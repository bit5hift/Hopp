//! Touche Windows seule comme raccourci.
//!
//! RegisterHotKey ne sait pas capter la touche Windows toute seule. On pose donc
//! un hook clavier bas niveau qui **retient** l'appui sur la touche Windows :
//! Windows ne le voit pas tant qu'on ne sait pas ce que l'utilisateur veut faire.
//! - Win relâchée seule : on avale aussi le relâchement. Windows n'a rien vu,
//!   donc pas de menu Démarrer, ni à l'ouverture ni à la fermeture de Hopp.
//! - Une autre touche arrive pendant que Win est tenue (Win+E, Win+L…) : on
//!   rejoue l'appui sur Win puis cette touche, et la combinaison marche normalement.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::OnceLock;

/// 0 = inactif, 1 = la touche Windows ouvre Hopp, 2 = enregistrement d'un raccourci.
static MODE: AtomicU8 = AtomicU8::new(0);
static CALLBACK: OnceLock<Box<dyn Fn(Tap) + Send + Sync>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub enum Tap {
    /// La touche Windows a été tapée seule alors qu'elle sert de raccourci.
    Toggle,
    /// La touche Windows a été tapée seule pendant l'enregistrement d'un raccourci.
    Recorded,
}

/// Raccourci « relais » enregistré par Hopp (RegisterHotKey) quand la touche Windows sert
/// de raccourci. Sur un appui de Win seule, le hook simule ce raccourci : Windows envoie
/// alors WM_HOTKEY à Hopp, ce qui lui donne le droit de passer au premier plan. Sans ça,
/// Windows refuse le premier plan (l'appui a été avalé), Hopp perd le focus aussitôt
/// et la fenêtre précédente ou le menu Démarrer reprend la main.
pub const RELAY_ACCEL: &str = "ctrl+alt+shift+F24";
static RELAY: AtomicBool = AtomicBool::new(false);

pub fn set_relay(on: bool) {
    RELAY.store(on, Ordering::SeqCst);
}

pub fn set_mode_toggle(on: bool) {
    MODE.store(if on { 1 } else { 0 }, Ordering::SeqCst);
}

pub fn set_mode_record() {
    MODE.store(2, Ordering::SeqCst);
}

/// Fenêtre au premier plan (processus, classe, titre), pour le journal de diagnostic.
pub fn foreground_info() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let mut cls = [0u16; 128];
        let n = GetClassNameW(fg, &mut cls) as usize;
        let mut title = [0u16; 128];
        let t = GetWindowTextW(fg, &mut title) as usize;
        format!(
            "fg_pid={pid} class={} title={:?}",
            String::from_utf16_lossy(&cls[..n.min(128)]),
            String::from_utf16_lossy(&title[..t.min(128)])
        )
    }
    #[cfg(not(windows))]
    String::new()
}

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Journal de diagnostic du clavier, seulement en mode dev : %TEMP%\hopp-keys.log.
/// Écrit par un fil à part pour ne jamais ralentir le hook.
pub fn debug_log(line: &str) {
    #[cfg(debug_assertions)]
    {
        use std::sync::mpsc::{channel, Sender};
        use std::sync::Mutex;
        static TX: OnceLock<Mutex<Sender<String>>> = OnceLock::new();
        let tx = TX.get_or_init(|| {
            let (tx, rx) = channel::<String>();
            std::thread::spawn(move || {
                use std::io::Write;
                let path = std::env::temp_dir().join("hopp-keys.log");
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
                for l in rx {
                    if let Some(f) = f.as_mut() {
                        let _ = writeln!(f, "{l}");
                        let _ = f.flush();
                    }
                }
            });
            Mutex::new(tx)
        });
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 1_000_000).unwrap_or(0);
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(format!("{ms:>6} {line}"));
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = line;
}

pub fn install(cb: impl Fn(Tap) + Send + Sync + 'static) {
    let _ = CALLBACK.set(Box::new(cb));
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    imp::spawn();
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU16};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN, VK_RWIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, SetWindowsHookExW, TranslateMessage,
        KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP,
    };

    /// Win est tenue et retenue (Windows ne l'a pas vue).
    static HELD: AtomicBool = AtomicBool::new(false);
    /// Win a été rejouée vers Windows (une combinaison est en cours).
    static RELEASED_TO_OS: AtomicBool = AtomicBool::new(false);
    static HELD_VK: AtomicU16 = AtomicU16::new(0);

    fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let mode = MODE.load(Ordering::SeqCst);
            if mode != 0 && (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
                let vk = kb.vkCode as u16;
                let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                let held = HELD.load(Ordering::SeqCst);
                let replayed = RELEASED_TO_OS.load(Ordering::SeqCst);
                if is_win || held || replayed {
                    let fg = GetForegroundWindow();
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(fg, Some(&mut pid));
                    super::debug_log(&format!(
                        "key vk={vk:#04x} msg={msg:#06x} flags={:#x} held={held} replayed={replayed} mode={mode} fg_pid={pid} self={}",
                        kb.flags.0,
                        pid == std::process::id()
                    ));
                }

                if is_win && down {
                    if !held && !replayed {
                        HELD.store(true, Ordering::SeqCst);
                        HELD_VK.store(vk, Ordering::SeqCst);
                    }
                    // Appui retenu (et ses répétitions) : Windows ne voit rien pour l'instant.
                    if !replayed {
                        return LRESULT(1);
                    }
                } else if !is_win && down && held && !replayed {
                    // Combinaison Win + touche : on rejoue Win puis cette touche, dans l'ordre.
                    RELEASED_TO_OS.store(true, Ordering::SeqCst);
                    HELD.store(false, Ordering::SeqCst);
                    let win = HELD_VK.load(Ordering::SeqCst);
                    let mut f = KEYBD_EVENT_FLAGS(0);
                    if (kb.flags.0 & LLKHF_EXTENDED.0) != 0 {
                        f |= KEYEVENTF_EXTENDEDKEY;
                    }
                    let inputs = [key(win, 0, KEYEVENTF_EXTENDEDKEY), key(vk, kb.scanCode as u16, f)];
                    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                    return LRESULT(1);
                } else if is_win && up {
                    if replayed {
                        // Fin d'une combinaison : le relâchement passe normalement.
                        RELEASED_TO_OS.store(false, Ordering::SeqCst);
                        HELD.store(false, Ordering::SeqCst);
                    } else if held {
                        // Win tapée seule : on avale le relâchement, Windows n'a rien vu.
                        HELD.store(false, Ordering::SeqCst);
                        let tap = if mode == 2 { Tap::Recorded } else { Tap::Toggle };
                        if matches!(tap, Tap::Toggle) && RELAY.load(Ordering::SeqCst) {
                            // Ctrl+Alt+Maj+F24, injecté : il passe le hook et déclenche WM_HOTKEY chez Hopp.
                            const F24: u16 = 0x87;
                            let (ctrl, alt, shift) = (0x11u16, 0x12u16, 0x10u16);
                            let up = KEYEVENTF_KEYUP;
                            let none = KEYBD_EVENT_FLAGS(0);
                            let inputs = [
                                key(ctrl, 0, none), key(alt, 0, none), key(shift, 0, none), key(F24, 0, none),
                                key(F24, 0, up), key(shift, 0, up), key(alt, 0, up), key(ctrl, 0, up),
                            ];
                            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                            super::debug_log("tap: relais Ctrl+Alt+Maj+F24 envoyé");
                            return LRESULT(1);
                        }
                        std::thread::spawn(move || {
                            if let Some(cb) = CALLBACK.get() {
                                cb(tap);
                            }
                        });
                        return LRESULT(1);
                    }
                }
            } else if (kb.vkCode as u16 == VK_LWIN.0 || kb.vkCode as u16 == VK_RWIN.0) && mode != 0 {
                super::debug_log(&format!("key injecté vk={:#04x} msg={:#06x} (laissé passer)", kb.vkCode, wparam.0));
            } else if mode == 0 && (HELD.load(Ordering::SeqCst) || RELEASED_TO_OS.load(Ordering::SeqCst)) {
                HELD.store(false, Ordering::SeqCst);
                RELEASED_TO_OS.store(false, Ordering::SeqCst);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    pub fn spawn() {
        std::thread::Builder::new()
            .name("hopp-winkey".into())
            .spawn(|| unsafe {
                let hmod = GetModuleHandleW(None).ok();
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), hmod.map(|h| h.into()), 0);
                if let Err(e) = &hook {
                    super::debug_log(&format!("hook: échec de l'installation : {e}"));
                    return;
                }
                super::debug_log("hook: installé");
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();
    }
}
