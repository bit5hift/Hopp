//! Réglages et statistiques d'usage, stockés en JSON dans le dossier de config de l'app.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkey {
    /// Accélérateur compris par le plugin global-shortcut (ex. "alt+Space"),
    /// ou "win" pour la touche Windows seule.
    pub accel: String,
    /// Libellés des touches, pour l'affichage (ex. ["Alt", "Espace"]).
    pub label: Vec<String>,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self { accel: "alt+Space".into(), label: vec!["Alt".into(), "Espace".into()] }
    }
}

impl Hotkey {
    pub fn is_win_key(&self) -> bool {
        self.accel.eq_ignore_ascii_case("win")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub onboarded: bool,
    pub hotkey: Hotkey,
    pub launch_at_startup: bool,
    pub open_on_active_screen: bool,
    pub clear_on_close: bool,
    pub hide_tray: bool,
    /// "dark" | "light" | "auto"
    pub theme: String,
    pub accent: String,
    /// Opacité du fond de la barre, de 40 à 100.
    pub opacity: u8,
    pub language: String,
    /// Sources désactivées par l'utilisateur (ids de `index::Source`).
    pub disabled_sources: Vec<String>,
    /// Dossiers ajoutés à la main, scannés pour .exe/.lnk/.url.
    pub extra_folders: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            hotkey: Hotkey::default(),
            launch_at_startup: true,
            open_on_active_screen: true,
            clear_on_close: true,
            hide_tray: false,
            theme: "dark".into(),
            accent: "#6E56F8".into(),
            opacity: 78,
            language: "fr".into(),
            disabled_sources: vec![],
            extra_folders: vec![],
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    pub count: u32,
    /// Secondes depuis l'époque Unix.
    pub last: u64,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        Self { dir }
    }

    fn read<T: for<'de> Deserialize<'de> + Default>(&self, name: &str) -> T {
        fs::read_to_string(self.dir.join(name))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) {
        if let Ok(s) = serde_json::to_string_pretty(value) {
            let tmp = self.dir.join(format!("{name}.tmp"));
            if fs::write(&tmp, s).is_ok() {
                let _ = fs::rename(&tmp, self.dir.join(name));
            }
        }
    }

    pub fn load_settings(&self) -> Settings {
        self.read("settings.json")
    }

    pub fn save_settings(&self, s: &Settings) {
        self.write("settings.json", s)
    }

    pub fn load_usage(&self) -> HashMap<String, Usage> {
        self.read("usage.json")
    }

    pub fn save_usage(&self, u: &HashMap<String, Usage>) {
        self.write("usage.json", u)
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
