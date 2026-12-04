// Pont vers le cœur Rust. Hors de Tauri (aperçu dans un navigateur), on sert des
// données de démonstration pour pouvoir travailler l'interface.

const T = window.__TAURI__;
export const inTauri = !!T;

export const invoke = inTauri ? T.core.invoke : mockInvoke;
export const listen = inTauri ? T.event.listen : async () => () => {};
export const currentWindow = () => (inTauri ? T.window.getCurrentWindow() : null);

/** Applique thème, accent et opacité sur la page. */
export function applyLook(s) {
  const root = document.documentElement;
  let theme = s.theme;
  if (theme === 'auto') theme = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  root.dataset.theme = theme;
  root.style.setProperty('--accent', s.accent || '#6E56F8');
  root.style.setProperty('--alpha', String((s.opacity ?? 78) / 100));
}

export async function watchLook() {
  const s = await invoke('get_settings');
  applyLook(s);
  matchMedia('(prefers-color-scheme: light)').addEventListener('change', async () => applyLook(await invoke('get_settings')));
  await listen('settings-changed', (e) => applyLook(e.payload));
  return s;
}

/** Fenêtres sans bordure : boutons réduire / fermer. */
export function wireWindowControls() {
  document.querySelectorAll('[data-win="close"]').forEach((b) => b.addEventListener('click', () => currentWindow()?.close()));
  document.querySelectorAll('[data-win="min"]').forEach((b) => b.addEventListener('click', () => currentWindow()?.minimize()));
}

// ----------------------------------------------------------------- démo

const demoSettings = {
  onboarded: false,
  hotkey: { accel: 'alt+Space', label: ['Alt', 'Espace'] },
  launchAtStartup: true,
  openOnActiveScreen: true,
  clearOnClose: true,
  hideTray: false,
  theme: 'dark',
  accent: '#6E56F8',
  opacity: 78,
  language: 'fr',
  disabledSources: [],
  extraFolders: [],
};

const demoEntries = [
  ['Visual Studio Code', 'app', 'start', 'Installée', 12],
  ['Discord', 'app', 'start', 'Installée', 9],
  ['Spotify', 'app', 'start', 'Microsoft Store', 7],
  ['Steam', 'app', 'start', 'Installée', 5],
  ['Counter-Strike 2', 'game', 'steam', 'Steam', 6],
  ['Stardew Valley', 'game', 'steam', 'Steam', 3],
  ['Hades II', 'game', 'epic', 'Epic Games', 4],
  ['Fortnite', 'game', 'epic', 'Epic Games', 0],
  ['Forza Horizon 5', 'game', 'xbox', 'Xbox', 2],
  ['Overwatch 2', 'game', 'bnet', 'Battle.net', 1],
  ['The Witcher 3: Wild Hunt', 'game', 'gog', 'GOG', 0],
  ['Zen Browser', 'app', 'start', 'Installée', 0],
  ['Terminal', 'system', 'start', 'Windows', 0],
  ['Paramètres', 'system', 'start', 'Windows', 0],
  ['Explorateur de fichiers', 'system', 'start', 'Windows', 0],
  ['Calculatrice', 'system', 'start', 'Windows', 0],
  ['Google Chrome', 'app', 'start', 'Installée', 0],
  ['Notepad++', 'app', 'start', 'Installée', 0],
].map(([name, kind, source, badge, uses], i) => ({
  id: 'demo:' + i, name, kind, source, badge, path: kind === 'app' ? 'C:\\Apps\\' + name + '.exe' : null, uses, last: uses ? 1e10 - i : 0,
}));

const demoSources = [
  ['start', 'Menu Démarrer', '#4B5563', 'W'], ['steam', 'Steam', '#2A475E', 'St'], ['epic', 'Epic Games', '#2B2B2B', 'Ep'],
  ['xbox', 'Xbox / Game Pass', '#107C10', 'X'], ['gog', 'GOG Galaxy', '#6B2FA3', 'G'], ['bnet', 'Battle.net', '#1A6FD1', 'B'],
  ['ea', 'EA app', '#C2262E', 'EA'], ['ubi', 'Ubisoft Connect', '#1F4FBF', 'U'], ['folders', 'Dossiers ajoutés', '#8A5BC7', '+'],
];

async function mockInvoke(cmd, args = {}) {
  switch (cmd) {
    case 'get_settings': return { ...demoSettings };
    case 'update_settings': Object.assign(demoSettings, args.patch); applyLook(demoSettings); return { ...demoSettings };
    case 'set_hotkey': demoSettings.hotkey = { accel: args.accel, label: args.label }; return { ...demoSettings };
    case 'get_index': return { entries: demoEntries, scanning: false };
    case 'get_sources':
      return demoSources.map(([id, name, color, initials]) => {
        const mine = demoEntries.filter((e) => e.source === id);
        return { id, name, color, initials, count: mine.length, games: mine.filter((e) => e.kind === 'game').length, enabled: !demoSettings.disabledSources.includes(id) };
      });
    case 'get_icons': return {};
    case 'app_version': return '0.1.0';
    case 'pick_folder': return null;
    default: console.log('[démo]', cmd, args); return null;
  }
}
