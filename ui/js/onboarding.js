import { invoke, listen, inTauri, watchLook } from './bridge.js';
import { makeRecorder } from './hotkey.js';

if (inTauri) document.documentElement.classList.add('native');

const $ = (id) => document.getElementById(id);
let s = null;
let step = 0;
let choice = 'alt';

const PRESETS = [
  { id: 'alt', accel: 'alt+Space', label: ['Alt', 'Espace'], title: 'Alt + Espace', desc: 'Recommandé. Rapide et ne gêne aucune autre app.' },
  { id: 'win', accel: 'win', label: ['⊞ Win'], title: 'Touche Windows', desc: 'Remplace le menu Démarrer. Win + lettre reste utilisable.' },
  { id: 'ctrl', accel: 'ctrl+Space', label: ['Ctrl', 'Espace'], title: 'Ctrl + Espace', desc: 'Pratique, mais peut entrer en conflit avec certains éditeurs.' },
];

function caps(labels) {
  const row = document.createElement('span');
  row.className = 'capsrow';
  for (const l of labels) {
    const k = document.createElement('span');
    k.className = 'keycap';
    k.textContent = l;
    row.append(k);
  }
  return row;
}

function keyCard(id, labels, title, desc) {
  const b = document.createElement('button');
  b.className = 'key';
  b.dataset.id = id;
  b.setAttribute('aria-pressed', String(choice === id));
  const t = document.createElement('span');
  t.className = 'kt';
  t.textContent = title;
  const d = document.createElement('span');
  d.className = 'kd';
  d.textContent = desc;
  b.append(caps(labels), t, d);
  return b;
}

function markChoice(id) {
  choice = id;
  document.querySelectorAll('.key').forEach((k) => k.setAttribute('aria-pressed', String(k.dataset.id === id)));
}

function renderKeys() {
  const box = $('keys');
  box.textContent = '';
  for (const p of PRESETS) {
    const b = keyCard(p.id, p.label, p.title, p.desc);
    b.addEventListener('click', async () => {
      try {
        s = await invoke('set_hotkey', { accel: p.accel, label: p.label });
        $('hkErr').textContent = '';
        markChoice(p.id);
      } catch (e) {
        $('hkErr').textContent = String(e);
      }
    });
    box.append(b);
  }
  // Carte « Personnalisé » : un enregistreur.
  const isCustom = choice === 'custom';
  const custom = keyCard('custom', isCustom ? s.hotkey.label : ['Clique ici'], 'Personnalisé', 'Clique puis appuie sur la combinaison de ton choix.');
  const capsHolder = custom.querySelector('.capsrow');
  const recBtn = document.createElement('span');
  recBtn.className = 'capsrow';
  capsHolder.replaceWith(recBtn);
  box.append(custom);
  // L'enregistreur dessine ses touches dans la carte entière ; on garde titre et description.
  const title = custom.querySelector('.kt');
  const desc = custom.querySelector('.kd');
  const rec = makeRecorder(custom, {
    getCurrent: () => (choice === 'custom' ? s.hotkey : { label: ['Clique ici'] }),
    onChange: (ns) => { s = ns; markChoice('custom'); keepText(); },
    onError: (m) => { $('hkErr').textContent = m; keepText(); },
    onState: () => keepText(),
  });
  function keepText() {
    const keys = [...custom.querySelectorAll('.keycap, .rec-hint')];
    custom.textContent = '';
    const row = document.createElement('span');
    row.className = 'capsrow';
    row.append(...keys);
    custom.append(row, title, desc);
  }
  keepText();
}

async function renderSources() {
  const list = (await invoke('get_sources')).filter((x) => x.id !== 'folders');
  const st = await invoke('get_index');
  $('srcIntro').textContent = st.scanning && !st.entries.length
    ? 'Hopp fait le tour de ton PC… Les compteurs se remplissent dans un instant.'
    : 'Hopp a trouvé ces bibliothèques sur ton PC. Décoche celles que tu ne veux pas voir dans les résultats.';
  const box = $('sources');
  box.textContent = '';
  for (const src of list) {
    const b = document.createElement('button');
    b.className = 'src';
    b.setAttribute('role', 'switch');
    b.setAttribute('aria-checked', String(src.enabled));
    b.innerHTML = '<span class="si" aria-hidden="true"></span><span class="st"><span class="sn"></span><span class="sc"></span></span><span class="switch" aria-hidden="true"></span>';
    b.querySelector('.si').style.background = src.color;
    b.querySelector('.si').textContent = src.initials;
    b.querySelector('.sn').textContent = src.name;
    const n = src.count;
    b.querySelector('.sc').textContent = !src.enabled ? 'Masqué' : n === 0 ? (st.scanning ? 'Recherche…' : 'Rien trouvé') : src.games === n ? `${n} jeu${n > 1 ? 'x' : ''}` : `${n} application${n > 1 ? 's' : ''}`;
    b.addEventListener('click', async () => {
      const off = new Set(s.disabledSources);
      src.enabled ? off.add(src.id) : off.delete(src.id);
      src.enabled = !src.enabled;
      b.setAttribute('aria-checked', String(src.enabled));
      s = await invoke('update_settings', { patch: { disabledSources: [...off] } });
    });
    box.append(b);
  }
}

function renderDone() {
  const c = $('caps');
  c.textContent = '';
  for (const l of s.hotkey.label) {
    const k = document.createElement('span');
    k.className = 'keycap big';
    k.textContent = l;
    c.append(k);
  }
  $('boot').checked = !!s.launchAtStartup;
}

function go(n) {
  step = n;
  document.querySelectorAll('section[data-step]').forEach((sec) => (sec.hidden = +sec.dataset.step !== n));
  $('stepOf').textContent = `Étape ${n + 1} sur 4`;
  $('back').hidden = n === 0;
  $('next').textContent = n === 0 ? 'Commencer' : n === 3 ? 'Terminer' : 'Continuer';
  $('dots').innerHTML = [0, 1, 2, 3].map((i) => `<span class="${i === n ? 'on' : i < n ? 'past' : ''}"></span>`).join('');
  if (n === 1) renderKeys();
  if (n === 2) renderSources();
  if (n === 3) renderDone();
  $('next').focus({ focusVisible: false });
}

$('next').addEventListener('click', () => (step === 3 ? invoke('finish_onboarding') : go(step + 1)));
$('back').addEventListener('click', () => go(Math.max(0, step - 1)));
$('skip').addEventListener('click', () => invoke('finish_onboarding'));
$('boot').addEventListener('change', async (e) => { s = await invoke('update_settings', { patch: { launchAtStartup: e.target.checked } }); });
document.addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && step !== 1 && document.activeElement?.tagName !== 'INPUT') { e.preventDefault(); $('next').click(); }
});

(async () => {
  s = await watchLook();
  const preset = PRESETS.find((p) => p.accel === s.hotkey.accel);
  choice = preset ? preset.id : 'custom';
  await listen('settings-changed', (e) => { s = e.payload; });
  await listen('index-updated', () => { if (step === 2) renderSources(); });
  go(0);
})();
