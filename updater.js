'use strict';
// Updates by themselves (Settings -> About -> "Update by itself", on unless turned off). While the app runs it asks
// GitHub for the newest release, soon after starting and then every two hours.
// Windows: a newer one's Update zip (the program's own files, about 20 MB, the same zip a church would extract by hand)
// is downloaded when the app is not listening, checked against the SHA-256 the release gives for it, and unpacked in
// data\updates. It goes in the next time the app opens, before anything else is loaded (or at once with Restart now):
// every file it replaces is kept first and put back if anything goes wrong, and the app starts again on the new files.
// Mac: a signed app can't have its files changed one by one, so the whole new app comes: the release's zip for this
// Mac's kind of chip (220-260 MB, downloaded only while the app is not listening, and going on from where it stopped the
// next time). It is checked against the release's SHA-256, unpacked with ditto in data/updates and checked by macOS
// itself: signed and unchanged since, by the same developer as this app, accepted by Gatekeeper, new enough for this
// Mac. It goes in as the app closes, or at once with Update now (the new one opens by itself): the app's Contents folder
// is swapped for the new one's, so it stays the same app in Applications and in the Dock. The old one's files are kept
// until the new one has started.
// Never in a folder that is a git checkout (the developer's own), nor where the files can't be written; then, and for a
// release with nothing for this computer, the console says a new version is out, with its download page.
const fs = require('fs'), fsp = fs.promises, path = require('path'), zlib = require('zlib'), crypto = require('crypto');
const { execFile, execFileSync } = require('child_process');
const { promisify } = require('util');
const inflateRaw = promisify(zlib.inflateRaw);

const REPO = 'SamehFaragallah/arabic-church-assistant';
const API = (process.env.ACA_UPDATE_API || `https://api.github.com/repos/${REPO}`).replace(/\/+$/, '');
// asked 8 s after the app opens (1 Dec 2026: at a minute and a half, an app opened and closed again never asked, and the
// update came only with Check now), then every 2 hours
const FIRST = 8 * 1000, EVERY = 2 * 3600000;

const sleep = ms => new Promise(r => setTimeout(r, ms));
const p2 = n => String(n).padStart(2, '0');
// is version a newer than b ("3.4.10" > "3.4.9")
function newer(a, b) {
  const x = String(a || '').replace(/^v/, '').split(/[.-]/).map(n => parseInt(n, 10) || 0);
  const y = String(b || '').replace(/^v/, '').split(/[.-]/).map(n => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0);
  return false;
}
function readJson(p, dflt) { try { return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, '')); } catch { return dflt; } }
function writeJson(p, v) {
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p + '.tmp', JSON.stringify(v, null, 1));
  fs.renameSync(p + '.tmp', p);
}
const rm = p => { try { fs.rmSync(p, { recursive: true, force: true }); } catch { /* gone */ } };
function where(DATA) {
  const U = path.join(DATA, 'updates');
  return { U, STAGED: path.join(U, 'staged.json'), APPLIED: path.join(U, 'applied.json'), FAILED: path.join(U, 'failed.json') };
}
const isGit = ROOT => fs.existsSync(path.join(ROOT, '.git'));
function versionIn(ROOT) { try { return JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8')).version || '0'; } catch { return '0'; } }
function writable(dir) {
  const probe = path.join(dir, `.update-probe-${process.pid}`);
  try { fs.writeFileSync(probe, ''); fs.unlinkSync(probe); return true; } catch { return false; }
}
// a path inside the app's folder, from the zip: never absolute, never "..", never into the data folder's own records
function safeRel(name) {
  const n = String(name).replace(/\\/g, '/');
  if (!n || n.startsWith('/') || /^[a-zA-Z]:/.test(n) || n.split('/').some(s => s === '' || s === '.' || s === '..')) return null;
  if (/^(data\/(updates|history|logs|recordings|reports|images)\/|settings\.json$|\.git\/)/i.test(n)) return null;
  return n;
}
function logTo(DATA, msg) {
  try {
    const d = new Date(), dir = path.join(DATA, 'logs');
    fs.mkdirSync(dir, { recursive: true });
    fs.appendFileSync(path.join(dir, `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}.log`),
      `${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}  update  ${msg}\n`);
  } catch { /* the log is a nice-to-have */ }
}

// the zip's files (stored or deflated; our Update zips are well under 4 GB): [{ name, data }]
async function unzip(buf) {
  let end = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 22 - 65535); i--) if (buf.readUInt32LE(i) === 0x06054b50) { end = i; break; }
  if (end < 0) throw new Error('not a zip file');
  const count = buf.readUInt16LE(end + 10), out = [];
  let p = buf.readUInt32LE(end + 16);
  for (let i = 0; i < count; i++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error('the zip is damaged');
    const flags = buf.readUInt16LE(p + 8), method = buf.readUInt16LE(p + 10), crc = buf.readUInt32LE(p + 16);
    const csize = buf.readUInt32LE(p + 20), usize = buf.readUInt32LE(p + 24);
    const nlen = buf.readUInt16LE(p + 28), elen = buf.readUInt16LE(p + 30), clen = buf.readUInt16LE(p + 32), at = buf.readUInt32LE(p + 42);
    const name = buf.toString(flags & 0x800 ? 'utf8' : 'latin1', p + 46, p + 46 + nlen);
    p += 46 + nlen + elen + clen;
    if (name.endsWith('/') || name.endsWith('\\')) continue;
    if (buf.readUInt32LE(at) !== 0x04034b50) throw new Error('the zip is damaged');
    const start = at + 30 + buf.readUInt16LE(at + 26) + buf.readUInt16LE(at + 28);
    const raw = buf.subarray(start, start + csize);
    const data = method === 0 ? Buffer.from(raw) : method === 8 ? await inflateRaw(raw) : null;
    if (!data) throw new Error(`${name}: packed in a way this app can't read (${method})`);
    if (data.length !== usize) throw new Error(`${name} came out the wrong size`);
    if (typeof zlib.crc32 === 'function' && (zlib.crc32(data) >>> 0) !== crc) throw new Error(`${name} came out different`);
    out.push({ name, data });
  }
  return out;
}

// is the file already the same as the new one
function same(a, b) {
  try { return fs.statSync(a).size === fs.statSync(b).size && fs.readFileSync(a).equals(fs.readFileSync(b)); } catch { return false; }
}
// a file still open in a program that is closing (the launcher that started this app): tried again for 3 seconds
function copyWaiting(from, to) {
  for (let i = 0; ; i++) {
    try { return fs.copyFileSync(from, to); } catch (e) {
      if (i >= 15 || !['EBUSY', 'EPERM', 'EACCES'].includes(e.code)) throw e;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 200);
    }
  }
}
// an update that could not be put in: said in the log, and tried again when the app next looks (three times in all)
function dropStaged(F, DATA, st, why) {
  logTo(DATA, `The update to ${st.version} was not put in: ${why}`);
  const before = readJson(F.FAILED, null);
  writeJson(F.FAILED, { version: st.version, why, at: Date.now(), tries: (before && before.version === st.version ? before.tries || 1 : 0) + 1 });
  rm(F.STAGED); rm(path.join(F.U, st.version));
  return null;
}

// ------------------------------------------------------------------------------------------------ when the app opens
// (electron\main.js, before anything else is loaded) an update downloaded before goes in: { from, to, relaunch } or null
function applyStaged({ ROOT, DATA }) {
  const F = where(DATA), st = readJson(F.STAGED, null);
  if (!st || !st.version || !Array.isArray(st.files)) return null;
  const cur = versionIn(ROOT), dir = path.join(F.U, st.version, 'files');
  const drop = why => dropStaged(F, DATA, st, why);
  if (!newer(st.version, cur)) { rm(F.STAGED); rm(path.join(F.U, st.version)); return null; }   // (put in already, by hand)
  if (isGit(ROOT)) return drop('this folder is a git checkout');
  if (!writable(ROOT)) return drop("the app's folder can't be written to");
  const files = st.files.map(safeRel);
  if (files.some(f => !f || !fs.existsSync(path.join(dir, f)))) return drop('the downloaded files are not all there');
  const backup = path.join(F.U, 'before-' + st.version), done = [];
  let now = '';
  rm(backup);
  try {
    for (const rel of files) {
      const to = path.join(ROOT, rel), from = path.join(dir, rel);
      now = rel;
      if (same(from, to)) continue;              // (unchanged: the launcher, songs.db…)
      if (fs.existsSync(to)) { fs.mkdirSync(path.dirname(path.join(backup, rel)), { recursive: true }); fs.copyFileSync(to, path.join(backup, rel)); }
      done.push(rel);
      fs.mkdirSync(path.dirname(to), { recursive: true });
      copyWaiting(from, to);
    }
  } catch (e) {
    for (const rel of done) {                    // everything back as it was
      const b = path.join(backup, rel), to = path.join(ROOT, rel);
      try { if (fs.existsSync(b)) fs.copyFileSync(b, to); else fs.rmSync(to, { force: true }); } catch { /* as far as it goes */ }
    }
    return drop(`${now} could not be replaced (${e.code || e.message}); the files it had replaced are back`);
  }
  writeJson(F.APPLIED, { from: cur, to: st.version, at: Date.now(), files: files.length, shown: false });
  rm(F.STAGED); rm(path.join(F.U, st.version)); rm(F.FAILED);
  for (const d of fs.readdirSync(F.U)) if (d.startsWith('before-') && d !== 'before-' + st.version) rm(path.join(F.U, d));   // (the last one kept)
  logTo(DATA, `Updated from ${cur} to ${st.version} (${files.length} files); the files it replaced are in data\\updates\\before-${st.version}`);
  return { from: cur, to: st.version, relaunch: true };
}

// ------------------------------------------------------------------------------------------------ the Mac app
// the app this program runs in (…/Arabic Church Assistant.app), or null
function macBundle(execPath = process.execPath) {
  const b = path.resolve(execPath, '../../..');
  return /\.app$/i.test(b) ? b : null;
}
const canWrite = p => { try { fs.accessSync(p, fs.constants.W_OK); return true; } catch { return false; } };
// a path as the log says it: the Mac user's own folder as ~ (the log goes to the developer with the reports)
const tilde = p => String(p).replace(/\/Users\/[^/\s]+/g, '~');
// what keeps this Mac app from updating itself ('' when nothing does)
function macWhy(app, ROOT) {
  if (!app) return "the app's own folder was not found";
  if (!String(ROOT).startsWith(path.join(app, 'Contents') + path.sep)) return 'this is not the app as it is released';   // (run with electron)
  if (/\/AppTranslocation\//.test(app)) return 'move the app into Applications, then open it from there';   // (macOS runs it from a copy it can't change)
  if (!canWrite(app) || !canWrite(path.join(app, 'Contents'))) return "this Mac user can't change the app";
  return '';
}
// a new Mac app is downloaded and waiting to go in
function macStaged(DATA, ROOT) {
  const F = where(DATA), st = readJson(F.STAGED, null);
  return !!(st && st.mac && st.app && newer(st.version, versionIn(ROOT))
    && fs.existsSync(path.join(F.U, st.version, path.basename(String(st.app)), 'Contents', 'Info.plist')));
}
// (electron/main.js, as the app closes, or as it opens when it couldn't then) the new app takes this one's place:
// { from, to, relaunch } or null. The Contents folder is swapped for the new one's (two moves on the same disk: a moment);
// the old one goes into data/updates, and is put back if the new one can't go in.
function applyStagedMac({ ROOT, DATA, bundle }) {
  const F = where(DATA), st = readJson(F.STAGED, null);
  if (!st || !st.mac || !st.version) return null;
  const cur = versionIn(ROOT), dir = path.join(F.U, st.version);
  if (!newer(st.version, cur)) { rm(F.STAGED); rm(dir); return null; }        // (put in already, by hand)
  const app = bundle || macBundle(), drop = why => dropStaged(F, DATA, st, why);
  const stop = macWhy(app, ROOT);
  if (stop) return drop(stop);
  const fresh = path.join(dir, path.basename(String(st.app || '')), 'Contents'), old = path.join(app, 'Contents');
  if (!st.app || !fs.existsSync(path.join(fresh, 'Info.plist'))) return drop('the downloaded app is not all there');
  let aside = path.join(F.U, 'before-' + st.version);
  const moveAside = () => { rm(aside); fs.mkdirSync(aside, { recursive: true }); fs.renameSync(old, path.join(aside, 'Contents')); };
  try { moveAside(); } catch (e) {
    rm(aside);
    if (e.code !== 'EXDEV') return drop(`the app could not be changed (${e.code || e.message})`);
    aside = path.join(path.dirname(app), `.${path.basename(app)}-before-${st.version}`);    // (the app is on another disk: next to it, hidden)
    try { moveAside(); } catch (e2) { rm(aside); return drop(`the app could not be changed (${e2.code || e2.message})`); }
  }
  try {
    try { fs.renameSync(fresh, old); } catch (e) { if (e.code !== 'EXDEV') throw e; execFileSync('/usr/bin/ditto', [fresh, old]); }
  } catch (e) {
    rm(old);                                     // (whatever got there) and the old one back
    try { fs.renameSync(path.join(aside, 'Contents'), old); } catch { logTo(DATA, `The old app could not be put back either: its Contents folder is in ${tilde(aside)}`); }
    return drop(`the new app could not be put in (${e.code || e.message}); the old one is back`);
  }
  writeJson(F.APPLIED, { from: cur, to: st.version, at: Date.now(), mac: true, aside, shown: false });
  rm(F.STAGED); rm(dir); rm(F.FAILED);
  logTo(DATA, `Updated from ${cur} to ${st.version}: the new app is in ${tilde(app)} (the old one's files are in ${tilde(aside)} until it has started)`);
  return { from: cur, to: st.version, relaunch: true };
}
// a macOS tool's answer: { code, out, err }
function runCmd(cmd, args, ms = 120000) {
  return new Promise(res => execFile(cmd, args, { timeout: ms, maxBuffer: 8 << 20 }, (e, out, err) =>
    res({ code: e ? (typeof e.code === 'number' ? e.code : 1) : 0, out: String(out || ''), err: String(err || (e ? e.message : '')) })));
}

// ------------------------------------------------------------------------------------------------ while the app runs
// o: { ROOT, DATA, version, desktop, log(line), isListening(), enabled(), notice(key, message, action, ms), idle(), restart() }
//   idle(): the app was opened a moment ago and nothing is going on (not listening, nothing on the screen): an update found
//   then goes in at once (the app restarts by itself in about a second), instead of waiting for the next time it opens
//   (tests: o.platform, o.arch, o.bundle and o.run(cmd, args, ms) stand in for this computer's)
function createUpdater(o) {
  const F = where(o.DATA);
  const platform = o.platform || process.platform, mac = platform === 'darwin', run = o.run || runCmd;
  const app = mac ? (o.bundle !== undefined ? o.bundle : macBundle()) : null;
  const why = !o.desktop ? 'updates go in by themselves in the desktop app' : isGit(o.ROOT) ? 'this folder is a git checkout: updated with git'
    : mac ? macWhy(app, o.ROOT) : platform !== 'win32' || !writable(o.ROOT) ? "the app's folder can't be written to" : '';
  const canApply = !why;
  const S = { state: 'idle', current: o.version, latest: null, ready: null, page: null, error: null, checkedAt: null, progress: null, canApply, why, mac };
  let busy = false, timer = null, team0 = null;
  const st0 = readJson(F.STAGED, null);
  if (st0 && newer(st0.version, o.version)) Object.assign(S, { state: 'ready', ready: st0.version });
  const ap = readJson(F.APPLIED, null);                 // the update put in as the app opened: said once
  if (ap && !ap.shown && ap.to === o.version) {
    setTimeout(() => o.notice('update', `Updated to ${ap.to} (it was ${ap.from}).`, null, 10000), 4000).unref();
    ap.shown = true;
    try { writeJson(F.APPLIED, ap); } catch { /* said again next time */ }
  }
  // the old Mac app's files, once the new one runs (only a folder this updater made)
  if (ap && ap.mac && ap.to === o.version && ap.aside && /^(before-|\..+\.app-before-)[\d.]+$/.test(path.basename(ap.aside)) && fs.existsSync(ap.aside)) {
    setTimeout(() => fsp.rm(ap.aside, { recursive: true, force: true }).then(() => o.log(`The files of ${ap.from} are removed`),
      e => o.log(`The files of ${ap.from} could not be removed: ${e.message}`)), 20000).unref();
  }

  async function get(url, json) {
    const ctl = new AbortController(), t = setTimeout(() => ctl.abort(), json ? 30000 : 15 * 60000);
    try {
      const res = await fetch(url, { signal: ctl.signal, headers: { Accept: json ? 'application/vnd.github+json' : 'application/octet-stream',
        'User-Agent': `ArabicChurchAssistant/${o.version}` } });
      if (!res.ok) throw new Error(`${res.status} from ${new URL(url).host}`);
      return json ? res.json() : Buffer.from(await res.arrayBuffer());
    } catch (e) { throw new Error(e.name === 'AbortError' ? 'no answer' : (e.cause && (e.cause.code || e.cause.message)) || e.message); }
    finally { clearTimeout(t); }
  }
  // a big file into file, going on from where an earlier try stopped (GitHub's downloads take a range); it waits while
  // the app listens, and gives up after two minutes with nothing coming. Its SHA-256
  async function fetchTo(url, file, size) {
    let have = 0;
    try { have = fs.statSync(file).size; } catch { /* from the start */ }
    if (have > size) { rm(file); have = 0; }
    const h = crypto.createHash('sha256');
    const hashPart = async () => { for await (const c of fs.createReadStream(file)) h.update(c); };
    if (have && have === size) { await hashPart(); return h.digest('hex'); }
    const ctl = new AbortController();
    let t = null;
    const idle = () => { clearTimeout(t); t = setTimeout(() => ctl.abort(), 120000); };
    try {
      idle();
      const res = await fetch(url, { signal: ctl.signal, headers: { Accept: 'application/octet-stream',
        'User-Agent': `ArabicChurchAssistant/${o.version}`, ...(have ? { Range: `bytes=${have}-` } : {}) } });
      if (!res.ok) throw new Error(`${res.status} from ${new URL(url).host}`);
      if (res.status === 206) {
        if (!new RegExp(`^bytes ${have}-`).test(res.headers.get('content-range') || '')) { rm(file); throw new Error('the download could not go on from where it stopped'); }
        await hashPart();
      } else have = 0;                                  // (from the start after all)
      const fh = await fsp.open(file, have ? 'a' : 'w');
      let got = have;
      try {
        for await (const c of res.body) {
          idle();
          h.update(c);
          await fh.write(c);
          got += c.length;
          S.progress = size ? Math.min(99, Math.floor(got * 100 / size)) : null;
          if (o.isListening()) {                       // (not while listening: it waits, and goes on after)
            clearTimeout(t);
            S.state = 'waiting';
            while (o.isListening()) await sleep(15000);
            S.state = 'downloading';
            idle();
          }
        }
      } finally { await fh.close(); }
      if (size && got !== size) throw new Error(`the download stopped after ${Math.round(got / 1048576)} of ${Math.round(size / 1048576)} MB`);
      return h.digest('hex');
    } catch (e) { throw new Error(e.name === 'AbortError' ? 'no answer' : (e.cause && (e.cause.code || e.cause.message)) || e.message); }
    finally { clearTimeout(t); }
  }
  // the newest release for this computer: a Mac's is the newest tagged …-mac, Windows' the newest without it (GitHub's
  // "latest" can be a Mac release, published after the Windows one)
  async function newest() {
    const list = await get(`${API}/releases?per_page=30`, true);
    let best = null;
    for (const x of Array.isArray(list) ? list : []) {
      const tag = String(x.tag_name || '');
      if (x.draft || x.prerelease || /-mac$/i.test(tag) !== mac) continue;
      const version = tag.replace(/^v/i, '').replace(/-mac$/i, '');
      if (!best || newer(version, best.version)) best = { version, assets: x.assets || [], body: x.body || '', page: x.html_url };
    }
    return best;
  }
  // what a file of the release must hash to: its "`name`: `SHA-256`" line in the release's notes, else what GitHub says
  function shaOf(rel, asset) {
    const esc = asset.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const m = new RegExp('`' + esc + '`\\s*:\\s*`([0-9A-Fa-f]{64})`').exec(rel.body);
    const digest = /^sha256:([0-9a-f]{64})$/i.exec(asset.digest || '');
    const sha = (m && m[1]) || (digest && digest[1]);
    return sha ? sha.toLowerCase() : null;
  }
  // what to download and what it must hash to. Windows: the Update zip, from the release's …-Update.json, else its notes;
  // a Mac: the whole app, for its kind of chip
  async function plan(rel) {
    const byName = n => rel.assets.find(a => a.name === n);
    if (mac) {
      const zip = rel.assets.find(a => ((o.arch || process.arch) === 'arm64' ? /-Mac-AppleSilicon\.zip$/i : /-Mac-Intel\.zip$/i).test(a.name));
      const sha = zip && shaOf(rel, zip);
      return sha ? { url: zip.browser_download_url, name: zip.name, size: zip.size, sha256: sha, from: null } : null;
    }
    const manifest = rel.assets.find(a => /-Update\.json$/i.test(a.name));
    if (manifest) {
      const m = await get(manifest.browser_download_url, true);
      const zip = m && byName(m.zip);
      if (zip && /^[0-9a-f]{64}$/i.test(m.sha256 || '') && m.version === rel.version) {
        return { url: zip.browser_download_url, name: zip.name, size: zip.size, sha256: m.sha256.toLowerCase(), from: m.from || null };
      }
    }
    const zip = rel.assets.find(a => /-Update\.zip$/i.test(a.name));
    const sha = zip && shaOf(rel, zip);
    return sha ? { url: zip.browser_download_url, name: zip.name, size: zip.size, sha256: sha, from: null } : null;
  }
  function outThere(rel, how) {
    S.state = 'manual';
    o.notice('update', `Version ${rel.version} is out${how ? ` (${how})` : ''}. Download it from GitHub.`, { label: 'Open the download page', open: rel.page });
  }
  // a version that can never go in on this computer (not asked again until Check now)
  function refuse(version, why) { writeJson(F.FAILED, { version, why, at: Date.now(), tries: 3 }); }

  // Windows: the Update zip's files, unpacked in data\updates\<version>\files
  async function stageFiles(rel, p) {
    const zip = await get(p.url, false);
    const sha = crypto.createHash('sha256').update(zip).digest('hex');
    if (sha !== p.sha256) throw new Error(`the download came out different from the release (${sha.slice(0, 12)}…)`);
    const dir = path.join(F.U, rel.version, 'files'), files = [];
    rm(path.join(F.U, rel.version));
    for (const e of await unzip(zip)) {
      if (/^UPDATE-[^/\\]*\.txt$/i.test(e.name)) continue;          // (what to do by hand: nothing to do here)
      const rel2 = safeRel(e.name);
      if (!rel2) { o.log(`Left out of the update: ${e.name}`); continue; }
      await fsp.mkdir(path.dirname(path.join(dir, rel2)), { recursive: true });
      await fsp.writeFile(path.join(dir, rel2), e.data);
      files.push(rel2);
    }
    if (!files.length) throw new Error('the update package is empty');
    writeJson(F.STAGED, { version: rel.version, files, at: Date.now(), sha256: sha });
    return `${files.length} files`;
  }
  // a Mac: the new app, unpacked in data/updates/<version> and checked
  async function stageMac(rel, p) {
    await fsp.mkdir(F.U, { recursive: true });
    const part = path.join(F.U, p.name + '.part');
    const sha = await fetchTo(p.url, part, p.size);
    if (sha !== p.sha256) { rm(part); throw new Error(`the download came out different from the release (${sha.slice(0, 12)}…)`); }
    S.state = 'verifying';
    const dir = path.join(F.U, rel.version);
    rm(dir);
    await fsp.mkdir(dir, { recursive: true });
    const x = await run('/usr/bin/ditto', ['-x', '-k', part, dir], 600000);
    rm(part);
    if (x.code !== 0) { rm(dir); throw new Error('the zip could not be unpacked' + said(x)); }
    const apps = fs.readdirSync(dir).filter(n => /\.app$/i.test(n));
    const bad = apps.length !== 1 ? 'the zip has no app in it' : await macCheck(path.join(dir, apps[0]), rel.version);
    if (bad) { rm(dir); refuse(rel.version, bad); throw new Error(bad); }
    const before = readJson(F.STAGED, null);              // (an older one still waiting is not needed now)
    if (before && before.version && before.version !== rel.version) rm(path.join(F.U, before.version));
    writeJson(F.STAGED, { version: rel.version, mac: true, app: apps[0], at: Date.now(), sha256: sha });
    return 'the whole app';
  }
  // what is wrong with the new Mac app (null: nothing): its version, the same app, new enough for this Mac, and macOS's own
  // checks (signed and unchanged since, by the same developer as this one, accepted by Gatekeeper)
  async function macCheck(fresh, version) {
    if (versionIn(path.join(fresh, path.relative(app, o.ROOT))) !== version) return `the app in it is not version ${version}`;
    const info = path.join(fresh, 'Contents', 'Info.plist');
    const [id, idHere, need, have] = await Promise.all([plist(info, 'CFBundleIdentifier'), plist(path.join(app, 'Contents', 'Info.plist'), 'CFBundleIdentifier'),
      plist(info, 'LSMinimumSystemVersion'), run('/usr/bin/sw_vers', ['-productVersion']).then(r => r.out.trim())]);
    if (!id || id !== idHere) return 'the zip has a different app in it';
    if (need && have && newer(need, have)) return `it needs macOS ${need} or newer (this Mac has ${have})`;
    const v = await run('/usr/bin/codesign', ['--verify', '--deep', '--strict', fresh], 600000);
    if (v.code !== 0) return "macOS says the new app's signature is not right" + said(v);
    if (await team(fresh) !== team0) return 'the new app is not signed by the same developer';
    const g = await run('/usr/sbin/spctl', ['--assess', '--type', 'execute', fresh], 600000);
    if (g.code !== 0) return "macOS's Gatekeeper does not accept the new app" + said(g);
    return null;
  }
  const plist = (file, key) => run('/usr/libexec/PlistBuddy', ['-c', `Print :${key}`, file]).then(r => (r.code === 0 ? r.out.trim() : ''));
  const said = r => { const l = tilde(String(r.err || '').trim().split('\n').pop()); return l ? ` (${l.slice(0, 140)})` : ''; };
  // the developer an app is signed by (null: not signed by one)
  async function team(p) {
    const r = await run('/usr/bin/codesign', ['-dv', '--verbose=2', p]);
    const m = /^TeamIdentifier=(\w+)\s*$/m.exec(`${r.err}\n${r.out}`);
    return m ? m[1] : null;
  }

  async function check(byHand) {
    if (busy) return status();
    if (!byHand && !o.enabled()) return status();
    busy = true;
    Object.assign(S, { state: 'checking', error: null, progress: null });
    try {
      const rel = await newest();
      Object.assign(S, { checkedAt: Date.now(), latest: rel ? rel.version : null, page: rel ? rel.page : null });
      if (!rel || !newer(rel.version, o.version)) { S.state = S.ready ? 'ready' : 'current'; return status(); }
      if (S.ready === rel.version) { S.state = 'ready'; return status(); }
      const failed = readJson(F.FAILED, null);           // (Check now tries again)
      if (!byHand && failed && failed.version === rel.version && (failed.tries || 1) >= 3) { Object.assign(S, { state: 'error', error: `${rel.version} could not be put in: ${failed.why}` }); return status(); }
      if (!canApply) { outThere(rel, mac ? why : ''); return status(); }
      if (mac && !(team0 = team0 || await team(app))) {    // (the developer's own build: the new one can't be checked against it)
        S.why = 'this copy of the app is not signed';
        outThere(rel, S.why);
        return status();
      }
      const p = await plan(rel);
      if (!p) { outThere(rel, mac ? 'there is no zip for this Mac in it' : 'it has no update package'); return status(); }
      if (p.from && newer(p.from, o.version)) { outThere(rel, `its update needs ${p.from} or newer`); return status(); }
      while (o.isListening()) { S.state = 'waiting'; await sleep(60000); }     // (not while listening)
      S.state = 'downloading';
      o.log(`Downloading version ${rel.version} (${p.name}, ${(p.size / 1048576).toFixed(1)} MB)`);
      const what = mac ? await stageMac(rel, p) : await stageFiles(rel, p);
      Object.assign(S, { state: 'ready', ready: rel.version, progress: null });
      if (!byHand && o.idle && o.idle()) {
        o.log(`Version ${rel.version} is ready (${what}): putting it in now (the app was opened a moment ago and is not in use)`);
        o.notice('update', `Updating to ${rel.version}…`);
        setTimeout(() => o.restart(), 1200);
        return status();
      }
      o.log(`Version ${rel.version} is ready (${what}): it goes in the next time the app opens`);
      o.notice('update', `Version ${rel.version} is ready. It goes in the next time the app opens.`, { label: mac ? 'Update now' : 'Restart now', post: '/api/update/restart' });
    } catch (e) {
      Object.assign(S, { state: 'error', error: String(e.message || e).slice(0, 200), progress: null });
      o.log('Could not update: ' + S.error);
    } finally { busy = false; }
    return status();
  }
  function status() { return Object.assign({ enabled: o.enabled() }, S); }
  function start() {
    const go = () => { check(false).catch(() => {}); };
    setTimeout(go, FIRST).unref();
    timer = setInterval(go, EVERY);
    timer.unref();
  }
  return { start, check, status };
}

module.exports = { applyStaged, applyStagedMac, macStaged, macBundle, createUpdater, newer, unzip, safeRel };
