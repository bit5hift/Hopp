# hopp

**Tape. Hop. C’est ouvert.** Hopp est un lanceur rapide et gratuit pour Windows, dans l’esprit de Raycast.
Un raccourci, quelques lettres, Entrée : tes apps et tes jeux de toutes les plateformes s’ouvrent.

## Ce que fait la v0.1

- **Raccourci global** entièrement personnalisable : Alt + Espace par défaut, n’importe quelle combinaison, ou la **touche Windows seule** (Win + lettre continue de marcher).
- **Recherche floue** dans toutes les apps : menu Démarrer, raccourcis `.lnk`, apps du Microsoft Store (UWP), apps système.
- **Jeux de toutes les plateformes** : Steam, Epic Games, Xbox / Game Pass, GOG, Battle.net, EA app, Ubisoft Connect, plus tes propres dossiers.
- Entrée lance, Échap ferme, ↑ ↓ pour naviguer, **Ctrl K** pour les actions (administrateur, ouvrir l’emplacement, chercher sur le web).
- Ce que tu lances souvent remonte en premier.
- **Présentation** au premier lancement, **paramètres** (raccourci, démarrage avec Windows, apparence, sources).
- Discret : vit près de l’horloge, scanne les bibliothèques au démarrage puis toutes les 10 minutes.

## Installer

Chaque push construit l’installateur Windows dans GitHub Actions :
onglet **Actions** → workflow **Installateur Windows** → dernier run → artefact **Hopp-installateur-exe**.
Dézippe, lance `Hopp_0.1.0_x64-setup.exe`. L’installateur n’est pas encore signé : Windows SmartScreen peut afficher « Windows a protégé votre ordinateur », clique sur **Informations complémentaires** puis **Exécuter quand même**.

## Développer

Prérequis : Windows 10/11, [Rust](https://rustup.rs), Node 20+, WebView2 (déjà présent sur Windows 11).

```bash
npm install
npm run dev      # lance Hopp en mode développement
npm run build    # construit l’installateur dans src-tauri/target/release/bundle
```

L’interface (`ui/`) est en HTML/CSS/JS sans framework. Ouverte dans un navigateur (`python -m http.server` dans `ui/`), elle tourne avec des données de démonstration.

| Dossier | Rôle |
| --- | --- |
| `src-tauri/src/lib.rs` | fenêtres, raccourci, zone de notification, commandes |
| `src-tauri/src/index/` | scan des apps et des jeux, lancement, icônes |
| `src-tauri/src/winkey.rs` | touche Windows seule (hook clavier bas niveau) |
| `src-tauri/src/settings.rs` | réglages et statistiques d’usage (JSON dans `%APPDATA%\app.hopp.launcher`) |
| `ui/` | barre de recherche, paramètres, présentation |
