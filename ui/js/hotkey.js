// Enregistreur de raccourci : clique, appuie sur ta combinaison, c'est retenu.
import { invoke, listen } from './bridge.js';

const NAMES = {
  Space: 'Espace', Enter: 'Entrée', Tab: 'Tab', Backspace: '⌫', Delete: 'Suppr', Insert: 'Inser',
  Home: 'Début', End: 'Fin', PageUp: 'Pg↑', PageDown: 'Pg↓',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→',
};
const MODIFIER_KEYS = ['Control', 'Alt', 'Shift', 'Meta', 'OS', 'AltGraph'];

/** Convertit un événement clavier en { accel, label }, ou null si incomplet. */
export function fromEvent(ev) {
  if (MODIFIER_KEYS.includes(ev.key)) return null;
  const mods = [];
  const label = [];
  if (ev.ctrlKey) { mods.push('ctrl'); label.push('Ctrl'); }
  if (ev.altKey) { mods.push('alt'); label.push('Alt'); }
  if (ev.shiftKey) { mods.push('shift'); label.push('Maj'); }
  if (ev.metaKey) { mods.push('super'); label.push('Win'); }
  let code = ev.code;
  let name;
  // Lettres : on suit la touche imprimée (AZERTY, QWERTZ…), pas sa position physique.
  if (/^[a-z]$/i.test(ev.key)) { code = 'Key' + ev.key.toUpperCase(); name = ev.key.toUpperCase(); }
  else if (/^Digit\d$/.test(code)) name = code.slice(5);
  else if (/^Numpad\d$/.test(code)) name = 'Pavé ' + code.slice(6);
  else if (/^F\d{1,2}$/.test(code)) name = code;
  else name = NAMES[code] || (ev.key.length === 1 && ev.key !== ' ' ? ev.key.toUpperCase() : code);
  const isF = /^F\d{1,2}$/.test(code);
  if (!mods.length && !isF) return { error: 'Ajoute au moins Ctrl, Alt, Maj ou Win (ou choisis une touche F1–F24).' };
  return { accel: [...mods, code].join('+'), label: [...label, name] };
}

export const WIN_ONLY = { accel: 'win', label: ['⊞ Win'] };

/**
 * Transforme un bouton en enregistreur.
 * onChange(settings) est appelé après un enregistrement réussi ; onError(message) en cas de refus.
 */
export function makeRecorder(button, { getCurrent, onChange, onError, onState }) {
  let recording = false;

  const paint = (labels, hint) => {
    button.textContent = '';
    for (const l of labels) {
      const k = document.createElement('span');
      k.className = 'keycap';
      k.textContent = l;
      button.append(k);
    }
    if (hint) {
      const h = document.createElement('span');
      h.className = 'rec-hint';
      h.textContent = hint;
      button.append(h);
    }
  };

  const stop = async () => {
    if (!recording) return;
    recording = false;
    button.classList.remove('recording');
    window.removeEventListener('keydown', onKey, true);
    await invoke('end_hotkey_capture');
    paint(getCurrent().label);
    onState?.(false);
  };

  const commit = async (hk) => {
    await stop();
    try {
      const s = await invoke('set_hotkey', { accel: hk.accel, label: hk.label });
      paint(s.hotkey.label);
      onChange?.(s);
    } catch (e) {
      paint(getCurrent().label);
      onError?.(String(e));
    }
  };

  const onKey = (ev) => {
    ev.preventDefault();
    ev.stopPropagation();
    if (ev.key === 'Escape' && !ev.ctrlKey && !ev.altKey && !ev.shiftKey) return stop();
    const r = fromEvent(ev);
    if (!r) return;
    if (r.error) return onError?.(r.error);
    commit(r);
  };

  button.addEventListener('click', async () => {
    if (recording) return stop();
    recording = true;
    button.classList.add('recording');
    paint(['Appuie sur tes touches…'], 'Échap pour annuler');
    onError?.('');
    onState?.(true);
    await invoke('begin_hotkey_capture');
    window.addEventListener('keydown', onKey, true);
  });
  button.addEventListener('blur', () => setTimeout(stop, 120));

  listen('hotkey-win-tapped', () => { if (recording) commit(WIN_ONLY); });

  paint(getCurrent().label);
  return { repaint: () => paint(getCurrent().label), commit };
}
