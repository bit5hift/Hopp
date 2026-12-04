//! Index des apps et des jeux installés.
//!
//! Chaque « source » (menu Démarrer, Steam, Epic…) produit des `Entry`.
//! On fusionne ensuite le tout en retirant les doublons : un jeu trouvé par
//! Steam l'emporte sur le raccourci .url que Steam a posé dans le menu Démarrer.

use serde::Serialize;
use std::collections::HashSet;

#[cfg(windows)]
mod win;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Game,
    System,
}

/// Comment lancer une entrée : tout passe par ShellExecute, qui sait ouvrir
/// un .exe, un .lnk, une URL (steam://…) ou un élément shell:AppsFolder.
#[derive(Clone, Debug)]
pub struct Launch {
    pub target: String,
    pub args: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Debug)]
pub enum IconRef {
    /// Nom d'analyse shell (chemin de fichier ou shell:AppsFolder\AUMID).
    Shell(String),
    /// Image déjà prête sur le disque (jaquette Steam…).
    Image(String),
    None,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Id de la source (voir `SOURCES`).
    pub source: &'static str,
    /// Libellé court affiché dans la pastille du résultat.
    pub badge: String,
    /// Fichier sur le disque, quand il y en a un (pour « Ouvrir l'emplacement »).
    pub path: Option<String>,
    #[serde(skip)]
    pub launch: Launch,
    #[serde(skip)]
    pub icon: IconRef,
}

pub struct SourceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub color: &'static str,
    pub initials: &'static str,
}

pub const SOURCES: &[SourceInfo] = &[
    SourceInfo { id: "start", name: "Menu Démarrer", color: "#4B5563", initials: "W" },
    SourceInfo { id: "steam", name: "Steam", color: "#2A475E", initials: "St" },
    SourceInfo { id: "epic", name: "Epic Games", color: "#2B2B2B", initials: "Ep" },
    SourceInfo { id: "xbox", name: "Xbox / Game Pass", color: "#107C10", initials: "X" },
    SourceInfo { id: "gog", name: "GOG Galaxy", color: "#6B2FA3", initials: "G" },
    SourceInfo { id: "bnet", name: "Battle.net", color: "#1A6FD1", initials: "B" },
    SourceInfo { id: "ea", name: "EA app", color: "#C2262E", initials: "EA" },
    SourceInfo { id: "ubi", name: "Ubisoft Connect", color: "#1F4FBF", initials: "U" },
    SourceInfo { id: "folders", name: "Dossiers ajoutés", color: "#8A5BC7", initials: "+" },
];

/// Clé de dédoublonnage : nom en minuscules, sans symboles de marque ni espaces superflus.
pub fn dedupe_key(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Fusionne des listes déjà triées par priorité (la première gagne).
pub fn merge(lists: Vec<Vec<Entry>>) -> Vec<Entry> {
    let mut seen_names = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for e in list {
            if e.name.trim().is_empty() {
                continue;
            }
            let key = dedupe_key(&e.name);
            if seen_names.contains(&key) || seen_ids.contains(&e.id) {
                continue;
            }
            seen_names.insert(key);
            seen_ids.insert(e.id.clone());
            out.push(e);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Construit l'index complet. Peut prendre une à quelques secondes : à appeler hors du thread principal.
pub fn build(disabled: &[String], extra_folders: &[String]) -> Vec<Entry> {
    #[cfg(windows)]
    {
        let on = |id: &str| !disabled.iter().any(|d| d == id);
        let mut lists = Vec::new();
        // Les jeux d'abord : ils gagnent les doublons.
        if on("steam") { lists.push(win::steam()); }
        if on("epic") { lists.push(win::epic()); }
        if on("gog") { lists.push(win::gog()); }
        if on("ubi") { lists.push(win::ubisoft()); }
        if on("bnet") { lists.push(win::uninstall_games("bnet")); }
        if on("ea") { lists.push(win::uninstall_games("ea")); }
        let (start_apps, xbox) = win::start_apps();
        if on("xbox") { lists.push(xbox); }
        if on("start") {
            lists.push(win::start_menu_shortcuts());
            lists.push(start_apps);
        }
        if on("folders") { lists.push(win::folders(extra_folders)); }
        merge(lists)
    }
    #[cfg(not(windows))]
    {
        let _ = (disabled, extra_folders);
        Vec::new()
    }
}

pub fn launch(e: &Entry, as_admin: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::shell_execute(&e.launch, as_admin)
    }
    #[cfg(not(windows))]
    {
        let _ = (e, as_admin);
        Err("Hopp ne sait lancer des apps que sous Windows.".into())
    }
}

pub fn reveal(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::reveal(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Indisponible hors de Windows.".into())
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::shell_execute(&Launch { target: url.to_string(), args: None, cwd: None }, false)
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Indisponible hors de Windows.".into())
    }
}

/// Icône en data URL (PNG ou JPEG), ou None.
pub fn icon_data_url(icon: &IconRef) -> Option<String> {
    use base64::Engine;
    match icon {
        IconRef::None => None,
        IconRef::Image(p) => {
            let bytes = std::fs::read(p).ok()?;
            let mime = if p.to_lowercase().ends_with(".png") { "image/png" } else { "image/jpeg" };
            Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
        }
        IconRef::Shell(_p) => {
            #[cfg(windows)]
            {
                let png = win::shell_icon_png(_p, 64)?;
                Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
            }
            #[cfg(not(windows))]
            {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: &str, name: &str) -> Entry {
        Entry {
            id: id.into(),
            name: name.into(),
            kind: Kind::App,
            source: "start",
            badge: "Installée".into(),
            path: None,
            launch: Launch { target: String::new(), args: None, cwd: None },
            icon: IconRef::None,
        }
    }

    #[test]
    fn first_list_wins_duplicates() {
        let out = merge(vec![vec![e("steam:1", "Hades II™")], vec![e("lnk:x", "hades  ii"), e("lnk:y", "Discord")]]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "Discord");
        assert_eq!(out[1].id, "steam:1");
    }
}
