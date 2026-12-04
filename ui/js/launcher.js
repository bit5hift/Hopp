import { invoke, listen, inTauri, watchLook } from './bridge.js';
import { search, usageBoost, norm, score } from './fuzzy.js';
import { paintIcon } from './icons.js';

if (inTauri) document.documentElement.classList.add('native');

const $q = document.getElementById('q');
const $results = document.getElementById('results');
const $list = document.getElementById('list');
const $actions = document.getElementById('actions');
const $actionLabel = document.getElementById('actionLabel');
const $status = document.getElementById('status');

const KIND = { app: 'Application', game: 'Jeu', system: 'Application système', command: 'Commande Hopp' };

const COMMANDS = [
  { id: 'cmd:settings', name: 'Paramètres Hopp', alias: 'reglages preferences options settings raccourci', run: () => invoke('open_settings_cmd') },
  { id: 'cmd:rescan', name: 'Rescanner les apps et les jeux', alias: 'actualiser rafraichir scan refresh', run: () => { invoke('rescan_now'); toast('Scan lancé. Les résultats se mettent à jour tout seuls.', false); } },
  { id: 'cmd:onboarding', name: 'Revoir la présentation de Hopp', alias: 'bienvenue aide tutoriel onboarding', run: () => invoke('open_onboarding_cmd') },
  { id: 'cmd:quit', name: 'Quitter Hopp', alias: 'fermer exit quit', run: () => invoke('quit') },
].map((c) => ({ ...c, kind: 'command', badge: 'Hopp', iconUrl: 'img/logo.svg', uses: 0, last: 0 }));

let settings = null;
let entries = [];
let scanning = false;
let flat = []; // résultats affichés, dans l'ordre
let sel = 0;
let actionsOpen = false;
let actionSel = 0;

// ------------------------------------------------------------------ données

async function loadIndex() {
  const res = await invoke('get_index');
  entries = res?.entries || [];
  scanning = !!res?.scanning;
  $status.textContent = scanning ? (entries.length ? 'Mise à jour…' : '') : '';
  render();
}

// ------------------------------------------------------------------ rendu

function groupsFor(query) {
  const q = query.trim();
  if (!q) {
    const recents = entries.filter((e) => e.uses > 0).sort((a, b) => usageBoost(b) - usageBoost(a)).slice(0, 8);
    const groups = [];
    if (recents.length) groups.push({ label: 'Récents', items: recents });
    else if (entries.length) groups.push({ label: 'Applications et jeux', items: entries.slice(0, 50) });
    groups.push({ label: 'Commandes Hopp', items: COMMANDS });
    return groups;
  }
  const nq = norm(q);
  const hits = search(entries, q, 80);
  for (const c of COMMANDS) {
    const s = Math.max(score(nq, c.name), score(nq, c.alias) * 0.8);
    if (s > 0) hits.push({ e: c, s: s - 40 });
  }
  hits.sort((a, b) => b.s - a.s);
  const apps = hits.filter((h) => h.e.kind !== 'game');
  const games = hits.filter((h) => h.e.kind === 'game');
  const groups = [];
  if (apps.length) groups.push({ label: 'Applications', items: apps.slice(0, 40).map((h) => h.e), best: apps[0].s });
  if (games.length) groups.push({ label: 'Jeux', items: games.slice(0, 30).map((h) => h.e), best: games[0].s });
  groups.sort((a, b) => b.best - a.best);
  return groups;
}

function highlight(el, name, query) {
  const q = norm(query.trim());
  const n = norm(name);
  const i = q ? n.indexOf(q) : -1;
  // norm() ne change pas la longueur pour les accents courants : les indices restent alignés.
  if (i < 0 || n.length !== name.length) { el.textContent = name; return; }
  el.append(name.slice(0, i));
  const m = document.createElement('mark');
  m.textContent = name.slice(i, i + q.length);
  el.append(m, name.slice(i + q.length));
}

function render() {
  const query = $q.value;
  const groups = groupsFor(query);
  flat = [];
  $list.textContent = '';
  $list.append($dot);

  if (!entries.length && scanning && !query.trim()) {
    const g = document.createElement('div');
    g.className = 'group';
    g.textContent = 'Hopp fait le tour de ton PC…';
    $list.append(g);
    for (let i = 0; i < 5; i++) {
      const s = document.createElement('div');
      s.className = 'skeleton';
      s.innerHTML = '<i style="width:36px;height:36px"></i><i style="width:' + (120 + i * 37) % 260 + 'px;height:14px"></i>';
      $list.append(s);
    }
  }

  for (const g of groups) {
    const h = document.createElement('div');
    h.className = 'group';
    h.textContent = g.label;
    h.setAttribute('role', 'presentation');
    $list.append(h);
    for (const e of g.items) {
      const idx = flat.length;
      flat.push(e);
      const row = document.createElement('button');
      row.className = 'row';
      row.setAttribute('role', 'option');
      row.id = 'opt-' + idx;
      row.tabIndex = -1;
      row.dataset.idx = idx;
      const icon = document.createElement('span');
      icon.className = 'appicon';
      icon.setAttribute('aria-hidden', 'true');
      paintIcon(icon, e);
      const txt = document.createElement('span');
      txt.className = 'txt';
      const name = document.createElement('span');
      name.className = 'name';
      highlight(name, e.name, query);
      const kind = document.createElement('span');
      kind.className = 'kind';
      kind.textContent = KIND[e.kind] || 'Application';
      txt.append(name, kind);
      const badge = document.createElement('span');
      badge.className = 'badge';
      badge.textContent = e.badge;
      row.append(icon, txt, badge);
      $list.append(row);
    }
  }

  if (query.trim() && flat.length === 0) {
    const d = document.createElement('div');
    d.className = 'empty';
    d.innerHTML = 'Aucun résultat pour « <strong></strong> ».<br>Appuie sur Entrée pour chercher sur le web.';
    d.querySelector('strong').textContent = query.trim();
    $list.append(d);
  }

  sel = Math.min(sel, Math.max(flat.length - 1, 0));
  closeActions();
  updateSelection(false);
}

function updateSelection(animate = true) {
  $list.querySelectorAll('.row[aria-selected="true"]').forEach((r) => r.setAttribute('aria-selected', 'false'));
  const row = document.getElementById('opt-' + sel);
  const cur = flat[sel];
  $actionLabel.textContent = cur ? (cur.kind === 'game' ? 'Lancer le jeu' : cur.kind === 'command' ? 'Exécuter' : 'Ouvrir') : 'Chercher sur le web';
  if (!row) {
    $q.removeAttribute('aria-activedescendant');
    $dot.classList.remove('on');
    return;
  }
  row.setAttribute('aria-selected', 'true');
  $q.setAttribute('aria-activedescendant', row.id);
  row.scrollIntoView({ block: 'nearest' });
  moveDot(row, animate);
}

// ------------------------------------------------------------------ point lime

// Un seul point, posé dans la liste (il défile avec elle). Il glisse de la ligne
// d'avant à la nouvelle en s'étirant un peu, puis se pose pile au centre de la carte.
const $dot = document.createElement('span');
$dot.className = 'hopdot';
$dot.setAttribute('aria-hidden', 'true');
let dotY = null;
const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)');

function dotTarget(row) {
  return row.offsetTop + row.offsetHeight / 2 - 4;
}

function currentDotY() {
  const t = getComputedStyle($dot).transform;
  return t && t !== 'none' ? new DOMMatrixReadOnly(t).m42 : dotY;
}

function moveDot(row, animate) {
  const to = dotTarget(row);
  const from = animate && dotY !== null && $dot.classList.contains('on') ? currentDotY() : null;
  $dot.getAnimations().forEach((a) => a.cancel());
  $dot.style.transform = `translateY(${to}px)`;
  $dot.classList.add('on');
  dotY = to;
  if (from === null || Math.abs(to - from) < 1 || reduceMotion.matches) return;
  const dist = Math.abs(to - from);
  const stretch = Math.min(1 + dist / 90, 2.6);
  const mid = from + (to - from) * 0.55;
  $dot.animate(
    [
      { transform: `translateY(${from}px) scale(1, 1)` },
      { transform: `translateY(${mid}px) scale(${1 / Math.sqrt(stretch)}, ${stretch})`, offset: 0.45 },
      { transform: `translateY(${to}px) scale(1.15, 0.85)`, offset: 0.85 },
      { transform: `translateY(${to}px) scale(1, 1)` },
    ],
    { duration: Math.min(170 + dist * 0.35, 380), easing: 'cubic-bezier(.3,.75,.25,1)' },
  );
}

function move(delta) {
  if (!flat.length) return;
  sel = (sel + delta + flat.length) % flat.length;
  updateSelection();
}

// ------------------------------------------------------------------ actions

function actionsFor(e) {
  if (!e) return [];
  if (e.kind === 'command') return [{ label: 'Exécuter', key: '↵', run: () => activate(e) }];
  const list = [{ label: e.kind === 'game' ? 'Lancer le jeu' : 'Ouvrir', key: '↵', run: () => activate(e) }];
  if (e.kind !== 'game' || e.path) list.push({ label: 'Exécuter en tant qu’administrateur', key: 'Ctrl Maj ↵', run: () => activate(e, true) });
  if (e.path) list.push({ label: 'Ouvrir l’emplacement du fichier', key: 'Ctrl O', run: () => invoke('reveal', { id: e.id }).catch(toast) });
  list.push({ label: 'Chercher « ' + e.name + ' » sur le web', key: '', run: () => invoke('search_web', { query: e.name }) });
  return list;
}

function openActions() {
  const e = flat[sel];
  const list = actionsFor(e);
  if (!list.length) return;
  actionsOpen = true;
  actionSel = 0;
  $actions.textContent = '';
  const t = document.createElement('div');
  t.className = 'ttl';
  t.textContent = e.name;
  $actions.append(t);
  list.forEach((a, i) => {
    const b = document.createElement('button');
    b.setAttribute('role', 'menuitem');
    b.setAttribute('aria-selected', i === 0 ? 'true' : 'false');
    b.textContent = a.label;
    if (a.key) {
      const k = document.createElement('span');
      k.className = 'k';
      k.textContent = a.key;
      b.append(k);
    }
    b.addEventListener('click', () => { closeActions(); a.run(); });
    b._run = a.run;
    $actions.append(b);
  });
  $actions.hidden = false;
}

function closeActions() {
  actionsOpen = false;
  $actions.hidden = true;
}

function moveAction(d) {
  const bs = [...$actions.querySelectorAll('button')];
  actionSel = (actionSel + d + bs.length) % bs.length;
  bs.forEach((b, i) => b.setAttribute('aria-selected', i === actionSel ? 'true' : 'false'));
}

// ------------------------------------------------------------------ lancement

async function activate(e, admin = false) {
  if (!e) {
    const q = $q.value.trim();
    if (q) invoke('search_web', { query: q });
    return;
  }
  if (e.kind === 'command') return e.run();
  try {
    await invoke('launch', { id: e.id, admin });
    e.uses = (e.uses || 0) + 1;
    e.last = Date.now() / 1000;
  } catch (err) {
    toast(err);
  }
}

let toastTimer;
function toast(msg, isError = true) {
  document.querySelector('.toast')?.remove();
  const t = document.createElement('div');
  t.className = 'toast';
  if (!isError) t.style.background = 'var(--accent)';
  t.textContent = String(msg);
  document.querySelector('.launcher').append(t);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.remove(), 3500);
}

// ------------------------------------------------------------------ événements

$q.addEventListener('input', () => { sel = 0; render(); });

$q.addEventListener('keydown', (ev) => {
  const k = ev.key;
  if (actionsOpen) {
    if (k === 'ArrowDown') { ev.preventDefault(); return moveAction(1); }
    if (k === 'ArrowUp') { ev.preventDefault(); return moveAction(-1); }
    if (k === 'Enter') {
      ev.preventDefault();
      const b = $actions.querySelectorAll('button')[actionSel];
      closeActions();
      return b?._run();
    }
    if (k === 'Escape' || (ev.ctrlKey && k.toLowerCase() === 'k')) { ev.preventDefault(); return closeActions(); }
  }
  if (k === 'ArrowDown' || (ev.ctrlKey && k.toLowerCase() === 'n')) { ev.preventDefault(); move(1); }
  else if (k === 'ArrowUp' || (ev.ctrlKey && k.toLowerCase() === 'p')) { ev.preventDefault(); move(-1); }
  else if (k === 'PageDown') { ev.preventDefault(); move(Math.min(6, flat.length - 1 - sel) || 0); }
  else if (k === 'PageUp') { ev.preventDefault(); move(-Math.min(6, sel)); }
  else if (k === 'Enter') { ev.preventDefault(); activate(flat[sel], ev.ctrlKey && ev.shiftKey); }
  else if (k === 'Escape') { ev.preventDefault(); invoke('hide_launcher_cmd'); }
  else if (ev.ctrlKey && k.toLowerCase() === 'k') { ev.preventDefault(); openActions(); }
  else if (ev.ctrlKey && k.toLowerCase() === 'o') { ev.preventDefault(); const e = flat[sel]; if (e?.path) invoke('reveal', { id: e.id }).catch(toast); }
  else if (ev.ctrlKey && k === ',') { ev.preventDefault(); invoke('open_settings_cmd'); }
});

let lastMouse = '';
$list.addEventListener('mousemove', (ev) => {
  const pos = ev.screenX + ':' + ev.screenY;
  if (pos === lastMouse) return;
  lastMouse = pos;
  const row = ev.target.closest('.row');
  if (row && +row.dataset.idx !== sel) { sel = +row.dataset.idx; updateSelection(); }
});
$list.addEventListener('click', (ev) => {
  const row = ev.target.closest('.row');
  if (row) activate(flat[+row.dataset.idx]);
  $q.focus();
});
document.addEventListener('mousedown', (ev) => {
  if (actionsOpen && !$actions.contains(ev.target)) closeActions();
  if (ev.target !== $q) setTimeout(() => $q.focus(), 0);
});

// Comme Raycast : dès que Hopp perd le focus (clic ailleurs, Alt+Tab), il se masque.
window.addEventListener('blur', () => {
  setTimeout(() => { if (!document.hasFocus()) invoke('hide_launcher_cmd'); }, 60);
});

// Touche Windows comme raccourci : quand Hopp a le focus, l'appui arrive ici et pas au
// hook clavier. Le côté Rust envoie une touche masque (pas de menu Démarrer), puis Hopp
// se ferme au relâchement si Win a été tapée seule.
let winDown = false;
let winAlone = false;
window.addEventListener('keydown', (ev) => {
  if (ev.key === 'Meta' || ev.key === 'OS') {
    if (!ev.repeat && !winDown) {
      winDown = true;
      winAlone = true;
      invoke('win_key_in_window', { down: true, alone: true });
    }
    ev.preventDefault();
  } else if (winDown && ev.keyCode !== 232 && ev.key !== 'Unidentified') {
    // 232 (0xE8) : notre propre touche masque, qui revient ici. Ce n'est pas une combinaison.
    winAlone = false;
  }
}, true);
window.addEventListener('keyup', (ev) => {
  // Le relâchement est surveillé côté Rust ; ici on remet juste l'état à zéro.
  if (ev.key === 'Meta' || ev.key === 'OS') winDown = false;
}, true);
window.addEventListener('blur', () => { winDown = false; });
listen('launcher-hidden', () => { winDown = false; });

// ------------------------------------------------------------------ démarrage

(async () => {
  settings = await watchLook();
  await listen('settings-changed', (e) => { settings = e.payload; });
  await listen('index-updated', loadIndex);
  await listen('launcher-shown', () => {
    $q.focus();
    $q.select();
    loadIndex();
  });
  await listen('launcher-hidden', () => {
    closeActions();
    if (settings?.clearOnClose) {
      $q.value = '';
      sel = 0;
      render();
    }
  });
  await loadIndex();
  $q.focus();
})();
