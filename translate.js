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

function createTranslator(o) {   // o: { dataDir, log, fetch, gap, now (tests) }
  const get = o.fetch || fetch;
  const now = o.now || Date.now;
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
  const lang = to => (/^[a-z]{2}(-[A-Z]{2})?$/.test(to || '') ? to : 'en');
  const clean = list => (Array.isArray(list) ? list : []).map(x => String(x || '').replace(/\s+/g, ' ').trim().slice(0, 500)).filter(Boolean).slice(0, 40);

  // Google's free translator answers "too many requests" (429) when one network asks it too often. It is then left
  // alone for a while (1 minute, then 2, 4… up to 15 while it keeps refusing), and lines asked for meanwhile come back
  // at once, with when it will be asked again. (5 Dec, the church laptop: "the translator is busy" did not go away. Each
  // refusal was asked again at once, and the phone's Live tab asked again every second, so Google kept refusing.) The
  // requests go one at a time, at least 1.5 s apart.
  const GAP = o.gap != null ? o.gap : 1500;
  let restUntil = 0, rest = 0, lastAt = 0, turn = Promise.resolve();
  const sent = [];                     // when each request of the last hour went (for the log)
  const resting = () => Object.assign(new Error('Google Translate asked us to wait (too many requests)'), { retryAt: restUntil });
  function google(q, to) {
    const run = async () => {
      if (now() < restUntil) throw resting();
      const w = lastAt + GAP - now();
      if (w > 0) await wait(w);
      lastAt = now();
      sent.push(lastAt);
      while (sent[0] < lastAt - 3600e3) sent.shift();
      const url = 'https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=' + to + '&dt=t&dt=rm&q=' + encodeURIComponent(q);
      const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 12000);
      let r, j;
      try {
        r = await get(url, { signal: ctl.signal, headers: { 'User-Agent': 'Mozilla/5.0' } });
        if (r.ok) j = await r.json().catch(() => undefined);
      } finally { clearTimeout(timer); }
      // refused: 429 (or 503), or its "unusual traffic" web page where the answer should be
      if (r.status === 429 || r.status === 503 || (r.ok && j === undefined)) {
        const after = parseInt(r.headers && typeof r.headers.get === 'function' ? r.headers.get('retry-after') : '', 10);
        rest = Math.min(rest ? rest * 2 : 60e3, 15 * 60e3);
        restUntil = now() + Math.max(rest, after > 0 ? after * 1000 : 0);
        if (o.log) o.log(`Google Translate refused (${r.status}${r.ok ? ', a web page' : ''}) after ${sent.filter(t => t > lastAt - 600e3).length} requests in 10 minutes and ${sent.length} in the hour: not asked again for ${Math.round((restUntil - now()) / 60e3)} min`);
        throw resting();
      }
      if (!r.ok) throw new Error(`the translator answered ${r.status}`);
      rest = 0;
      return j;
    };
    const p = turn.then(run, run);
    turn = p.catch(() => {});
    return p;
  }
  // a line not translated: why, and in how long it is asked again (while Google rests)
  const failure = e => Object.assign({ en: '', roman: '', error: e && e.name === 'AbortError' ? 'the translator did not answer' : String((e && e.message) || e) },
    e && e.retryAt ? { retryIn: Math.max(1000, e.retryAt - now()) } : {});

  // one request: lines -> [{ en, roman }] in the same order (null where Google's answer could not be matched to a line)
  async function ask(texts, to) {
    const j = await google(texts.map(forGoogle).join('\n'), to);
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
  // Lines asked for by two phones at once are asked of Google once: the request asking for a line (to|line, or
  // to#passage for a screen together) is kept here until it answers.
  const pending = new Map();
  const letGo = (key, job) => { const done = () => { if (pending.get(key) === job) pending.delete(key); }; job.then(done, done); };
  // some lines in one request (when Google's answer is not lined up with them, each on its own) -> Map line -> result
  async function batch(list, to) {
    const res = new Map();
    try {
      const got = await ask(list, to);
      if (got.every(Boolean)) list.forEach((t, k) => res.set(t, got[k]));
      else for (const t of list) res.set(t, (await ask([t], to))[0] || { en: '', roman: '' });
    } catch (e) {
      const f = failure(e);
      for (const t of list) if (!res.has(t)) res.set(t, f);
    }
    let kept = 0;
    for (const [t, r] of res) if (!r.error) { cache.set(to + '|' + t, r); kept++; }
    if (kept) save();
    return res;
  }
  // lines -> [{ text, en, roman }] (a line that could not be translated: en '' and error, and retryIn while Google rests)
  async function lines(list, to) {
    to = lang(to);
    const texts = clean(list);
    const want = [...new Set(texts.filter(t => !cache.has(to + '|' + t) && !pending.has(to + '|' + t)))];
    // the lines not kept yet, up to 20 (and about 1,500 letters) to a request
    for (let i = 0; i < want.length;) {
      const b = [];
      let size = 0;
      while (i < want.length && b.length < 20 && (!b.length || size + want[i].length < 1500)) { size += want[i].length + 1; b.push(want[i++]); }
      const job = batch(b, to);
      for (const t of b) { pending.set(to + '|' + t, job); letGo(to + '|' + t, job); }
    }
    const jobs = texts.map(t => pending.get(to + '|' + t));   // (taken now: a request may answer and be let go meanwhile)
    const out = [];
    for (let i = 0; i < texts.length; i++) {
      const t = texts[i];
      const r = cache.get(to + '|' + t) || (jobs[i] && (await jobs[i]).get(t));
      out.push(Object.assign({ text: t }, r || { en: '', roman: '', error: 'not translated' }));
    }
    return out;
  }
  // The lines on the screen translated together, as one passage, so each is put into English with the others around it
  // (the user, 5 Dec: «take the entire thing on screen and translate it all at once so it has context … then split that
  // result up»; each line on its own lost what it meant). The lines go numbered, «[1] … [2] …», and Google keeps the
  // numbers in its English and in how the words sound; the answer is cut at them. When it does not keep them all, the
  // passage's English is shared out among the lines by their length (until 3.4.21 each line went again on its own, and
  // «ليه السلطان» came back as "Why the Sultan?"). opts.before: the lines just before them (the slide before, the
  // sentence said before), sent first for their meaning and not given back (the user, 6 Dec: "give it more context
  // around it so it can translate correctly"). -> [{ text, en, roman }]
  async function together(list, to, opts) {
    to = lang(to);
    const texts = clean(list), before = clean(opts && opts.before).slice(-3);
    while (before.length && before.join(' ').length > 600) before.shift();
    // (up to about 1,500 letters a passage: a long screen goes in a few, each of lines that follow one another)
    const groups = [];
    for (const t of texts) {
      const g = groups[groups.length - 1];
      if (g && g.size + t.length < 1500) { g.texts.push(t); g.size += t.length + 6; } else groups.push({ texts: [t], size: t.length + 6 });
    }
    const out = [];
    for (let gi = 0; gi < groups.length; gi++) {
      const g = groups[gi].texts, ctx = gi ? groups[gi - 1].texts.slice(-2) : before;
      if (g.length < 2 && !ctx.length) { out.push(...await lines(g, to)); continue; }
      const key = to + '#' + g.join('\n');
      let got = cache.get(key);
      if (!got) {
        let job = pending.get(key);
        if (!job) {
          job = askTogether(g, to, ctx).then(r => { if (r) { cache.set(key, r); save(); } return r; });
          pending.set(key, job);
          letGo(key, job);
        }
        try { got = await job; } catch (e) { const f = failure(e); got = g.map(() => f); }
      }
      g.forEach((t, k) => out.push(Object.assign({ text: t }, (got && got[k]) || { en: '', roman: '', error: 'not translated' })));
    }
    return out;
  }
  // one request: lines (after the lines before them, for their meaning) -> [{ en, roman }], or null when Google gave nothing
  async function askTogether(texts, to, ctx) {
    const all = (ctx || []).concat(texts), n = all.length, k0 = n - texts.length;
    const j = await google(all.map((t, i) => `[${i + 1}] ${forGoogle(t)}`).join(' '), to);
    const parts = Array.isArray(j && j[0]) ? j[0] : [];
    const said = parts.filter(p => Array.isArray(p) && typeof p[0] === 'string').map(p => p[0]).join('');
    const en = cut(said, n) || share(said, all);
    if (!en) return null;
    const rm = parts.find(p => Array.isArray(p) && p[0] == null && typeof p[3] === 'string');
    const roman = rm ? cut(rm[3], n) || share(rm[3], all, true) : null;
    return texts.map((t, i) => ({ en: en[k0 + i] || '', roman: roman && roman[k0 + i] ? friendly(roman[k0 + i], t) : '' }));
  }
  return { lines, together };
}
// «[1] … [2] … [3] …» -> the n pieces, or null when the numbers 1 to n are not all there in order
function cut(s, n) {
  const marks = [...String(s || '').matchAll(/[\[【(]\s*(\d{1,2})\s*[\]】)]/g)];
  if (marks.length !== n || marks.some((m, i) => +m[1] !== i + 1) || marks[0].index > 3) return null;
  // (a comma Google put after a number belongs to the line before: «[2], my illness»)
  const out = marks.map((m, i) => s.slice(m.index + m[0].length, i + 1 < n ? marks[i + 1].index : undefined).replace(/[​‌‎‏]/g, '').trim().replace(/^[,;:،؛]+\s*/, ''));
  return out.some(x => !x) ? null : out;
}
// A passage's English (without the numbers Google lost) shared out among its Arabic lines: each line a part as long as
// its share of the Arabic words, each cut moved a word or two to a comma or a full stop, or to before "and", "who"…,
// when there is one. words: how the Arabic sounds, word for word, so not moved. -> [string] or null
const STARTS = /^(and|but|who|whom|whose|which|that|because|for|so|or|when|while|if|then|until|as|before|after)$/i;
function share(s, src, words) {
  const w = String(s || '').replace(/[\[【(]\s*\d{1,2}\s*[\]】)]/g, ' ').replace(/[​‌‎‏]/g, '').split(/\s+/).filter(Boolean);
  if (!w.length) return null;
  const size = src.map(t => Math.max(1, String(t).split(/\s+/).filter(Boolean).length));
  const total = size.reduce((a, b) => a + b, 0), out = [];
  let from = 0, sum = 0;
  for (let i = 0; i < src.length - 1; i++) {
    sum += size[i];
    let at = Math.round(w.length * sum / total);
    if (!words) {
      const near = [0, 1, -1, 2, -2].map(d => at + d).filter(k => k > from && k < w.length);
      at = near.find(k => /[,;:.!?،]$/.test(w[k - 1])) || near.find(k => STARTS.test(w[k])) || at;
    }
    at = Math.min(Math.max(at, from + 1), Math.max(from, w.length - (src.length - 1 - i)));
    out.push(w.slice(from, at).join(' '));
    from = at;
  }
  out.push(w.slice(from).join(' '));
  return out;
}

module.exports = { createTranslator, forGoogle, friendly, cut, share };
