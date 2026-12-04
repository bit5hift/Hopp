//! Hopp : un lanceur rapide pour Windows.

mod index;
mod settings;
mod winkey;

use index::Entry;
use serde::Serialize;
use settings::{now_secs, Hotkey, Settings, Store, Usage};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Color, Effect, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const LAUNCHER: &str = "launcher";
const TRAY_ID: &str = "hopp-tray";

struct AppState {
    store: Store,
    settings: Mutex<Settings>,
    usage: Mutex<HashMap<String, Usage>>,
    entries: Mutex<Arc<Vec<Entry>>>,
    icons: Mutex<HashMap<String, Option<String>>>,
    scanning: AtomicBool,
}

type St<'a> = tauri::State<'a, AppState>;

// ------------------------------------------------------------------ fenêtres

fn launcher(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LAUNCHER)
}

fn place_launcher(app: &AppHandle, w: &WebviewWindow) {
    let active = app.state::<AppState>().settings.lock().unwrap().open_on_active_screen;
    let monitor = if active {
        app.cursor_position().ok().and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
    } else {
        None
    }
    .or_else(|| app.primary_monitor().ok().flatten());
    let (Some(m), Ok(size)) = (monitor, w.outer_size()) else { return };
    let (mp, ms) = (m.position(), m.size());
    let x = mp.x + (ms.width as i32 - size.width as i32) / 2;
    let y = mp.y + (ms.height as f64 * 0.2) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

fn show_launcher(app: &AppHandle) {
    let Some(w) = launcher(app) else { return };
    winkey::debug_log("launcher: show");
    place_launcher(app, &w);
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    let _ = app.emit_to(LAUNCHER, "launcher-shown", ());
}

fn hide_launcher(app: &AppHandle) {
    if let Some(w) = launcher(app) {
        if w.is_visible().unwrap_or(false) {
            winkey::debug_log("launcher: hide");
        }
        let _ = w.hide();
        let _ = app.emit_to(LAUNCHER, "launcher-hidden", ());
    }
}

/// Bascule selon l'état réel : visible -> on masque, masqué -> on affiche.
/// (Quand Hopp perd le focus, il se masque tout seul : voir `on_window_event` et l'écouteur
/// `blur` côté interface.)
fn toggle_launcher(app: &AppHandle) {
    let Some(w) = launcher(app) else { return };
    let visible = w.is_visible().unwrap_or(false);
    winkey::debug_log(&format!("toggle: visible={visible} focused={:?}", w.is_focused().ok()));
    if visible {
        hide_launcher(app);
    } else {
        show_launcher(app);
    }
}

/// Mica sur Windows 11, Acrylic sur Windows 10.
fn panel_effects() -> tauri::utils::config::WindowEffectsConfig {
    #[cfg(windows)]
    let win11 = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|b| b.parse::<u32>().ok())
        .map(|b| b >= 22000)
        .unwrap_or(false);
    #[cfg(not(windows))]
    let win11 = false;
    let effect = if win11 { Effect::MicaDark } else { Effect::Acrylic };
    EffectsBuilder::new().effect(effect).color(Color(13, 11, 20, 200)).build()
}

fn open_panel(app: &AppHandle, label: &str, page: &str, title: &str, w: f64, h: f64) {
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(w, h)
        .resizable(false)
        .maximizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .center()
        .effects(panel_effects())
        .build();
    if let Ok(win) = built {
        let _ = win.set_focus();
    }
}

fn open_settings(app: &AppHandle) {
    hide_launcher(app);
    open_panel(app, "settings", "settings.html", "Paramètres de Hopp", 960.0, 640.0);
}

fn open_onboarding(app: &AppHandle) {
    open_panel(app, "onboarding", "onboarding.html", "Bienvenue dans Hopp", 860.0, 580.0);
}

// ------------------------------------------------------------------ raccourci

fn apply_hotkey(app: &AppHandle, hk: &Hotkey) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if hk.is_win_key() {
        let relay = gs
            .on_shortcut(winkey::RELAY_ACCEL, |app, _sc, ev| {
                if ev.state == ShortcutState::Pressed {
                    winkey::debug_log("relais: WM_HOTKEY reçu");
                    toggle_launcher(app);
                }
            })
            .is_ok();
        winkey::set_relay(relay);
        winkey::debug_log(&format!("raccourci: touche Windows (relais={relay})"));
        winkey::set_mode_toggle(true);
        return Ok(());
    }
    winkey::set_relay(false);
    winkey::set_mode_toggle(false);
    gs.on_shortcut(hk.accel.as_str(), |app, _sc, ev| {
        if ev.state == ShortcutState::Pressed {
            toggle_launcher(app);
        }
    })
    .map_err(|e| format!("Ce raccourci est déjà pris par Windows ou une autre app ({e})."))
}

// ------------------------------------------------------------------ index

fn rescan(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit("index-updated", ());
    let app = app.clone();
    std::thread::spawn(move || {
        let (disabled, folders) = {
            let s = app.state::<AppState>().settings.lock().unwrap().clone();
            (s.disabled_sources, s.extra_folders)
        };
        let entries = index::build(&disabled, &folders);
        let state = app.state::<AppState>();
        *state.entries.lock().unwrap() = Arc::new(entries);
        state.scanning.store(false, Ordering::SeqCst);
        let _ = app.emit("index-updated", ());
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryOut<'a> {
    #[serde(flatten)]
    entry: &'a Entry,
    uses: u32,
    last: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexOut<'a> {
    entries: Vec<EntryOut<'a>>,
    scanning: bool,
}

#[tauri::command]
fn get_index(state: St<'_>) -> serde_json::Value {
    let entries = state.entries.lock().unwrap().clone();
    let usage = state.usage.lock().unwrap();
    let out = IndexOut {
        entries: entries
            .iter()
            .map(|e| {
                let u = usage.get(&e.id).cloned().unwrap_or_default();
                EntryOut { entry: e, uses: u.count, last: u.last }
            })
            .collect(),
        scanning: state.scanning.load(Ordering::SeqCst),
    };
    serde_json::to_value(out).unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceOut {
    id: &'static str,
    name: &'static str,
    color: &'static str,
    initials: &'static str,
    count: usize,
    games: usize,
    enabled: bool,
}

#[tauri::command]
fn get_sources(state: St<'_>) -> Vec<SourceOut> {
    let entries = state.entries.lock().unwrap().clone();
    let disabled = state.settings.lock().unwrap().disabled_sources.clone();
    index::SOURCES
        .iter()
        .map(|s| {
            let mine = entries.iter().filter(|e| e.source == s.id);
            let (count, games) = mine.fold((0, 0), |(c, g), e| (c + 1, g + (e.kind == index::Kind::Game) as usize));
            SourceOut {
                id: s.id,
                name: s.name,
                color: s.color,
                initials: s.initials,
                count,
                games,
                enabled: !disabled.iter().any(|d| d == s.id),
            }
        })
        .collect()
}

#[tauri::command]
async fn get_icons(app: AppHandle, ids: Vec<String>) -> HashMap<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let entries = state.entries.lock().unwrap().clone();
        let mut out = HashMap::new();
        for id in ids {
            let cached = state.icons.lock().unwrap().get(&id).cloned();
            let icon = match cached {
                Some(v) => v,
                None => {
                    let v = entries.iter().find(|e| e.id == id).and_then(|e| index::icon_data_url(&e.icon));
                    state.icons.lock().unwrap().insert(id.clone(), v.clone());
                    v
                }
            };
            if let Some(i) = icon {
                out.insert(id, i);
            }
        }
        out
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
fn rescan_now(app: AppHandle) {
    rescan(&app);
}

#[tauri::command]
fn launch(app: AppHandle, state: St<'_>, id: String, admin: Option<bool>) -> Result<(), String> {
    let entries = state.entries.lock().unwrap().clone();
    let e = entries.iter().find(|e| e.id == id).ok_or("Introuvable. Relance un scan.")?;
    hide_launcher(&app);
    index::launch(e, admin.unwrap_or(false))?;
    let mut usage = state.usage.lock().unwrap();
    let u = usage.entry(id).or_default();
    u.count += 1;
    u.last = now_secs();
    state.store.save_usage(&usage);
    Ok(())
}

#[tauri::command]
fn reveal(app: AppHandle, state: St<'_>, id: String) -> Result<(), String> {
    let entries = state.entries.lock().unwrap().clone();
    let path = entries.iter().find(|e| e.id == id).and_then(|e| e.path.clone()).ok_or("Pas d'emplacement connu.")?;
    hide_launcher(&app);
    index::reveal(&path)
}

#[tauri::command]
fn search_web(app: AppHandle, query: String) -> Result<(), String> {
    hide_launcher(&app);
    let q: String = query
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    index::open_url(&format!("https://www.google.com/search?q={q}"))
}

// ------------------------------------------------------------------ réglages

fn apply_side_effects(app: &AppHandle, s: &Settings) {
    let al = app.autolaunch();
    let enabled = al.is_enabled().unwrap_or(false);
    if s.launch_at_startup && !enabled {
        let _ = al.enable();
    } else if !s.launch_at_startup && enabled {
        let _ = al.disable();
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(!s.hide_tray);
    }
}

#[tauri::command]
fn get_settings(state: St<'_>) -> Settings {
    state.settings.lock().unwrap().clone()
}

/// Applique un objet partiel de réglages (ex. `{ "theme": "light" }`).
#[tauri::command]
fn update_settings(app: AppHandle, state: St<'_>, patch: serde_json::Value) -> Result<Settings, String> {
    let (new, sources_changed) = {
        let mut cur = state.settings.lock().unwrap();
        let mut v = serde_json::to_value(&*cur).map_err(|e| e.to_string())?;
        if let (Some(obj), Some(p)) = (v.as_object_mut(), patch.as_object()) {
            for (k, val) in p {
                if k != "hotkey" {
                    obj.insert(k.clone(), val.clone());
                }
            }
        }
        let new: Settings = serde_json::from_value(v).map_err(|e| e.to_string())?;
        let changed = new.disabled_sources != cur.disabled_sources || new.extra_folders != cur.extra_folders;
        *cur = new.clone();
        state.store.save_settings(&new);
        (new, changed)
    };
    apply_side_effects(&app, &new);
    let _ = app.emit("settings-changed", &new);
    if sources_changed {
        rescan(&app);
    }
    Ok(new)
}

#[tauri::command]
fn begin_hotkey_capture(app: AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    winkey::set_mode_record();
}

#[tauri::command]
fn end_hotkey_capture(app: AppHandle, state: St<'_>) {
    let hk = state.settings.lock().unwrap().hotkey.clone();
    let _ = apply_hotkey(&app, &hk);
}

#[tauri::command]
fn set_hotkey(app: AppHandle, state: St<'_>, accel: String, label: Vec<String>) -> Result<Settings, String> {
    let hk = Hotkey { accel, label };
    let old = state.settings.lock().unwrap().hotkey.clone();
    if let Err(e) = apply_hotkey(&app, &hk) {
        let _ = apply_hotkey(&app, &old);
        return Err(e);
    }
    let new = {
        let mut s = state.settings.lock().unwrap();
        s.hotkey = hk;
        state.store.save_settings(&s);
        s.clone()
    };
    let _ = app.emit("settings-changed", &new);
    Ok(new)
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("Ajouter un dossier à Hopp").blocking_pick_folder()?;
    picked.into_path().ok().map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn finish_onboarding(app: AppHandle, state: St<'_>) {
    {
        let mut s = state.settings.lock().unwrap();
        s.onboarded = true;
        state.store.save_settings(&s);
    }
    if let Some(w) = app.get_webview_window("onboarding") {
        let _ = w.close();
    }
    show_launcher(&app);
}

/// La touche Windows arrive dans la fenêtre de Hopp elle-même : quand Hopp est au premier
/// plan, Windows ne passe pas cet appui à notre hook clavier. On le gère donc ici :
/// à l'appui, touche masque (pas de Démarrer) ; au relâchement, Hopp se ferme.
#[tauri::command]
fn win_key_in_window(app: AppHandle, state: St<'_>, down: bool, alone: bool) {
    let is_win = state.settings.lock().map(|s| s.hotkey.is_win_key()).unwrap_or(false);
    if !is_win {
        return;
    }
    if down {
        winkey::mask();
        // On n'attend pas le relâchement côté page (pas toujours transmis) : on surveille
        // la touche nous-mêmes et on ferme Hopp dès qu'elle est relâchée.
        let app = app.clone();
        std::thread::spawn(move || {
            for _ in 0..500 {
                std::thread::sleep(std::time::Duration::from_millis(8));
                if !winkey::win_is_down() {
                    winkey::debug_log("fenêtre: Win relâchée -> hide");
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || hide_launcher(&a));
                    return;
                }
            }
        });
    } else if alone {
        winkey::debug_log("fenêtre: Win relâchée seule -> hide");
        hide_launcher(&app);
    }
}

#[tauri::command]
fn hide_launcher_cmd(app: AppHandle) {
    hide_launcher(&app);
}

#[tauri::command]
fn open_settings_cmd(app: AppHandle) {
    open_settings(&app);
}

#[tauri::command]
fn open_onboarding_cmd(app: AppHandle) {
    hide_launcher(&app);
    open_onboarding(&app);
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

// ------------------------------------------------------------------ démarrage

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Ouvrir Hopp", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Paramètres…", true, None::<&str>)?;
    let scan = MenuItem::with_id(app, "rescan", "Rescanner les apps", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter Hopp", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &settings, &scan, &sep, &quit])?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID).tooltip("Hopp").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.on_menu_event(|app, ev| match ev.id().as_ref() {
        "open" => show_launcher(app),
        "settings" => open_settings(app),
        "rescan" => rescan(app),
        "quit" => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, ev| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            show_launcher(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_launcher(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--autostart"])))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let dir = app.path().app_config_dir().unwrap_or_else(|_| std::env::temp_dir().join("hopp"));
            let store = Store::new(dir);
            let settings = store.load_settings();
            let usage = store.load_usage();
            app.manage(AppState {
                store,
                settings: Mutex::new(settings.clone()),
                usage: Mutex::new(usage),
                entries: Mutex::new(Arc::new(Vec::new())),
                icons: Mutex::new(HashMap::new()),
                scanning: AtomicBool::new(false),
            });

            build_tray(&handle)?;
            apply_side_effects(&handle, &settings);

            let h = handle.clone();
            winkey::install(move |tap| match tap {
                winkey::Tap::Toggle => {
                    let h2 = h.clone();
                    let _ = h.run_on_main_thread(move || toggle_launcher(&h2));
                }
                winkey::Tap::Recorded => {
                    let _ = h.emit("hotkey-win-tapped", ());
                }
            });
            if let Err(e) = apply_hotkey(&handle, &settings.hotkey) {
                eprintln!("raccourci : {e}");
            }

            rescan(&handle);
            let h = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(600));
                rescan(&h);
            });

            let autostarted = std::env::args().any(|a| a == "--autostart");
            if !settings.onboarded {
                open_onboarding(&handle);
            } else if !autostarted {
                show_launcher(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != LAUNCHER {
                return;
            }
            match event {
                WindowEvent::Focused(focused) => {
                    if *focused {
                        winkey::debug_log("launcher: focused=true");
                        // La vue web peut poser son propre hook clavier en prenant le focus :
                        // on repasse devant, tout de suite puis un peu après.
                        winkey::refresh();
                        std::thread::spawn(|| {
                            for ms in [150u64, 600] {
                                std::thread::sleep(std::time::Duration::from_millis(ms));
                                winkey::refresh();
                            }
                        });
                    } else {
                        let h = window.app_handle().clone();
                        // On regarde qui a pris le premier plan, juste après.
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(30));
                            winkey::debug_log(&format!("launcher: focused=false -> {}", winkey::foreground_info()));
                            let _ = h;
                        });
                    }
                    if !focused {
                        hide_launcher(window.app_handle());
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_launcher(window.app_handle());
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_index,
            win_key_in_window,
            get_sources,
            get_icons,
            rescan_now,
            launch,
            reveal,
            search_web,
            get_settings,
            update_settings,
            begin_hotkey_capture,
            end_hotkey_capture,
            set_hotkey,
            pick_folder,
            finish_onboarding,
            hide_launcher_cmd,
            open_settings_cmd,
            open_onboarding_cmd,
            quit,
            app_version
        ])
        .build(tauri::generate_context!())
        .expect("impossible de démarrer Hopp")
        .run(|_app, event| {
            // Hopp vit dans la zone de notification : fermer les fenêtres ne quitte pas l'app.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
