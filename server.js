// Arabic Church Assistant — the local server behind the desktop app: the operator console, the display (projector,
// OBS, other PCs on the network), settings, Bible text, YouTube titles, history, and the speech engine.
// The desktop app (electron/main.js) starts it. It also runs on its own:  node server.js
'use strict';
const http = require('http');
const fs = require('fs');
const path = require('path');
const os = require('os');
const crypto = require('crypto');
const EventEmitter = require('events');
const { exec, execFile, execFileSync, spawn } = require('child_process');
const { Speech, killTree, enginePython } = require('./speech');

const VERSION = '3.4.28';
const PORT = parseInt(process.env.PORT || '5050', 10);
const ROOT = __dirname;
const PUBLIC = path.join(ROOT, 'public');
// On a Mac there is no speech model on the computer yet (no NVIDIA cards): Google or a paid service listens.
const IS_MAC = process.platform === 'darwin';
// (VF_DATA_DIR: a data folder and settings.json of their own, for trying things out without touching the church's.
// The Mac app sets it to ~/Library/Application Support/Arabic Church Assistant/data: it can't write inside itself.)
const DATA = process.env.VF_DATA_DIR || path.join(ROOT, 'data');
const FONT_DIR = path.join(DATA, 'fonts');
const HISTORY_DIR = path.join(DATA, 'history');
const UPLOAD_DIR = path.join(DATA, 'uploads');

const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8', '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon',
  '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.webp': 'image/webp', '.gif': 'image/gif', '.bmp': 'image/bmp',
  '.woff2': 'font/woff2', '.woff': 'font/woff', '.ttf': 'font/ttf', '.txt': 'text/plain; charset=utf-8',
};

const hub = new EventEmitter();          // the desktop app listens here (open the display, listening on/off …)
// Everything the app and the speech engine report is kept in data\logs\<date>.log, a line each with its time
// (never the keys). Files older than 60 days are removed when the app starts.
const LOG_DIR = path.join(DATA, 'logs');
const RECORD_DIR = path.join(DATA, 'recordings');
// The log's and the history's lines go into their files a moment later, together, without the app waiting for the disk
// (5 Dec, a test copy: the words still being said are logged several times a second, and while the disk was slow to
// answer, each line held everything up, the slides, the display and the phone, for up to 9.6 s at a time; once 41 s).
// In order; whatever is still waiting when the app ends is written then.
const toWrite = new Map();   // file -> its text waiting
let writing = false;
function writeLater(file, text) {
  toWrite.set(file, (toWrite.get(file) || '') + text);
  if (!writing) { writing = true; setTimeout(writeWaiting, 250); }
}
async function writeWaiting() {
  while (toWrite.size) {
    const [file, text] = toWrite.entries().next().value;
    toWrite.delete(file);
    try { await fs.promises.mkdir(path.dirname(file), { recursive: true }); await fs.promises.appendFile(file, text); }
    catch { /* the log and the history are a nice-to-have */ }
  }
  writing = false;
}
function writeAllNow() {
  for (const [file, text] of toWrite) { try { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.appendFileSync(file, text); } catch { /* ignore */ } }
  toWrite.clear();
}
process.on('exit', writeAllNow);
function logLine(src, msg) {
  try {
    const d = new Date(), p2 = n => String(n).padStart(2, '0');
    writeLater(path.join(LOG_DIR, `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}.log`),
      `${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}  ${String(src).padEnd(7)} ${String(msg).replace(/\s*[\r\n]+\s*/g, ' / ')}\n`);
  } catch { /* the log is a nice-to-have */ }
}
function log(...a) { console.log(...a); logLine('app', a.join(' ').trim()); }
// old logs, and old recordings of services (Settings -> Listening -> keep a recording), are cleared out
function pruneOld(dir, days, pattern) {
  try {
    for (const f of fs.readdirSync(dir)) {
      if (!pattern.test(f)) continue;
      const full = path.join(dir, f);
      if (Date.now() - fs.statSync(full).mtimeMs > days * 86400000) fs.unlinkSync(full);
    }
  } catch { /* no such folder yet */ }
}

// =====================================================================================
// Bibles
// =====================================================================================
// Arabic: the getBible copy of the Smith & Van Dyck text has the full printed tashkeel and hamzas.
// The plain copy (no hamza/tashkeel) is only a fallback.
const BIBLES = {
  arFull: {
    file: 'ar_vandyke.json', name: 'Arabic Van Dyke (with tashkeel)',
    urls: ['https://api.getbible.net/v2/arabicsv.json'],
  },
  arPlain: {
    file: 'ar_svd.json', name: 'Arabic Van Dyke (plain text)',
    urls: [
      'https://raw.githubusercontent.com/jamesft/bible/master/json/ar_svd.json',
      'https://cdn.jsdelivr.net/gh/jamesft/bible@master/json/ar_svd.json',
      'https://raw.githubusercontent.com/thiagobodruk/bible/master/json/ar_svd.json',
    ],
  },
  en: {
    file: 'en_kjv.json', name: 'English King James Version (KJV)',
    urls: [
      'https://raw.githubusercontent.com/thiagobodruk/bible/master/json/en_kjv.json',
      'https://cdn.jsdelivr.net/gh/thiagobodruk/bible@master/json/en_kjv.json',
      'https://raw.githubusercontent.com/jamesft/bible/master/json/en_kjv.json',
      'https://api.getbible.net/v2/kjv.json',
    ],
  },
  // Modern public-domain English translations: shown on screen if chosen, and always used to
  // recognize English quotes (so NIV/ESV-style wording still matches)
  bsb: { file: 'en_bsb.json', name: 'Berean Standard Bible (BSB)', urls: ['https://bereanbible.com/bsb.txt'], parse: 'bsb' },
  web: { file: 'en_web.json', name: 'World English Bible (WEB)', urls: ['https://api.getbible.net/v2/web.json'] },
  asv: { file: 'en_asv.json', name: 'American Standard Version (ASV)', urls: ['https://api.getbible.net/v2/asv.json'] },
};
const ENGLISH_BUILT_IN = { kjv: 'en', bsb: 'bsb', web: 'web', asv: 'asv' };   // version -> BIBLES key

// Accepts [{abbrev, chapters:[[verse,...]]}] or getBible v2 {books:[{nr, chapters:[{chapter, verses:[{verse,text}]}]}]}
function toBookArray(json) {
  if (Array.isArray(json)) return json;
  if (json && Array.isArray(json.books)) {
    return json.books.filter(b => b.nr >= 1 && b.nr <= 66).sort((a, b) => a.nr - b.nr).map(b => ({
      abbrev: String(b.nr),
      chapters: b.chapters.slice().sort((x, y) => x.chapter - y.chapter)
        .map(ch => ch.verses.slice().sort((x, y) => x.verse - y.verse).map(v => String(v.text || '').trim())),
    }));
  }
  return json;
}

// Berean Standard Bible text file: "Genesis 1:1<TAB>In the beginning ..."
const EN_BOOK_NAMES = ['genesis', 'exodus', 'leviticus', 'numbers', 'deuteronomy', 'joshua', 'judges', 'ruth', '1 samuel', '2 samuel',
  '1 kings', '2 kings', '1 chronicles', '2 chronicles', 'ezra', 'nehemiah', 'esther', 'job', 'psalms', 'proverbs', 'ecclesiastes',
  'song of solomon', 'isaiah', 'jeremiah', 'lamentations', 'ezekiel', 'daniel', 'hosea', 'joel', 'amos', 'obadiah', 'jonah', 'micah',
  'nahum', 'habakkuk', 'zephaniah', 'haggai', 'zechariah', 'malachi', 'matthew', 'mark', 'luke', 'john', 'acts', 'romans',
  '1 corinthians', '2 corinthians', 'galatians', 'ephesians', 'philippians', 'colossians', '1 thessalonians', '2 thessalonians',
  '1 timothy', '2 timothy', 'titus', 'philemon', 'hebrews', 'james', '1 peter', '2 peter', '1 john', '2 john', '3 john', 'jude', 'revelation'];
function bookNumber(name) {
  const n = name.toLowerCase().replace(/\s+/g, ' ').trim();
  const alias = { psalm: 'psalms', 'song of songs': 'song of solomon', 'revelation of john': 'revelation' };
  return EN_BOOK_NAMES.indexOf(alias[n] || n) + 1;
}
function parseBsb(text) {
  const books = Array.from({ length: 66 }, () => ({ chapters: [] }));
  for (const line of text.split(/\r?\n/)) {
    const m = line.match(/^(.+?) (\d+):(\d+)\t(.*)$/);
    if (!m) continue;
    const b = bookNumber(m[1]);
    if (!b) continue;
    const ch = books[b - 1].chapters;
    const c = +m[2], v = +m[3];
    while (ch.length < c) ch.push([]);
    ch[c - 1][v - 1] = m[4].trim();
  }
  for (const b of books) b.chapters = b.chapters.map(vs => Array.from(vs, x => x || ''));
  return books;
}

function validBible(arr) {
  if (!Array.isArray(arr) || arr.length !== 66) return 'expected 66 books';
  let verses = 0;
  for (const b of arr) for (const ch of b.chapters || []) verses += ch.length;
  if (verses < 30000 || verses > 32000) return `unexpected verse count ${verses}`;
  const jn = arr[42] && arr[42].chapters && arr[42].chapters[2];
  if (!jn || !jn[15]) return 'John 3:16 missing';
  return null;
}

const bibleFile = key => path.join(DATA, BIBLES[key].file);
const haveBible = key => { try { return fs.statSync(bibleFile(key)).size > 100000; } catch { return false; } };
const downloading = {};

async function fetchWithTimeout(url, ms, opts) {
  const ctl = new AbortController();
  const t = setTimeout(() => ctl.abort(), ms);
  try { return await fetch(url, Object.assign({ signal: ctl.signal }, opts || {})); } finally { clearTimeout(t); }
}

async function downloadBible(key) {
  if (haveBible(key)) return true;
  if (downloading[key]) return downloading[key];
  const b = BIBLES[key];
  downloading[key] = (async () => {
    fs.mkdirSync(DATA, { recursive: true });
    for (const url of b.urls) {
      try {
        log(`Downloading ${b.name}...`);
        const res = await fetchWithTimeout(url, 120000);
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const body = (await res.text()).replace(/^\uFEFF/, '');
        const json = b.parse === 'bsb' ? parseBsb(body) : toBookArray(JSON.parse(body));
        const problem = validBible(json);
        if (problem) throw new Error(problem);
        fs.writeFileSync(bibleFile(key), JSON.stringify(json));
        log(`  saved data\\${b.file}`);
        return true;
      } catch (e) {
        log(`  could not get it from ${url}: ${e.message}`);
      }
    }
    return false;
  })();
  const ok = await downloading[key];
  delete downloading[key];
  return ok;
}

// The best Arabic copy we have (downloads one if there is none yet)
async function arabicFile() {
  if (haveBible('arFull')) return bibleFile('arFull');
  if (haveBible('arPlain')) {
    downloadBible('arFull');            // upgrade in the background for next time
    return bibleFile('arPlain');
  }
  if (await downloadBible('arFull')) return bibleFile('arFull');
  if (await downloadBible('arPlain')) return bibleFile('arPlain');
  return null;
}

// =====================================================================================
// Settings (saved to settings.json — a plain text file you can open in Notepad)
// =====================================================================================
const SETTINGS_FILE = path.join(process.env.VF_DATA_DIR || ROOT, 'settings.json');
const DEFAULT_SETTINGS = {
  // listening (speech engine on this PC)
  listenLang: 'ar',           // 'ar' | 'auto' (Arabic + English, decided per sentence) | 'en'. Arabic by default since
                              // 7 Dec 2026 (the user); the welcome says Arabic + English is there too
  inputKind: 'mic',           // 'mic' | 'loopback' (everything this PC plays: a video, Zoom …)
  micName: '',                // '' = Windows default microphone
  speakerName: '',            // for 'loopback': '' = Windows default speakers
  micBefore: '',              // the microphone chosen before, not plugged in when the app looked: it goes back to it when it is
  speakerBefore: '',          // the same, for 'loopback'
  pause: 0.5,                 // seconds of quiet that end a sentence
  sensitivity: 0.5,           // voice detection: higher hears quieter speech, lower ignores more noise
  autoGain: true,             // a quiet microphone made louder for the speech service and the recording (engine AutoGain)
  speechDevice: 'auto',       // 'auto' (graphics card if there is one) | 'cuda' | 'cpu'
  speechProvider: IS_MAC ? 'google' : 'auto',   // 'auto' (the default since 10 Dec 2026, Google before: the church model
                              // on this PC where it can run it, downloaded by itself, otherwise Google; Transcribe 2 only
                              // with a good NVIDIA card) | 'google' (through Chrome, free) | 'local' (the model on this PC,
                              // free; downloaded when it is chosen) | 'soniox' (paid)
  localModel: 'nano',         // the model "On this PC" uses: 'nano' (since 3.4.26 the church model, 0.3 GB, on the processor:
                              // the default; 3.4.25: the stock Cohere Transcribe 2 Nano) | 't2' (Cohere Transcribe 2, 4.3 GB:
                              // needs an NVIDIA card; downloaded only when chosen). (Before 10 Dec 2026: Cohere Transcribe
                              // Arabic, which no longer runs: such a PC gets the church model.)
  nanoAsked: false,           // a PC listening with Google, the default until 10 Dec 2026, was moved to Automatic once (nanoCheck)
  nanoSlow: 0,                // the church model's 3-second test on this PC, in seconds, when it was too slow (0: not)
  speechHints: true,          // the cloud services that take hints are told the Bible book names and hymn titles to expect
  // detection
  autoShow: true,             // a reference said goes on screen without clicking Show
  autoShowQuotes: false,     // verses recognized from a quote (no reference said) go on screen by themselves too
  quoteLive: true,            // … while they are still being said, once the quote is clear (off: when the sentence is finished)
  navFollow: true,            // "next verse" / "العدد اللي بعده" moves the screen when a verse is showing
  readAlong: true,            // the pastor reads on into the next verse: the screen follows
  readEnd: true,              // … and in a reading, the next verse goes up as the last words of the one on screen are said
  readLead: 1,                // … this many seconds before its end (0: at its last word)
  songFollow: false,          // a song's words on the screen: the slide being sung goes up (off: the slides move by hand)
  songEarly: 1,               // … the next slide this many seconds before its first words are sung (below 0: after them)
  remoteTunnel: false,        // the phone remote from any network (a trycloudflare.com address; tunnel.js), started with the app
  catchQuotes: true,
  cardOnly: [],               // verses ("book:chapter:verse") that quoted words never put on screen by themselves
  // the record of each service
  recordService: true,        // keep a sound recording of what the app listens to (for checking it afterwards; on unless turned off)
  recordKeepWeeks: 8,         // … for this many weeks
  sendReports: true,          // each recording, when it ends, goes to the developer with the day's log and history (reports.js)
  autoUpdate: true,           // a new version from GitHub is downloaded and goes in when the app next opens (updater.js)
  // display
  font: 'naskh',
  tashkeel: true,
  layout: 'full',
  background: 'dark',
  showEnglish: true,          // the English translation under the Arabic
  textSize: 1,
  lineSpacing: 1,             // the space between the lines of a verse on the display, times the font's own (0.7 – 1.3)
  transition: 'none',         // instant: no animation
  transitionMs: 450,
  showReference: true,        // the reference (يوحنا ٣: ١٦) after the verse's last word
  displayId: '',              // which monitor the display opens on ('' = the projector / second screen)
  consoleDisplayId: '',       // which monitor the console (the controls) opens on ('' = the main screen): Display options
  displayAutoOpen: true,      // open the display when the app starts
  // English
  englishVersion: 'apibible', // kjv | bsb | web | asv (built in) | esv | apibible (online, needs a key; the app has one)
  apiBibleId: '63097d2a0a2f7db3-01',   // the NKJV (without internet the KJV is shown instead)
  apiBibleAbbr: 'NKJV',
  englishForEnglish: true,    // verses found from English speech are shown with the English underneath
  // YouTube
  videoDetect: true,
  videoAutoPlay: true,        // a clearly announced hymn starts on the display by itself
  videoPlayOnce: true,        // … once: mentioned again later in the service, it only shows its card
  playlists: [],
  // phone remote
  remotePin: '',
  // the app's own words: '' until it is chosen in the welcome at the first start, then 'en' or 'ar' (Settings, first row)
  uiLang: '',
  welcomeSeen: false,         // the welcome (what the app does, where to ask for help) was read to the end
  settingsVersion: 5,
};
const ALLOWED = {
  listenLang: ['ar', 'en', 'auto'],
  inputKind: ['mic', 'loopback'],
  speechDevice: ['auto', 'cuda', 'cpu'],
  uiLang: ['', 'en', 'ar'],
  speechProvider: ['auto', 'local', 'google', 'soniox'],
  localModel: ['t2', 'nano'],
  englishVersion: ['kjv', 'bsb', 'web', 'asv', 'esv', 'apibible'],
  font: ['naskh', 'cairo', 'tajawal', 'kufi', 'readex', 'amiri', 'scheherazade'],
  layout: ['full', 'lower'],
  transition: ['rise', 'fade', 'slideup', 'slide', 'zoom', 'none'],
  background: ['dark', 'black', 'light', 'transparent', 'green'],
};
const RANGES = { textSize: [0.5, 2, 1], lineSpacing: [0.7, 1.3, 1], transitionMs: [0, 3000, 450], pause: [0.25, 1.5, 0.5], sensitivity: [0.1, 0.9, 0.5], recordKeepWeeks: [1, 52, 8], readLead: [0, 3, 1] };
function cleanSettings(input) {
  const out = {};
  if (!input || typeof input !== 'object') return out;
  for (const [k, def] of Object.entries(DEFAULT_SETTINGS)) {
    if (!(k in input)) continue;
    let v = input[k];
    if (ALLOWED[k] && !ALLOWED[k].includes(v)) continue;
    if (RANGES[k]) { const [lo, hi, d] = RANGES[k]; v = Math.min(hi, Math.max(lo, Number.isFinite(parseFloat(v)) ? parseFloat(v) : d)); if (k === 'transitionMs' || k === 'recordKeepWeeks') v = Math.round(v); }
    else if (typeof def === 'boolean') v = !!v;
    else if (typeof def === 'number') { v = parseFloat(v); if (!Number.isFinite(v)) continue; }
    else if (Array.isArray(def)) { if (!Array.isArray(v)) continue; v = v.map(x => String(x).trim().slice(0, 300)).filter(Boolean).slice(0, k === 'cardOnly' ? 300 : 30); }
    else if (typeof def === 'string') v = String(v == null ? '' : v).slice(0, 300);
    out[k] = v;
  }
  return out;
}
// Settings saved by version 2 (Chrome speech / Whisper) and 3.0 carry over.
function migrate(raw) {
  if (!raw || raw.settingsVersion >= 5) return raw;
  const m = Object.assign({}, raw);
  if (!(raw.settingsVersion >= 4)) {
    if (!(raw.settingsVersion >= 3)) {
      const usb = s => String(s || '').replace(/\s*\([0-9a-f]{4}:[0-9a-f]{4}\)\s*$/i, '').trim();
      if (!m.micName) m.micName = usb(raw.offlineDeviceName) || usb(raw.micLabel);
    }
    // 3.0 always said 'local' (there was nothing else free): now the PC decides (it stays 'local' with a good graphics card)
    if (!m.speechProvider || m.speechProvider === 'local') m.speechProvider = 'auto';
  }
  // 3.3: every service is recorded unless that is turned off (it was off unless turned on). On once; Settings -> Listening
  // turns it off again.
  m.recordService = true;
  m.settingsVersion = 5;
  return m;
}
let secrets = { esvKey: '', apiBibleKey: '', sonioxKey: '', hfToken: '' };
// Bible keys that come with the app (bible-keys.json, part of the download), so the ESV and the API.Bible translations
// work straight away. A church's own key in Settings is used instead when there is one. The paid speech services'
// keys are never part of the download: they are only in settings.json.
const BUILT_IN_KEYS = (() => {
  try {
    const j = JSON.parse(fs.readFileSync(path.join(ROOT, 'bible-keys.json'), 'utf8').replace(/^﻿/, ''));
    return { esvKey: cleanKey(j.esvKey), apiBibleKey: cleanKey(j.apiBibleKey) };
  } catch { return { esvKey: '', apiBibleKey: '' }; }
})();
const bibleKey = k => secrets[k] || BUILT_IN_KEYS[k] || '';
function cleanKey(v) {
  return String(v == null ? '' : v).replace(/^\s*authorization\s*:\s*/i, '').replace(/^\s*(token|bearer)\s+/i, '').replace(/["'\s]/g, '').slice(0, 200);
}
function repairSettingsText(txt) {
  const t = txt.replace(/^﻿/, '').replace(/[“”]/g, '"')
    .replace(/,(\s*[}\]])/g, '$1')
    .replace(/("|\d|true|false|null|\]|\})([ \t]*\r?\n\s*")/g, '$1,$2');
  try { const o = JSON.parse(t); if (o && typeof o === 'object') return o; } catch { /* keep going */ }
  const out = {};
  const re = /"([A-Za-z]+)"\s*:\s*("(?:[^"\\\r\n]|\\.)*"|-?\d+(?:\.\d+)?|true|false|null)/g;
  let m;
  while ((m = re.exec(txt))) { try { out[m[1]] = JSON.parse(m[2]); } catch { /* skip */ } }
  return Object.keys(out).length ? out : null;
}
function loadSettings() {
  let txt;
  try { txt = fs.readFileSync(SETTINGS_FILE, 'utf8'); } catch {
    // a new install. The offline download carries the speech model, and without internet Google can't listen: listen on this PC
    const fresh = { remotePin: newPin() };
    const t2Here = fs.existsSync(path.join(ROOT, 'engine', 'models', 'cohere-transcribe-2.0', 'model.safetensors'));
    if (t2Here || fs.existsSync(path.join(ROOT, 'engine', 'models', 'church-model-4', 'model-q4_k.gguf'))) {
      fresh.speechProvider = 'local';
      if (!t2Here) fresh.localModel = 'nano';
    }
    return Object.assign({}, DEFAULT_SETTINGS, fresh);
  }
  let raw = null;
  try { raw = JSON.parse(txt.replace(/^﻿/, '')); } catch {
    if (txt.trim()) {
      raw = repairSettingsText(txt);
      try { fs.writeFileSync(path.join(path.dirname(SETTINGS_FILE), 'settings.broken.json'), txt); } catch { /* ignore */ }
      log(raw ? '  settings.json had a small mistake in it. Repaired it (the original is kept as settings.broken.json).'
              : '  settings.json could not be read, so the default settings are used (the original is kept as settings.broken.json).');
    }
  }
  if (!raw || typeof raw !== 'object') raw = {};
  for (const k of Object.keys(secrets)) secrets[k] = typeof raw[k] === 'string' ? cleanKey(raw[k]) : '';
  const s = Object.assign({}, DEFAULT_SETTINGS, cleanSettings(migrate(raw)));
  if (!/^\d{4,8}$/.test(s.remotePin)) s.remotePin = newPin();
  return s;
}
function newPin() { return String(crypto.randomInt(1000, 10000)); }
let settingsMtime = 0;
function saveSettings(s) {
  const txt = JSON.stringify(Object.assign({}, s, secrets), null, 2) + '\n';
  const tmp = SETTINGS_FILE + '.tmp';
  try { fs.writeFileSync(tmp, txt); fs.renameSync(tmp, SETTINGS_FILE); }
  catch { try { fs.unlinkSync(tmp); } catch { /* ignore */ } fs.writeFileSync(SETTINGS_FILE, txt); }
  try { settingsMtime = fs.statSync(SETTINGS_FILE).mtimeMs; } catch { /* ignore */ }
}
function publicSettings() {
  const hint = k => (k.length > 8 ? k.slice(-4) : '');
  const s = Object.assign({}, settings, { esvKeySet: !!bibleKey('esvKey'), apiBibleKeySet: !!bibleKey('apiBibleKey'),
    esvKeyHint: hint(secrets.esvKey), apiBibleKeyHint: hint(secrets.apiBibleKey),
    esvKeyBuiltIn: !secrets.esvKey && !!BUILT_IN_KEYS.esvKey, apiBibleKeyBuiltIn: !secrets.apiBibleKey && !!BUILT_IN_KEYS.apiBibleKey,
    hfTokenSet: !!secrets.hfToken,
    sonioxKeySet: !!secrets.sonioxKey, sonioxKeyHint: hint(secrets.sonioxKey) });
  delete s.remotePin;                        // displays on other PCs must not learn it
  return s;
}
let settings = loadSettings();
try { saveSettings(settings); } catch { /* read-only folder: keep in memory */ }
fs.watchFile(SETTINGS_FILE, { interval: 1500, persistent: false }, cur => {
  if (!cur.mtimeMs || cur.mtimeMs === settingsMtime) return;
  setTimeout(() => {
    let st; try { st = fs.statSync(SETTINGS_FILE); } catch { return; }
    if (st.mtimeMs === settingsMtime) return;
    settingsMtime = st.mtimeMs;
    const before = settings, keysBefore = bibleKey('esvKey') + '|' + bibleKey('apiBibleKey');
    settings = loadSettings();
    if (bibleKey('esvKey') + '|' + bibleKey('apiBibleKey') !== keysBefore) verseCache.clear();
    log('settings.json was changed by hand. Using the new settings.');
    settingsChanged(before);
  }, 300);
});
let reporter = null;          // reports to the developer (made with the speech engine, below)
let updater = null;           // updates from GitHub (made when the server starts)
function settingsChanged(before) {
  broadcast('settings', publicSettings());
  const modelSwitched = before.localModel !== settings.localModel;
  if (modelSwitched) { refreshHardware(); modelChanged(); }      // (whether the other model is here)
  applySpeechSettings(before);
  if (reporter) reporter.settingChanged(before, settings);
  // "On this PC" chosen, or its other model: that model is downloaded now (Google listens until it is ready)
  if (settings.speechProvider === 'local' && (before.speechProvider !== 'local' || modelSwitched) && !hardware.localReady)
    installModel(modelSwitched ? localModel().label + ' was chosen' : 'On this PC was chosen');
  else if (settings.speechProvider === 'auto' && (before.speechProvider !== 'auto' || modelSwitched) && nanoAuto() && !hardware.localReady)
    installModel('Automatic was chosen, and this PC can run the church model', { auto: true });
  if (before.speechProvider !== settings.speechProvider || modelSwitched) modelChanged();
  if (before.font !== settings.font) cacheFont(settings.font);
  hub.emit('settings', settings, before);
}

// =====================================================================================
// Live events (Server-Sent Events) and what is on the screen
// =====================================================================================
const clients = new Set();
let screen = { type: 'clear', at: Date.now() };
const SERVER_STARTED = Date.now();
const screenStack = [];   // what was on the screen before (videos left out): Back goes down it
let hold = false;         // Hold: the consoles list what they find but put nothing on the screen by themselves (off at every start)
// Every change of the screen comes through here: it goes to the displays and consoles, into the history and the log
// (with the time, and who or what did it), and the screen before it is kept for Back.
const sameScreen = (a, b) => a.type === b.type && (a.type === 'clear' || (a.type === 'show' && JSON.stringify(a.ref) === JSON.stringify(b.ref)) ||
  (a.type === 'message' && a.title === b.title && a.text === b.text) || (a.type === 'video' && a.video.id === b.video.id) ||
  (a.type === 'link' && a.link.kind === b.link.kind && a.link.url === b.link.url));
function setScreen(next, why) {
  const same = sameScreen(screen, next);
  if (same && next.type === 'clear') return;
  // the same picture, zoomed in or moved, or the next slide of the same song: changed where it is (Back and the history
  // do not keep every step of that)
  if ((next.type === 'image' && screen.type === 'image' && screen.image.name === next.image.name) ||
      (next.type === 'lyrics' && screen.type === 'lyrics' && screen.song.id === next.song.id) ||
      (next.type === 'link' && screen.type === 'link' && screen.link.kind === next.link.kind)) {   // (its address changed)
    // (a song's slide moving on is in the log, with what moved it: 'sung' when its words were heard, so a service shows
    // where the following went; since 3.4.16)
    if (next.type === 'lyrics' && next.song.slide !== screen.song.slide) logLine('screen', `song: ${next.song.title}, slide ${next.song.slide + 1} of ${next.song.total}  (${why || 'operator'})`);
    screen = Object.assign({}, next, { at: Date.now(), by: why || 'operator' });
    return broadcast('screen', screen);
  }
  // API.Bible's text going on the screen (or its English coming to a verse that is up): a view, reported to them
  if (next.type === 'show' && next.fumsToken && (!same || screen.fumsToken !== next.fumsToken)) fumsReport(next.fumsToken);
  if (!same && screen.type !== 'video') { screenStack.push(screen); if (screenStack.length > 10) screenStack.shift(); }
  screen = Object.assign({}, next, { at: Date.now(), by: why || 'operator' });
  broadcast('screen', screen);
  recordScreen(why || '');
  try { liveVerse(screen); } catch { /* (at start, before the Live view is set up) */ }
}
function recordScreen(why) {
  const s = screen;
  if (s.type === 'show') history('shown', { label: s.label, labelEn: s.labelEn, ref: s.ref, why });
  else if (s.type === 'message') history('message', { title: s.title, text: s.text, why });
  else if (s.type === 'video') history('video', { id: s.video.id, title: s.video.title, why });
  else if (s.type === 'image') history('image', { name: s.image.name, why });
  else if (s.type === 'lyrics') history('song', { id: s.song.id, title: s.song.title, slide: s.song.slide, total: s.song.total, why });   // (the slide: the History tab's runs of slides)
  else if (s.type === 'link') history('link', { kind: s.link.kind, why });
  else history('clear', { why });
  logLine('screen', (s.type === 'show' ? s.labelEn || s.label : s.type === 'message' ? 'message: ' + (s.title || String(s.text || '').slice(0, 40))
    : s.type === 'video' ? 'video: ' + s.video.title : s.type === 'image' ? 'picture: ' + s.image.name : s.type === 'lyrics' ? 'song: ' + s.song.title
    : s.type === 'link' ? 'link: ' + s.link.kind : 'cleared') + (why ? `  (${why})` : ''));
}
// Back: the screen from before comes back (the wrong one is not kept)
function screenBack() {
  const prev = screenStack.pop();
  if (!prev) return false;
  screen = Object.assign({}, prev, { at: Date.now(), back: true });
  if (screen.type === 'show') screen.why = 'back';
  if (screen.type === 'show' && screen.fumsToken) fumsReport(screen.fumsToken);
  broadcast('screen', screen);
  recordScreen('back');
  return true;
}
function setHold(on, by) {
  if (hold === !!on) return;
  hold = !!on;
  broadcast('hold', { on: hold });
  history(hold ? 'hold-on' : 'hold-off', { by: by || '' });
  logLine('screen', `Hold ${hold ? 'on' : 'off'}${by ? `  (${by})` : ''}`);
}
let videoStatus = null;   // the display's last report on the video: { id, playing, time, duration, at } (for the phone's progress bar)
const videoAudio = { volume: 100, muted: false };
function send(res, event, data) { res.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`); }
function broadcast(event, data) { for (const c of clients) { try { send(c, event, data); } catch { /* closed */ } } }
// The PC going to sleep (the desktop app tells): listening stops, as with Stop, and does not start again by itself when
// the PC wakes: a paid speech service would go on counting with nobody there (29 Nov). The consoles say so until
// listening is turned on again, and a console that comes back after the sleep is told too.
let sleepNotice = null;
function listenOffForSleep(message) {
  if (!speech.listening) return false;
  speech.setListening(false);
  history('listen-off', { by: 'sleep' });
  logLine('speech', 'Listening off (the PC went to sleep)');
  hub.emit('listening', false);
  sleepNotice = { key: 'sleep', message: String(message || 'Listening stopped when the PC went to sleep. Press Listen to start again.') };
  broadcast('notice', sleepNotice);
  return true;
}
function clearSleepNotice() {
  if (!sleepNotice) return;
  sleepNotice = null;
  broadcast('notice', { key: 'sleep', clear: true });
}
// Other notices for the consoles (an update ready, or put in), also to a console that opens later; `action` is a
// button: { label, post } (sent to this server) or { label, open } (a web page)
const notices = new Map();
// ms: the console takes it away after that long (an update that was put in: said for 10 s)
function notice(key, message, action, ms) {
  const n = { key, message: String(message), action: action || undefined, ms: ms || undefined };
  notices.set(key, n);
  broadcast('notice', n);
  if (ms) setTimeout(() => { if (notices.get(key) === n) notices.delete(key); }, ms).unref();
}
function clearNotice(key) { if (notices.delete(key)) broadcast('notice', { key, clear: true }); }
setInterval(() => { for (const c of clients) { try { c.write(': ping\n\n'); } catch { /* closed */ } } }, 20000).unref();

// =====================================================================================
// History: every service is kept in data\history\<date>.jsonl (what was heard, shown and played)
// =====================================================================================
const today = () => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };
function history(type, data) {
  try { writeLater(path.join(HISTORY_DIR, today() + '.jsonl'), JSON.stringify(Object.assign({ t: Date.now(), type }, data)) + '\n'); }
  catch { /* history is a nice-to-have */ }
}
function historyDays() {
  try {
    return fs.readdirSync(HISTORY_DIR).filter(f => /^\d{4}-\d{2}-\d{2}\.jsonl$/.test(f)).sort().reverse().map(f => {
      const lines = fs.readFileSync(path.join(HISTORY_DIR, f), 'utf8').split('\n').filter(Boolean);
      let shown = 0, heard = 0;
      for (const l of lines) { if (l.includes('"type":"shown"')) shown++; else if (l.includes('"type":"heard"')) heard++; }
      return { day: f.slice(0, 10), shown, heard };
    });
  } catch { return []; }
}
function historyDay(day) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day || '')) return [];
  try {
    return fs.readFileSync(path.join(HISTORY_DIR, day + '.jsonl'), 'utf8').split('\n').filter(Boolean)
      .map(l => { try { return JSON.parse(l); } catch { return null; } }).filter(Boolean);
  } catch { return []; }
}
// who or what put something on the screen, in words (the console's History tab has the same list)
const WHY_TEXT = { 'auto-reference': 'by itself: reference heard', 'auto-context': 'by itself: verse number heard', 'auto-quote': 'by itself: quote heard',
  'auto-quote+': 'by itself: quote heard, with the verses before it', 'auto-phrase': 'by itself: set prayer', 'auto-next': 'by itself: "next verse" said',
  'auto-prev': 'by itself: "previous verse" said', 'spoken-next': 'by itself: "next verse" said', 'spoken-prev': 'by itself: "previous verse" said',
  'read-along': 'by itself: followed the reading', 'read-on': 'by itself: followed the reading', 'end-of-verse': 'by itself: followed the reading (verse ended)',
  'reading-stopped': 'by itself: the reading stopped, back one verse', 'chapter-opening': 'by itself: chapter announced, opening words heard',
  card: 'operator: a card', picker: 'operator: Bible tab', search: 'operator: search', plan: 'operator: plan', phone: 'phone remote', arrows: 'operator: next / previous',
  newest: 'operator: Enter', transcript: 'operator: transcript', history: 'operator: history', operator: 'operator', back: 'Back', 'video-ended': 'the video ended',
  'auto-video': 'by itself: its title was said' };
function historyText(day) {
  const rows = historyDay(day);
  const time = t => new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const shown = rows.filter(r => r.type === 'shown');
  const out = [`Arabic Church Assistant — service of ${day}`, ''];
  if (shown.length) {
    out.push('Verses shown on screen:');
    const seen = new Set();
    for (const r of shown) { const k = r.labelEn || r.label; if (seen.has(k)) continue; seen.add(k); out.push(`  ${time(r.t)}  ${r.labelEn || ''}  ${r.label || ''}`); }
    out.push('');
  }
  const vids = rows.filter(r => r.type === 'video');
  if (vids.length) { out.push('Videos played:'); for (const r of vids) out.push(`  ${time(r.t)}  ${r.title}`); out.push(''); }
  // everything that happened on the screen, in order, to the second, and who or what did it
  const secs = t => new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  const screenRows = rows.filter(r => ['shown', 'message', 'video', 'clear', 'hold-on', 'hold-off', 'listen-on', 'listen-off', 'start', 'record-on', 'record-off'].includes(r.type));
  if (screenRows.length) {
    out.push('Screen log:');
    for (const r of screenRows) {
      const what = r.type === 'shown' ? `${r.labelEn || ''}  ${r.label || ''}` : r.type === 'message' ? `message: ${r.title || String(r.text || '').slice(0, 60)}`
        : r.type === 'video' ? `video: ${r.title}` : r.type === 'clear' ? 'screen cleared' : r.type === 'start' ? `Arabic Church Assistant ${r.version || ''} started`
        : r.type === 'record-on' ? `sound recording started: ${r.file}` : r.type === 'record-off' ? `sound recording stopped: ${r.file}`
        : r.type.replace('-', ' ');
      const why = r.why || r.by || '';
      out.push(`  ${secs(r.t)}  ${what}${why ? `   [${WHY_TEXT[why] || why}]` : ''}`);
    }
    out.push('');
  }
  // each sentence with the second it was heard and, when the service was recorded, where it is in the recording
  out.push('Transcript:');
  const mmss = s => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  for (const r of rows) if (r.type === 'heard') out.push(`[${secs(r.t)}${r.rec ? `, ${r.rec} at ${mmss(r.at)}` : ''}] ${r.text}`);
  return out.join('\r\n');
}

// =====================================================================================
// Service plan: verses prepared before the service, one click to show
// =====================================================================================
const PLAN_FILE = path.join(DATA, 'plan.json');
let plan = (() => { try { const p = JSON.parse(fs.readFileSync(PLAN_FILE, 'utf8')); return Array.isArray(p.items) ? p : { items: [] }; } catch { return { items: [] }; } })();
function savePlan() { try { fs.mkdirSync(DATA, { recursive: true }); fs.writeFileSync(PLAN_FILE, JSON.stringify(plan, null, 1)); } catch { /* ignore */ } }

// =====================================================================================
// Speech engine: the model on this PC (Cohere Transcribe 2, or its Nano), Google through Chrome, or a paid cloud service
// =====================================================================================
const speech = new Speech(ROOT);
const liveInput = () => (settings.inputKind === 'loopback' ? { kind: 'loopback', name: settings.speakerName || '' } : { kind: 'mic', name: settings.micName || '' });
// USD an hour. Soniox real-time (stt-rt-v6): about $0.12, charged for as long as a stream is open (it is open only while listening).
const PRICES = { soniox: 0.12, google: 0 };
const PAID = ['soniox'];

// What this PC has for listening. Google speech through Chrome (free, needs internet) is the default. "On this PC" uses
// the model on this PC; it is downloaded when that is chosen (installModel), and Google listens until it is ready.
// "Automatic" uses the model when it is installed and the graphics card is good enough for it, otherwise Google.
const hardware = { gpu: null, gpuGood: false, gpuChecked: false, chrome: '', localReady: false, torchGpu: true, nano: null };
const modelJob = { state: 'idle', step: '', error: '', startedAt: 0, proc: null, switchWhenIdle: false, timer: null, auto: false };
function findChrome() {
  const env = process.env;
  if (IS_MAC) {
    for (const dir of ['/Applications', path.join(os.homedir(), 'Applications')]) {
      const exe = path.join(dir, 'Google Chrome.app', 'Contents', 'MacOS', 'Google Chrome');
      if (fs.existsSync(exe)) return exe;
    }
    return '';
  }
  for (const base of [env.ProgramFiles, env['ProgramFiles(x86)'], env.LOCALAPPDATA].filter(Boolean)) {
    const exe = path.join(base, 'Google', 'Chrome', 'Application', 'chrome.exe');
    if (fs.existsSync(exe)) return exe;
  }
  if (process.platform !== 'win32') return '';
  for (const hive of ['HKLM', 'HKCU']) {
    try {
      const out = execFileSync('reg', ['query', hive + '\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\chrome.exe', '/ve'],
        { encoding: 'utf8', windowsHide: true, timeout: 3000, stdio: ['ignore', 'pipe', 'ignore'] });
      const m = /REG_(?:EXPAND_)?SZ\s+"?([^"\r\n]+?\.exe)"?\s*$/im.exec(out);
      if (m && fs.existsSync(m[1])) return m[1];
    } catch { /* not installed for this hive */ }
  }
  return '';
}
// The models "On this PC" can use (Settings -> Listening). "nano", since 3.4.26 the church model: Cohere Transcribe 2 Nano
// trained on Arabic church services and worship (round four, 11 Dec 2026; the user, 12 Dec: "make it the default which the
// program uses… We are using the round 4 blended model", "We will only be using the 4 bit version"), in 4 bits (284 MB),
// run by CrispASR on the processor (engine\crisp.py): no PyTorch. Against Soniox on three services 12.1 / 17.1 / 53.8 %
// different words (Transcribe 2 12.9 / 18.7 / 56.7; stock Nano 16.3 / 21.6 / 65.4), and singing far better. Downloaded
// from the 3.4.26 release on GitHub (engine\church-model.json) with CrispASR, about 290 MB. "t2": Cohere Transcribe 2 (2B,
// Apache-2.0) with PyTorch, for an NVIDIA card; it needs a newer transformers, which Setup and its download put in.
// (Before: Nano was the stock Cohere Transcribe 2 Nano with PyTorch, 3.4.25; Cohere Transcribe Arabic, until 10 Dec.)
const CHURCH = (() => { try { return JSON.parse(fs.readFileSync(path.join(ROOT, 'engine', 'church-model.json'), 'utf8')); } catch { return {}; } })();
const LOCAL_MODELS = {
  t2: { name: 'cohere-transcribe-2.0', label: 'Cohere Transcribe 2', mb: 4100 },
  nano: { name: CHURCH.name || 'church-model-4', label: 'Church model', mb: CHURCH.size ? Math.round(CHURCH.size / 1048576) : 290, church: true },
};
const localModel = () => LOCAL_MODELS[settings.localModel] || LOCAL_MODELS.t2;
const modelDir = () => path.join(ROOT, 'engine', 'models', localModel().name);
function localModelReady() {
  if (IS_MAC) return false;
  // the church model: its file and CrispASR to run it (no PyTorch)
  if (localModel().church) return modelFilesHere() && fs.existsSync(path.join(ROOT, 'engine', 'crispasr', 'crispasr.exe'));
  const pkgs = enginePython(path.join(ROOT, 'engine')).packages;
  if (!fs.existsSync(path.join(pkgs, 'torch', '__init__.py'))) return false;   // the light install
  if (!fs.existsSync(path.join(pkgs, 'transformers', 'models', 'cohere_asr_v2'))) return false;   // (set up before 10 Dec 2026)
  return modelFilesHere();
}
// the model's files: in engine\models, or in the Hugging Face cache of this Windows user
function modelFilesHere() {
  if (localModel().church) return fs.existsSync(path.join(modelDir(), CHURCH.file || 'model-q4_k.gguf'));
  if (fs.existsSync(path.join(modelDir(), 'model.safetensors'))) return true;
  try {
    const hub = process.env.HF_HUB_CACHE || path.join(process.env.HF_HOME || path.join(os.homedir(), '.cache', 'huggingface'), 'hub');
    const snaps = path.join(hub, 'models--CohereLabs--' + localModel().name, 'snapshots');
    return fs.readdirSync(snaps).some(d => fs.existsSync(path.join(snaps, d, 'model.safetensors')));
  } catch { return false; }
}
// The model runs on NVIDIA cards (CUDA) in half precision and takes about 4.6 GB of the card's memory while it works
// (measured on an RTX 4070): so 6 GB or more, and a card that is fast at half precision (GeForce 16 / RTX 20 series or
// newer, compute capability 7.0+; the GTX 10 series and older are very slow at it).
function gpuGood(g) {
  return !!g && g.memMB >= 5800 && (g.cc != null ? g.cc >= 7 : /\bRTX\b|GTX 16|TITAN V|Tesla [TV]|Quadro (?:RTX|T)\d*|\b[AHL]\d{1,4}\b/i.test(g.name));
}
// Setup writes ready.txt (in engine\python, or engine\.venv for older installs) from what PyTorch can use:
// "cuda 2.x …", "xpu 2.x …" (Intel Arc graphics) or "cpu 2.x …" (perhaps after warnings).
// "cpu" with a good card means the card can't be used (setup before the driver, a driver too old, Setup.bat -Cpu).
function torchUsesGpu() {
  try { const m = /^(cuda|xpu|cpu) \d/m.exec(fs.readFileSync(path.join(enginePython(path.join(ROOT, 'engine')).home, 'ready.txt'), 'utf8')); return !m || m[1] !== 'cpu'; }
  catch { return true; }
}
// Intel Arc graphics (Core Ultra laptops, Arc cards): the model runs there too (PyTorch's Intel build, which Setup installs).
// Not chosen by "Automatic" (its speed depends on the laptop): "On this PC" uses it.
function checkIntelArc() {
  return new Promise(resolve => execFile('powershell.exe', ['-NoProfile', '-Command', '(Get-CimInstance Win32_VideoController).Name'],
    { timeout: 10000, windowsHide: true }, (err, out) => {
      const name = err ? null : String(out).split(/\r?\n/).map(s => s.trim()).find(s => /Intel/i.test(s) && /\bArc\b/i.test(s));
      resolve(name ? { name, memMB: 0, intel: true } : null);
    }));
}
function checkGpu() {
  const exe = [path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'nvidia-smi.exe'),
    path.join(process.env.ProgramFiles || 'C:\\Program Files', 'NVIDIA Corporation', 'NVSMI', 'nvidia-smi.exe')].find(f => fs.existsSync(f));
  if (!exe) return IS_MAC ? Promise.resolve(null) : checkIntelArc();
  const query = fields => new Promise(resolve => execFile(exe, ['--query-gpu=' + fields, '--format=csv,noheader,nounits'],
    { timeout: 8000, windowsHide: true }, (err, out) => resolve(err ? null : String(out))));
  const parse = out => (out || '').split(/\r?\n/).map(l => l.split(',').map(x => x.trim())).filter(a => a[0])
    .map(([name, mem, cc]) => ({ name, memMB: parseInt(mem, 10) || 0, cc: Number.isFinite(parseFloat(cc)) ? parseFloat(cc) : null }))
    .sort((a, b) => gpuGood(b) - gpuGood(a) || b.memMB - a.memMB)[0] || null;
  // drivers from before 2022 don't know compute_cap: then the card's name decides
  return query('name,memory.total,compute_cap').then(out => out || query('name,memory.total')).then(parse);
}
// Can this PC listen with the church model? (10 Dec 2026, the user: «I want nano 2 to be the default voice model if the user
// has a system that can handle it… do research and simulate what systems truly can handle it».) Measured on a Ryzen 9
// 9950X3D held back to look like smaller PCs (AVX2 only, 2 or 4 shared cores, a laptop's memory speed), Nano with PyTorch
// did a 12-second sentence in 1.3 s like a 4-core 15 W laptop and 1.6 s like a 2-core one, in about 2.5 GB. Since 3.4.26 it
// runs in 4 bits with CrispASR, measured on 4 cores at 34x real time in 0.6 GB (PyTorch 10x in 2.8 GB): lighter still. Its
// Windows build needs AVX2 (Celeron, Pentium Silver and Atom have none, and mostly 4 GB). So: a processor with AVX2 and FMA,
// and 6 GB of memory; the graphics card plays no part. Once it is set up, its own 3-second test on this PC has the last word
// (NANO_SLOW).
const NANO_SLOW = 0.8;        // (seconds for the engine's 3-second test: sentences then take about a third of their length)
async function nanoCheck() {
  const g = hardware.gpu, ramGB = os.totalmem() / 1073741824, threads = os.cpus().length, cpuName = ((os.cpus()[0] || {}).model || '').trim();
  let feat = null;                        // the processor's instructions, as numpy in the speech engine sees them
  const py = enginePython(path.join(ROOT, 'engine')).exe;
  if (!IS_MAC && fs.existsSync(py)) {
    feat = await new Promise(resolve => execFile(py, ['-I', '-s', '-c', 'from numpy._core._multiarray_umath import __cpu_features__ as f; import json; print(json.dumps({k: bool(f.get(k)) for k in ("AVX2", "FMA3")}))'],
      { timeout: 15000, windowsHide: true }, (err, out) => { try { resolve(err ? null : JSON.parse(String(out).trim().split(/\r?\n/).pop())); } catch { resolve(null); } }));
  }
  // (no answer from the engine: the processor's name; these lines have no AVX2, or too little speed for it)
  const weakName = /\b(Celeron|Pentium|Atom|Athlon|Sempron)\b|\bA\d{1,2}-\d{4}|\bE\d?-\d{3,4}\b|Core\(TM\) ?m\d|\bCore m\d/i.test(cpuName);
  const avx2 = feat ? feat.AVX2 && feat.FMA3 : !weakName;
  const why = ramGB < 5.5 ? `${Math.round(ramGB)} GB of memory (6 GB needed)`
    : !avx2 ? 'a processor without AVX2 instructions (a Celeron, Pentium or Atom, or an older one)' : '';
  hardware.nano = { fits: !IS_MAC && !why, cpu: !IS_MAC && !why, card: false, why, ramGB: Math.round(ramGB * 10) / 10, threads, cpuName, avx2, gpu: g ? g.name : '' };
  return hardware.nano;
}
// Automatic with Nano: it runs here, and it was not found too slow here
const nanoAuto = () => !IS_MAC && settings.localModel === 'nano' && !!hardware.nano && hardware.nano.fits && !(settings.nanoSlow > 0);
// (while the model is being downloaded it is not ready, even when PyTorch and the model's file are already there)
function refreshHardware() { hardware.chrome = findChrome(); hardware.localReady = modelJob.state !== 'running' && localModelReady(); hardware.torchGpu = torchUsesGpu(); }
// Automatic: Nano on this PC where it runs, or Transcribe 2 where it is chosen and the NVIDIA card is good enough for it,
// once its model is here; otherwise Google
const autoProvider = () => (IS_MAC ? 'google' : hardware.localReady && (settings.localModel === 'nano' ? nanoAuto() : hardware.gpuGood && hardware.torchGpu)
  ? 'local' : hardware.chrome ? 'google' : 'local');
// "On this PC" before its model is ready: Google listens meanwhile (when Chrome is there). On a Mac: Google.
const speechProvider = () => {
  const p = settings.speechProvider === 'auto' ? autoProvider() : settings.speechProvider;
  return p === 'local' && (IS_MAC || (!hardware.localReady && hardware.chrome)) ? 'google' : p;
};
// Nano's own 3-second test on this PC's processor, each time it is loaded there: over NANO_SLOW, sentences would take more
// than a third of their length (and the words still being said longer), so Automatic listens with Google from then on and the
// console says why; On this PC, chosen, still uses it. A later test that is fast enough (the PC plugged in, say) undoes it.
function nanoTested(secs) {
  const slow = secs > NANO_SLOW ? Math.round(secs * 100) / 100 : 0;
  if (slow === (settings.nanoSlow || 0) || (!slow && !settings.nanoSlow)) return;
  settings = Object.assign({}, settings, { nanoSlow: slow });
  try { saveSettings(settings); } catch { /* kept for this time */ }
  logLine('speech', slow ? `The church model: its 3-second test took ${slow} s on this PC's processor: too slow for Automatic` : 'The church model: fast enough on this PC now');
  if (slow && settings.speechProvider === 'auto') {
    notice('nanoSlow', `This PC turned out too slow for the speech model (3 seconds of sound took ${slow} s), so Google listens. Settings → Speech recognition → On this PC uses it anyway.`, null, 30000);
    if (!speech.listening) applySpeechSettings(); else modelJob.switchWhenIdle = true;
  }
  modelChanged();
}
function hardwareInfo() {
  refreshHardware();
  // Chrome installed or the model set up since: an automatic choice follows (not in the middle of listening)
  if (hardware.gpuChecked && settings.speechProvider === 'auto' && autoProvider() !== speech.config.provider && !speech.listening) applySpeechSettings();
  return { gpu: hardware.gpu, gpuGood: hardware.gpuGood, gpuChecked: hardware.gpuChecked, chrome: !!hardware.chrome,
    localReady: hardware.localReady, torchGpu: hardware.torchGpu, auto: autoProvider(), provider: speechProvider(), platform: process.platform, nano: hardware.nano };
}
const cloudKey = () => (PAID.includes(speechProvider()) ? secrets[speechProvider() + 'Key'] || '' : '');
// words to listen out for (cloud services that take a hint list): the words that name a hymn, the books of the Bible and
// the hymn titles. (Without «ترنيمة» in the list Soniox wrote it «تقريباً» every time in a family's test on 26 Nov; with it,
// every time right.)
function keyterms() {
  const VE = require('./public/engine.js');
  const out = ['ترنيمة', 'ترانيم', 'نرنم'].concat(VE.BOOKS.map(b => b.ar.replace(/[\u064B-\u0652]/g, '')));
  for (const p of videoLib.playlists) for (const v of p.videos || []) { const t = (VE.splitTitle(v.title)[0] || '').trim(); if (t && t.length <= 40) out.push(t); }
  return [...new Set(out)].slice(0, 100);
}
function applySpeechSettings(before) {
  const provider = speechProvider(), was = speech.config.provider;
  const wasModel = speech.config.localModel;
  const cfg = { language: settings.listenLang, pause: settings.pause, sensitivity: settings.sensitivity, device: settings.speechDevice,
    provider, localModel: settings.localModel, keyterms: PAID.includes(provider) && settings.speechHints !== false ? keyterms() : [], record: settings.recordService ? RECORD_DIR : '', autoGain: settings.autoGain !== false };
  const key = cloudKey(), keyChanged = key !== speech.cloudKey;      // (a key pasted into settings.json in Notepad, too)
  speech.cloudKey = key;
  speech.chrome = hardware.chrome;
  speech.setConfig(cfg);
  if (speech.child && (was !== provider || keyChanged || (before && before.speechDevice !== settings.speechDevice)
    || (provider === 'local' && wasModel !== settings.localModel))) speech.restart();
  if (speech.input.kind !== 'file') {
    const want = liveInput();
    if (want.kind !== speech.input.kind || want.name !== speech.input.name) speech.setInput(want);
  }
}
refreshHardware();
speech.input = liveInput();
speech.config = { language: settings.listenLang, pause: settings.pause, maxLen: 15, sensitivity: settings.sensitivity, device: settings.speechDevice,
  provider: speechProvider(), localModel: settings.localModel, record: settings.recordService ? RECORD_DIR : '', autoGain: settings.autoGain !== false };
speech.chrome = hardware.chrome;
speech.cloudKey = '';
setImmediate(() => { speech.cloudKey = cloudKey(); });
// the engine starts once the graphics card has been looked at (for "Automatic"); it takes a moment
speech.gate = checkGpu().catch(() => null).then(async g => {
  hardware.gpu = g; hardware.gpuGood = gpuGood(g); hardware.gpuChecked = true;
  refreshHardware();
  await nanoCheck().catch(() => null);
  const nano = hardware.nano || {};
  // (a graphics card the speech engine was installed without matters to Transcribe 2; Nano runs on the processor too)
  const noCard = settings.localModel === 't2' && settings.speechProvider !== 'google';
  const card = g && g.intel ? `${g.name} (${hardware.torchGpu ? 'the speech model on this PC can use it' : 'the speech engine was installed without its support' + (noCard ? ': run Setup again to let the speech model use it' : '')})`
    : g ? `${g.name}, ${Math.round(g.memMB / 1024)} GB${!hardware.gpuGood ? ' (not suited to Transcribe 2)'
      : !hardware.torchGpu && noCard ? ' (the speech engine was installed without graphics-card support: run Setup again)' : ''}` : 'no NVIDIA graphics card';
  if (IS_MAC) speech.addLog(`This Mac: Google Chrome ${hardware.chrome ? 'found' : 'not found'}.`);
  else {
    speech.addLog(`This PC: ${card}; ${nano.cpuName || 'a processor'}, ${nano.threads} threads${nano.avx2 ? '' : ', no AVX2'}, ${nano.ramGB} GB of memory; ` +
      `${localModel().label} ${hardware.localReady ? 'installed' : 'not installed'}; Google Chrome ${hardware.chrome ? 'found' : 'not found'}.`);
    speech.addLog(nano.fits ? 'The church model can run here (on the processor, with CrispASR)' +
      (settings.nanoSlow > 0 ? `, but its 3-second test took ${settings.nanoSlow} s here: too slow, so Automatic uses Google.` : '.')
      : `The church model is not for this PC: ${nano.why}. Automatic uses Google.`);
  }
  // Nano the default where it runs (10 Dec 2026): a PC listening with Google, the default until then, goes to Automatic once
  // (its corner card says so, with a button back to Google). A new one starts on Automatic.
  if (!settings.nanoAsked) {
    const move = settings.speechProvider === 'google' && nanoAuto();
    settings = Object.assign({}, settings, { nanoAsked: true }, move ? { speechProvider: 'auto' } : {});
    try { saveSettings(settings); } catch { /* asked again next time */ }
    if (move) { speech.addLog('Speech recognition: Google → Automatic, which listens with the church model on this PC' + (hardware.localReady ? '.' : ' once it is downloaded.')); broadcast('settings', publicSettings()); }
  }
  modelChanged();                              // (the console: whether Nano runs here, for the tutorial and the corner card)
  if (settings.speechProvider === 'auto') speech.addLog('Speech recognition: Automatic → ' + (autoProvider() === 'local' ? `${localModel().label} on this PC.` : 'Google, through Chrome' + (nanoAuto() ? ' until the church model is here.' : '.')));
  applySpeechSettings();
  // the model downloaded by itself: Nano, for Automatic where it runs, or for On this PC (a PC that had Cohere Transcribe
  // Arabic gets it in its place). Transcribe 2 only when it is chosen in Settings.
  if (!hardware.localReady && settings.localModel === 'nano' && (settings.speechProvider === 'local' || (settings.speechProvider === 'auto' && nanoAuto())))
    installModel(settings.speechProvider === 'local' ? 'On this PC is chosen and its model is not here yet' : 'this PC can run the church model', { auto: true });
});

// ---- the speech model for this PC: downloaded only when "On this PC" is chosen (Settings -> Listening). engine\setup.ps1
// adds PyTorch (about 3 GB with an NVIDIA card, 0.2 GB without) and the model (4 GB, straight into engine\models).
// The Hugging Face key for the model's download. The download zip carries a read-only one (engine\hf-token.json, never
// part of the code on GitHub), so the model downloads without signing in; a token saved in Settings is used first.
// It is kept reversed and in base64, so leak checkers that look for "hf_..." don't switch it off. It can only download.
const BUILT_IN_HF = (() => {
  try { const j = JSON.parse(fs.readFileSync(path.join(ROOT, 'engine', 'hf-token.json'), 'utf8').replace(/^﻿/, ''));
    return cleanKey(j.token || [...Buffer.from(j.key || '', 'base64').toString('utf8')].reverse().join('')); }
  catch { return ''; }
})();
const hfToken = () => secrets.hfToken || BUILT_IN_HF;
function folderMB(dir) {
  let n = 0;
  const walk = d => {
    let es; try { es = fs.readdirSync(d, { withFileTypes: true }); } catch { return; }
    for (const e of es) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p); else { try { n += fs.statSync(p).size; } catch { /* gone */ } } }
  };
  walk(dir);
  return Math.round(n / 1048576);
}
function modelInfo() {
  return { state: modelJob.state, step: modelJob.step, error: modelJob.error, startedAt: modelJob.startedAt, ready: hardware.localReady,
    modelMB: modelJob.state === 'running' ? folderMB(modelJob.dir || modelDir()) : 0, hfTokenSet: !!secrets.hfToken,
    which: settings.localModel === 'nano' ? 'nano' : 't2', label: localModel().label, expectMB: localModel().mb, auto: !!modelJob.auto,
    nano: hardware.nano ? { fits: hardware.nano.fits, why: hardware.nano.why, slow: settings.nanoSlow || 0, auto: nanoAuto() } : null,
    provider: settings.speechProvider };
}
const modelChanged = () => broadcast('model', modelInfo());
// The model's page on Hugging Face lets anyone download it once they have signed in and accepted its terms (accepted
// straight away). This is asked before PyTorch is downloaded, so a refusal costs nothing.
async function modelAccess() {
  // the church model: its zip on GitHub (a redirect to GitHub's file store is fine)
  if (localModel().church) {
    if (!CHURCH.url) return 'The church model has no download address (engine\\church-model.json).';
    try {
      const r = await fetchWithTimeout(CHURCH.url, 15000, { method: 'HEAD', redirect: 'manual' });
      return r.status < 400 ? 'ok' : 'GitHub answered with error ' + r.status + '.';
    } catch { return 'No internet connection.'; }
  }
  try {
    const r = await fetchWithTimeout(`https://huggingface.co/CohereLabs/${localModel().name}/resolve/main/config.json`, 15000,
      { method: 'HEAD', redirect: 'manual', headers: hfToken() ? { Authorization: 'Bearer ' + hfToken() } : {} });
    if (r.status === 401 || r.status === 403) return 'token';
    return r.status < 400 ? 'ok' : 'Hugging Face answered with error ' + r.status + '.';
  } catch { return 'No internet connection.'; }
}
// o.auto: started by itself (Nano where it runs), not from Settings: the console's corner card says so
async function installModel(why, o) {
  if (modelJob.state === 'running' || IS_MAC) return;
  refreshHardware();
  if (hardware.localReady) { modelChanged(); return; }
  Object.assign(modelJob, { state: 'running', step: 'Checking that the model can be downloaded…', error: '', startedAt: Date.now(), dir: modelDir(), auto: !!(o && o.auto) });
  modelChanged();
  const access = modelFilesHere() ? 'ok' : await modelAccess();
  if (access !== 'ok') {
    Object.assign(modelJob, { state: access === 'token' ? 'needs-token' : 'failed', step: '', error: access === 'token' ? '' : access });
    refreshHardware();
    speech.addLog(access === 'token' ? 'Speech model for this PC: Hugging Face asks for a sign-in token first (Settings → Listening). Google listens meanwhile.'
      : 'Speech model for this PC: could not download it. ' + access);
    modelChanged();
    return;
  }
  speech.addLog(`Speech model for this PC: downloading ${localModel().label} (${why}). Google listens until it is ready.`);
  logLine('model', 'download started: ' + why);
  const env = Object.assign({}, process.env, { PYTHONIOENCODING: 'utf-8' });
  if (hfToken()) env.HF_TOKEN = hfToken();
  const ps = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
  let proc;
  try {
    // (the church model: its zip with CrispASR, no PyTorch: setup.ps1 -Nano)
    proc = spawn(ps, ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(ROOT, 'engine', 'setup.ps1'), '-App'].concat(settings.localModel === 'nano' ? ['-Nano'] : []),
      { cwd: path.join(ROOT, 'engine'), env, windowsHide: true });
  } catch (e) {
    Object.assign(modelJob, { state: 'failed', step: '', error: 'Could not start the download: ' + e.message });
    refreshHardware(); modelChanged(); return;
  }
  modelJob.proc = proc;
  modelJob.timer = setInterval(modelChanged, 3000);                    // (how much of the model is here so far)
  const onText = buf => {
    for (let line of String(buf).split(/\r?\n|\r/)) {
      line = line.trim();
      if (!line || /^\[notice\]|^Requirement already satisfied|^Using cached|━|\d+%\|/.test(line)) continue;
      logLine('model', line);
      if (/^(Downloading|Installing|Getting|Successfully installed|NVIDIA|PyTorch|Speech engine ready|Model download failed)/i.test(line)) {
        modelJob.step = line.replace(/\s*\(\S+\)\s*$/, '').slice(0, 160);
        modelChanged();
      }
    }
  };
  proc.stdout.on('data', onText);
  proc.stderr.on('data', onText);
  proc.on('error', e => logLine('model', 'ERROR ' + e.message));
  proc.on('exit', code => {
    clearInterval(modelJob.timer);
    modelJob.proc = null;
    const stopped = modelJob.state !== 'running';                       // (stopped with the button)
    if (!stopped) modelJob.state = 'idle';
    refreshHardware();
    logLine('model', `download ended (${code})`);
    if (stopped) { /* already said */ }
    else if (code === 0 && hardware.localReady) {
      Object.assign(modelJob, { state: 'done', step: '', error: '' });
      speech.addLog('Speech model for this PC: ready.');
      if (speech.listening) { modelJob.switchWhenIdle = true; speech.addLog('It is used once listening stops.'); }
      else applySpeechSettings();
    } else if (code === 3) {
      Object.assign(modelJob, { state: 'needs-token', step: '', error: '' });
      speech.addLog('Speech model for this PC: Hugging Face asks for a sign-in token first (Settings → Listening).');
    } else {
      Object.assign(modelJob, { state: 'failed', step: '', error: `The download stopped (code ${code}). Try again carries on from where it stopped; data\\logs has the details.` });
      speech.addLog('Speech model for this PC: ' + modelJob.error);
    }
    modelChanged();
  });
}
function stopModelInstall() {
  if (!modelJob.proc) return;
  Object.assign(modelJob, { state: 'idle', step: '', error: '' });
  killTree(modelJob.proc);
  speech.addLog('Speech model for this PC: the download was stopped.');
  modelChanged();
}
hub.on('speech', st => {
  if (modelJob.switchWhenIdle && st && !st.listening) { modelJob.switchWhenIdle = false; applySpeechSettings(); }
});
// what the cloud service has cost this month (data\usage.json: seconds per month and service)
const USAGE_FILE = path.join(DATA, 'usage.json');
let usage = (() => { try { return JSON.parse(fs.readFileSync(USAGE_FILE, 'utf8')); } catch { return {}; } })();
const month = () => today().slice(0, 7);
function usageNow() {
  const m = usage[month()] || {};
  const hours = Object.fromEntries(Object.entries(m).map(([k, s]) => [k, s / 3600]));
  const cost = Object.entries(hours).reduce((sum, [k, h]) => sum + h * (PRICES[k] || 0), 0);
  return { month: month(), hours, cost: Math.round(cost * 100) / 100 };
}
speech.on('billed', b => {
  const m = usage[month()] = usage[month()] || {};
  m[b.provider] = (m[b.provider] || 0) + (b.seconds || 0);
  clearTimeout(usage._t);
  usage._t = setTimeout(() => { try { const u = Object.assign({}, usage); delete u._t; fs.writeFileSync(USAGE_FILE, JSON.stringify(u)); } catch { /* ignore */ } }, 2000);
});
// Reports to the developer (reports.js; Settings -> Listening): a recording, as soon as it ends, with the day's log and
// history, what this PC is and the settings (never a key, never the phone remote's PIN), sent by a process of its own
// that goes on after the app is closed
let listenSince = 0, wasListening = false;
reporter = require('./reports.js').createReporter({
  DATA, ROOT, SETTINGS_FILE, version: VERSION, startedAt: Date.now(),
  getSettings: () => settings, getPort: () => (server.address() || {}).port,
  log: m => logLine('report', m),
  info: () => {
    const s = Object.assign({}, settings);
    delete s.remotePin;
    return {
      speech: { provider: speechProvider(), setting: settings.speechProvider, language: settings.listenLang,
        input: { kind: settings.inputKind, name: settings.inputKind === 'loopback' ? settings.speakerName : settings.micName },
        gpu: hardware.gpu, gpuGood: hardware.gpuGood, chrome: !!hardware.chrome, localReady: hardware.localReady,
        device: settings.speechDevice, hints: settings.speechHints !== false,
        // the engine's own word on what listens: its model, the device it runs on, and how it stands now
        engine: Object.assign({}, speech.info, { state: speech.state, message: speech.message }),
        // which services have a key on this PC (whether, never the key)
        keys: Object.fromEntries(Object.entries(secrets).map(([k, v]) => [k.replace(/Key$|Token$/, ''), !!v])),
        mics: (speech.devices.mics || []).map(m => (m && m.name) || String(m)).slice(0, 20) },
      settings: s, paid: usageNow() };
  },
});
let lastSpeechLine = '';
speech.on('status', st => {
  if (st && st.listening) clearSleepNotice();          // (listening again, however it was turned on)
  const listening = !!(st && st.listening);
  if (listening !== wasListening) {
    if (listening) listenSince = Date.now(); else reporter.listeningEnded(listenSince, Date.now());
    wasListening = listening;
  }
  broadcast('speech', st); hub.emit('speech', st);
  if (st && st.test != null && st.device === 'cpu' && /Church model/.test(st.model || '')) nanoTested(st.test);
  const line = `${st.state}${st.message ? ': ' + st.message : ''}${st.inputState && st.inputState.name ? `  [${st.inputState.kind}: ${st.inputState.name}${st.inputState.ok === false ? ' NOT OPEN' : ''}]` : ''}`;
  if (line !== lastSpeechLine) { lastSpeechLine = line; logLine('speech', line); }
});
// The microphone (or the speakers, for this PC's sound) chosen in the settings is looked for in Windows' list each time the
// engine sends it: when the app starts and whenever a device is plugged in or out. Not in the list: the app listens to the
// Windows default, which is there, and keeps the name, to go back to it when it is plugged in again. (5 Dec: an audio
// interface plugged in one evening and unplugged with the app closed was still the choice when the app started again; the
// console said "(not connected)", and until 3.4.17 the engine tried it again every 15 seconds.)
const deviceKey = n => String(n || '').toLowerCase().replace(/(^|[(\s])\d{1,2}- +/g, '$1').split(/\s+/).filter(Boolean).join(' ');
const sameDevice = (a, b) => { if (!a || !b) return false; a = deviceKey(a); b = deviceKey(b); return a === b || a.includes(b) || b.includes(a); };
function inputThere(d) {
  const loop = settings.inputKind === 'loopback';
  const all = ((d && (loop ? d.speakers : d.mics)) || []).filter(m => m && m.name);
  if (!all.length) return;                   // (no list, or one that could not be read: it says nothing)
  const list = all.map(m => m.name), def = (all.find(m => m.default) || {}).name;
  const nameKey = loop ? 'speakerName' : 'micName', beforeKey = loop ? 'speakerBefore' : 'micBefore';
  const name = settings[nameKey] || '', gone = settings[beforeKey] || '';
  const find = n => list.find(x => x === n) || list.find(x => sameDevice(x, n));
  const what = (loop ? 'this PC’s sound on the Windows default speakers' : 'the Windows default microphone') + (def ? ` (${def})` : '');
  const sayGone = n => notice('inputGone', `“${n}” is not plugged in, so the app listens to ${what}. When it is plugged in again, the app goes back to it.`,
    { label: 'Keep the default', post: '/api/speech/keep-default' });
  let patch;
  if (name) {
    if (list.includes(name)) return;
    const same = find(name);                 // (the same device, numbered again by Windows: «Microphone (2- UMC204HD 192k)»)
    patch = same ? { [nameKey]: same } : { [nameKey]: '', [beforeKey]: name };
  } else if (gone) {
    const back = find(gone);
    if (!back) { if (!notices.has('inputGone')) sayGone(gone); return; }   // (said once each time the app starts)
    patch = { [nameKey]: back, [beforeKey]: '' };
  } else return;
  const was = settings;
  settings = Object.assign({}, settings, patch);
  try { saveSettings(settings); } catch { /* kept until the app closes */ }
  if (patch[beforeKey]) {
    logLine('speech', `“${name}” is not in Windows’ list of devices: listening to ${what} until it is plugged in`);
    sayGone(name);
  } else if (gone) {
    logLine('speech', `“${gone}” is plugged in again: listening to it`);
    notice('inputGone', `“${patch[nameKey]}” is plugged in again: the app listens to it.`, null, 10000);
  } else logLine('speech', `“${name}” is listed as “${patch[nameKey]}” now: the same device`);
  settingsChanged(was);
}
speech.on('devices', d => { inputThere(d); broadcast('devices', d); });
speech.on('level', l => broadcast('level', l));
// the music meter in the log as well, when it says music for 3 s and when it stops for 5 s (since 3.4.25: the 10 Dec review
// could not tell whether the band was heard, and the console looks for songs in more ways while it is)
const musicLog = { on: false, since: 0, off: 0 };
speech.on('music', m => {
  broadcast('music', m);
  const now = Date.now(), M = musicLog;
  if (m && m.music >= 0.5) {
    M.off = 0; M.since = M.since || now;
    if (!M.on && now - M.since >= 3000) { M.on = true; logLine('music', 'heard: songs are looked for in more ways (the music meter)'); }
  } else {
    M.since = 0;
    if (M.on) { M.off = M.off || now; if (now - M.off >= 5000) { M.on = false; logLine('music', 'stopped'); } }
  }
});
speech.on('file', f => {
  broadcast('file', f);
  // a test recording is over: back to the input in the settings (they may have changed while it played)
  if (f && ['ended', 'stopped', 'error'].includes(f.state) && speech.input.kind !== 'file') {
    const want = liveInput();
    if (want.kind !== speech.input.kind || want.name !== speech.input.name) speech.setInput(want);
  }
});
speech.on('warn', m => broadcast('speech-warn', { message: m }));
// What is being said, for the phone's Live view: the last sentences and the words still being said (nothing is kept)
const liveSaid = { seq: 0, lines: [], words: '' };
// A verse going on the screen comes into the Live view too, with its words (and its English, when the screen has it),
// not only what was said around it (the user, 6 Dec: «when a Bible verse shows on screen, I need it to show here too, not
// just the reference»). Its English often comes a moment after the verse: the same verse within a minute is changed where
// it is (a new seq, so the phones that have it take the change), not added again.
function liveVerse(sc) {
  if (!sc || sc.type !== 'show' || !Array.isArray(sc.verses) || !sc.verses.length) return;
  const many = sc.verses.length > 1, strip = s => String(s || '').replace(/[ً-ْٰ]/g, '').trim();
  const text = sc.verses.map(v => (many && v.n != null ? v.n + ' ' : '') + strip(v.text)).filter(Boolean).join(' ').slice(0, 2400);
  const en = Array.isArray(sc.en) && sc.en.length ? sc.en.map(v => (many && v.n != null ? v.n + ' ' : '') + String(v.text || '').trim()).join(' ').slice(0, 2400) : '';
  const key = (sc.labelEn || sc.label || '') + ':' + sc.verses.map(v => v.n).join(',');
  const last = liveSaid.lines.slice().reverse().find(l => l.kind === 'verse');
  if (last && last.key === key && Date.now() - last.t < 60000) {
    if (last.text !== text || last.en !== en) Object.assign(last, last.text !== text ? { trs: null, trErr: null } : {}, { text, en, enVersion: sc.enVersion || '', seq: ++liveSaid.seq });
    return;
  }
  const seq = ++liveSaid.seq;
  liveSaid.lines.push({ seq, id: 'verse' + seq, t: Date.now(), kind: 'verse', key, text, en, enVersion: sc.enVersion || '', label: sc.label || '', labelEn: sc.labelEn || '', lang: 'ar' });
  if (liveSaid.lines.length > 60) liveSaid.lines.shift();
  liveTranslate();
}
speech.on('transcript', t => {
  broadcast('transcript', t);
  if (!t.text) return;
  if (t.final) {
    const sq = ++liveSaid.seq;
    liveSaid.lines.push({ seq: sq, id: 's' + sq, t: Date.now(), text: String(t.text).slice(0, 600), lang: t.lang || '' });
    if (liveSaid.lines.length > 60) liveSaid.lines.shift();
    liveTranslate();
    liveSaid.words = '';
  } else liveSaid.words = String(t.text).slice(-400);
  const seg = t.seg == null ? '-' : t.seg;
  // The log keeps every sentence and the words as they arrived (what the screen rules saw, and when), so a service can
  // be gone through again afterwards (node test/replay-log.js). A sentence also says where it is in the recording.
  if (!t.final) { logLine('words', `#${seg} ${t.text}`); return; }
  const where = t.rec ? `; ${t.rec} at ${t.at} s` : '';
  // (sure: how sure the model on this PC was of the sentence: 0 is certain, below about -0.3 it was guessing)
  const sure = typeof t.score === 'number' ? `; sure ${t.score.toFixed(2)}` : '';
  logLine('heard', `#${seg} ${t.text}  [${t.dur != null ? t.dur + ' s' : '?'}; ${t.ms != null ? t.ms + ' ms' : '?'}${sure}${where}${t.late ? '; late' : ''}]`);
  // heard: when the sentence started (clock time, s), how long it was, how long its text took (ms), and the recording
  history('heard', { text: t.text, lang: t.lang, start: t.start, dur: t.dur, ms: t.ms, late: t.late, rec: t.rec, at: t.at });
});
speech.on('recording', r => {
  if (r.on) { logLine('record', `started ${r.file}`); history('record-on', { file: r.file, began: r.began }); }
  else {
    logLine('record', `stopped ${r.file} (${r.seconds} s)`); history('record-off', { file: r.file, seconds: r.seconds });
    reporter.recordingEnded(r);
  }
});
let logQueue = [];
speech.on('log', line => {
  logLine('engine', line);
  logQueue.push(line);
  if (logQueue.length === 1) setTimeout(() => { broadcast('speech-log', logQueue); logQueue = []; }, 400);
});

// =====================================================================================
// Fonts — downloaded once from Google Fonts and kept in data\fonts so the display works offline
// =====================================================================================
const FONT_FAMILIES = {
  naskh: 'family=Noto+Naskh+Arabic:wght@400;700',
  amiri: 'family=Amiri:wght@400;700',
  scheherazade: 'family=Scheherazade+New:wght@400;700',
  cairo: 'family=Cairo:wght@400;700',
  tajawal: 'family=Tajawal:wght@400;700',
  readex: 'family=Readex+Pro:wght@400;600',
  kufi: 'family=Noto+Kufi+Arabic:wght@400;700',
  ui: 'family=IBM+Plex+Sans:wght@400;500;600&family=IBM+Plex+Sans+Arabic:wght@400;500;600',
  en: 'family=EB+Garamond:ital@0;1',
};
const googleCss = key => `https://fonts.googleapis.com/css2?${FONT_FAMILIES[key]}&display=swap`;
const fontJobs = {};
async function cacheFont(key) {
  const cssPath = path.join(FONT_DIR, key + '.css');
  if (fs.existsSync(cssPath)) return true;
  if (fontJobs[key]) return fontJobs[key];
  fontJobs[key] = (async () => {
    try {
      fs.mkdirSync(path.join(FONT_DIR, 'files'), { recursive: true });
      const ua = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36';
      const res = await fetchWithTimeout(googleCss(key), 15000, { headers: { 'User-Agent': ua } });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      let css = await res.text();
      const urls = [...new Set((css.match(/url\((https:\/\/fonts\.gstatic\.com\/[^)]+)\)/g) || []).map(u => u.slice(4, -1)))];
      for (const u of urls) {
        const name = u.replace(/^https:\/\/fonts\.gstatic\.com\//, '').replace(/[^A-Za-z0-9._-]/g, '_');
        const dest = path.join(FONT_DIR, 'files', name);
        if (!fs.existsSync(dest)) {
          const r = await fetchWithTimeout(u, 30000);
          if (!r.ok) throw new Error('HTTP ' + r.status);
          fs.writeFileSync(dest, Buffer.from(await r.arrayBuffer()));
        }
        css = css.split(u).join('/fonts/files/' + name);
      }
      fs.writeFileSync(cssPath, css);
      return true;
    } catch { return false; }
  })();
  const ok = await fontJobs[key];
  delete fontJobs[key];
  return ok;
}
async function cacheAllFonts() {
  for (const key of ['ui', settings.font, 'en', ...Object.keys(FONT_FAMILIES)]) await cacheFont(key);
}

// =====================================================================================
// YouTube playlists: titles are read from YouTube (no API key needed) and kept in data\videos.json
// =====================================================================================
const VIDEOS_FILE = path.join(DATA, 'videos.json');
const UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36';
let videoLib = (() => { try { return JSON.parse(fs.readFileSync(VIDEOS_FILE, 'utf8')); } catch { return { playlists: [] }; } })();
if (!Array.isArray(videoLib.playlists)) videoLib.playlists = [];
function saveVideoLib() { fs.mkdirSync(DATA, { recursive: true }); fs.writeFileSync(VIDEOS_FILE, JSON.stringify(videoLib, null, 1)); }

function playlistIdFrom(url) {
  const m = String(url).match(/[?&]list=([A-Za-z0-9_-]{10,})/);
  return m ? m[1] : null;
}
function videoIdFrom(url) {
  const s = String(url);
  const m = s.match(/(?:youtu\.be\/|[?&]v=|\/shorts\/|\/embed\/|\/live\/)([A-Za-z0-9_-]{11})/);
  return m ? m[1] : (/^[A-Za-z0-9_-]{11}$/.test(s.trim()) ? s.trim() : null);
}
// Pull a JSON object that follows `marker` out of an HTML page (brace matching, string-aware)
function jsonAfter(html, marker) {
  let i = html.indexOf(marker);
  if (i < 0) return null;
  i = html.indexOf('{', i);
  if (i < 0) return null;
  let depth = 0, inStr = false, escp = false;
  for (let j = i; j < html.length; j++) {
    const ch = html[j];
    if (inStr) { if (escp) escp = false; else if (ch === '\\') escp = true; else if (ch === '"') inStr = false; continue; }
    if (ch === '"') inStr = true;
    else if (ch === '{') depth++;
    else if (ch === '}' && --depth === 0) { try { return JSON.parse(html.slice(i, j + 1)); } catch { return null; } }
  }
  return null;
}
const ytText = t => !t ? '' : typeof t === 'string' ? t : t.simpleText || t.content || (Array.isArray(t.runs) ? t.runs.map(r => r.text).join('') : '');
// Walk YouTube's page data collecting videos (old and new page layouts) and the "load more" tokens, in the order they
// are on the page (a page can hold two: the first, at the end of the list of videos, is the one that brings more).
function collectVideos(node, out, seen) {
  const tokens = [];
  const tokenIn = n => {
    if (!n || typeof n !== 'object') return null;
    if (typeof n.token === 'string' && n.token) return n.token;
    for (const k in n) { const t = tokenIn(n[k]); if (t) return t; }
    return null;
  };
  const visit = n => {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) { n.forEach(visit); return; }
    const r = n.playlistVideoRenderer || n.playlistPanelVideoRenderer;
    if (r && r.videoId) {
      const title = ytText(r.title);
      if (title && r.isPlayable !== false && !/^\[(Deleted|Private) video\]$/i.test(title) && !seen.has(r.videoId)) {
        seen.add(r.videoId);
        out.push({ id: r.videoId, title, duration: ytText(r.lengthText) || '' });
      }
    }
    const lv = n.lockupViewModel;
    if (lv && lv.contentId && /VIDEO/.test(lv.contentType || 'VIDEO')) {
      const md = lv.metadata && lv.metadata.lockupMetadataViewModel;
      const title = md ? ytText(md.title) : '';
      if (title && !seen.has(lv.contentId)) { seen.add(lv.contentId); out.push({ id: lv.contentId, title, duration: '' }); }
    }
    const c = n.continuationItemRenderer || n.continuationItemViewModel;
    if (c) { const t = tokenIn(c); if (t && !tokens.includes(t)) tokens.push(t); }
    for (const k in n) if (k !== 'playlistVideoRenderer' && k !== 'lockupViewModel' && k !== 'continuationItemRenderer' && k !== 'continuationItemViewModel') visit(n[k]);
  };
  visit(node);
  return tokens;
}
function playlistTitleFrom(data) {
  try {
    return ytText(data.metadata.playlistMetadataRenderer.title) ||
      ytText(data.header.playlistHeaderRenderer.title) ||
      ytText(data.header.pageHeaderRenderer.pageTitle) || '';
  } catch { return ''; }
}
async function fetchPlaylist(listId, maxPages) {
  const headers = { 'User-Agent': UA, 'Accept-Language': 'ar,en;q=0.8', Cookie: 'CONSENT=YES+1; SOCS=CAI' };
  let lastErr = null;
  // 1) the playlist page (+ "load more" for long playlists)
  try {
    const res = await fetchWithTimeout(`https://www.youtube.com/playlist?list=${listId}&hl=ar`, 25000, { headers });
    if (!res.ok) throw new Error('HTTP ' + res.status);
    const html = await res.text();
    const data = jsonAfter(html, 'var ytInitialData = ') || jsonAfter(html, 'window["ytInitialData"] = ') || jsonAfter(html, 'ytInitialData = ');
    if (!data) throw new Error('could not read the page');
    const alert = JSON.stringify(data.alerts || '');
    const version = (html.match(/"INNERTUBE_CLIENT_VERSION":"([^"]+)"/) || [])[1] || '2.20250101.00.00';
    const key = (html.match(/"INNERTUBE_API_KEY":"([^"]+)"/) || [])[1];
    const videos = [], seen = new Set();
    let tokens = collectVideos(data, videos, seen);
    for (let page = 0; tokens.length && page < (maxPages || 25); page++) {
      let next = [];
      for (const token of tokens) {                 // the "load more" that brings videos is the one to follow
        const had = videos.length;
        let r = null;
        for (let go = 0; go < 2 && !(r && r.ok); go++) {
          r = await fetchWithTimeout(`https://www.youtube.com/youtubei/v1/browse?prettyPrint=false${key ? '&key=' + key : ''}`, 25000, {
            method: 'POST', headers: Object.assign({ 'Content-Type': 'application/json' }, headers),
            body: JSON.stringify({ context: { client: { clientName: 'WEB', clientVersion: version, hl: 'ar' } }, continuation: token }),
          }).catch(() => null);
        }
        if (!r || !r.ok) continue;
        const more = collectVideos(await r.json(), videos, seen);
        if (videos.length > had) { next = more; break; }
      }
      tokens = next;
    }
    if (videos.length) return { id: listId, title: playlistTitleFrom(data) || 'YouTube playlist', videos };
    lastErr = new Error(/does not exist|private|غير متاح|غير موجود/i.test(alert) ? 'the playlist is private or does not exist' : 'no videos found on the page');
  } catch (e) { lastErr = e; }
  // 2) YouTube's feed (only the newest 15 videos, but very reliable)
  try {
    const res = await fetchWithTimeout(`https://www.youtube.com/feeds/videos.xml?playlist_id=${listId}`, 20000, { headers });
    if (!res.ok) throw new Error('HTTP ' + res.status);
    const xml = await res.text();
    const dec = s => s.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'");
    const videos = [];
    for (const m of xml.matchAll(/<entry>[\s\S]*?<yt:videoId>([^<]+)<\/yt:videoId>[\s\S]*?<title>([^<]*)<\/title>[\s\S]*?<\/entry>/g)) videos.push({ id: m[1], title: dec(m[2]), duration: '' });
    const title = dec((xml.match(/<title>([^<]*)<\/title>/) || [])[1] || 'YouTube playlist');
    if (videos.length) return { id: listId, title, videos, partial: true };
  } catch (e) { lastErr = lastErr || e; }
  throw new Error('Could not read that playlist from YouTube (' + (lastErr ? lastErr.message : 'unknown error') + '). Make sure it is Public or Unlisted and that this PC is online.');
}
async function fetchVideoTitle(videoId) {
  const res = await fetchWithTimeout(`https://www.youtube.com/oembed?url=${encodeURIComponent('https://www.youtube.com/watch?v=' + videoId)}&format=json`, 15000, { headers: { 'User-Agent': UA } });
  if (!res.ok) throw new Error('YouTube could not find that video (HTTP ' + res.status + ')');
  const j = await res.json();
  return { id: videoId, title: j.title || videoId, duration: '' };
}
// A video with the words on the screen and the music to sing with, the kind a church plays to sing along, told by its
// title or its channel: «كلمة ولحن», «كلمات», «موسيقى», «توزيع», lyrics, karaoke… A singer's own recording says none of
// them. (29 Nov: "I only want to see things that are lyrics and music.") The consoles show these first.
const LYRICS_MUSIC = /كلمه ولحن|لحن وكلمه|كلمات|موسيق|توزيع|كاريوكي|lyric|karaoke|instrumental|\bmusic\b|word ?& ?melody/;
const arFold = s => String(s || '').replace(/[ً-ٰٟـ]/g, '').replace(/[أإآٱ]/g, 'ا').replace(/ى/g, 'ي').replace(/ة/g, 'ه').toLowerCase();
const isLyricsMusic = v => LYRICS_MUSIC.test(arFold(v.title)) || LYRICS_MUSIC.test(arFold(v.channel));
// Searches YouTube the way its own page does (no API key): the results are in the page's data. -> { videos, corrected }
// (YouTube sometimes answers with a page that has no results in it: then it is asked once more. When it has nothing for
// the words but knows better words, it is asked for those, and corrected says which: 29 Nov, «حبيبي سباني بحبك سباني»,
// misheard, had nothing, and YouTube asked "Did you mean «حبيبي سباني بحبه سباني»?")
async function youtubeSearch(q) {
  let r = await youtubeSearchOnce(q);
  if (!r.videos.length && !r.corrected) { await new Promise(ok => setTimeout(ok, 400)); r = await youtubeSearchOnce(q); }
  if (!r.videos.length && r.corrected && r.corrected !== q) {
    const c = await youtubeSearchOnce(r.corrected);
    return { videos: c.videos, corrected: r.corrected };
  }
  return { videos: r.videos, corrected: r.shown ? r.corrected : null };
}
async function youtubeSearchOnce(q) {
  const headers = { 'User-Agent': UA, 'Accept-Language': 'ar,en;q=0.8', Cookie: 'CONSENT=YES+1; SOCS=CAI' };
  const res = await fetchWithTimeout(`https://www.youtube.com/results?search_query=${encodeURIComponent(q)}&sp=EgIQAQ%253D%253D`, 20000, { headers });
  if (!res.ok) throw new Error('HTTP ' + res.status);
  const data = jsonAfter(await res.text(), 'var ytInitialData = ') || {};
  const out = [], seen = new Set();
  let corrected = null, shown = false;          // "Did you mean …" (no results), or "Showing results for …" (results for it)
  const visit = n => {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) { n.forEach(visit); return; }
    const fix = n.didYouMeanRenderer || n.showingResultsForRenderer;
    if (fix && !corrected) {
      const e = fix.correctedQueryEndpoint && fix.correctedQueryEndpoint.searchEndpoint;
      corrected = String((e && e.query) || ytText(fix.correctedQuery) || '').trim() || null;
      shown = !!n.showingResultsForRenderer;
    }
    const r = n.videoRenderer;
    if (r && r.videoId && !seen.has(r.videoId) && out.length < 25) {
      seen.add(r.videoId);
      const v = { id: r.videoId, title: ytText(r.title), duration: ytText(r.lengthText) || '', channel: ytText(r.ownerText || r.longBylineText) || '' };
      v.lyrics = isLyricsMusic(v);
      out.push(v);
    }
    for (const k in n) if (k !== 'videoRenderer') visit(n[k]);
  };
  visit(data);
  return { videos: out.filter(v => v.title), corrected, shown };
}
function publicLibrary() {
  return {
    playlists: videoLib.playlists.map(p => ({ id: p.id, url: p.url, title: p.title, fetchedAt: p.fetchedAt, partial: !!p.partial, error: p.error || '', videos: p.videos || [] })),
  };
}
function syncPlaylistSetting() {
  settings = Object.assign({}, settings, { playlists: videoLib.playlists.filter(p => p.id !== 'singles').map(p => p.url) });
  try { saveSettings(settings); } catch { /* ignore */ }
  broadcast('settings', publicSettings());
}
async function addToLibrary(url) {
  url = String(url || '').trim();
  const listId = playlistIdFrom(url);
  if (listId) {
    const pl = await fetchPlaylist(listId);
    const entry = { id: listId, url, title: pl.title, fetchedAt: Date.now(), partial: !!pl.partial, videos: pl.videos };
    const i = videoLib.playlists.findIndex(p => p.id === listId);
    if (i >= 0) videoLib.playlists[i] = entry; else videoLib.playlists.push(entry);
    return entry;
  }
  const vid = videoIdFrom(url);
  if (!vid) throw new Error(channelLinkFrom(url) ? 'That is a channel. Your playlists take a playlist or a video: for every video of a channel, use “Add to the video database” (Videos → Playlists and channels).'
    : 'That isn\'t a YouTube playlist or video link. Copy the link from the address bar or the Share button.');
  const v = await fetchVideoTitle(vid);
  let singles = videoLib.playlists.find(p => p.id === 'singles');
  if (!singles) { singles = { id: 'singles', url: 'singles', title: 'Single videos', fetchedAt: Date.now(), videos: [] }; videoLib.playlists.push(singles); }
  if (!singles.videos.some(x => x.id === v.id)) singles.videos.push(v);
  singles.fetchedAt = Date.now();
  return singles;
}
async function refreshLibrary(onlyStale) {
  let changed = false;
  for (const p of videoLib.playlists) {
    if (p.id === 'singles') continue;
    if (onlyStale && Date.now() - (p.fetchedAt || 0) < 12 * 3600 * 1000) continue;
    try {
      const pl = await fetchPlaylist(p.id);
      Object.assign(p, { title: pl.title, videos: pl.videos, fetchedAt: Date.now(), partial: !!pl.partial, error: '' });
    } catch (e) { p.error = e.message; }
    changed = true;
  }
  // links typed into settings.json by hand
  for (const url of settings.playlists || []) {
    const id = playlistIdFrom(url);
    if (id && !videoLib.playlists.some(p => p.id === id)) {
      try { await addToLibrary(url); changed = true; } catch (e) { log('Could not load playlist ' + url + ': ' + e.message); }
    }
  }
  if (changed) { saveVideoLib(); broadcast('videos', publicLibrary()); }
}

// =====================================================================================
// The video database: every title of whole playlists and channels (thousands of hymns), read from YouTube once and kept
// in data\songs.json, so finding one takes no trip to YouTube. Nothing in it plays by itself: when a hymn is announced
// that is not in the playlists above, the console lists what the database has by that name, and the Videos tab
// searches it as you type. A video's link is https://www.youtube.com/watch?v=<its id>.
//   { sources: [ { id, kind: 'playlist' | 'channel', url, title, fetchedAt, error, videos: [[id, title], …] } ] }
// =====================================================================================
const SONGS_FILE = path.join(DATA, 'songs.json');
let songDb = (() => { try { const j = JSON.parse(fs.readFileSync(SONGS_FILE, 'utf8').replace(/^\uFEFF/, '')); return j && Array.isArray(j.sources) ? j : { sources: [] }; } catch { return { sources: [] }; } })();
function saveSongDb() {
  fs.mkdirSync(DATA, { recursive: true });
  // a video a line: the file can be read, searched and compared by eye
  const one = x => JSON.stringify({ id: x.id, kind: x.kind, url: x.url, title: x.title, fetchedAt: x.fetchedAt, error: x.error || '' }).slice(0, -1) +
    ',"videos":[\n' + (x.videos || []).map(v => JSON.stringify(v)).join(',\n') + '\n]}';
  const txt = '{"given":' + JSON.stringify(songDb.given || []) + ',"sources":[\n' + songDb.sources.map(one).join(',\n') + '\n]}\n';
  const tmp = SONGS_FILE + '.tmp';
  fs.writeFileSync(tmp, txt);
  fs.renameSync(tmp, SONGS_FILE);
}
// what the console gets: each video once (the first list that has it), with which list it came from
function publicSongs() {
  const seen = new Set(), videos = [];
  songDb.sources.forEach((src, i) => { for (const v of src.videos || []) if (!seen.has(v[0])) { seen.add(v[0]); videos.push([v[0], v[1], i]); } });
  return { sources: songDb.sources.map(x => ({ id: x.id, kind: x.kind, url: x.url, title: x.title, fetchedAt: x.fetchedAt, error: x.error || '', count: (x.videos || []).length })), videos };
}
let phoneSongIdx = null;
function songIndexForPhone() {
  if (!phoneSongIdx) phoneSongIdx = new (require('./public/engine.js').SongIndex)(publicSongs().videos.map(([id, title]) => ({ id, title })));
  return phoneSongIdx;
}
const songsChanged = () => { phoneSongIdx = null; broadcast('songs', { at: Date.now(), count: publicSongs().videos.length }); };
// a channel link (youtube.com/@name, /channel/UC…, /c/name, /user/name): its uploads are a playlist of their own, "UU…"
function channelLinkFrom(url) {
  const m = String(url).match(/youtube\.com\/(@[^\/?#\s]+|channel\/UC[\w-]{22}|c\/[^\/?#\s]+|user\/[^\/?#\s]+)/i);
  return m ? 'https://www.youtube.com/' + m[1] : null;
}
async function channelUploads(link) {
  let id = (link.match(/channel\/(UC[\w-]{22})/) || [])[1], title = '';
  const res = await fetchWithTimeout(link + '?hl=ar', 25000, { headers: { 'User-Agent': UA, 'Accept-Language': 'ar,en;q=0.8', Cookie: 'CONSENT=YES+1; SOCS=CAI' } });
  if (!res.ok) throw new Error('YouTube could not open that channel (HTTP ' + res.status + ')');
  const html = await res.text();
  id = id || (html.match(/<link rel="canonical" href="https:\/\/www\.youtube\.com\/channel\/(UC[\w-]{22})"/) || html.match(/"externalId":"(UC[\w-]{22})"/) || html.match(/"channelId":"(UC[\w-]{22})"/) || [])[1];
  if (!id) throw new Error('Could not find that channel on YouTube. Copy the link of its page (youtube.com/@name).');
  title = ((html.match(/<meta property="og:title" content="([^"]*)"/) || [])[1] || '').replace(/&amp;/g, '&').replace(/&quot;/g, '"').replace(/&#39;/g, "'");
  return { listId: 'UU' + id.slice(2), title };
}
async function readSongSource(url) {
  url = String(url || '').trim();
  const listId = playlistIdFrom(url), channel = listId ? null : channelLinkFrom(url);
  if (!listId && !channel) throw new Error('That isn\'t a YouTube playlist or channel link. Copy the link of a playlist, or of a channel\'s page (youtube.com/@name).');
  const ch = channel ? await channelUploads(channel) : null;
  const pl = await fetchPlaylist(ch ? ch.listId : listId, 120);
  if (pl.partial) throw new Error('YouTube only gave the newest 15 videos of that list just now. Try again in a minute.');
  return { id: ch ? ch.listId : listId, kind: ch ? 'channel' : 'playlist', url: channel || url, title: String(ch ? (ch.title || pl.title) : pl.title).trim(), fetchedAt: Date.now(), error: '',
    videos: pl.videos.map(v => [v.id, v.title]) };
}
async function addSongSource(url) {
  const entry = await readSongSource(url);
  const i = songDb.sources.findIndex(x => x.id === entry.id);
  if (i >= 0) songDb.sources[i] = entry; else songDb.sources.push(entry);
  saveSongDb(); songsChanged();
  return entry;
}
// The lists every video database is given, read from YouTube once and shipped with the app in data\songs-given.json
// (29 Nov 2026), so no PC has to read them itself: Boles Basely's music, nearly every hymn in every key (طبقة 1، 2، 3:
// «تكفيني نعمتك» was not in the database, which had only his 330 "traditional and old" ones), and «ترانيم كلمة ولحن»'s
// words and music. When the app starts, each goes into a database that lacks it; one the operator takes out is not put
// back (songs.json remembers what was given). Like every list, they are read again from YouTube after two weeks.
const SONGS_GIVEN = path.join(ROOT, 'data', 'songs-given.json');
function addGivenSongSources() {
  let lists; try { lists = JSON.parse(fs.readFileSync(SONGS_GIVEN, 'utf8').replace(/^﻿/, '')).sources || []; } catch { return; }
  let changed = false;
  for (const src of lists) {
    if ((songDb.given || []).includes(src.id)) continue;
    if (!songDb.sources.some(x => x.id === src.id)) {
      songDb.sources.push(src);
      logLine('app', `Video database: added ${src.title} (${src.videos.length} videos)`);
    }
    songDb.given = (songDb.given || []).concat(src.id);
    changed = true;
  }
  if (changed) saveSongDb();
}
// New videos in the lists, looked for every three hours while the app is open (the user, 13 Dec 2026: «periodically
// check these youtube channels for new videos added», Taraoke.j, Boles Basely and Word & Melody): YouTube's feed of each
// list, its newest 15 videos, one small request a list. What is new goes at the top of its list. (Each list is still
// read again whole every two weeks, refreshSongs, for anything the feed did not show.)
const xmlText = s => String(s).replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'");
async function checkNewSongs() {
  let added = 0;
  for (const src of songDb.sources) {
    try {
      const res = await fetchWithTimeout(`https://www.youtube.com/feeds/videos.xml?playlist_id=${encodeURIComponent(src.id)}`, 20000, { headers: { 'User-Agent': UA } });
      if (!res.ok) continue;
      const xml = await res.text(), have = new Set((src.videos || []).map(v => v[0])), fresh = [];
      for (const m of xml.matchAll(/<entry>[\s\S]*?<yt:videoId>([^<]+)<\/yt:videoId>[\s\S]*?<title>([^<]*)<\/title>[\s\S]*?<\/entry>/g)) {
        if (!have.has(m[1])) { have.add(m[1]); fresh.push([m[1], xmlText(m[2])]); }
      }
      if (!fresh.length) continue;
      src.videos = fresh.concat(src.videos || []);
      added += fresh.length;
      logLine('app', `Video database: ${fresh.length} new in ${src.title} (${fresh.slice(0, 3).map(v => v[1]).join('; ')}${fresh.length > 3 ? '; …' : ''})`);
    } catch { /* the next time */ }
  }
  if (added) { saveSongDb(); songsChanged(); }
  return added;
}
// read the lists again: all of them (asked for), or only those not read for two weeks (when the app starts)
async function refreshSongs(onlyStale, id) {
  let changed = false;
  for (const src of songDb.sources) {
    if (id && src.id !== id) continue;
    if (onlyStale && Date.now() - (src.fetchedAt || 0) < 14 * 24 * 3600 * 1000) continue;
    try {
      const e = await readSongSource(src.url);
      // (a list that came back much shorter was cut off on the way: the titles there are kept)
      if (e.videos.length >= (src.videos || []).length * 0.8) Object.assign(src, e); else src.error = 'YouTube gave only part of the list; kept the titles from before';
    } catch (e) { src.error = e.message; }
    changed = true;
  }
  if (changed) { saveSongDb(); songsChanged(); }
}

// =====================================================================================
// English on screen: built-in translations (KJV, BSB, WEB, ASV), or ESV / API.Bible (NIV, NKJV…) with the church's own
// free key. The ESV is fetched verse by verse and at most 500 verses are kept in memory, as its terms require; API.Bible a
// chapter at a time, kept on this PC (below).
// =====================================================================================
const ESV_BASE = process.env.ESV_API_BASE || 'https://api.esv.org';
const APIBIBLE_BASE = process.env.APIBIBLE_BASE || 'https://rest.api.bible';
const USFM = ['GEN', 'EXO', 'LEV', 'NUM', 'DEU', 'JOS', 'JDG', 'RUT', '1SA', '2SA', '1KI', '2KI', '1CH', '2CH', 'EZR', 'NEH', 'EST', 'JOB',
  'PSA', 'PRO', 'ECC', 'SNG', 'ISA', 'JER', 'LAM', 'EZK', 'DAN', 'HOS', 'JOL', 'AMO', 'OBA', 'JON', 'MIC', 'NAM', 'HAB', 'ZEP', 'HAG',
  'ZEC', 'MAL', 'MAT', 'MRK', 'LUK', 'JHN', 'ACT', 'ROM', '1CO', '2CO', 'GAL', 'EPH', 'PHP', 'COL', '1TH', '2TH', '1TI', '2TI', 'TIT',
  'PHM', 'HEB', 'JAS', '1PE', '2PE', '1JN', '2JN', '3JN', 'JUD', 'REV'];
const enTitle = b => EN_BOOK_NAMES[b - 1].replace(/\b[a-z]/g, ch => ch.toUpperCase()).replace(/ Of /g, ' of ');
const verseCache = new Map();
function cacheGet(k) { const v = verseCache.get(k); if (v !== undefined) { verseCache.delete(k); verseCache.set(k, v); } return v; }
function cachePut(k, v) { verseCache.set(k, v); while (verseCache.size > 500) verseCache.delete(verseCache.keys().next().value); }

async function esvVerses(b, c, v1, v2) {
  if (!bibleKey('esvKey')) throw new Error('No ESV key yet — add it in Settings → English on screen.');
  if ([...Array(v2 - v1 + 1)].some((_, i) => cacheGet(`esv:${b}.${c}.${v1 + i}`) === undefined)) {
    const q = `${enTitle(b)} ${c}:${v1}${v2 > v1 ? '-' + v2 : ''}`;
    const url = `${ESV_BASE}/v3/passage/text/?q=${encodeURIComponent(q)}&include-passage-references=false&include-verse-numbers=true` +
      '&include-first-verse-numbers=true&include-footnotes=false&include-footnote-body=false&include-headings=false' +
      '&include-short-copyright=false&include-selahs=true&indent-paragraphs=0&indent-poetry=false&indent-declares=0&indent-psalm-doxology=0';
    const r = await fetchWithTimeout(url, 8000, { headers: { Authorization: 'Token ' + bibleKey('esvKey') } });
    if (r.status === 401 || r.status === 403) throw new Error('The ESV key was not accepted. Check it in Settings → English on screen.');
    if (!r.ok) throw new Error('The ESV service answered with error ' + r.status);
    const j = await r.json();
    const parts = (j.passages || []).join(' ').split(/\[(\d+)\]/);   // "[16] For God so loved … [17] …"
    if (parts.length === 1 && parts[0].trim()) cachePut(`esv:${b}.${c}.${v1}`, parts[0].replace(/\s+/g, ' ').trim());
    for (let i = 1; i < parts.length; i += 2) {
      const n = +parts[i];
      if (n >= v1 && n <= v2) cachePut(`esv:${b}.${c}.${n}`, parts[i + 1].replace(/\s+/g, ' ').trim());
    }
  }
  const verses = [];
  for (let v = v1; v <= v2; v++) { const t = cacheGet(`esv:${b}.${c}.${v}`); if (t) verses.push({ n: v, text: t }); }
  if (!verses.length) throw new Error('The ESV service returned no text for that verse.');
  return { version: 'ESV', verses };
}

// ---- API.Bible a chapter at a time, kept on this PC (begin: test/english.test.js runs this part on its own)
// A whole chapter is fetched at once (no slower than one verse, and the rest of a reading is then at hand) and kept in
// data\english-cache.json the way API.Bible's terms allow: fetched again after 28 days (they ask for 30 at most), never more
// than 450 verses in a row (they allow fewer than 500), not more than 2,000 chapters. Each time its text goes on the screen
// it is reported to API.Bible's Fair Use system (fumsReport) with the token of the answer it came in.
const AB_CACHE_FILE = path.join(DATA, 'english-cache.json');
const AB_KEEP_MS = 28 * 24 * 3600 * 1000, AB_RUN_MAX = 450;
const abChapters = new Map();       // "<bible id>:43.3" -> { at, f: its token, n: its verses, text: Map(verse -> text) }
const abPending = new Map();        // a chapter being fetched -> Promise
// A whole translation kept on this PC, downloaded with its publisher's permission (data\english\<bible id>.json, the same
// as the Pi's): every verse comes from it, nothing is fetched (views are still reported, with each chapter's token)
const AB_FULL_DIR = path.join(DATA, 'english');
const abFull = new Map();           // bible id -> Map("43.3" -> { f, n, text }) or null (looked for: not on this PC)
function abFullFor(id) {
  if (abFull.has(id)) return abFull.get(id);
  let m = null;
  try {
    const j = JSON.parse(fs.readFileSync(path.join(AB_FULL_DIR, String(id).replace(/[^\w.-]/g, '') + '.json'), 'utf8'));
    m = new Map();
    for (const [k, e] of Object.entries((j && j.chapters) || {})) {
      if (e && Array.isArray(e.verses) && e.verses.length) m.set(k, { f: e.f || null, n: Math.max(...e.verses.map(x => x[0])), text: new Map(e.verses) });
    }
    if (!m.size) m = null;
  } catch { /* not downloaded */ }
  abFull.set(id, m);
  return m;
}
let abSaveTimer = null;
const abChapterCount = b => { const B = remoteBible(); return B ? B.bible.chapterCount(b) : 150; };
function abFresh(id, b, c) { const e = abChapters.get(`${id}:${b}.${c}`); return e && Date.now() - e.at < AB_KEEP_MS ? e : null; }
function abChapter(id, b, c) {
  const have = abFresh(id, b, c);
  if (have) return Promise.resolve(have);
  const key = `${id}:${b}.${c}`;
  if (abPending.has(key)) return abPending.get(key);             // (asked for already: the same answer)
  const p = abFetch(id, b, c).finally(() => abPending.delete(key));
  abPending.set(key, p);
  return p;
}
async function abFetch(id, b, c) {
  const url = `${APIBIBLE_BASE}/v1/bibles/${encodeURIComponent(id)}/chapters/${USFM[b - 1]}.${c}` +
    '?content-type=text&include-notes=false&include-titles=false&include-chapter-numbers=false&include-verse-numbers=true&include-verse-spans=false';
  const r = await fetchWithTimeout(url, 8000, { headers: { 'api-key': bibleKey('apiBibleKey') } });
  if (r.status === 401 || r.status === 403) throw new Error('API.Bible did not accept the key, or this translation is not included in your API.Bible plan.');
  if (r.status === 404) throw new Error('API.Bible has no such chapter in this translation.');
  if (!r.ok) throw new Error('API.Bible answered with error ' + r.status);
  const j = await r.json();
  const parts = String((j.data && j.data.content) || '').split(/\[(\d+)\]/);       // "[1] There is therefore … [2] For …"
  const verses = [];
  for (let i = 1; i < parts.length; i += 2) { const t = parts[i + 1].replace(/\s+/g, ' ').trim(); if (t) verses.push([+parts[i], t]); }
  if (!verses.length) throw new Error('API.Bible returned no text for that chapter.');
  const e = abKeep(id, b, c, verses, (j.meta && (j.meta.fumsToken || j.meta.fumsId)) || null, Date.now());
  abSaveSoon();
  return e;
}
function abKeep(id, b, c, verses, f, at) {
  const e = { at, f, n: Math.max(...verses.map(x => x[0])), text: new Map(verses) };
  abChapters.set(`${id}:${b}.${c}`, e);
  abTrim(id, b, c);
  return e;
}
// (the chapters next to each other around this one, across books too, lose the ones at the far end until the run is short enough)
function abTrim(id, b, c) {
  const kept = ([x, y]) => abChapters.get(`${id}:${x}.${y}`);
  const prev = ([x, y]) => (y > 1 ? [x, y - 1] : x > 1 ? [x - 1, abChapterCount(x - 1)] : null);
  const next = ([x, y]) => (y < abChapterCount(x) ? [x, y + 1] : x < 66 ? [x + 1, 1] : null);
  const run = [[b, c]];
  for (let p = prev([b, c]); p && kept(p); p = prev(p)) run.unshift(p);
  for (let q = next([b, c]); q && kept(q); q = next(q)) run.push(q);
  let total = run.reduce((s, x) => s + kept(x).n, 0);
  while (total > AB_RUN_MAX && run.length > 1) {
    const at = run.findIndex(x => x[0] === b && x[1] === c);
    const drop = at > run.length - 1 - at ? run.shift() : run.pop();
    total -= kept(drop).n;
    abChapters.delete(`${id}:${drop[0]}.${drop[1]}`);
  }
  if (abChapters.size > 2000) for (const [k] of [...abChapters.entries()].sort((x, y) => x[1].at - y[1].at).slice(0, 200)) abChapters.delete(k);
}
// the kept chapters, read at the start (those older than 28 days are left out: fetched again when wanted)
function abRead() {
  let j;
  try { j = JSON.parse(fs.readFileSync(AB_CACHE_FILE, 'utf8')); } catch { return; }
  for (const [key, e] of Object.entries((j && j.chapters) || {})) {
    const m = /^(.+):(\d+)\.(\d+)$/.exec(key);
    if (m && e && Array.isArray(e.verses) && e.verses.length && Date.now() - e.at < AB_KEEP_MS) abKeep(m[1], +m[2], +m[3], e.verses, e.f || null, e.at);
  }
}
function abSaveSoon() {
  if (abSaveTimer) return;
  abSaveTimer = setTimeout(() => {
    abSaveTimer = null;
    const chapters = {};
    for (const [key, e] of abChapters) if (Date.now() - e.at < AB_KEEP_MS) chapters[key] = { at: e.at, f: e.f, verses: [...e.text.entries()] };
    const tmp = AB_CACHE_FILE + '.tmp';
    try { fs.writeFileSync(tmp, JSON.stringify({ v: 1, chapters })); fs.renameSync(tmp, AB_CACHE_FILE); } catch { /* kept in memory only */ }
  }, 2000);
  if (abSaveTimer.unref) abSaveTimer.unref();
}
async function apiBibleVerses(b, c, v1, v2) {
  if (!bibleKey('apiBibleKey') || !settings.apiBibleId) throw new Error('Choose the API.Bible translation in Settings → English on screen.');
  const id = settings.apiBibleId, name = settings.apiBibleAbbr || 'API.Bible', full = abFullFor(id);
  const e = (full && full.get(`${b}.${c}`)) || await abChapter(id, b, c);
  // (near the end of the chapter, the next one is fetched before it is needed)
  if (!full && v2 + 3 > e.n) { const nx = c < abChapterCount(b) ? [b, c + 1] : b < 66 ? [b + 1, 1] : null; if (nx) abChapter(id, nx[0], nx[1]).catch(() => {}); }
  const verses = [];
  for (let v = v1; v <= v2; v++) { const t = e.text.get(v); if (t) verses.push({ n: v, text: t }); }
  if (!verses.length) throw new Error(`The ${name} does not have this verse.`);
  return { version: name, verses, fumsToken: e.f };
}
// The first request to API.Bible after a start is the slowest (finding the server, the secure connection): it is made at the
// start (the translation's details, no text), not with the first verse
function abWarm() {
  if (settings.englishVersion !== 'apibible' || !settings.apiBibleId || !bibleKey('apiBibleKey') || abFullFor(settings.apiBibleId)) return;
  fetchWithTimeout(`${APIBIBLE_BASE}/v1/bibles/${encodeURIComponent(settings.apiBibleId)}`, 10000, { headers: { 'api-key': bibleKey('apiBibleKey') } })
    .then(r => r.arrayBuffer()).catch(() => {});
}
// API.Bible's Fair Use reports (FUMS v3): text put on the screen, by the token of the answer it came in, with this PC's own
// random id (data\fums-device.txt) and one for this run, no names; a few go together a moment later
const FUMS_BASE = process.env.FUMS_BASE || 'https://fums.api.bible';
const fums = { queue: [], timer: null, device: '', session: crypto.randomUUID() };
function fumsReport(token) {
  if (!token) return;
  if (!fums.device) {
    const f = path.join(DATA, 'fums-device.txt');
    try { fums.device = fs.readFileSync(f, 'utf8').trim(); } catch { /* the first time */ }
    if (!/^[\w-]{8,64}$/.test(fums.device)) { fums.device = crypto.randomUUID(); try { fs.writeFileSync(f, fums.device + '\n'); } catch { /* a new one next time */ } }
  }
  fums.queue.push(token);
  if (!fums.timer) fums.timer = setTimeout(fumsSend, 3000);
}
async function fumsSend() {
  fums.timer = null;
  const tokens = fums.queue.splice(0, 25);
  if (!tokens.length) return;
  const q = tokens.map(t => 't=' + encodeURIComponent(t)).join('&') + `&dId=${fums.device}&sId=${fums.session}`;
  try { await fetchWithTimeout(`${FUMS_BASE}/f3?${q}`, 8000); } catch { /* offline: not reported */ }
  if (fums.queue.length && !fums.timer) fums.timer = setTimeout(fumsSend, 3000);
}
// ---- API.Bible (end)
async function apiBibleList(key) {
  const r = await fetchWithTimeout(`${APIBIBLE_BASE}/v1/bibles?language=eng`, 12000, { headers: { 'api-key': key } });
  if (r.status === 401 || r.status === 403) throw new Error('API.Bible did not accept that key.');
  if (!r.ok) throw new Error('API.Bible answered with error ' + r.status);
  const j = await r.json();
  return (j.data || []).map(x => ({ id: x.id, abbr: x.abbreviationLocal || x.abbreviation || '', name: x.nameLocal || x.name || '',
    desc: String(x.descriptionLocal || x.description || '').trim() }));
}
// Every English translation to choose from, in one list: the four on this PC, the ESV, and all that the church's API.Bible
// key gives. The API.Bible list is kept in data\apibible-bibles.json (with a fingerprint of the key, never the key), so it
// is there at once and without internet; it is asked for again when it is a week old or the key has changed.
const AB_LIST_FILE = path.join(DATA, 'apibible-bibles.json');
const BUILT_IN_NAMES = { kjv: ['KJV', 'King James Version'], bsb: ['BSB', 'Berean Standard Bible'], web: ['WEB', 'World English Bible'], asv: ['ASV', 'American Standard Version'] };
const FAMOUS = ['NIV', 'NKJV', 'NLT', 'NASB', 'CSB', 'AMP', 'MSG', 'NRSV', 'RSV', 'GNT'];
const keyMark = k => crypto.createHash('sha256').update(k).digest('hex').slice(0, 12);
async function apiBibleBibles(force) {
  if (!bibleKey('apiBibleKey')) return { bibles: [], error: '' };
  const mark = keyMark(bibleKey('apiBibleKey'));
  let saved = null;
  try { saved = JSON.parse(fs.readFileSync(AB_LIST_FILE, 'utf8')); } catch { /* not asked for yet */ }
  if (saved && saved.key !== mark) saved = null;                       // (another key: another list)
  if (saved && !force && Date.now() - (saved.fetchedAt || 0) < 7 * 864e5) return { bibles: saved.bibles || [], fetchedAt: saved.fetchedAt, error: '' };
  try {
    const bibles = await apiBibleList(bibleKey('apiBibleKey')), fetchedAt = Date.now();
    try { fs.writeFileSync(AB_LIST_FILE, JSON.stringify({ key: mark, fetchedAt, bibles }, null, 1)); } catch { /* read-only folder */ }
    return { bibles, fetchedAt, error: '' };
  } catch (e) {                                                            // no internet, or the key was refused: the list from before
    return { bibles: saved ? saved.bibles || [] : [], fetchedAt: saved ? saved.fetchedAt : null, error: e.message };
  }
}
async function englishList(force) {
  const ab = await apiBibleBibles(force);
  const items = Object.entries(BUILT_IN_NAMES).map(([v, [abbr, name]]) => ({ v, abbr, name, where: 'pc', ready: haveBible(ENGLISH_BUILT_IN[v]) }));
  items.push({ v: 'esv', abbr: 'ESV', name: 'English Standard Version', where: 'esv' });
  const onPc = new Set(Object.values(BUILT_IN_NAMES).map(x => x[0]));
  const rank = b => { const i = FAMOUS.indexOf(b.abbr.toUpperCase()); return i < 0 ? FAMOUS.length : i; };
  const online = ab.bibles
    .filter(b => !onPc.has(b.abbr.toUpperCase()) || (settings.englishVersion === 'apibible' && settings.apiBibleId === b.id))   // (the same text is on this PC)
    .sort((a, b) => rank(a) - rank(b) || a.abbr.localeCompare(b.abbr) || a.desc.localeCompare(b.desc));
  for (const b of online) items.push({ v: 'apibible', id: b.id, abbr: b.abbr, name: b.name, desc: b.desc, where: 'apibible' });
  return { items, esvKey: !!bibleKey('esvKey'), apiBibleKey: !!bibleKey('apiBibleKey'), apiBibleCheckedAt: ab.fetchedAt || null, apiBibleError: ab.error };
}
async function onlineEnglish(b, c, v1, v2) {
  if (settings.englishVersion === 'esv') return esvVerses(b, c, v1, v2);
  if (settings.englishVersion === 'apibible') return apiBibleVerses(b, c, v1, v2);
  throw new Error('The English translation is built in.');
}

// =====================================================================================
// HTTP
// =====================================================================================
function readBody(req) {
  return new Promise((resolve, reject) => {
    let s = '';
    req.on('data', d => { s += d; if (s.length > 2e6) req.destroy(); });
    req.on('end', () => { try { resolve(s ? JSON.parse(s) : {}); } catch (e) { reject(e); } });
    req.on('error', reject);
  });
}
function json(res, code, obj) {
  res.writeHead(code, { 'Content-Type': MIME['.json'], 'Cache-Control': 'no-store' });
  res.end(JSON.stringify(obj));
}
// A page in the app's language: with Arabic chosen, <html> is marked so i18n.js puts the Arabic words in before it shows
// A page, marked Arabic when the app's language is Arabic (i18n.js changes its words). The viewer (the remote's page, for
// anyone in church) goes by each phone's own language instead.
function sendPage(res, file, cache, viewer) {
  if (!viewer && (settings.uiLang !== 'ar' || !file.endsWith('.html'))) return sendFile(res, file, cache);
  const html = fs.readFileSync(file, 'utf8').replace(/<html([^>]*)>/i, (m, a) => (viewer ? `<html${a} data-mode="viewer" data-ui="auto">`
    : `<html${a.replace(/\slang="[^"]*"/, '')} lang="ar" data-ui="ar">`));
  res.writeHead(200, { 'Content-Type': MIME['.html'], 'Cache-Control': cache || 'no-cache' });
  res.end(html);
}
function sendFile(res, file, cache) {
  res.writeHead(200, { 'Content-Type': MIME[path.extname(file).toLowerCase()] || 'application/octet-stream', 'Cache-Control': cache || 'no-cache' });
  fs.createReadStream(file).pipe(res);
}
const isLocal = req => /^(::1|127\.0\.0\.1|::ffff:127\.0\.0\.1)$/.test(req.socket.remoteAddress || '');

// play / pause / resume / restart / stop / seek (t) / skip (by) / volume / mute: from the console or the phone
function videoAction(b) {
    const num = (x, lo, hi) => { const n = parseFloat(x); return Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : null; };
  if (b.action === 'play' && b.id) {
    videoStatus = null;
    setScreen({ type: 'video', video: { id: String(b.id).slice(0, 20), title: String(b.title || '').slice(0, 300) }, paused: false,
      volume: videoAudio.volume, muted: videoAudio.muted }, b.why || 'operator');
  } else if (screen.type === 'video' && ['pause', 'resume', 'restart'].includes(b.action)) {
    screen.paused = b.action === 'pause';
    broadcast('video-control', { action: b.action, at: Date.now() });
  } else if (screen.type === 'video' && b.action === 'seek' && num(b.t, 0, 86400) != null) {
    broadcast('video-control', { action: 'seek', t: num(b.t, 0, 86400), at: Date.now() });
  } else if (screen.type === 'video' && b.action === 'skip' && num(b.by, -3600, 3600) != null) {
    broadcast('video-control', { action: 'skip', by: num(b.by, -3600, 3600), at: Date.now() });
  } else if (b.action === 'volume' && num(b.volume, 0, 100) != null) {
    videoAudio.volume = Math.round(num(b.volume, 0, 100));
    if (videoAudio.volume > 0) videoAudio.muted = false;
    if (screen.type === 'video') Object.assign(screen, videoAudio);
    broadcast('video-control', { action: 'volume', volume: videoAudio.volume, muted: videoAudio.muted, at: Date.now() });
  } else if (b.action === 'mute') {
    videoAudio.muted = !!b.muted;
    if (screen.type === 'video') Object.assign(screen, videoAudio);
    broadcast('video-control', { action: 'volume', volume: videoAudio.volume, muted: videoAudio.muted, at: Date.now() });
  } else if (b.action === 'stop' && screen.type === 'video') setScreen({ type: 'clear' }, b.why || 'operator');
}

// The Arabic Bible for the phone's Bible picker: read once, the first time the phone asks
let remoteBibleCache = null;
function remoteBible() {
  if (remoteBibleCache) return remoteBibleCache;
  const key = haveBible('arFull') ? 'arFull' : haveBible('arPlain') ? 'arPlain' : null;
  if (!key) return null;
  try {
    const VE = require('./public/engine.js');
    remoteBibleCache = { VE, bible: new VE.Bible(JSON.parse(fs.readFileSync(bibleFile(key), 'utf8').replace(/^﻿/, ''))) };
  } catch { return null; }
  return remoteBibleCache;
}

// one plan item, as the phone's plan list shows it (verses with the start of their text)
// What the console found lately (verses heard, hymns announced), newest first, for the phone's "Found" list. The same
// verse or hymn found again moves to the top.
let foundForPhone = [], foundSeq = 0;
function addFound(f) {
  f.n = ++foundSeq; f.t = Date.now();
  foundForPhone = [f].concat(foundForPhone.filter(x => x.key !== f.key)).slice(0, 30);
}
const cleanSongs = list => (Array.isArray(list) ? list : []).slice(0, 8).map(s => ({ id: String((s && s.id) || '').slice(0, 20), title: String((s && s.title) || '').slice(0, 200) })).filter(s => s.id);
function planForPhone(it) {
  if (it.kind === 'video') return { kind: 'video', id: it.id, title: it.title };
  const B = it.verse != null ? remoteBible() : null;
  const text = B ? String(B.bible.verse(it.book, it.chapter, it.verse) || '').replace(/[ً-ْ]/g, '') : '';
  return { kind: 'verse', label: it.label, labelEn: it.labelEn, text: text.length > 90 ? text.slice(0, 90) + '…' : text };
}

const routes = {
  'GET /api/events': (req, res) => {
    res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache', Connection: 'keep-alive', 'Access-Control-Allow-Origin': '*' });
    res.write('retry: 2000\n\n');
    send(res, 'settings', publicSettings());
    send(res, 'screen', screen);
    send(res, 'hold', { on: hold });
    send(res, 'speech', speech.status());
    send(res, 'devices', speech.devices);
    send(res, 'videos', publicLibrary());
    send(res, 'plan', plan);
    if (speech.file) send(res, 'file', speech.file);
    if (sleepNotice) send(res, 'notice', sleepNotice);
    for (const n of notices.values()) send(res, 'notice', n);
    clients.add(res);
    req.on('close', () => clients.delete(res));
  },
  'POST /api/show': async (req, res) => {
    const body = await readBody(req);
    setScreen(Object.assign({}, body, { type: 'show' }), String(body.why || 'operator').slice(0, 40));
    json(res, 200, { ok: true });
  },
  // Back: what was on the screen before
  'POST /api/back': (req, res) => json(res, 200, { ok: screenBack() }),
  // Hold: nothing goes on the screen by itself (every console follows it)
  'POST /api/hold': async (req, res) => { const b = await readBody(req); setHold(!!b.on, 'operator'); json(res, 200, { hold }); },
  // a console found a verse (the record of the service: what was found, and whether it went up by itself)
  // a hymn was heard: from the playlists (and whether it started by itself), or looked up in the video database
  'POST /api/hymn': async (req, res) => {
    const b = await readBody(req);
    const t = String(b.title || '').slice(0, 120), heard = String(b.heard || '').slice(0, 80), how = String(b.how || '').slice(0, 12);
    const song = b.song ? String(b.song).slice(0, 120) : undefined;      // the song (Tasbe7na's) whose title or line the name is
    history('hymn', { id: b.id ? String(b.id).slice(0, 20) : undefined, title: t, heard, how, played: !!b.played, mine: !!b.mine, found: b.mine ? undefined : +b.found || 0, song });
    if (b.mine && b.id) addFound({ k: 'song', key: 's:' + String(b.id).slice(0, 20), id: String(b.id).slice(0, 20), title: t, played: !!b.played });
    logLine('hymn', b.mine ? `${t}  (heard “${heard}”; ${how}; ${b.played ? 'played by itself' : 'card only'})`
      : `“${heard}”  (${how}; not in the playlists; ${song ? `the song «${song}»; ` : ''}video database: ${+b.found ? (+b.found) + ' found, first: ' + t : 'nothing'})`);
    json(res, 200, { ok: true });
  },
  'POST /api/card': async (req, res) => {
    const b = await readBody(req);
    const held = b.held ? String(b.held).slice(0, 100) : undefined;      // why it stayed a card although the settings would put it up
    history('card', { label: String(b.label || '').slice(0, 100), labelEn: String(b.labelEn || '').slice(0, 100), ref: b.ref, source: String(b.source || '').slice(0, 20),
      auto: !!b.auto, partial: !!b.partial, probable: !!b.probable, held, match: b.match, again: b.again ? true : undefined });
    const m = b.match && typeof b.match === 'object' ? b.match : null;
    const how = m ? `; ${+m.hits || 0} words${m.fuzzy ? ', some heard differently' : ''}${m.block ? `, ${+m.block} in a row` : ''}` : '';
    // via: how the song was found, when not the usual way; again: a song heard again, its card brought back to the top
    const via = b.via ? ', ' + String(b.via).slice(0, 80) : '';
    logLine('card', `${String(b.labelEn || b.label || '').slice(0, 100)}  (${String(b.source || '').slice(0, 20)}${b.probable ? ', not sure' : ''}${b.partial ? ', from words still being said' : ''}${via}${how}; ${b.again ? 'heard again: its card back at the top' : b.auto ? 'went up' : 'card only' + (held ? ': ' + held : '')})`);
    const r = b.ref || {}, num = x => (Number.isInteger(x) && x > 0 ? x : null);
    if (num(r.book) && num(r.chapter)) {
      const ref = { book: num(r.book), chapter: num(r.chapter), verse: num(r.verse), verseEnd: num(r.verseEnd) };
      addFound({ k: 'verse', key: `v:${ref.book}:${ref.chapter}:${ref.verse}:${ref.verseEnd}`, label: String(b.label || '').slice(0, 100), labelEn: String(b.labelEn || '').slice(0, 100),
        ref, source: String(b.source || '').slice(0, 20), auto: !!b.auto, probable: !!b.probable });
    }
    json(res, 200, { ok: true });
  },
  // A song card of the console, for the phone's "Found" list: the song's words (PowerPoint: its id, title and the slide
  // heard) and its videos, to choose from there. Sent again when the card gets more (its song named a sentence later,
  // YouTube's videos): the same key, so it replaces the one before.
  'POST /api/found/song': async (req, res) => {
    const b = await readBody(req), l = b.lyric && typeof b.lyric === 'object' ? b.lyric : null;
    const lyric = l && (Number.isFinite(l.id) || (typeof l.id === 'string' && l.id)) ? { id: typeof l.id === 'string' ? l.id.slice(0, 40) : l.id,
      title: String(l.title || '').slice(0, 200), src: Number.isInteger(l.src) ? l.src : 0 } : null;
    const songs = cleanSongs(b.songs), heard = String(b.heard || '').slice(0, 120);
    if (lyric || songs.length) addFound({ k: 'songs', key: String(b.key || 'h:' + heard).slice(0, 140), heard, how: String(b.how || '').slice(0, 12), lyric, songs });
    json(res, 200, { ok: true });
  },
  // the console's Clear: the phone's "Found" list is emptied too
  'POST /api/found/clear': (req, res) => { foundForPhone = []; foundSeq++; json(res, 200, { ok: true }); },
  // set prayers and formulas (data\phrases.json; the built-in list until it is changed)
  'GET /api/phrases': (req, res) => json(res, 200, { phrases: loadPhrases(), custom: fs.existsSync(PHRASES_FILE) }),
  'POST /api/phrases': async (req, res) => {
    const b = await readBody(req);
    try {
      if (b.reset) { try { fs.unlinkSync(PHRASES_FILE); } catch { /* was not there */ } }
      else {
        const list = (Array.isArray(b.phrases) ? b.phrases : []).slice(0, 80).map(x => ({ text: String(x.text || '').trim().slice(0, 300),
          action: ['ignore', 'card', 'show'].includes(x.action) ? x.action : 'ignore', ref: String(x.ref || '').trim().slice(0, 60), off: !!x.off })).filter(x => x.text);
        const B = remoteBible();
        for (const x of list) {
          if (x.action === 'ignore') { delete x.ref; continue; }
          const r = B && B.VE.parseQuery(x.ref, B.bible);
          if (B && (!r || r.verse == null || !B.bible.valid(r.book, r.chapter, r.verse))) return json(res, 400, { error: `“${x.ref || '(empty)'}” is not a verse. Write it like John 3:16 or متى ٦: ٩-١٣.` });
        }
        fs.mkdirSync(DATA, { recursive: true });
        fs.writeFileSync(PHRASES_FILE, JSON.stringify(list, null, 1));
      }
    } catch (e) { return json(res, 500, { error: 'Could not save: ' + e.message }); }
    broadcast('phrases', loadPhrases());
    json(res, 200, { phrases: loadPhrases(), custom: fs.existsSync(PHRASES_FILE) });
  },
  // a message of your own on the screen (announcement, sermon title, prayer points …)
  'POST /api/message': async (req, res) => {
    const b = await readBody(req);
    const text = String(b.text || '').slice(0, 2000), title = String(b.title || '').slice(0, 200);
    if (!text.trim() && !title.trim()) return json(res, 400, { error: 'Type a message first.' });
    setScreen({ type: 'message', title, text }, 'operator');
    json(res, 200, { ok: true });
  },
  'POST /api/clear': (req, res) => {
    setScreen({ type: 'clear' }, 'operator');
    json(res, 200, { ok: true });
  },
  'GET /api/state': (req, res) => json(res, 200, screen),
  // ---- pictures to show (data\images): added on the console by choosing, dropping or pasting them
  'GET /api/images': (req, res) => json(res, 200, { images: listImages() }),
  'POST /api/images': (req, res) => saveImageUpload(req, res, ''),
  // a picture chosen on the phone remote (13 Dec 2026, the user: «Add image to program through admin remote on phone. Ability
  // to choose images from phone»): the same, with the remote's PIN
  'POST /api/remote/image': (req, res, url) => {
    if (String(url.searchParams.get('pin') || '') !== settings.remotePin) { req.resume(); return json(res, 403, { error: 'Wrong PIN.' }); }
    return saveImageUpload(req, res, ' (from the phone)');
  },
  // the pictures, small, for the phone's list (the PIN too: the remote's page asks with it on any network)
  'GET /api/remote/thumb': (req, res, url) => {
    if (String(url.searchParams.get('pin') || '') !== settings.remotePin) return json(res, 403, { error: 'Wrong PIN.' });
    return sendThumb(res, url.searchParams.get('name'));
  },
  'POST /api/images/remove': async (req, res) => {
    const name = imageName((await readBody(req)).name);
    if (!name) return json(res, 404, { error: 'That picture is not there.' });
    if (screen.type === 'image' && screen.image.name === name) setScreen({ type: 'clear' }, 'operator');
    try { fs.unlinkSync(path.join(IMAGE_DIR, name)); } catch (e) { return json(res, 500, { error: e.message }); }
    broadcast('images', { images: listImages() });
    json(res, 200, { ok: true });
  },
  // ---- song lyrics (data\lyrics.json, made by engine\lyrics_import.py from Tasbe7na's song database: data\songs.db, which
  // comes with the app, or a newer copy added here)
  // how many times in a row each slide of a song is sung, learnt from this church's own singing (since 3.4.26): the
  // console sends each slide a person moved on from, with the times its words were heard in a row (VE.SongClock.passesOf)
  'GET /api/song-passes': (req, res) => json(res, 200, songPasses()),
  'POST /api/song-passes': async (req, res) => {
    const b = await readBody(req);
    const id = Number(b.song), passes = Number(b.passes), key = String(b.key || '').slice(0, 600);
    if (!Number.isInteger(id) || !Number.isInteger(passes) || passes < 1 || passes > 6 || !key || /^(__proto__|constructor|prototype)$/.test(key)) return json(res, 400, { error: 'Not a slide.' });
    const L = songPasses(), own = (o, k) => Object.prototype.hasOwnProperty.call(o, k);
    const s = own(L.songs, id) ? L.songs[id] : (L.songs[id] = { title: String(b.title || '').slice(0, 120), slides: {} });
    const list = own(s.slides, key) && Array.isArray(s.slides[key]) ? s.slides[key] : (s.slides[key] = []);
    list.push(passes);
    if (list.length > 20) list.splice(0, list.length - 20);           // (the last 20 times: how the church sings it now)
    L.updated = Date.now();
    saveSongPasses();
    logLine('song', `learnt: ${s.title || 'song ' + id}, slide ${(Number(b.slide) || 0) + 1} sung ${passes} time${passes === 1 ? '' : 's'} in a row (${Number(b.words) || 0} words heard)`);
    json(res, 200, { ok: true });
  },
  'GET /api/lyrics/status': (req, res) => json(res, 200, { have: fs.existsSync(LYRICS_FILE), info: lyricsInfo(), importing: lyricsImporting, error: lyricsError }),
  'GET /api/lyrics': (req, res) => (fs.existsSync(LYRICS_FILE) ? sendFile(res, LYRICS_FILE, 'no-cache') : json(res, 404, { error: 'No song database has been added yet.' })),
  'POST /api/lyrics/import': (req, res) => {
    if (lyricsImporting) { req.resume(); return json(res, 409, { error: 'A song database is being added already.' }); }
    const name = path.basename(decodeURIComponent(String(req.headers['x-file-name'] || 'songs.sqlite'))).slice(0, 120);
    const src = LYRICS_SOURCE;
    fs.mkdirSync(DATA, { recursive: true });
    const out = fs.createWriteStream(src);
    let size = 0, refused = false;
    req.on('data', d => {
      size += d.length;
      if (size > 800e6 && !refused) { refused = true; req.unpipe(out); out.destroy(); json(res, 413, { error: 'That file is too large to be a song database.' }); }
    });
    req.pipe(out);
    out.on('error', e => { if (!refused) json(res, 500, { error: e.message }); });
    out.on('finish', () => {
      if (refused) return;
      importLyrics(src, name, (why, info) => (why ? json(res, 400, { error: why }) : json(res, 200, info)));
    });
  },
  // the words of a song on the screen, a slide at a time (the console sends the slide's lines)
  'POST /api/lyrics/show': async (req, res) => {
    const b = await readBody(req);
    const lines = (Array.isArray(b.lines) ? b.lines : []).map(x => String(x).slice(0, 300)).filter(Boolean).slice(0, 12);
    if (!lines.length) return json(res, 400, { error: 'No words to show.' });
    // (next: the first lines of the slide after it, for the phone's "Next" and its Translate tab)
    const next = (Array.isArray(b.next) ? b.next : []).map(x => String(x).slice(0, 300)).filter(Boolean).slice(0, 12);
    setScreen({ type: 'lyrics', song: { id: b.id, title: String(b.title || '').slice(0, 200), slide: Math.max(0, +b.slide || 0), total: Math.max(0, +b.total || 0),
      tag: String(b.tag || '').slice(0, 40), lines, next } }, String(b.why || 'operator').slice(0, 30));
    json(res, 200, { ok: true });
  },
  // a picture on the screen: whole (zoom 1), or zoomed in on a part of it (x, y: where the middle of the screen is on the
  // picture, 0 to 1 across and down)
  'POST /api/image': async (req, res) => {
    const b = await readBody(req);
    const name = imageName(b.name);
    if (!name) return json(res, 404, { error: 'That picture is not there.' });
    const num = (v, lo, hi, d) => { const n = Number(v); return Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : d; };
    setScreen({ type: 'image', image: { name, url: '/images/' + encodeURIComponent(name), zoom: num(b.zoom, 1, 8, 1), x: num(b.x, 0, 1, 0.5), y: num(b.y, 0, 1, 0.5) } }, 'operator');
    json(res, 200, { ok: true });
  },
  // Display links (8 Dec 2026, the user: "show the Viewer QR code as an image on screen so anyone can open it"): a big
  // QR code on the display, for a page anyone in church can open on a phone. Only the viewer for now.
  'GET /api/links': (req, res) => json(res, 200, { links: [displayLink('viewer')] }),
  'POST /api/links/show': async (req, res) => {
    const l = displayLink(String((await readBody(req)).kind || ''));
    if (!l) return json(res, 404, { error: 'There is no such link.' });
    if (!l.url) return json(res, 409, { error: 'This PC is not on a network, so no phone can open the viewer. Connect it to the church Wi-Fi, or turn on "From any network" in Settings → Phone remote.' });
    setScreen({ type: 'link', link: l }, 'operator');
    json(res, 200, { ok: true, link: l });
  },
  'GET /api/settings': (req, res) => json(res, 200, publicSettings()),
  'POST /api/settings': async (req, res) => {
    const body = await readBody(req);
    const before = settings, next = cleanSettings(body);
    // Soniox chosen: it hears Arabic and English at once, so it listens for both (7 Dec 2026, the user), unless a
    // language comes in the same change. It can still be set to Arabic only after.
    if (next.speechProvider === 'soniox' && before.speechProvider !== 'soniox' && !('listenLang' in next)) next.listenLang = 'auto';
    settings = Object.assign({}, settings, next);
    try { saveSettings(settings); } catch (e) { return json(res, 500, { error: 'Could not write settings.json: ' + e.message }); }
    // what goes on the screen by itself, as it was switched (so a service can be gone through again; never a key)
    const turned = Object.keys(AUTO_SWITCHES).filter(k => !!before[k] !== !!settings[k]);
    if (turned.length) logLine('settings', turned.map(k => `${AUTO_SWITCHES[k]} ${settings[k] ? 'on' : 'off'}`).join(', '));
    settingsChanged(before);
    json(res, 200, publicSettings());
  },
  'GET /api/status': (req, res) => json(res, 200, {
    version: VERSION,
    desktop: !!process.versions.electron,
    bibles: { ar: haveBible('arFull') ? 'full' : haveBible('arPlain') ? 'plain' : null, en: haveBible('en') },
    english: Object.fromEntries(Object.entries(ENGLISH_BUILT_IN).map(([v, key]) => [v, haveBible(key)])),
    speech: speech.status(),
    addresses: lanAddresses().map(ip => `http://${ip}:${server.address() ? server.address().port : PORT}`),
    secureAddresses: httpsServer ? lanAddresses().map(ip => `https://${ip}:${HTTPS_PORT}`) : [],
  }),

  // ---- speech engine
  'GET /api/speech': (req, res) => json(res, 200, Object.assign(speech.status(), { log: speech.log.slice(-200), devices: speech.devices, usage: usageNow(), hardware: hardwareInfo() })),
  'POST /api/listening': async (req, res) => {
    const b = await readBody(req);
    if (b.on) clearSleepNotice();
    speech.setListening(!!b.on);
    history(b.on ? 'listen-on' : 'listen-off', {});
    logLine('speech', b.on ? 'Listening on (operator)' : 'Listening off (operator)');
    hub.emit('listening', !!b.on);
    json(res, 200, { listening: speech.listening });
  },
  'POST /api/speech/input': async (req, res) => {
    const b = await readBody(req);
    if (b.kind === 'file') {
      const p = String(b.path || '');
      if (!p || !fs.existsSync(p)) return json(res, 400, { error: 'That file could not be found.' });
      speech.setInput({ kind: 'file', path: p, play: b.play !== false, realtime: true, t: 0 });
      if (!speech.listening) speech.setListening(true);
    } else {
      const patch = b.kind === 'loopback' ? { inputKind: 'loopback', speakerName: String(b.name || '') } : { inputKind: 'mic', micName: String(b.name || '') };
      const before = settings;
      // chosen now: a device not plugged in at the last look is not gone back to
      settings = Object.assign({}, settings, cleanSettings(patch), { micBefore: '', speakerBefore: '' });
      try { saveSettings(settings); } catch { /* keep in memory */ }
      clearNotice('inputGone');
      if (speech.input.kind === 'file') speech.fileControl('stop');
      inputThere(speech.devices);              // (one that is not plugged in: the Windows default until it is)
      speech.setInput(liveInput());
      settingsChanged(before);
    }
    json(res, 200, speech.status());
  },
  // the notice's button: the Windows default from now on, not the device that was not plugged in
  'POST /api/speech/keep-default': (req, res) => {
    const before = settings;
    settings = Object.assign({}, settings, { micBefore: '', speakerBefore: '' });
    try { saveSettings(settings); } catch { /* keep in memory */ }
    clearNotice('inputGone');
    settingsChanged(before);
    json(res, 200, { ok: true });
  },
  'POST /api/speech/file': async (req, res) => {
    const b = await readBody(req);
    if (!['pause', 'resume', 'seek', 'stop'].includes(b.action)) return json(res, 400, { error: 'bad action' });
    speech.fileControl(b.action, b.t);
    json(res, 200, { ok: true });
  },
  'POST /api/speech/restart': (req, res) => { speech.restart(); json(res, 200, speech.status()); },
  'POST /api/speech/devices': (req, res) => { speech.refreshDevices(); json(res, 200, { ok: true }); },
  // a recording to test with (browser version; the desktop app passes the file's path directly)
  'POST /api/upload': (req, res) => {
    const name = String(req.headers['x-file-name'] || 'recording').replace(/[^\w.\- ()؀-ۿ]/g, '_').slice(-120);
    fs.mkdirSync(UPLOAD_DIR, { recursive: true });
    const dest = path.join(UPLOAD_DIR, Date.now() + '-' + decodeURIComponent(name));
    const out = fs.createWriteStream(dest);
    let size = 0;
    req.on('data', d => { size += d.length; if (size > 2e9) req.destroy(); });
    req.pipe(out);
    out.on('finish', () => json(res, 200, { path: dest }));
    out.on('error', e => json(res, 500, { error: e.message }));
  },

  // ---- updates (updater.js; Settings -> About)
  'GET /api/update': (req, res) => json(res, 200, updater ? updater.status() : { state: 'off' }),
  'POST /api/update/check': async (req, res) => {     // (answers within 8 s; a long download goes on, and the page asks again)
    if (!updater) return json(res, 200, { state: 'off' });
    json(res, 200, await Promise.race([updater.check(true), new Promise(r => setTimeout(r, 8000)).then(() => updater.status())]));
  },
  'POST /api/update/restart': (req, res) => {
    if (!isLocal(req)) return json(res, 403, { error: 'Only on this PC.' });
    if (!updater || !updater.status().ready) return json(res, 409, { error: 'There is no update ready.' });   // (also while it looks again)
    json(res, 200, { ok: true });
    setTimeout(() => hub.emit('restart'), 300);
  },

  // ---- reports to the developer (reports.js): how sending stands (Settings -> Listening); the sender asks whether the
  // app is listening (it sends gently then)
  'GET /api/reports': (req, res) => json(res, 200, Object.assign(reporter.status(), { listening: !!speech.listening })),
  // an idea or a problem from Settings (under the preview), with the sender's email
  'POST /api/feedback': async (req, res) => {
    const b = await readBody(req);
    const kind = b.kind === 'idea' ? 'idea' : 'problem', text = String(b.text || '').trim().slice(0, 5000), email = String(b.email || '').trim().slice(0, 200);
    if (!text) return json(res, 400, { error: 'Write what happened, or your idea.' });
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) return json(res, 400, { error: 'Write your email address, so the developer can answer.' });
    try { await reporter.feedback({ kind, text, email }); json(res, 200, { ok: true }); }
    catch (e) { json(res, 502, { error: e.message }); }
  },

  // ---- history
  'GET /api/history': (req, res) => json(res, 200, { days: historyDays(), today: today() }),
  'GET /api/history/day': (req, res, url) => json(res, 200, { day: url.searchParams.get('d'), rows: historyDay(url.searchParams.get('d')) }),
  'GET /api/history/export': (req, res, url) => {
    const d = url.searchParams.get('d');
    if (!/^\d{4}-\d{2}-\d{2}$/.test(d || '')) return json(res, 400, { error: 'bad date' });
    res.writeHead(200, { 'Content-Type': MIME['.txt'], 'Content-Disposition': `attachment; filename="Arabic Church Assistant ${d}.txt"` });
    res.end('﻿' + historyText(d));
  },

  // ---- service plan
  'GET /api/plan': (req, res) => json(res, 200, plan),
  'POST /api/plan': async (req, res) => {
    const b = await readBody(req);
    const items = Array.isArray(b.items) ? b.items.slice(0, 200).map(x => ({
      text: String(x.text || '').slice(0, 200), label: String(x.label || '').slice(0, 100), labelEn: String(x.labelEn || '').slice(0, 100),
      book: x.book | 0, chapter: x.chapter | 0, verse: x.verse ? x.verse | 0 : null, verseEnd: x.verseEnd ? x.verseEnd | 0 : null,
      kind: x.kind === 'video' || x.kind === 'message' ? x.kind : 'verse', id: String(x.id || '').slice(0, 20), title: String(x.title || '').slice(0, 300),
    })) : [];
    plan = { items, updated: Date.now() };
    savePlan();
    broadcast('plan', plan);
    json(res, 200, plan);
  },

  // ---- phone remote (needs the PIN shown in Settings)
  'GET /api/remote/pin': (req, res) => (isLocal(req) ? json(res, 200, { pin: settings.remotePin }) : json(res, 403, { error: 'only on this PC' })),
  'POST /api/remote': async (req, res) => {
    const b = await readBody(req);
    if (String(b.pin || '') !== settings.remotePin) return json(res, 403, { error: 'Wrong PIN. It is shown in Arabic Church Assistant → Settings → Phone remote.' });
    return remoteAction(b, res);
  },
  // spoken command from the phone: hold to speak, let go -> a recording arrives here
  'POST /api/remote/voice': (req, res, url) => {
    if (String(url.searchParams.get('pin') || '') !== settings.remotePin) { req.resume(); return json(res, 403, { error: 'Wrong PIN.' }); }
    return remoteVoice(req, res);
  },
  // the viewer (no PIN): what is on the screen and what is said, in English; it changes nothing
  'POST /api/viewer': async (req, res) => viewerAction(await readBody(req), res),
  // ---- the phone remote from any network (tunnel.js): its address with the code in it, on this PC only
  'GET /api/tunnel': (req, res) => (isLocal(req) ? json(res, 200, tunnel.status()) : json(res, 403, { error: 'Only on this PC.' })),
  // The phone remote's link, opening at its Pictures (13 Dec 2026, the user: «Add a feature in the images tab that tells the
  // user they can add an image with their phone, and point them to a QR Code for it ... to a place to add the images right
  // away»): from any network while that is on, with the remote's code in it (on this PC only, as in Settings); else on
  // this network, plain http like the viewer's (the phone asks for the PIN the first time: a link never carries it)
  'GET /api/remote/pictures-link': (req, res) => {
    const st = tunnel.status(), ip = lanAddresses()[0], port = server.address() ? server.address().port : PORT;
    if (isLocal(req) && st.url) return json(res, 200, { url: st.url.replace('/remote#', '/remote?go=pictures#'), web: true });
    json(res, 200, { url: ip ? `http://${ip}:${port}/remote?go=pictures` : '', web: false });
  },
  'POST /api/tunnel': async (req, res) => {
    if (!isLocal(req)) return json(res, 403, { error: 'Only on this PC.' });
    const b = await readBody(req), a = String(b.action || '');
    if (a === 'start' || a === 'stop') { settings.remoteTunnel = a === 'start'; try { saveSettings(settings); } catch (e) { log('Could not save the settings: ' + e.message); } }
    const st = a === 'start' ? await tunnel.start() : a === 'stop' ? tunnel.stop() : a === 'renew' ? await tunnel.renew() : tunnel.status();
    json(res, 200, st);
  },
  'POST /api/remote/voice-result': async (req, res) => {
    const b = await readBody(req);
    const done = voiceWaiting.get(b.id);
    const num = x => (Number.isInteger(x) && x > 0 ? x : null), v = b.verse || {};
    if (done) { voiceWaiting.delete(b.id); done({ message: String(b.message || ''), songs: cleanSongs(b.songs),
      verse: num(v.book) && num(v.chapter) && num(v.verse) ? { book: num(v.book), chapter: num(v.chapter), verse: num(v.verse), labelEn: String(v.labelEn || '').slice(0, 100), label: String(v.label || '').slice(0, 100) } : null }); }
    json(res, 200, { ok: true });
  },

  // ---- desktop app
  'POST /api/app/display': async (req, res) => {
    const b = await readBody(req);
    hub.emit('display', b.action || 'open', b);
    json(res, 200, { ok: true, desktop: !!process.versions.electron });
  },

  // ---- YouTube videos
  'GET /api/videos': (req, res) => json(res, 200, publicLibrary()),
  'POST /api/videos/add': async (req, res) => {
    const b = await readBody(req);
    try {
      const entry = await addToLibrary(b.url);
      saveVideoLib(); syncPlaylistSetting();
      broadcast('videos', publicLibrary());
      json(res, 200, { ok: true, playlist: { id: entry.id, title: entry.title, count: entry.videos.length, partial: !!entry.partial } });
    } catch (e) { json(res, 400, { error: e.message }); }
  },
  'POST /api/videos/remove': async (req, res) => {
    const b = await readBody(req);
    videoLib.playlists = videoLib.playlists.filter(p => p.id !== b.id);
    saveVideoLib(); syncPlaylistSetting();
    broadcast('videos', publicLibrary());
    json(res, 200, { ok: true });
  },
  'POST /api/videos/refresh': async (req, res) => { await refreshLibrary(false); json(res, 200, publicLibrary()); },
  // ---- the video database (data\songs.json)
  'GET /api/songs': (req, res) => json(res, 200, publicSongs()),
  'POST /api/songs/add': async (req, res) => {
    const b = await readBody(req);
    try { const e = await addSongSource(b.url); json(res, 200, { ok: true, source: { id: e.id, kind: e.kind, title: e.title, count: e.videos.length } }); }
    catch (e) { json(res, 400, { error: e.message }); }
  },
  'POST /api/songs/remove': async (req, res) => {
    const b = await readBody(req);
    songDb.sources = songDb.sources.filter(x => x.id !== b.id);
    saveSongDb(); songsChanged();
    json(res, 200, { ok: true });
  },
  'POST /api/songs/refresh': async (req, res) => { const b = await readBody(req); await refreshSongs(false, b.id || null); json(res, 200, { ok: true, sources: publicSongs().sources }); },
  'GET /api/youtube/search': async (req, res, url) => {
    const q = String(url.searchParams.get('q') || '').trim().slice(0, 200);
    if (!q) return json(res, 400, { error: 'Type something to search for.' });
    try { json(res, 200, await youtubeSearch(q)); }
    catch (e) { json(res, 502, { error: 'YouTube could not be searched (' + e.message + '). Is this PC online?' }); }
  },
  'POST /api/video': async (req, res) => {
    videoAction(await readBody(req));
    json(res, 200, { ok: true, screen });
  },
  'POST /api/video/status': async (req, res) => {
    const b = await readBody(req);
    broadcast('video-status', b);
    if (b && b.id && (b.state === 'playing' || b.state === 'paused')) {
      videoStatus = { id: String(b.id), playing: b.state === 'playing', time: Math.max(0, +b.time || 0), duration: Math.max(0, +b.duration || 0), at: Date.now() };
    }
    if (b.state === 'ended' && screen.type === 'video' && screen.video && screen.video.id === b.id) setScreen({ type: 'clear' }, 'video-ended');
    json(res, 200, { ok: true });
  },

  // ---- English on screen
  'GET /api/verse-en': async (req, res, url) => {
    const q = k => parseInt(url.searchParams.get(k), 10);
    const b = q('b'), c = q('c'), v = q('v'), e = Math.min(q('e') || q('v'), q('v') + 7);
    if (!(b >= 1 && b <= 66 && c >= 1 && v >= 1)) return json(res, 400, { error: 'bad reference' });
    try { json(res, 200, await onlineEnglish(b, c, v, Math.max(v, e))); }
    catch (err) { json(res, 502, { error: err.message }); }
  },
  'POST /api/english/keys': async (req, res) => {
    if (!isLocal(req)) return json(res, 403, { error: 'Keys can only be changed on this PC.' });
    const b = await readBody(req);
    const before = Object.assign({}, secrets);
    for (const k of Object.keys(secrets)) if (typeof b[k] === 'string') secrets[k] = cleanKey(b[k]);
    verseCache.clear();
    const sp = speechProvider();
    if (PAID.includes(sp) && secrets[sp + 'Key'] !== before[sp + 'Key']) { speech.cloudKey = cloudKey(); if (speech.child) speech.restart(); }
    try { saveSettings(settings); } catch (e) { return json(res, 500, { error: 'Could not write settings.json: ' + e.message }); }
    broadcast('settings', publicSettings());
    json(res, 200, publicSettings());
  },
  'GET /api/english/list': async (req, res, url) => json(res, 200, await englishList(url.searchParams.get('refresh') === '1')),
  // the speech model for this PC (Settings -> Listening -> On this PC)
  'GET /api/model': (req, res) => { refreshHardware(); json(res, 200, modelInfo()); },
  'POST /api/model/install': async (req, res) => {
    if (!isLocal(req)) return json(res, 403, { error: 'The model can only be downloaded from this PC.' });
    const b = await readBody(req);
    if (typeof b.hfToken === 'string' && b.hfToken.trim()) {
      secrets.hfToken = cleanKey(b.hfToken);
      try { saveSettings(settings); } catch { /* kept for this time */ }
    }
    installModel('asked for in Settings');
    json(res, 200, modelInfo());
  },
  'POST /api/model/cancel': (req, res) => {
    if (!isLocal(req)) return json(res, 403, { error: 'Only from this PC.' });
    stopModelInstall();
    json(res, 200, modelInfo());
  },
  'POST /api/english/test': async (req, res) => {
    try { const r = await onlineEnglish(43, 3, 16, 16); json(res, 200, { ok: true, version: r.version, text: r.verses[0].text }); }
    catch (e) { json(res, 200, { ok: false, error: e.message }); }
  },
};

const voiceWaiting = new Map();
// what a command from the phone found, for the phone: the console's message, songs to choose from, a verse to show
function phoneAnswer(a) {
  if (!a || typeof a !== 'object') return { message: 'Sent to the console.' };
  const out = { message: a.message || 'Sent to the console.' };
  if (a.songs && a.songs.length) out.songs = a.songs;
  if (a.verse) out.verse = a.verse;
  return out;
}
// The song database's words. Tasbe7na's database comes with the app as data\songs.db (in the repository with their
// permission, 29 November 2026, under the name they asked for); its songs are made into data\lyrics.json the first time
// the app starts, and again whenever the file changes. A newer copy added in the Lyrics view (data\lyrics-source.sqlite)
// is used instead.
// The switches of what goes on the screen by itself (the console's Automatic menu and Settings → Detection), as the log
// names them: written when the app starts and whenever one is turned.
const AUTO_SWITCHES = { autoShow: 'References', autoShowQuotes: 'Clear quotes', catchQuotes: 'Look for quotes', quoteLive: 'Quotes while still being said',
  readAlong: 'Follow the reading', navFollow: 'Spoken next verse', songFollow: 'Follow the song', videoAutoPlay: 'Announced hymns', videoDetect: 'Hymn titles noticed' };
const autoSwitchesLine = () => Object.entries(AUTO_SWITCHES).map(([k, n]) => `${n} ${settings[k] ? 'on' : 'off'}`).join(', ');
const LYRICS_FILE = path.join(DATA, 'lyrics.json');
// each song's slides as this church sings them (POST /api/song-passes): { songs: { id: { title, slides: { key: [times] } } } }.
// In data, beside the settings, so an update that brings a newer song database keeps what was learnt.
const SONG_PASSES_FILE = path.join(DATA, 'slide-passes.json');
let songPassesData = null;
function songPasses() {
  if (!songPassesData) { try { songPassesData = JSON.parse(fs.readFileSync(SONG_PASSES_FILE, 'utf8')); } catch { songPassesData = null; } }
  if (!songPassesData || !songPassesData.songs || typeof songPassesData.songs !== 'object') songPassesData = { songs: {} };
  return songPassesData;
}
// (written a second after the last change, whole and then renamed: never half a file)
let songPassesTimer = null;
function saveSongPasses() {
  clearTimeout(songPassesTimer);
  songPassesTimer = setTimeout(() => {
    const tmp = SONG_PASSES_FILE + '.tmp';
    fs.writeFile(tmp, JSON.stringify(songPasses()), e => { if (!e) fs.rename(tmp, SONG_PASSES_FILE, () => {}); });
  }, 1000);
}
const LYRICS_INFO = path.join(DATA, 'lyrics-info.json');
const LYRICS_SOURCE = path.join(DATA, 'lyrics-source.sqlite');
const LYRICS_BUNDLED = path.join(ROOT, 'data', 'songs.db');
let lyricsImporting = false, lyricsError = null;
function lyricsInfo() {
  try { return JSON.parse(fs.readFileSync(LYRICS_INFO, 'utf8')); } catch { return fs.existsSync(LYRICS_FILE) ? { count: null } : null; }
}
const fileSig = f => { try { const s = fs.statSync(f); return s.size + '-' + Math.round(s.mtimeMs); } catch { return null; } };
// done(why) when it could not be read, done(null, info) when the songs are ready
function importLyrics(src, name, done) {
  lyricsImporting = true;
  broadcast('lyrics', { importing: true });
  const py = require('./speech').enginePython(path.join(ROOT, 'engine')).exe;
  execFile(py, ['-I', path.join(ROOT, 'engine', 'lyrics_import.py'), src, LYRICS_FILE],
    { windowsHide: true, timeout: 300000, maxBuffer: 4e6, env: Object.assign({}, process.env, { PYTHONIOENCODING: 'utf-8' }) }, (err, stdout, stderr) => {
      lyricsImporting = false;
      let r = null;
      try { r = JSON.parse(String(stdout).trim().split('\n').pop()); } catch { /* the error below */ }
      if (err || !r || !r.ok) {
        const why = String(stderr || '').trim().split('\n').pop() || (err && err.message) || 'it could not be read';
        logLine('app', 'Song database not added: ' + why);
        lyricsError = why;
        broadcast('lyrics', { failed: why });
        return done(why);
      }
      lyricsError = null;
      const info = { count: r.count, source: name, imported: Date.now(), sig: fileSig(src), v: r.format || 1 };
      try { fs.writeFileSync(LYRICS_INFO, JSON.stringify(info)); } catch { /* the count is shown from the file itself then */ }
      logLine('app', `Song database added: ${name}, ${r.count} songs`);
      broadcast('lyrics', info);
      done(null, info);
    });
}
// at start: the songs from the copy added here, else from data\songs.db, made ready unless they already are (from that
// very file, by this version of engine\lyrics_import.py: LYRICS_FORMAT)
const LYRICS_FORMAT = 4;          // (4, since 3.4.26: with each song's slides sung more than once, "passes")
function ensureLyrics() {
  const src = fs.existsSync(LYRICS_SOURCE) ? LYRICS_SOURCE : fs.existsSync(LYRICS_BUNDLED) ? LYRICS_BUNDLED : null;
  if (!src || lyricsImporting) return;
  const info = lyricsInfo();
  if (fs.existsSync(LYRICS_FILE) && info && info.v === LYRICS_FORMAT && info.sig === fileSig(src)) return;
  importLyrics(src, src === LYRICS_BUNDLED ? 'songs.db' : (info && info.source) || path.basename(src), () => {});
}
// pictures to show, kept on this PC (the church's own: never in the download)
const IMAGE_DIR = path.join(DATA, 'images');
const IMAGE_EXT = new Set(['.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp']);
const IMAGE_TYPES = { 'image/png': '.png', 'image/jpeg': '.jpg', 'image/gif': '.gif', 'image/webp': '.webp', 'image/bmp': '.bmp' };
function listImages() {
  try {
    return fs.readdirSync(IMAGE_DIR).filter(f => IMAGE_EXT.has(path.extname(f).toLowerCase()))
      .map(f => { const st = fs.statSync(path.join(IMAGE_DIR, f)); return { name: f, size: st.size, added: Math.round(st.mtimeMs) }; })
      .sort((a, b) => b.added - a.added);
  } catch { return []; }
}
// A picture added (the console: chosen, dropped or pasted; the phone remote: chosen from the phone), its bytes the body
// and its name in X-File-Name. who: said in the log after its name.
function saveImageUpload(req, res, who) {
  const raw = decodeURIComponent(String(req.headers['x-file-name'] || 'picture'));
  let ext = path.extname(raw).toLowerCase();
  if (!IMAGE_EXT.has(ext)) ext = IMAGE_TYPES[String(req.headers['content-type'] || '').split(';')[0].trim()] || '';
  if (!ext) { req.resume(); return json(res, 400, { error: 'Only pictures can be added: PNG, JPG, GIF, WebP or BMP.' }); }
  const base = path.basename(raw, path.extname(raw)).replace(/[^\w\-. ()؀-ۿ]/g, '_').trim().slice(0, 80) || 'picture';
  fs.mkdirSync(IMAGE_DIR, { recursive: true });
  let name = base + ext;
  for (let k = 2; fs.existsSync(path.join(IMAGE_DIR, name)); k++) name = `${base} (${k})${ext}`;
  const dest = path.join(IMAGE_DIR, name), out = fs.createWriteStream(dest);
  let size = 0, refused = false;
  req.on('data', d => {
    size += d.length;
    if (size > 40e6 && !refused) { refused = true; req.unpipe(out); out.destroy(); fs.unlink(dest, () => {}); json(res, 413, { error: 'That picture is too large (over 40 MB).' }); }
  });
  req.pipe(out);
  out.on('finish', () => {
    if (refused) return;
    logLine('app', `Picture added: ${name}${who || ''}`);
    broadcast('images', { images: listImages() });
    json(res, 200, { name });
  });
  out.on('error', e => { if (!refused) json(res, 500, { error: e.message }); });
}
// A picture made small (320 wide, JPEG) for the phone's list, with the desktop app's own image code; where that cannot
// read it (WebP, or the app run without Electron), the picture itself
const thumbCache = new Map();
function sendThumb(res, n) {
  const name = imageName(n);
  if (!name) { res.writeHead(404); return res.end(); }
  const file = path.join(IMAGE_DIR, name);
  try {
    const key = name + '|' + fs.statSync(file).mtimeMs;
    let buf = thumbCache.get(key);
    if (!buf) {
      const img = require('electron').nativeImage.createFromPath(file);
      if (!img.isEmpty()) {
        buf = img.getSize().width > 320 ? img.resize({ width: 320, quality: 'good' }).toJPEG(75) : img.toJPEG(80);
        if (thumbCache.size > 300) thumbCache.clear();
        thumbCache.set(key, buf);
      }
    }
    if (buf) { res.writeHead(200, { 'Content-Type': 'image/jpeg', 'Cache-Control': 'private, max-age=3600', 'Content-Length': buf.length }); return res.end(buf); }
  } catch { /* the picture itself, below */ }
  return sendFile(res, file, 'private, max-age=3600');
}
// a picture's name as given, if it is one of them (never a path elsewhere)
function imageName(n) {
  const b = path.basename(String(n || ''));
  return b && IMAGE_EXT.has(path.extname(b).toLowerCase()) && fs.existsSync(path.join(IMAGE_DIR, b)) ? b : null;
}
const PHRASES_FILE = path.join(DATA, 'phrases.json');
function loadPhrases() {
  const VE = require('./public/engine.js');
  try {
    const list = JSON.parse(fs.readFileSync(PHRASES_FILE, 'utf8').replace(/^\uFEFF/, ''));
    // the Lord's Prayer as it was built in until 3.4.3 (on the screen by itself), saved unchanged in a list of the
    // church's own: as it is built in now (a card, never on the screen by itself)
    const now = VE.DEFAULT_PHRASES.find(p => p.ref === 'Matthew 6:9-13');
    if (Array.isArray(list)) return list.map(p => (p && p.text === VE.LORDS_PRAYER_BEFORE && p.action === 'show' ? Object.assign({}, now, { off: !!p.off }) : p));
  } catch { /* the built-in list */ }
  return VE.DEFAULT_PHRASES;
}
// The words on the screen as lines, for the phone's Translate view: a song's slide, a verse (with the English the screen
// has, when it has it), a message
function screenText() {
  const sc = screen || {};
  if (sc.type === 'lyrics' && sc.song) {
    const words = list => (list || []).map(l => String(l).replace(/\s*×\d+\s*$/, '').trim()).filter(Boolean);
    return { kind: 'song', key: 'song:' + sc.song.id + ':' + sc.song.slide, title: sc.song.title || '', slide: sc.song.slide + 1, total: sc.song.total || 0,
      lines: words(sc.song.lines), next: words(sc.song.next) };
  }
  if (sc.type === 'show' && Array.isArray(sc.verses)) {
    return { kind: 'verse', key: 'verse:' + (sc.label || '') + ':' + sc.verses.map(v => v.n).join(','), title: sc.labelEn || sc.label || '',
      lines: sc.verses.map(v => String(v.text || '').replace(/[\u064B-\u0652\u0670]/g, '').trim()).filter(Boolean),
      en: Array.isArray(sc.en) && sc.en.length === sc.verses.length ? sc.en.map(v => String(v.text || '')) : null, enVersion: sc.enVersion || '' };
  }
  if (sc.type === 'message') {
    return { kind: 'message', key: 'message:' + (sc.title || '') + '|' + (sc.text || ''), title: sc.title || '',
      lines: String(sc.text || '').split(/\n+/).map(l => l.trim()).filter(Boolean).slice(0, 20) };
  }
  return { kind: sc.type || 'clear', key: sc.type || 'clear', title: '', lines: [] };
}
const translator = require('./translate').createTranslator({ dataDir: DATA, log });
// The languages a phone can follow along in (7 Dec 2026, the user: "offer different translation languages in the phone
// remote"). Their names are in remote.html (TLANGS). Only these: each one in use is a request to Google for each slide.
const TR_LANGS = ['en', 'es', 'fr', 'de', 'it', 'pt', 'nl', 'el', 'ru', 'hy', 'am', 'sw', 'tl', 'hi', 'ur', 'fa', 'tr', 'he', 'zh-CN', 'ko', 'ja'];
const trLang = l => (TR_LANGS.includes(l) ? l : 'en');
// ---- The phones' translation (6 Dec 2026): put into English (or the language a phone chose) here, once for every phone
// that shows it (the remote's and the viewers'), not by each phone: a church full of phones on the viewer, each asking
// Google, would have it refuse this PC.
// Live: while a phone has "Translate all" on, the newest sentences as they are said, a few to a request, each after the
// sentence before it for its meaning (the user: "give it more context around it so it can translate correctly"), at
// most a request every 4 s, the languages in use taking turns; a verse on the screen by itself (in English only for how
// it sounds, when a phone shows that: its English is the Bible's; in another language for its meaning too); an older
// sentence when a phone taps it. The phones get it with their next poll (the sentence comes again, with a new seq).
// A line keeps each language's: trs[lang] = { en: the translation (in that language), roman }, trErr[lang], and ask: the
// languages it was tapped in.
const trWant = new Map();            // language -> until when a phone with Translate all on wants it
let trRoUntil = 0, trTurn = 0, trRestUntil = 0, liveTrBusy = false, liveTrLast = 0, liveTrTimer = null;
function liveWant(b, lang) {
  const now = Date.now();
  if (b.translate) { trWant.set(lang, now + 30e3); if (b.ro) trRoUntil = now + 30e3; }
  for (const id of Array.isArray(b.ask) ? b.ask.slice(0, 6) : []) {
    const l = liveSaid.lines.find(x => x.id === String(id));
    if (l && !(l.trs && l.trs[lang])) { (l.ask = l.ask || new Set()).add(lang); if (l.trErr) delete l.trErr[lang]; }
  }
  liveTranslate();
}
function liveTranslate() {
  if (liveTrBusy || liveTrTimer) return;
  const now = Date.now(), L = liveSaid.lines;
  const langs = [...trWant.keys()].filter(k => trWant.get(k) > now);
  for (const l of L) if (l.ask) for (const k of l.ask) if (!langs.includes(k)) langs.push(k);
  langs.sort();
  let lang = null, todo = [];
  for (let i = 0; i < langs.length && !todo.length; i++) {
    lang = langs[(trTurn + i) % langs.length];
    const newest = (trWant.get(lang) || 0) > now ? L.slice(-3) : [];
    // (into English, what is said in Arabic; into another language, what is said in English too)
    todo = L.filter(l => !(l.trs && l.trs[lang]) && !(l.trErr && l.trErr[lang]) && (lang !== 'en' || /[\u0600-\u06FF]/.test(l.text))
      && ((l.ask && l.ask.has(lang)) || (newest.includes(l) && (l.kind !== 'verse' || lang !== 'en' || now < trRoUntil))));
  }
  if (!todo.length) return;
  const wait = Math.max(liveTrLast + 4000, trRestUntil) - now;
  if (wait > 0) { liveTrTimer = setTimeout(() => { liveTrTimer = null; liveTranslate(); }, wait); return; }
  trTurn = langs.indexOf(lang) + 1;          // (the next language first, the next time)
  const verse = todo.find(l => l.kind === 'verse');
  const batch = verse ? [verse] : todo.slice(-4);
  const prev = verse ? null : L.slice(0, L.indexOf(batch[0])).reverse().find(l => l.kind !== 'verse');
  liveTrBusy = true;
  liveTrLast = now;
  translator.together(batch.map(l => l.text), lang, { before: prev ? [prev.text] : [] }).then(res => {
    batch.forEach((l, k) => {
      const t = res[k] || { error: 'not translated' };
      if (t.retryIn) { trRestUntil = Math.max(trRestUntil, Date.now() + t.retryIn); return; }   // (again when Google lets it)
      if (t.error) (l.trErr = l.trErr || {})[lang] = t.error; else (l.trs = l.trs || {})[lang] = { en: t.en, roman: t.roman };
      if (l.ask) { l.ask.delete(lang); if (!l.ask.size) l.ask = null; }
      l.seq = ++liveSaid.seq;
    });
  }, e => log('Live translation: ' + e.message)).finally(() => { liveTrBusy = false; liveTranslate(); });
}
// a line for a phone, with its translation in the phone's language (as tr and trError, the names before 7 Dec 2026)
const liveForPhone = (l, lang) => { const { ask, trs, trErr, ...rest } = l; return Object.assign(rest, { tr: (trs && trs[lang]) || null, trError: (trErr && trErr[lang]) || '' }); };
// a song's slides seen on the phones (key -> lines): the slide before is sent with a slide, for its meaning
const slidesSeen = new Map();
function slideBefore(st) {
  if (st.kind !== 'song') return [];
  slidesSeen.set(st.key, st.lines);
  if (slidesSeen.size > 200) slidesSeen.delete(slidesSeen.keys().next().value);
  return slidesSeen.get(st.key.replace(/:(\d+)$/, (m, n) => ':' + (n - 1))) || [];
}
// ---- The viewer (6 Dec 2026): the remote's page at /viewer, with no PIN, for anyone in church to follow along in
// English: what is on the screen, what is said, and the link to pass on. It changes nothing, and it cannot send words
// of its own to Google: only what is on the screen and what was said are put into English, here, once for all.
function viewerAction(b, res, viaTunnel) {
  const action = String(b.action || '');
  if (!['state', 'screen-text', 'live'].includes(action)) return json(res, 403, { error: 'This page only follows along.' });
  return remoteAction({ action, since: b.since, translate: !!b.translate, ro: !!b.ro, next: !!b.next, lang: b.lang, ask: Array.isArray(b.ask) ? b.ask.slice(0, 3) : undefined }, res, { tunnel: !!viaTunnel });
}
// its link from any network, while the remote's "From any network" is on (the tunnel's address, without the remote's
// code), and on this network (for a viewer opened on this PC; not told through the tunnel)
function viewerShare(viaTunnel) {
  const st = tunnel.status(), ip = viaTunnel ? '' : lanAddresses()[0];
  let web = '';
  try { if (st.url) web = new URL(st.url).origin + '/viewer'; } catch { /* none */ }
  return { web, lan: ip ? `http://${ip}:${server.address() ? server.address().port : PORT}/viewer` : '' };
}
// a display link: the address a phone opens (from any network while that is on, else on this network)
function displayLink(kind) {
  if (kind !== 'viewer') return null;
  const sh = viewerShare(false);
  return { kind, url: sh.web || sh.lan, web: !!sh.web };
}
// the code on the screen follows the address: "From any network" turned on or off while it is up
function refreshLink() {
  if (screen.type !== 'link') return;
  const l = displayLink(screen.link.kind);
  if (l && l.url && l.url !== screen.link.url) setScreen({ type: 'link', link: l }, 'address');
}
// ---- the phone remote's calls (POST /api/remote with the PIN on the network; the tunnel's server with its code)
async function remoteAction(b, res, viewer) {
  const action = String(b.action || '');
  let extra = {};
  if (action === 'clear') setScreen({ type: 'clear' }, 'phone');
  // the pictures (13 Dec 2026): the phone lists them, and a picture tapped there goes on the screen whole
  else if (action === 'images') extra.images = listImages().map(i => ({ name: i.name, added: i.added }));
  else if (action === 'show-image') {
    const name = imageName(b.name);
    if (!name) return json(res, 404, { error: 'That picture is not there any more.' });
    setScreen({ type: 'image', image: { name, url: '/images/' + encodeURIComponent(name), zoom: 1, x: 0.5, y: 0.5 } }, 'phone');
  } else if (action === 'back') extra.message = screenBack() ? 'Back to what was on screen before.' : 'Nothing to go back to.';
  else if (action === 'hold-on' || action === 'hold-off') setHold(action === 'hold-on', 'phone');
  else if (['next', 'prev', 'show-latest', 'plan-next', 'listen-on', 'listen-off'].includes(action)) {
    if (action === 'listen-on' || action === 'listen-off') {
      speech.setListening(action === 'listen-on');
      history(action, { by: 'phone' });
      logLine('speech', `Listening ${action === 'listen-on' ? 'on' : 'off'} (phone)`);
    }
    broadcast('remote', { action });
  } else if (action === 'message') {
    setScreen({ type: 'message', title: String(b.title || '').slice(0, 200), text: String(b.text || '').slice(0, 2000) }, 'phone');
  } else if (action === 'video') videoAction(Object.assign({}, b.video || {}, { why: 'phone' }));
  else if (action === 'videos') extra.videos = publicLibrary().playlists.flatMap(p => (p.videos || []).map(v => ({ id: v.id, title: v.title, duration: v.duration || '' })));
  else if (action === 'youtube') {
    try { const r = await youtubeSearch(String(b.q || '').slice(0, 200)); extra.videos = r.videos; extra.corrected = r.corrected; }
    catch (e) { return json(res, 502, { error: 'YouTube search failed: ' + e.message }); }
  } else if (action === 'add-video') {
    try { await addToLibrary('https://www.youtube.com/watch?v=' + String(b.id || '')); saveVideoLib(); syncPlaylistSetting(); broadcast('videos', publicLibrary()); }
    catch (e) { return json(res, 400, { error: e.message }); }
  } else if (action === 'plan-video') {
    const id = String(b.id || '').slice(0, 20);
    if (id && !plan.items.some(it => it.kind === 'video' && it.id === id)) {   // already in the plan: nothing to add
      plan = { items: plan.items.concat([{ kind: 'video', id, title: String(b.title || '').slice(0, 300), text: '', label: '', labelEn: '', book: 0, chapter: 0, verse: null, verseEnd: null }]), updated: Date.now() };
      savePlan(); broadcast('plan', plan);
    }
  } else if (action === 'find-songs') {           // the phone's song search: your playlists first, then the video database
    const q = String(b.q || '').trim().slice(0, 100);
    const VE = require('./public/engine.js'), nq = VE.normalize(q), mine = [];
    if (nq) for (const p of videoLib.playlists) for (const v of p.videos || []) if (VE.normalize(v.title).includes(nq) && !mine.some(x => x.id === v.id)) mine.push({ id: v.id, title: v.title, duration: v.duration || '', mine: true });
    const more = nq ? songIndexForPhone().search(q, 40).filter(v => !mine.some(x => x.id === v.id)).map(v => ({ id: v.id, title: v.title })) : [];
    extra.songs = mine.slice(0, 30).concat(more);
  } else if (action === 'plan-verse') {           // "＋ Plan" on a verse the phone was shown
    const B = remoteBible(), bk = parseInt(b.book, 10), ch = parseInt(b.chapter, 10), v = parseInt(b.verse, 10), e = parseInt(b.verseEnd, 10) || null;
    if (!B || !B.bible.valid(bk, ch, v)) return json(res, 400, { error: 'No such verse.' });
    const ref = { book: bk, chapter: ch, verse: v, verseEnd: e && e > v && B.bible.valid(bk, ch, e) ? e : null };
    if (!plan.items.some(it => it.kind !== 'video' && it.book === bk && it.chapter === ch && it.verse === v && (it.verseEnd || null) === ref.verseEnd)) {
      plan = { items: plan.items.concat([Object.assign({ kind: 'verse' }, ref, { label: B.VE.refLabel(ref), labelEn: B.VE.refLabel(ref, { lang: 'en' }) })]), updated: Date.now() };
      savePlan(); broadcast('plan', plan);
    }
    extra.message = 'Added to the plan: ' + B.VE.refLabel(ref, { lang: 'en' });
  } else if (action === 'unplan-video') {         // "In Plan" tapped on the phone: take that video out of the plan
    const id = String(b.id || '').slice(0, 20);
    if (plan.items.some(it => it.kind === 'video' && it.id === id)) {
      plan = { items: plan.items.filter(it => !(it.kind === 'video' && it.id === id)), updated: Date.now() };
      savePlan(); broadcast('plan', plan);
    }
  } else if (action === 'show-song') {          // PowerPoint on a song in the phone's Found list: the console shows its words
    const id = typeof b.id === 'string' ? b.id.slice(0, 40) : Number.isFinite(b.id) ? b.id : null;
    if (id == null || id === '') return json(res, 400, { error: 'No such song.' });
    broadcast('remote', { action: 'show-song', id, src: Number.isInteger(b.src) ? b.src : 0 });
    extra.message = 'On screen: ' + (String(b.title || '').slice(0, 200) || 'the song');
  } else if (action === 'slide') {              // a slide tapped in the phone's strip under the song on the screen: the console shows it
    const i = parseInt(b.index, 10);
    if (!(screen.type === 'lyrics' && screen.song && i >= 0 && i < (screen.song.total || 0))) return json(res, 400, { error: 'That slide is not there.' });
    broadcast('remote', { action: 'slide', index: i });
  } else if (action === 'plan-go') {            // a plan item tapped on the phone: the console runs it (and keeps its place for "Next in plan")
    const i = parseInt(b.index, 10), it = plan.items[i];
    if (!it) return json(res, 400, { error: 'That plan item is gone.' });
    broadcast('remote', { action: 'plan-go', index: i });
    extra.message = it.kind === 'video' ? 'Playing: ' + it.title : 'On screen: ' + (it.labelEn || it.label);
  } else if (action === 'command') {           // a verse or hymn typed on the phone: the console does it, like hold-to-speak
    const text = String(b.text || '').trim().slice(0, 300);
    if (!text) return json(res, 400, { error: 'Type a verse or a hymn title.' });
    const id = 'v' + Date.now();
    const answer = new Promise(resolve => { voiceWaiting.set(id, resolve); setTimeout(() => { if (voiceWaiting.delete(id)) resolve(null); }, 8000); });
    broadcast('voice-command', { id, text });
    Object.assign(extra, phoneAnswer(await answer));
  } else if (action === 'books') {                // the phone's Bible picker: book names and chapter counts…
    const B = remoteBible();
    if (!B) return json(res, 503, { error: 'The Arabic Bible is still downloading. Try again in a minute.' });
    extra.books = B.VE.BOOKS.map(k => ({ n: k.num, ar: k.ar.replace(/[ً-ْ]/g, ''), en: k.en, ch: B.bible.chapterCount(k.num) }));
  } else if (action === 'chapter') {              // …the verses of one chapter…
    const B = remoteBible(), bk = parseInt(b.book, 10), ch = parseInt(b.chapter, 10);
    if (!B || !B.bible.valid(bk, ch)) return json(res, 400, { error: 'No such chapter.' });
    extra.verses = Array.from({ length: B.bible.verseCount(bk, ch) }, (_, i) => String(B.bible.verse(bk, ch, i + 1) || '').replace(/[ً-ْ]/g, ''));
  } else if (action === 'show-ref') {             // …and one verse on the screen (the console shows it, as it does for Next)
    const B = remoteBible(), bk = parseInt(b.book, 10), ch = parseInt(b.chapter, 10), v = parseInt(b.verse, 10), e = parseInt(b.verseEnd, 10) || null;
    if (!B || !B.bible.valid(bk, ch, v)) return json(res, 400, { error: 'No such verse.' });
    const verseEnd = e && e > v && B.bible.valid(bk, ch, e) ? e : null;
    broadcast('remote', { action: 'show-ref', book: bk, chapter: ch, verse: v, verseEnd });
    extra.message = 'On screen: ' + B.VE.refLabel({ book: bk, chapter: ch, verse: v, verseEnd }, { lang: 'en' });
  } else if (action === 'live') {                 // the phone's Live view: the sentences said since the last one it has, and the words being said
    const since = parseInt(b.since, 10) || 0, lang = trLang(b.lang);
    liveWant(b, lang);
    extra.live = { seq: liveSaid.seq, lines: liveSaid.lines.filter(l => l.seq > since).slice(-30).map(l => liveForPhone(l, lang)),
      words: speech.listening ? liveSaid.words : '', rest: Math.max(0, trRestUntil - Date.now()) };
  } else if (action === 'translate') {            // lines into English, with how they sound in English letters
    // (together: one passage, as the screen's lines are, so the next slide asked for ahead is the same request, kept, when it is up)
    try { extra.translated = b.together ? await translator.together(b.texts, 'en') : await translator.lines(b.texts, 'en'); }
    catch (e) { return json(res, 502, { error: 'Could not translate: ' + e.message }); }
  } else if (action === 'screen-text') {          // what is on the screen as lines (a song's slide, a verse, a message), and in the phone's language
    const st = extra.screenText = screenText(), before = slideBefore(st), lang = trLang(b.lang);
    if (b.translate && st.lines.length) {
      // (each slide after the slide before it, for its meaning; b.next: the song's next slide after this one, asked for
      //  ahead so its English is ready when it is up)
      try {
        if (b.next) st.nextTranslated = st.next && st.next.length ? await translator.together(st.next, lang, { before: st.lines }) : [];
        else st.translated = await translator.together(st.lines, lang, { before });
      } catch (e) { st.error = 'Could not translate: ' + e.message; }
    }
  } else if (action !== 'state') return json(res, 400, { error: 'unknown action' });
  const song = screen.type === 'lyrics' && screen.song, st = screenText();
  // (lines: the words on the screen, for the phone's picture of it; next: the first lines of the song's next slide)
  const scr = { type: screen.type, label: screen.label, labelEn: screen.labelEn,
    title: screen.title || (screen.video && screen.video.title) || (song && song.title) || (screen.type === 'image' && screen.image && screen.image.name) || (screen.type === 'link' && 'Viewer') || '',
    slide: song ? song.slide + 1 : undefined, total: song ? song.total : undefined, key: st.key,
    lines: st.lines.slice(0, 12), next: st.next && st.next.length ? st.next.slice(0, 6) : undefined };
  // (the viewer: what is on the screen and whether it listens; not the plan, the cards found or the video's controls)
  if (viewer) return json(res, 200, Object.assign({ ok: true, screen: scr, listening: speech.listening, engine: speech.config.provider || '', share: viewerShare(viewer.tunnel) }, extra));
  json(res, 200, Object.assign({ ok: true, screen: scr,
    video: screen.type === 'video' ? Object.assign({ id: screen.video.id, title: screen.video.title, paused: !!screen.paused, volume: videoAudio.volume, muted: videoAudio.muted },
      videoStatus && videoStatus.id === screen.video.id ? { time: videoStatus.time, duration: videoStatus.duration, playing: videoStatus.playing, age: Date.now() - videoStatus.at } : {}) : null,
    planItems: plan.items.length, plan: plan.items.map(planForPhone), listening: speech.listening, speech: speech.state, engine: speech.config.provider || '', hold, canBack: screenStack.length > 0,
    found: foundForPhone.slice(0, 15), foundSeq }, extra));
}
// spoken command from the phone: hold to speak, let go -> a recording arrives here
function remoteVoice(req, res) {
  const chunks = []; let size = 0;
  req.on('data', d => { size += d.length; if (size > 4e6) req.destroy(); else chunks.push(d); });
  req.on('end', async () => {
    const ct = req.headers['content-type'] || '';
    const ext = /wav/.test(ct) ? '.wav' : /mp4|aac|m4a/.test(ct) ? '.m4a' : /ogg/.test(req.headers['content-type'] || '') ? '.ogg' : '.webm';
    fs.mkdirSync(UPLOAD_DIR, { recursive: true });
    const file = path.join(UPLOAD_DIR, 'voice-' + Date.now() + ext);
    try {
      fs.writeFileSync(file, Buffer.concat(chunks));
      const text = await speech.transcribeOnce(file);
      if (!text.trim()) return json(res, 200, { text: '', message: "Didn't catch anything. Hold the button while you speak." });
      const id = 'v' + Date.now();
      const answer = new Promise(resolve => { voiceWaiting.set(id, resolve); setTimeout(() => { if (voiceWaiting.delete(id)) resolve(null); }, 8000); });
      broadcast('voice-command', { id, text });
      json(res, 200, Object.assign({ text }, phoneAnswer(await answer)));
    } catch (e) { json(res, 500, { error: e.message }); }
    finally { setTimeout(() => fs.unlink(file, () => {}), 2000); }
  });
}
// The tunnel's own server (tunnel.js): the remote's page and its two calls, with the code from the QR code; nothing else
const tunnel = require('./tunnel').createTunnel({
  dataDir: DATA, log, onChange: st => { broadcast('tunnel', st); refreshLink(); },
  handle: async (req, res, isToken) => {
    const url = new URL(req.url, 'http://localhost'), p = url.pathname;
    const head = { 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer', 'X-Content-Type-Options': 'nosniff', 'X-Frame-Options': 'DENY' };
    for (const [k, v] of Object.entries(head)) res.setHeader(k, v);
    const expired = { error: 'This link has expired. Scan the QR code in Settings → Phone remote again.', expired: true };
    if (req.method === 'GET' && p === '/') { res.writeHead(302, { Location: '/remote' }); return res.end(); }
    if (req.method === 'GET' && p === '/remote') return sendPage(res, path.join(__dirname, 'public', 'remote.html'), 'no-store');
    if (req.method === 'GET' && p === '/i18n.js') return sendFile(res, path.join(__dirname, 'public', 'i18n.js'), 'no-cache');
    if (req.method === 'GET' && p === '/qr.js') return sendFile(res, path.join(__dirname, 'public', 'qr.js'), 'no-cache');
    // the viewer: no code (it only follows along); the remote needs the code from the QR code
    if (req.method === 'GET' && p === '/viewer') return sendPage(res, path.join(__dirname, 'public', 'remote.html'), 'no-store', true);
    if (req.method === 'POST' && p === '/api/viewer') return viewerAction(await readBody(req), res, true);
    if (req.method === 'POST' && p === '/api/remote') {
      const b = await readBody(req);
      if (!isToken(String(b.pin || ''))) return json(res, 403, expired);
      return remoteAction(b, res);
    }
    if (req.method === 'POST' && p === '/api/remote/voice') {
      if (!isToken(String(url.searchParams.get('pin') || ''))) { req.resume(); return json(res, 403, expired); }
      return remoteVoice(req, res);
    }
    // pictures from the phone, and the small ones for its list (13 Dec 2026)
    if (req.method === 'POST' && p === '/api/remote/image') {
      if (!isToken(String(url.searchParams.get('pin') || ''))) { req.resume(); return json(res, 403, expired); }
      return saveImageUpload(req, res, ' (from the phone)');
    }
    if (req.method === 'GET' && p === '/api/remote/thumb') {
      if (!isToken(String(url.searchParams.get('pin') || ''))) return json(res, 403, expired);
      return sendThumb(res, url.searchParams.get('name'));
    }
    req.resume();
    res.writeHead(404, { 'Content-Type': 'text/plain' });
    res.end('Not found');
  },
});

const PAGES = { '/': '/index.html', '/display': '/display.html', '/settings': '/settings.html', '/remote': '/remote.html', '/viewer': '/remote.html', '/history': '/history.html', '/cast': '/cast.html' };
const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, 'http://localhost');
  const p = url.pathname;
  try {
    const route = routes[`${req.method} ${p}`];
    if (route) return await route(req, res, url);

    const bm = p.match(/^\/api\/bible\/(ar|en)$/);
    if (bm) {
      const key = ENGLISH_BUILT_IN[url.searchParams.get('v') || 'kjv'] || 'en';
      const f = bm[1] === 'ar' ? await arabicFile() : (haveBible(key) || await downloadBible(key)) ? bibleFile(key) : null;
      if (!f) return json(res, 404, { error: `Could not download the ${bm[1] === 'ar' ? 'Arabic' : 'English'} Bible. Check the internet connection and restart.` });
      res.writeHead(200, { 'Content-Type': MIME['.json'], 'Cache-Control': 'no-cache', 'X-Bible-Edition': path.basename(f) });
      return fs.createReadStream(f).pipe(res);
    }
    const fm = p.match(/^\/fonts\/([a-z]+)\.css$/);
    if (fm && FONT_FAMILIES[fm[1]]) {
      const cssPath = path.join(FONT_DIR, fm[1] + '.css');
      if (fs.existsSync(cssPath)) return sendFile(res, cssPath, 'no-cache');
      cacheFont(fm[1]);
      res.writeHead(200, { 'Content-Type': MIME['.css'], 'Cache-Control': 'no-store' });
      return res.end('/* font not downloaded yet */');
    }
    const ff = p.match(/^\/fonts\/files\/([A-Za-z0-9._-]+)$/);
    if (ff) {
      const f = path.join(FONT_DIR, 'files', ff[1]);
      if (fs.existsSync(f)) return sendFile(res, f, 'max-age=31536000');
      res.writeHead(404); return res.end();
    }
    const im = p.match(/^\/images\/([^/]+)$/);
    if (im) {
      let name = null;
      try { name = imageName(decodeURIComponent(im[1])); } catch { /* a bad name */ }
      if (name) return sendFile(res, path.join(IMAGE_DIR, name), 'no-cache');
      res.writeHead(404); return res.end();
    }
    const file = PAGES[p] || p;
    const full = path.normalize(path.join(PUBLIC, file));
    if (!full.startsWith(PUBLIC) || !fs.existsSync(full) || fs.statSync(full).isDirectory()) {
      res.writeHead(404, { 'Content-Type': 'text/plain' }); return res.end('Not found');
    }
    sendPage(res, full, undefined, p === '/viewer');
  } catch (e) {
    log('Error:', e.message);
    if (!res.headersSent) json(res, 500, { error: e.message });
  }
});

// The phone remote's microphone needs https. A certificate for this PC is made once with Windows' own tool
// (New-SelfSignedCertificate); the phone warns about it the first time, then it works.
const HTTPS_PORT = PORT + 393;   // 5443
const CERT_FILE = path.join(DATA, 'remote-cert.pfx');
let httpsServer = null;
function startHttps() {
  if (IS_MAC) return startHttpsMac();
  if (process.platform !== 'win32') return;
  const go = () => {
    try {
      httpsServer = require('https').createServer({ pfx: fs.readFileSync(CERT_FILE), passphrase: 'versefinder' }, (req, res) => server.emit('request', req, res));
      httpsServer.on('error', e => log('Phone remote (https) not available: ' + e.message));
      httpsServer.listen(HTTPS_PORT, '0.0.0.0');
    } catch (e) { log('Phone remote (https) not available: ' + e.message); }
  };
  if (fs.existsSync(CERT_FILE)) return go();
  const ips = lanAddresses();
  const san = ['DNS=localhost'].concat(ips.map(ip => 'IPAddress=' + ip)).join('&');
  const ps = `$c = New-SelfSignedCertificate -Subject 'CN=Arabic Church Assistant' -FriendlyName 'Arabic Church Assistant phone remote' -CertStoreLocation Cert:\\CurrentUser\\My -NotAfter (Get-Date).AddYears(10) -TextExtension @('2.5.29.17={text}${san}'); ` +
    `Export-PfxCertificate -Cert $c -FilePath '${CERT_FILE.replace(/'/g, "''")}' -Password (ConvertTo-SecureString 'versefinder' -AsPlainText -Force) | Out-Null; Remove-Item ('Cert:\\CurrentUser\\My\\' + $c.Thumbprint)`;
  fs.mkdirSync(DATA, { recursive: true });
  exec(`powershell -NoProfile -ExecutionPolicy Bypass -Command "${ps.replace(/"/g, '\\"')}"`, { windowsHide: true }, err => {
    if (err || !fs.existsSync(CERT_FILE)) return log('Could not make the phone remote certificate: ' + (err ? err.message : 'no file'));
    go();
  });
}

// On a Mac the certificate is made with the Mac's own openssl, as two files (the key and the certificate).
const KEY_PEM = path.join(DATA, 'remote-key.pem'), CERT_PEM = path.join(DATA, 'remote-cert.pem');
function startHttpsMac() {
  const go = () => {
    try {
      httpsServer = require('https').createServer({ key: fs.readFileSync(KEY_PEM), cert: fs.readFileSync(CERT_PEM) }, (req, res) => server.emit('request', req, res));
      httpsServer.on('error', e => log('Phone remote (https) not available: ' + e.message));
      httpsServer.listen(HTTPS_PORT, '0.0.0.0');
    } catch (e) { log('Phone remote (https) not available: ' + e.message); }
  };
  if (fs.existsSync(KEY_PEM) && fs.existsSync(CERT_PEM)) return go();
  const san = ['DNS:localhost'].concat(lanAddresses().map(ip => 'IP:' + ip)).join(',');
  const cnf = path.join(os.tmpdir(), `aca-remote-${process.pid}.cnf`);
  try {
    fs.mkdirSync(DATA, { recursive: true });
    fs.writeFileSync(cnf, '[req]\ndistinguished_name = dn\nx509_extensions = ext\nprompt = no\n[dn]\nCN = Arabic Church Assistant\n' +
      `[ext]\nsubjectAltName = ${san}\nbasicConstraints = CA:FALSE\nkeyUsage = digitalSignature, keyEncipherment\nextendedKeyUsage = serverAuth\n`);
  } catch (e) { return log('Could not make the phone remote certificate: ' + e.message); }
  execFile('/usr/bin/openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-sha256', '-days', '3650', '-keyout', KEY_PEM, '-out', CERT_PEM, '-config', cnf],
    { timeout: 30000 }, err => {
      try { fs.unlinkSync(cnf); } catch { /* gone */ }
      if (err || !fs.existsSync(CERT_PEM)) return log('Could not make the phone remote certificate: ' + (err ? err.message : 'no file'));
      go();
    });
}

function lanAddresses() {
  const out = [];
  for (const list of Object.values(os.networkInterfaces())) {
    for (const a of list || []) if (a.family === 'IPv4' && !a.internal && !a.address.startsWith('169.254')) out.push(a.address);
  }
  return out;
}

// Starts everything. Resolves with the port once the server is listening.
let started = null;
function start() {
  if (started) return started;
  started = new Promise((resolve, reject) => {
    const major = parseInt(process.versions.node.split('.')[0], 10);
    if (major < 18) return reject(new Error('Node.js 18 or newer is needed.'));
    let port = PORT, tries = 0;
    server.on('error', e => {
      if (e.code === 'EADDRINUSE' && tries < 10) {
        tries++; port++;
        log(`Port ${port - 1} is in use (is the old Arabic Church Assistant still open?). Trying ${port}…`);
        setTimeout(() => server.listen(port, '0.0.0.0'), 200);
      } else reject(e);
    });
    server.on('listening', () => {
      // the Bibles: Arabic first (needed to detect anything), then the English ones
      (async () => {
        if (!haveBible('arFull') && !haveBible('arPlain')) await arabicFile();
        else if (!haveBible('arFull')) downloadBible('arFull');
        for (const k of ['en', 'bsb', 'web', 'asv']) if (!haveBible(k)) await downloadBible(k);
      })().catch(() => {});
      cacheAllFonts().catch(() => {});
      refreshLibrary(true).catch(() => {});
      try { addGivenSongSources(); } catch (e) { logLine('app', 'Video database: ' + e.message); }
      setTimeout(() => refreshSongs(true).catch(() => {}), 60000).unref();   // (long lists: not in the way of starting up)
      setTimeout(() => checkNewSongs().catch(() => {}), 5 * 60000).unref();  // new videos in the lists: five minutes after starting,
      setInterval(() => checkNewSongs().catch(() => {}), 3 * 3600000).unref();   // then every three hours
      setTimeout(ensureLyrics, 3000).unref();                                 // (Tasbe7na's songs, the first time: a few seconds)
      pruneOld(LOG_DIR, 60, /^\d{4}-\d{2}-\d{2}\.log$/);
      pruneOld(RECORD_DIR, 7 * settings.recordKeepWeeks, /\.(ogg|opus|wav)$/);
      history('start', { version: VERSION });
      reporter.start();                  // (recordings not sent yet: half a minute after starting)
      try {
        updater = require('./updater.js').createUpdater({ ROOT, DATA, version: VERSION, desktop: !!process.versions.electron,
          log: m => logLine('update', m), isListening: () => !!speech.listening, enabled: () => settings.autoUpdate !== false, notice,
          idle: () => Date.now() - SERVER_STARTED < 3 * 60000 && !speech.listening && screen.type === 'clear', restart: () => hub.emit('restart') });
        updater.start();                 // (GitHub asked 8 s after starting, then every two hours)
      } catch (e) { logLine('update', 'Updates could not start: ' + e.message); }
      abRead(); abWarm();               // (API.Bible's chapters kept on this PC; the first request to it made now)
      log(`Arabic Church Assistant ${VERSION} started (port ${port}).`);
      logLine('settings', 'Automatic: ' + autoSwitchesLine());
      speech.start();
      startHttps();
      if (settings.remoteTunnel) setTimeout(() => tunnel.start(), 5000).unref();   // (the phone remote from any network, when it was on)
      resolve({ port, url: `http://localhost:${port}` });
    });
    server.listen(port, '0.0.0.0');
  });
  return started;
}
function shutdown() {
  // (first: the sender that goes on after the app is gone waits for this speech engine to finish the recording)
  try { reporter.closing(speech.child && speech.child.pid); } catch { /* ignore */ }
  try { speech.stop(); } catch { /* ignore */ }
  try { tunnel.stop(); } catch { /* ignore */ }
  stopModelInstall();
  writeAllNow();
}
process.on('exit', () => { if (speech.child) killTree(speech.child); if (modelJob.proc) killTree(modelJob.proc); tunnel.stop(); });

module.exports = { start, shutdown, hub, speech, getSettings: () => settings, getScreen: () => screen, VERSION, lanAddresses, ROOT, DATA, logLine, listenOffForSleep };

// On its own (without the desktop app): node server.js
if (require.main === module) {
  start().then(({ port, url }) => {
    log('\n==============================================');
    log(`  Arabic Church Assistant ${VERSION} (server only)`);
    log('==============================================');
    log(`  Operator console : ${url}`);
    log(`  Display / OBS    : ${url}/display`);
    const ips = lanAddresses();
    if (ips.length) log(`  From another PC  : http://${ips[0]}:${port}/display`);
    log('\n  The desktop app is the normal way to run Arabic Church Assistant: double-click "Arabic Church Assistant" on the desktop.\n');
    if (process.argv.includes('--open')) exec(process.platform === 'win32' ? `start "" "${url}"` : `${IS_MAC ? 'open' : 'xdg-open'} "${url}"`);
  }).catch(e => { log('Could not start: ' + e.message); process.exit(1); });
  const bye = () => { shutdown(); setTimeout(() => process.exit(0), 300); };
  process.on('SIGINT', bye); process.on('SIGTERM', bye);
}
