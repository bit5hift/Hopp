// Recherche floue : préfixe > début de mot > acronyme > sous-chaîne > lettres dans l'ordre.

export function norm(s) {
  return s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/[™®©]/g, '');
}

function words(n) {
  return n.split(/[\s\-_.:/\\()[\]]+/).filter(Boolean);
}

/** Lettres de q dans l'ordre dans n : score > 0, ou 0 si pas de correspondance. */
function subsequence(q, n) {
  let score = 0;
  let qi = 0;
  let prev = -2;
  for (let i = 0; i < n.length && qi < q.length; i++) {
    if (n[i] === q[qi]) {
      const atWordStart = i === 0 || /[\s\-_.:]/.test(n[i - 1]);
      score += 10 + (i === prev + 1 ? 12 : 0) + (atWordStart ? 14 : 0) - Math.min(i - prev - 1, 6);
      prev = i;
      qi++;
    }
  }
  return qi === q.length ? score : 0;
}

/** Score de pertinence d'un nom pour une requête déjà normalisée. 0 = aucun rapport. */
export function score(q, name) {
  const n = norm(name);
  if (!q) return 1;
  if (n === q) return 1000;
  if (n.startsWith(q)) return 900 - Math.min(n.length - q.length, 80);
  const ws = words(n);
  if (ws.some((w) => w.startsWith(q))) return 800 - ws.findIndex((w) => w.startsWith(q)) * 5;
  const acronym = ws.map((w) => w[0]).join('');
  if (q.length >= 2 && acronym.startsWith(q)) return 760;
  const idx = n.indexOf(q);
  if (idx >= 0) return 650 - Math.min(idx, 50);
  // Plusieurs mots : chacun doit se retrouver quelque part.
  const parts = q.split(/\s+/).filter(Boolean);
  if (parts.length > 1 && parts.every((p) => ws.some((w) => w.startsWith(p)) || n.includes(p))) return 600;
  const sub = subsequence(q.replace(/\s+/g, ''), n);
  if (sub > q.length * 14) return 200 + Math.min(sub, 300);
  return 0;
}

/** Bonus d'usage : ce qu'on lance souvent et récemment remonte. */
export function usageBoost(e, now = Date.now() / 1000) {
  const uses = Math.min(e.uses || 0, 30);
  const age = e.last ? (now - e.last) / 86400 : Infinity;
  const recent = age < 1 ? 40 : age < 7 ? 25 : age < 30 ? 10 : 0;
  return uses * 6 + recent;
}

export function search(entries, query, limit = 60) {
  const q = norm(query.trim());
  const now = Date.now() / 1000;
  const out = [];
  for (const e of entries) {
    const s = score(q, e.name);
    if (s > 0) out.push({ e, s: s + usageBoost(e, now) });
  }
  out.sort((a, b) => b.s - a.s || a.e.name.localeCompare(b.e.name, 'fr'));
  return out.slice(0, limit);
}
