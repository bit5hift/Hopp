//! Scanners Windows : menu Démarrer, apps du Store et bibliothèques de jeux.

use super::{Entry, IconRef, Kind, Launch};
use serde::Deserialize;
use std::os::windows::process::CommandExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
use winreg::RegKey;

use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, ShellExecuteW, ShellLink,
    SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

fn entry(id: String, name: String, kind: Kind, source: &'static str, badge: &str, launch: Launch, icon: IconRef, path: Option<String>) -> Entry {
    Entry { id, name: name.trim().to_string(), kind, source, badge: badge.to_string(), path, launch, icon }
}

fn shell(target: impl Into<String>) -> Launch {
    Launch { target: target.into(), args: None, cwd: None }
}

/// Raccourcis qu'on ne veut jamais voir : désinstalleurs, aides, sites web…
fn is_junk(name: &str) -> bool {
    let n = name.to_lowercase();
    const BAD: &[&str] = &[
        "uninstall", "désinstall", "desinstall", "deinstall", "unins", "readme", "read me", "lisez-moi",
        "release notes", "notes de version", "documentation", "manual", "manuel", "help", "aide ",
        "website", "site web", "support", "license", "licence", "changelog", "what's new", "redistributable",
    ];
    BAD.iter().any(|b| n.contains(b)) || n == "aide"
}

fn walk(dir: &Path, depth: usize, exts: &[&str], out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, depth - 1, exts, out);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if exts.iter().any(|x| x.eq_ignore_ascii_case(ext)) {
                out.push(p);
            }
        }
    }
}

fn init_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// Cible et arguments d'un raccourci .lnk.
fn resolve_lnk(path: &Path) -> Option<(String, String)> {
    init_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(path.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let target = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]);
        let mut abuf = [0u16; 1024];
        let _ = link.GetArguments(&mut abuf);
        let args = String::from_utf16_lossy(&abuf[..abuf.iter().position(|&c| c == 0).unwrap_or(0)]);
        Some((target, args))
    }
}

fn read_url_file(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("URL=").map(|s| s.trim().to_string()))
}

// ---------------------------------------------------------------- menu Démarrer

pub fn start_menu_shortcuts() -> Vec<Entry> {
    let mut dirs = Vec::new();
    if let Some(p) = env_path("ProgramData") {
        dirs.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = env_path("APPDATA") {
        dirs.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut files = Vec::new();
    for d in &dirs {
        walk(d, 6, &["lnk", "url"], &mut files);
    }
    files.into_iter().filter_map(shortcut_entry("start", "Installée")).collect()
}

/// Transforme un .lnk / .url / .exe en entrée.
fn shortcut_entry(source: &'static str, badge: &'static str) -> impl Fn(PathBuf) -> Option<Entry> {
    move |p: PathBuf| {
        let name = p.file_stem()?.to_string_lossy().to_string();
        if is_junk(&name) {
            return None;
        }
        let ps = p.to_string_lossy().to_string();
        let ext = p.extension()?.to_string_lossy().to_lowercase();
        let id = format!("file:{}", ps.to_lowercase());
        match ext.as_str() {
            "url" => {
                let url = read_url_file(&p)?;
                let lower = url.to_lowercase();
                if lower.starts_with("http") || lower.starts_with("file:") {
                    return None;
                }
                let (src, b): (&'static str, &str) = if lower.starts_with("steam://") {
                    ("steam", "Steam")
                } else if lower.starts_with("com.epicgames.launcher://") {
                    ("epic", "Epic Games")
                } else if lower.starts_with("uplay://") {
                    ("ubi", "Ubisoft Connect")
                } else {
                    (source, badge)
                };
                let kind = if src == source { Kind::App } else { Kind::Game };
                Some(entry(id, name, kind, src, b, shell(ps.clone()), IconRef::Shell(ps), None))
            }
            "lnk" => {
                let (target, _args) = resolve_lnk(&p).unwrap_or_default();
                let tl = target.to_lowercase();
                if !tl.is_empty() {
                    let text_ext = [".txt", ".pdf", ".chm", ".htm", ".html", ".rtf", ".md", ".url", ".ini", ".log"];
                    if text_ext.iter().any(|x| tl.ends_with(x)) || tl.contains("unins") {
                        return None;
                    }
                }
                let path = if tl.ends_with(".exe") && exists(&target) { Some(target) } else { Some(ps.clone()) };
                let kind = if tl.contains(r"\steamapps\common\") || tl.contains(r"\xboxgames\") { Kind::Game } else { Kind::App };
                Some(entry(id, name, kind, source, badge, shell(ps.clone()), IconRef::Shell(ps), path))
            }
            "exe" => {
                let n = name.to_lowercase();
                if ["setup", "crash", "helper", "updater", "update", "install", "redist", "vc_redist"].iter().any(|b| n.contains(b)) {
                    return None;
                }
                let cwd = p.parent().map(|d| d.to_string_lossy().to_string());
                Some(entry(id, name, Kind::App, source, badge, Launch { target: ps.clone(), args: None, cwd }, IconRef::Shell(ps.clone()), Some(ps)))
            }
            _ => None,
        }
    }
}

pub fn folders(list: &[String]) -> Vec<Entry> {
    let mut files = Vec::new();
    for f in list {
        walk(Path::new(f), 3, &["exe", "lnk", "url"], &mut files);
    }
    files.into_iter().filter_map(shortcut_entry("folders", "Dossier")).collect()
}

// ---------------------------------------------------------------- apps du Store (et Xbox)

#[derive(Deserialize)]
struct PsApps {
    #[serde(default)]
    apps: Vec<PsApp>,
}

#[derive(Deserialize)]
struct PsApp {
    n: Option<String>,
    id: Option<String>,
    #[serde(default)]
    g: bool,
}

const PS_SCRIPT: &str = r#"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$games = @{}
try {
  Get-AppxPackage | ForEach-Object {
    if ($_.InstallLocation -and (Test-Path -LiteralPath (Join-Path $_.InstallLocation 'MicrosoftGame.config'))) { $games[$_.PackageFamilyName] = $true }
  }
} catch {}
$apps = @(Get-StartApps | ForEach-Object {
  $pfn = ($_.AppID -split '!')[0]
  [pscustomobject]@{ n = $_.Name; id = $_.AppID; g = [bool]$games[$pfn] }
})
@{ apps = $apps } | ConvertTo-Json -Compress -Depth 3
"#;

/// Toutes les apps de « shell:AppsFolder » (Win32 + Store), via Get-StartApps.
/// Renvoie (apps, jeux Xbox / Game Pass).
pub fn start_apps() -> (Vec<Entry>, Vec<Entry>) {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", PS_SCRIPT])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else { return (vec![], vec![]) };
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim_start_matches('\u{feff}').trim();
    let Ok(parsed) = serde_json::from_str::<PsApps>(text) else { return (vec![], vec![]) };
    let mut apps = Vec::new();
    let mut games = Vec::new();
    for a in parsed.apps {
        let (Some(name), Some(aumid)) = (a.n, a.id) else { continue };
        if is_junk(&name) || aumid.to_lowercase().starts_with("http") {
            continue;
        }
        let parsing = format!(r"shell:AppsFolder\{aumid}");
        let id = format!("app:{}", aumid.to_lowercase());
        let launch = shell(parsing.clone());
        let icon = IconRef::Shell(parsing);
        if a.g {
            games.push(entry(id, name, Kind::Game, "xbox", "Xbox", launch, icon, None));
            continue;
        }
        let (kind, badge) = if aumid.contains('!') {
            let pfn = aumid.to_lowercase();
            if pfn.starts_with("microsoft.windows") || pfn.starts_with("windows.") || pfn.starts_with("microsoftwindows.") {
                (Kind::System, "Windows")
            } else {
                (Kind::App, "Microsoft Store")
            }
        } else if aumid.starts_with('{') || aumid.starts_with("Microsoft.Windows") {
            (Kind::System, "Windows")
        } else {
            (Kind::App, "Installée")
        };
        apps.push(entry(id, name, kind, "start", badge, launch, icon, None));
    }
    (apps, games)
}

// ---------------------------------------------------------------- Steam

/// Extrait les paires "clé" "valeur" d'un fichier VDF/ACF (format texte de Steam).
fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut toks = Vec::new();
        let mut cur = String::new();
        let mut in_q = false;
        let mut esc = false;
        for c in line.chars() {
            if in_q {
                if esc {
                    cur.push(c);
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_q = false;
                    toks.push(std::mem::take(&mut cur));
                } else {
                    cur.push(c);
                }
            } else if c == '"' {
                in_q = true;
            }
        }
        if toks.len() == 2 {
            out.push((toks[0].to_lowercase(), toks[1].clone()));
        }
    }
    out
}

fn steam_root() -> Option<PathBuf> {
    let hk = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(k) = hk.open_subkey(r"Software\Valve\Steam") {
        if let Ok(p) = k.get_value::<String, _>("SteamPath") {
            let p = PathBuf::from(p.replace('/', "\\"));
            if p.exists() {
                return Some(p);
            }
        }
    }
    let p = PathBuf::from(r"C:\Program Files (x86)\Steam");
    p.exists().then_some(p)
}

/// Icône d'un jeu Steam, de la plus fidèle à la plus approximative :
/// icône du cache Steam, .ico du raccourci Steam, icône de l'exécutable du jeu, puis jaquette.
fn steam_icon(root: &Path, appid: &str, game_dir: Option<&Path>, url_icons: &HashMap<String, String>) -> IconRef {
    let cache = root.join(r"appcache\librarycache");
    let old = cache.join(format!("{appid}_icon.jpg"));
    if old.exists() {
        return IconRef::Image(old.to_string_lossy().to_string());
    }
    // Nouveau format : un dossier par jeu, l'icône est nommée par son empreinte SHA-1.
    let mut files = Vec::new();
    walk(&cache.join(appid), 3, &["jpg", "png", "ico"], &mut files);
    for p in &files {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if stem.len() == 40 && stem.chars().all(|c| c.is_ascii_hexdigit()) {
            return IconRef::Image(p.to_string_lossy().to_string());
        }
    }
    if let Some(ico) = url_icons.get(appid).filter(|p| exists(p)) {
        return IconRef::Shell(ico.clone());
    }
    if let Some(exe) = game_dir.and_then(main_exe) {
        return IconRef::Shell(exe);
    }
    for name in ["library_600x900.jpg", "header.jpg"] {
        if let Some(p) = files.iter().find(|p| p.file_name().map(|n| n == name).unwrap_or(false)) {
            return IconRef::Image(p.to_string_lossy().to_string());
        }
    }
    IconRef::None
}

/// L'exécutable principal d'un dossier de jeu : le plus gros .exe qui n'est pas un outil annexe.
fn main_exe(dir: &Path) -> Option<String> {
    let mut exes = Vec::new();
    walk(dir, 4, &["exe"], &mut exes);
    const SKIP: &[&str] = &["unins", "crash", "redist", "setup", "prereq", "dxsetup", "vcredist", "vc_redist", "easyanticheat", "eac", "battleye", "report", "helper", "cefprocess", "dotnet", "directx", "install", "updater", "uploader"];
    exes.into_iter()
        .filter(|p| {
            let n = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let full = p.to_string_lossy().to_lowercase();
            !SKIP.iter().any(|k| n.contains(k)) && !full.contains("_commonredist") && !full.contains("\\redist")
        })
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .map(|p| p.to_string_lossy().to_string())
}

/// Icônes des raccourcis Steam (.url) du menu Démarrer et du Bureau, par appid.
fn steam_url_icons() -> HashMap<String, String> {
    let mut dirs = Vec::new();
    for (var, sub) in [("ProgramData", r"Microsoft\Windows\Start Menu\Programs"), ("APPDATA", r"Microsoft\Windows\Start Menu\Programs"), ("USERPROFILE", "Desktop"), ("PUBLIC", "Desktop")] {
        if let Some(p) = env_path(var) {
            dirs.push(p.join(sub));
        }
    }
    let mut files = Vec::new();
    for d in &dirs {
        walk(d, 5, &["url"], &mut files);
    }
    let mut out = HashMap::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let url = text.lines().find_map(|l| l.trim().strip_prefix("URL="));
        let icon = text.lines().find_map(|l| l.trim().strip_prefix("IconFile="));
        if let (Some(url), Some(icon)) = (url, icon) {
            if let Some(id) = url.trim().strip_prefix("steam://rungameid/") {
                out.insert(id.trim().to_string(), icon.trim().to_string());
            }
        }
    }
    out
}

pub fn steam() -> Vec<Entry> {
    let Some(root) = steam_root() else { return vec![] };
    let mut libs = vec![root.clone()];
    if let Ok(t) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&t) {
            if k == "path" {
                let p = PathBuf::from(v.replace('/', "\\"));
                if !libs.contains(&p) {
                    libs.push(p);
                }
            }
        }
    }
    // Outils Steam qui ne sont pas des jeux.
    let url_icons = steam_url_icons();
    const TOOLS: &[&str] = &["228980", "1070560", "1391110", "1628350", "1493710", "2180100", "250820"];
    let mut out = Vec::new();
    for lib in libs {
        let Ok(rd) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let fname = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(&p) else { continue };
            let pairs = vdf_pairs(&t);
            let get = |k: &str| pairs.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
            let (Some(appid), Some(name)) = (get("appid"), get("name")) else { continue };
            let nl = name.to_lowercase();
            if TOOLS.contains(&appid.as_str()) || nl.starts_with("proton") || nl.starts_with("steam linux runtime") || nl.contains("redistributable") {
                continue;
            }
            let game_dir = get("installdir").map(|d| lib.join(r"steamapps\common").join(d)).filter(|d| d.exists());
            let icon = steam_icon(&root, &appid, game_dir.as_deref(), &url_icons);
            out.push(entry(format!("steam:{appid}"), name, Kind::Game, "steam", "Steam", shell(format!("steam://rungameid/{appid}")), icon, None));
        }
    }
    out
}

// ---------------------------------------------------------------- Epic Games

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicItem {
    display_name: Option<String>,
    app_name: Option<String>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
    install_location: Option<String>,
    launch_executable: Option<String>,
    #[serde(default)]
    app_categories: Vec<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
}

pub fn epic() -> Vec<Entry> {
    let Some(pd) = env_path("ProgramData") else { return vec![] };
    let dir = pd.join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().map(|x| x != "item").unwrap_or(true) {
            continue;
        }
        let Ok(t) = std::fs::read_to_string(&p) else { continue };
        let Ok(it) = serde_json::from_str::<EpicItem>(&t) else { continue };
        if it.incomplete || (!it.app_categories.is_empty() && !it.app_categories.iter().any(|c| c == "games")) {
            continue;
        }
        let (Some(name), Some(app), Some(ns), Some(cat)) = (it.display_name, it.app_name, it.catalog_namespace, it.catalog_item_id) else { continue };
        if app.starts_with("UE_") {
            continue;
        }
        let exe = match (&it.install_location, &it.launch_executable) {
            (Some(dir), Some(exe)) if !exe.is_empty() => Some(Path::new(dir).join(exe).to_string_lossy().to_string()),
            _ => None,
        };
        let icon = exe.clone().filter(|x| exists(x)).map(IconRef::Shell).unwrap_or(IconRef::None);
        let url = format!("com.epicgames.launcher://apps/{ns}%3A{cat}%3A{app}?action=launch&silent=true");
        out.push(entry(format!("epic:{}", app.to_lowercase()), name, Kind::Game, "epic", "Epic Games", shell(url), icon, exe));
    }
    out
}

// ---------------------------------------------------------------- GOG

fn hklm32(path: &str) -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_32KEY).ok()
}

pub fn gog() -> Vec<Entry> {
    let Some(games) = hklm32(r"SOFTWARE\GOG.com\Games") else { return vec![] };
    let mut out = Vec::new();
    for id in games.enum_keys().flatten() {
        let Ok(k) = games.open_subkey(&id) else { continue };
        let name: String = k.get_value("gameName").unwrap_or_default();
        let exe: String = k.get_value("exe").unwrap_or_default();
        if name.is_empty() || exe.is_empty() || !exists(&exe) {
            continue;
        }
        let cwd: Option<String> = k.get_value("workingDir").ok().filter(|s: &String| !s.is_empty());
        let args: Option<String> = k.get_value("launchParam").ok().filter(|s: &String| !s.is_empty());
        let launch = Launch { target: exe.clone(), args, cwd };
        out.push(entry(format!("gog:{id}"), name, Kind::Game, "gog", "GOG", launch, IconRef::Shell(exe.clone()), Some(exe)));
    }
    out
}

// ---------------------------------------------------------------- Ubisoft Connect

fn uninstall_keys() -> Vec<RegKey> {
    let mut v = Vec::new();
    let path = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(k) = lm.open_subkey_with_flags(path, KEY_READ) {
        v.push(k);
    }
    if let Ok(k) = lm.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_32KEY) {
        v.push(k);
    }
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path) {
        v.push(k);
    }
    v
}

/// Chemin d'un .exe tiré d'une valeur DisplayIcon ("C:\x\jeu.exe",0).
fn exe_from_display_icon(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"');
    let s = match s.rfind(',') {
        Some(i) if s[i + 1..].trim().parse::<i32>().is_ok() => &s[..i],
        _ => s,
    };
    let s = s.trim().trim_matches('"').to_string();
    (s.to_lowercase().ends_with(".exe") && exists(&s)).then_some(s)
}

pub fn ubisoft() -> Vec<Entry> {
    let Some(installs) = hklm32(r"SOFTWARE\Ubisoft\Launcher\Installs") else { return vec![] };
    let uninst = uninstall_keys();
    let mut out = Vec::new();
    for id in installs.enum_keys().flatten() {
        let Ok(k) = installs.open_subkey(&id) else { continue };
        let dir: String = k.get_value("InstallDir").unwrap_or_default();
        if dir.is_empty() {
            continue;
        }
        let mut name = String::new();
        let mut icon = IconRef::None;
        for u in &uninst {
            if let Ok(uk) = u.open_subkey(format!("Uplay Install {id}")) {
                name = uk.get_value("DisplayName").unwrap_or_default();
                if let Some(exe) = uk.get_value::<String, _>("DisplayIcon").ok().and_then(|s| exe_from_display_icon(&s)) {
                    icon = IconRef::Shell(exe);
                }
                break;
            }
        }
        if name.is_empty() {
            name = Path::new(dir.trim_end_matches(['/', '\\'])).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        }
        out.push(entry(format!("ubi:{id}"), name, Kind::Game, "ubi", "Ubisoft", shell(format!("uplay://launch/{id}/0")), icon, Some(dir)));
    }
    out
}

// ---------------------------------------------------------------- Battle.net, EA app

/// Jeux trouvés dans la liste « Programmes et fonctionnalités », par éditeur.
pub fn uninstall_games(source: &'static str) -> Vec<Entry> {
    let (publisher, badge, launchers): (&str, &str, &[&str]) = match source {
        "bnet" => ("blizzard", "Battle.net", &["battle.net"]),
        _ => ("electronic arts", "EA", &["ea app", "origin", "ea desktop"]),
    };
    let mut out = Vec::new();
    for root in uninstall_keys() {
        for sub in root.enum_keys().flatten() {
            let Ok(k) = root.open_subkey(&sub) else { continue };
            let pubr: String = k.get_value("Publisher").unwrap_or_default();
            if !pubr.to_lowercase().contains(publisher) {
                continue;
            }
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            let nl = name.to_lowercase();
            if name.is_empty() || is_junk(&name) || launchers.iter().any(|l| nl == *l) {
                continue;
            }
            if k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            let Some(exe) = k.get_value::<String, _>("DisplayIcon").ok().and_then(|s| exe_from_display_icon(&s)) else { continue };
            let cwd = Path::new(&exe).parent().map(|d| d.to_string_lossy().to_string());
            let launch = Launch { target: exe.clone(), args: None, cwd };
            out.push(entry(format!("{source}:{}", sub.to_lowercase()), name, Kind::Game, source, badge, launch, IconRef::Shell(exe.clone()), Some(exe)));
        }
    }
    out
}

// ---------------------------------------------------------------- lancement

fn wide_opt(s: &Option<String>) -> Option<HSTRING> {
    s.as_ref().filter(|x| !x.is_empty()).map(HSTRING::from)
}

pub fn shell_execute(l: &Launch, as_admin: bool) -> Result<(), String> {
    init_com();
    let verb = if as_admin { Some(HSTRING::from("runas")) } else { None };
    let file = HSTRING::from(l.target.as_str());
    let args = wide_opt(&l.args);
    let cwd = wide_opt(&l.cwd);
    let p = |h: &Option<HSTRING>| h.as_ref().map(|x| PCWSTR(x.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let r = ShellExecuteW(None::<HWND>, p(&verb), &file, p(&args), p(&cwd), SW_SHOWNORMAL);
        if r.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Impossible d'ouvrir « {} » (code {}).", l.target, r.0 as isize))
        }
    }
}

pub fn reveal(path: &str) -> Result<(), String> {
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- icônes

/// Icône d'un élément shell (fichier, raccourci, app du Store) encodée en PNG.
pub fn shell_icon_png(parsing: &str, size: i32) -> Option<Vec<u8>> {
    init_com();
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let hbmp = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY).ok()?;
        let obj = HGDIOBJ(hbmp.0);
        let mut bm = BITMAP::default();
        let got = GetObjectW(obj, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            let _ = DeleteObject(obj);
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let hdc = GetDC(None);
        let lines = GetDIBits(hdc, hbmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        ReleaseDC(None, hdc);
        let _ = DeleteObject(obj);
        if lines == 0 {
            return None;
        }
        let has_alpha = buf.chunks_exact(4).any(|px| px[3] != 0);
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2); // BGRA -> RGBA
            if !has_alpha {
                px[3] = 255;
            } else if px[3] > 0 && px[3] < 255 {
                // Alpha prémultiplié -> alpha droit.
                let a = px[3] as u32;
                for c in &mut px[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().ok()?;
            wr.write_image_data(&buf).ok()?;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vdf() {
        let t = "\"AppState\"\n{\n\t\"appid\"\t\t\"570\"\n\t\"name\"\t\t\"Dota \\\"2\\\"\"\n}";
        let p = vdf_pairs(t);
        assert_eq!(p, vec![("appid".into(), "570".into()), ("name".into(), "Dota \"2\"".into())]);
    }
}
