// Arabic into English for the phone remote (the user, 5 Dec 2026: the song on the screen and what is being said, in
// English, and how the Arabic words sound, written in English letters). Google's free web translator (no key, no
// account): the lines of a slide go in one request, each line once, then kept in data\translate-cache.json. The lines
// are what is on the screen or was said aloud in church; nothing else is sent.
const fs = require('fs');
const path = require('path');

// (the Van Dyke's alef wasla «ٱ» goes as a plain alef, or Google writes it as it is)
// Words that do end in alef maqsura (ى, said "a"). Any other word ending in ى is taken as ending in ي (said "i"): songs
// are written the Egyptian way («فى», «دموعى», «حياتى»), which Google would otherwise say as "faa", "dumueaa".
const MAQSURA = new Set(('على الى حتى متى لدى سوى مدى موسى عيسى يحيى تعالى اعلى اعطى مضى اتى راى هدى مصطفى اقصى ادنى كبرى ' +
  'صغرى اولى اخرى بشرى ذكرى تقوى معنى مستشفى منتهى مستوى بلى انتهى اشتهى تجلى تمنى ارتضى اهتدى سعى جرى رمى بكى مشى قضى ' +
  'نادى صلى اشترى التقى ارتقى استغنى اعتنى نجوى شكوى دعوى مرعى ماوى مسعى').split(' '));
function forGoogle(line) {
  return line.replace(/ٱ/g, 'ا').replace(/[ء-يً-ْٰ]+/g, w => {
    if (!/ى[ً-ْ]*$/.test(w)) return w;
    const bare = w.replace(/[ً-ْٰ]/g, '').replace(/[أإآ]/g, 'ا');
    const stem = [bare, bare.replace(/^[وف]/, ''), bare.replace(/^[وف]?(ال|[بلك])/, '')];
    return stem.some(s => MAQSURA.has(s)) ? w : w.replace(/ى(?=[ً-ْ]*$)/, 'ي');
  });
}
// Google writes ع as "e" ("samie", "eindak"); English readers know it as an apostrophe ("sami'", "'indak"). Words that
// were in English letters already are left as they are.
function friendly(roman, original) {
  const latin = new Set((original.match(/[A-Za-z][A-Za-z']*/g) || []).map(w => w.toLowerCase()));
  return roman.split(/(\s+)/).map(t => (latin.has(t.toLowerCase().replace(/[^a-z']/g, '')) ? t
    : t.replace(/[eE]/g, "'").replace(/([a-z])\1\1+/gi, '$1$1'))).join('').trim();   // ("allly": "ally")
}

function createTranslator(o) {   // o: { dataDir, log, fetch (tests) }
  const get = o.fetch || fetch;
  const file = path.join(o.dataDir, 'translate-cache.json');
  let cache = new Map(), dirty = false, saving = null;
  try { cache = new Map(Object.entries(JSON.parse(fs.readFileSync(file, 'utf8')))); } catch { /* none yet */ }
  const save = () => {
    dirty = true;
    if (saving) return;
    saving = setTimeout(() => {
      saving = null;
      if (!dirty) return;
      dirty = false;
      // the newest 5,000 lines are kept
      const keep = [...cache.entries()].slice(-5000);
      cache = new Map(keep);
      try { fs.writeFileSync(file, JSON.stringify(Object.fromEntries(keep))); } catch (e) { if (o.log) o.log('Translations not kept: ' + e.message); }
    }, 5000);
    if (saving.unref) saving.unref();
  };
  const wait = ms => new Promise(r => setTimeout(r, ms));
  // one request: lines -> [{ en, roman }] in the same order (null where Google's answer could not be matched to a line)
  async function ask(texts, to, tries) {
    const q = texts.map(forGoogle).join('\n');
    const url = 'https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=' + to + '&dt=t&dt=rm&q=' + encodeURIComponent(q);
    const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 12000);
    let r;
    try { r = await get(url, { signal: ctl.signal, headers: { 'User-Agent': 'Mozilla/5.0' } }); }
    finally { clearTimeout(timer); }
    if (r.status === 429 && tries > 0) { await wait(2500); return ask(texts, to, tries - 1); }   // busy: once more, a little later
    if (!r.ok) throw new Error(r.status === 429 ? 'the translator is busy: try again in a minute' : `the translator answered ${r.status}`);
    const j = await r.json();
    const parts = Array.isArray(j && j[0]) ? j[0] : [];
    // each line's English: the pieces up to one that ends the line (a line of two sentences comes in two pieces)
    const en = [];
    let cur = '';
    for (const p of parts) {
      if (!Array.isArray(p) || typeof p[0] !== 'string' || typeof p[1] !== 'string') continue;
      cur += p[0];
      if (/\n\s*$/.test(p[1])) { en.push(cur.trim()); cur = ''; }
    }
    if (cur.trim()) en.push(cur.trim());
    const rm = parts.find(p => Array.isArray(p) && p[0] == null && typeof p[3] === 'string');
    const roman = rm ? rm[3].split('\n') : [];
    return texts.map((t, i) => (en.length === texts.length ? { en: en[i], roman: roman.length === texts.length ? friendly(roman[i], t) : '' } : null));
  }
  // lines -> [{ text, en, roman }] (a line that could not be translated: en '' and error)
  async function lines(list, to) {
    to = /^[a-z]{2}(-[A-Z]{2})?$/.test(to || '') ? to : 'en';
    const texts = (Array.isArray(list) ? list : []).map(x => String(x || '').replace(/\s+/g, ' ').trim().slice(0, 500)).filter(Boolean).slice(0, 40);
    const found = new Map();
    const want = [...new Set(texts.filter(t => !cache.has(to + '|' + t)))];
    // the lines not kept yet, up to 20 (and about 1,500 letters) to a request, one request at a time
    for (let i = 0; i < want.length;) {
      const batch = [];
      let size = 0;
      while (i < want.length && batch.length < 20 && (!batch.length || size + want[i].length < 1500)) { size += want[i].length + 1; batch.push(want[i++]); }
      try {
        let got = await ask(batch, to, 1);
        // (Google's answer not lined up with the lines: each line on its own)
        if (got.some(x => !x)) { got = []; for (const t of batch) got.push((await ask([t], to, 1))[0] || { en: '', roman: '' }); }
        batch.forEach((t, k) => { cache.set(to + '|' + t, got[k]); });
        save();
      } catch (e) {
        const error = e.name === 'AbortError' ? 'the translator did not answer' : e.message;
        batch.forEach(t => found.set(t, { en: '', roman: '', error }));
      }
    }
    return texts.map(t => Object.assign({ text: t }, found.get(t) || cache.get(to + '|' + t) || { en: '', roman: '', error: 'not translated' }));
  }
  // The lines on the screen translated together, as one passage, so each is put into English with the others around it
  // (the user, 5 Dec: «take the entire thing on screen and translate it all at once so it has context … then split that
  // result up»; each line on its own lost what it meant). The lines go numbered, «[1] … [2] …», and Google keeps the
  // numbers in its English and in how the words sound; the answer is cut at them. When it does not keep them all, in
  // order: each line on its own (lines). -> [{ text, en, roman }]
  async function together(list, to) {
    to = /^[a-z]{2}(-[A-Z]{2})?$/.test(to || '') ? to : 'en';
    const texts = (Array.isArray(list) ? list : []).map(x => String(x || '').replace(/\s+/g, ' ').trim().slice(0, 500)).filter(Boolean).slice(0, 40);
    if (texts.length < 2) return lines(texts, to);
    // (up to about 1,500 letters a passage: a long screen goes in a few, each of lines that follow one another)
    const groups = [];
    for (const t of texts) {
      const g = groups[groups.length - 1];
      if (g && g.size + t.length < 1500) { g.texts.push(t); g.size += t.length + 6; } else groups.push({ texts: [t], size: t.length + 6 });
    }
    const out = [];
    for (const { texts: g } of groups) {
      const key = to + '#' + g.join('\n');
      let got = cache.get(key);
      if (!got && g.length > 1) {
        try {
          const r = await askTogether(g, to);
          if (r) { got = r; cache.set(key, r); save(); }
        } catch { /* each line on its own, below */ }
      }
      if (got && got.length === g.length) g.forEach((t, k) => out.push(Object.assign({ text: t }, got[k])));
      else out.push(...await lines(g, to));
    }
    return out;
  }
  // one request: lines -> [{ en, roman }], or null when the numbers did not all come back in order
  async function askTogether(texts, to) {
    const q = texts.map((t, i) => `[${i + 1}] ${forGoogle(t)}`).join(' ');
    const url = 'https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=' + to + '&dt=t&dt=rm&q=' + encodeURIComponent(q);
    const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 12000);
    let r;
    try { r = await get(url, { signal: ctl.signal, headers: { 'User-Agent': 'Mozilla/5.0' } }); }
    finally { clearTimeout(timer); }
    if (!r.ok) throw new Error(`the translator answered ${r.status}`);
    const j = await r.json();
    const parts = Array.isArray(j && j[0]) ? j[0] : [];
    const en = cut(parts.filter(p => Array.isArray(p) && typeof p[0] === 'string').map(p => p[0]).join(''), texts.length);
    if (!en) return null;
    const rm = parts.find(p => Array.isArray(p) && p[0] == null && typeof p[3] === 'string');
    const roman = rm ? cut(rm[3], texts.length) : null;
    return texts.map((t, i) => ({ en: en[i], roman: roman ? friendly(roman[i], t) : '' }));
  }
  return { lines, together };
}
// «[1] … [2] … [3] …» -> the n pieces, or null when the numbers 1 to n are not all there in order
function cut(s, n) {
  const marks = [...String(s || '').matchAll(/[\[【(]\s*(\d{1,2})\s*[\]】)]/g)];
  if (marks.length !== n || marks.some((m, i) => +m[1] !== i + 1) || marks[0].index > 3) return null;
  const out = marks.map((m, i) => s.slice(m.index + m[0].length, i + 1 < n ? marks[i + 1].index : undefined).replace(/[​‌‎‏]/g, '').trim());
  return out.some(x => !x) ? null : out;
}

module.exports = { createTranslator, forGoogle, friendly, cut };
