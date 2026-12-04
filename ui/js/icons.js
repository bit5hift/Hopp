import { invoke } from './bridge.js';

const PALETTE = ['#3B82F6', '#5865F2', '#1DB954', '#D9822B', '#5FA84A', '#B3324A', '#7A5AF8', '#107C10', '#E07A1F', '#0EA5A4', '#C2410C', '#4E62C9'];
const cache = new Map(); // id -> data URL | null
const waiting = new Map(); // id -> [callbacks]
let queue = new Set();
let timer = null;

export function initials(name) {
  const ws = name.replace(/[^\p{L}\p{N}\s]/gu, ' ').split(/\s+/).filter(Boolean);
  if (ws.length === 0) return '?';
  if (ws.length === 1) return ws[0].slice(0, 2).replace(/^./, (c) => c.toUpperCase());
  return (ws[0][0] + ws[1][0]).toUpperCase();
}

export function tileColor(name) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return PALETTE[h % PALETTE.length];
}

/** Remplit un élément .appicon : initiales tout de suite, vraie icône dès qu'elle arrive. */
export function paintIcon(el, entry) {
  el.textContent = '';
  el.classList.remove('has-img', 'cover');
  if (entry.iconUrl) return setImg(el, entry.iconUrl, false);
  el.style.background = tileColor(entry.name);
  el.textContent = initials(entry.name);
  if (!entry.id || entry.id.startsWith('cmd:')) return;
  const hit = cache.get(entry.id);
  if (hit) return setImg(el, hit, entry.source === 'steam');
  if (hit === null) return;
  el.dataset.iconFor = entry.id;
  request(entry.id, (url) => {
    if (url && el.dataset.iconFor === entry.id) setImg(el, url, entry.source === 'steam');
  });
}

function setImg(el, url, cover) {
  const img = new Image();
  img.alt = '';
  img.decoding = 'async';
  img.src = url;
  img.onload = () => {
    el.textContent = '';
    el.appendChild(img);
    el.classList.add('has-img');
    if (cover) el.classList.add('cover');
  };
}

function request(id, cb) {
  if (!waiting.has(id)) waiting.set(id, []);
  waiting.get(id).push(cb);
  queue.add(id);
  clearTimeout(timer);
  timer = setTimeout(flush, 16);
}

async function flush() {
  const ids = [...queue];
  queue = new Set();
  if (!ids.length) return;
  let got = {};
  try {
    got = (await invoke('get_icons', { ids })) || {};
  } catch {
    got = {};
  }
  for (const id of ids) {
    const url = got[id] || null;
    cache.set(id, url);
    for (const cb of waiting.get(id) || []) cb(url);
    waiting.delete(id);
  }
}

export function forgetIcons() {
  cache.clear();
}
