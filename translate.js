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
  return { lines };
}

module.exports = { createTranslator, forGoogle, friendly };
