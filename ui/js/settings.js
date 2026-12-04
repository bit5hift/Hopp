import { invoke, listen, inTauri, watchLook, wireWindowControls } from './bridge.js';
import { makeRecorder, WIN_ONLY } from './hotkey.js';

if (inTauri) document.documentElement.classList.add('native');
wireWindowControls();

let s = null;
const $ = (id) => document.getElementById(id);

async function patch(p) {
  s = await invoke('update_settings', { patch: p });
  return s;
}

// ------------------------------------------------------------------ onglets

function showTab(id) {
  document.querySelectorAll('.tab').forEach((t) => t.setAttribute('aria-current', t.dataset.tab === id ? 'page' : 'false'));
  document.querySelectorAll('section[data-page]').forEach((p) => (p.hidden = p.dataset.page !== id));
  if (id === 'src') renderSources();
}
document.querySelectorAll('.tab').forEach((t) => t.addEventListener('click', () => showTab(t.dataset.tab)));

// ------------------------------------------------------------------ Général

const TOGGLES = [
  ['launchAtStartup', 'Lancer au démarrage de Windows', 'Hopp est prêt dès que tu allumes ton PC.'],
  ['openOnActiveScreen', 'Ouvrir sur l’écran actif', 'Apparaît sur l’écran où se trouve ta souris.'],
  ['clearOnClose', 'Vider la recherche à la fermeture', 'Repartir d’une barre vide à chaque fois.'],
  ['hideTray', 'Masquer l’icône près de l’horloge', 'Hopp reste accessible par le raccourci.'],
];

function switchEl(on, label, onToggle) {
  const b = document.createElement('button');
  b.className = 'switch';
  b.setAttribute('role', 'switch');
  b.setAttribute('aria-checked', String(on));
  b.setAttribute('aria-label', label);
  b.addEventListener('click', () => {
    const next = b.getAttribute('aria-checked') !== 'true';
    b.setAttribute('aria-checked', String(next));
    onToggle(next);
  });
  return b;
}

function item(title, desc, right) {
  const it = document.createElement('div');
  it.className = 'item';
  const l = document.createElement('div');
  l.className = 'lbl';
  l.innerHTML = '<div class="t"></div>' + (desc ? '<div class="d"></div>' : '');
  l.querySelector('.t').textContent = title;
  if (desc) l.querySelector('.d').textContent = desc;
  it.append(l);
  if (right) it.append(...[].concat(right));
  return it;
}

function renderGeneral() {
  const box = $('toggles');
  box.textContent = '';
  for (const [key, t, d] of TOGGLES) box.append(item(t, d, switchEl(!!s[key], t, (v) => patch({ [key]: v }))));
  $('lang').value = s.language || 'fr';
}

// ------------------------------------------------------------------ Apparence

const THEMES = [['dark', 'Sombre', '#0D0B14', '#221E30'], ['light', 'Clair', '#F3F4F7', '#D9DCE3'], ['auto', 'Selon Windows', 'linear-gradient(90deg,#0D0B14 50%,#F3F4F7 50%)', '#8A86A0']];
const ACCENTS = [['Violet Hopp', '#6E56F8'], ['Menthe', '#5ED3A6'], ['Ambre', '#F4B860'], ['Corail', '#FF8A7A'], ['Lime Pop', '#C8F560'], ['Glace', '#7FD8F0']];

function renderLook() {
  const th = $('themes');
  th.textContent = '';
  for (const [id, label, bg, bar] of THEMES) {
    const b = document.createElement('button');
    b.className = 'theme';
    b.setAttribute('aria-pressed', String(s.theme === id));
    b.innerHTML = '<span class="swatch" aria-hidden="true"><i></i></span><span></span>';
    b.querySelector('.swatch').style.background = bg;
    b.querySelector('i').style.background = bar;
    b.lastChild.textContent = label;
    b.addEventListener('click', async () => { await patch({ theme: id }); renderLook(); });
    th.append(b);
  }
  const ac = $('accents');
  ac.textContent = '';
  for (const [name, c] of ACCENTS) {
    const b = document.createElement('button');
    b.className = 'accent';
    b.style.background = c;
    b.setAttribute('aria-label', name);
    b.title = name;
    b.setAttribute('aria-pressed', String(s.accent.toLowerCase() === c.toLowerCase()));
    b.addEventListener('click', async () => { await patch({ accent: c }); renderLook(); });
    ac.append(b);
  }
  $('opacity').value = s.opacity;
  $('opacityVal').textContent = s.opacity + ' %';
}

let opTimer;
$('opacity').addEventListener('input', (e) => {
  const v = Number(e.target.value);
  $('opacityVal').textContent = v + ' %';
  document.documentElement.style.setProperty('--alpha', String(v / 100));
  clearTimeout(opTimer);
  opTimer = setTimeout(() => patch({ opacity: v }), 150);
});

// ------------------------------------------------------------------ Apps et jeux

function countLabel(src) {
  if (src.count === 0) return src.enabled ? 'Rien trouvé sur ce PC' : 'Désactivé';
  if (src.games === src.count) return src.count + (src.count > 1 ? ' jeux' : ' jeu');
  return src.count + (src.count > 1 ? ' applications' : ' application');
}

async function renderSources() {
  const list = await invoke('get_sources');
  const box = $('sources');
  box.textContent = '';
  for (const src of list) {
    if (src.id === 'folders') continue;
    const ic = document.createElement('span');
    ic.className = 'src-icon';
    ic.style.background = src.color;
    ic.textContent = src.initials;
    ic.setAttribute('aria-hidden', 'true');
    const it = item(src.name, countLabel(src), switchEl(src.enabled, src.name, (on) => {
      const off = new Set(s.disabledSources);
      on ? off.delete(src.id) : off.add(src.id);
      patch({ disabledSources: [...off] });
    }));
    it.prepend(ic);
    box.append(it);
  }
  const fb = $('folders');
  fb.textContent = '';
  if (!s.extraFolders.length) {
    fb.append(item('Aucun dossier', 'Ajoute un dossier où tu ranges des jeux ou des apps portables : Hopp y cherchera les .exe et les raccourcis.'));
  }
  for (const f of s.extraFolders) {
    const x = document.createElement('button');
    x.className = 'x';
    x.setAttribute('aria-label', 'Retirer ' + f);
    x.textContent = '✕';
    x.addEventListener('click', async () => { await patch({ extraFolders: s.extraFolders.filter((y) => y !== f) }); renderSources(); });
    const it = item(f, '', x);
    it.querySelector('.t').classList.add('path');
    fb.append(it);
  }
}

$('addFolder').addEventListener('click', async () => {
  const f = await invoke('pick_folder');
  if (f && !s.extraFolders.includes(f)) {
    await patch({ extraFolders: [...s.extraFolders, f] });
    renderSources();
  }
});
$('rescan').addEventListener('click', () => {
  $('scanState').textContent = 'Scan en cours…';
  invoke('rescan_now');
});

// ------------------------------------------------------------------ démarrage

(async () => {
  s = await watchLook();
  const v = await invoke('app_version');
  $('ver').textContent = v.split('.').slice(0, 2).join('.');
  $('ver2').textContent = v;

  const rec = makeRecorder($('rec'), {
    getCurrent: () => s.hotkey,
    onChange: (ns) => { s = ns; $('hkErr').textContent = ''; },
    onError: (m) => { $('hkErr').textContent = m; },
  });
  $('useWin').addEventListener('click', () => rec.commit(WIN_ONLY));
  $('replay').addEventListener('click', () => invoke('open_onboarding_cmd'));

  await listen('settings-changed', (e) => { s = e.payload; rec.repaint(); });
  await listen('index-updated', async () => {
    const st = await invoke('get_index');
    $('scanState').textContent = st.scanning ? 'Scan en cours…' : '';
    if (!document.querySelector('section[data-page="src"]').hidden) renderSources();
  });

  renderGeneral();
  renderLook();
  showTab(new URLSearchParams(location.search).get('tab') || 'gen');
})();
