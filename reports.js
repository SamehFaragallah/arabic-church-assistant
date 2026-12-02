'use strict';
// Reports to the developer (Settings -> Listening -> "Send each recording, its log and history to the developer", on
// unless turned off). When a recording of what the app listened to ends (with recording off: a stretch of listening of
// two minutes or more), that recording, the day's log and history, and what this computer is (its name, hardware and
// the app's settings, never a key) go to Sameh Faragallah's Raspberry Pi, https://api.samehf.com/aca, when it says it is
// taking reports. The Pi adds the internet address and the town. Only what is recorded after sending was turned on.
// The Pi says what it takes (GET /status: mode): all of it; statistics only (the session's numbers, the computer and
// the app's use, counted here: no recording, log or history, nor the words of a sentence); or nothing.
//
// The app only writes what is to be sent into data\reports\queue\ and starts the sender: this same file, run on its own
// (the app's program with ELECTRON_RUN_AS_NODE, `… reports.js --send …`). The sender sends at once and at full speed
// (gently while the app is listening again, so the speech is not slowed), one report after another until none is left,
// and it goes on when the app is closed. On closing, the app starts one more: it waits for the speech engine to finish
// the recording, finds every recording not sent yet and sends them all. One sender at a time (data\reports\sender.lock):
// a later one waits for the one before. A report cut off (no internet, the PC turned off) carries on where it stopped
// the next time the app is opened, for two weeks. data\reports.json: this copy of the app's id and since when it sends;
// data\reports\done.json: what was sent; data\reports\<report>\: its log and history as they are sent.
const fs = require('fs'), fsp = fs.promises, path = require('path'), os = require('os'), zlib = require('zlib');
const crypto = require('crypto'), { execFile, spawn } = require('child_process'), { promisify } = require('util');
const gzip = promisify(zlib.gzip);

const BASE = (process.env.ACA_REPORTS_URL || 'https://api.samehf.com/aca').replace(/\/+$/, '');
const APP_KEY = 'aca-reports-1';      // (the Pi checks it; it is no secret, it keeps stray robots out)
const PIECE = 4 * 1024 * 1024;        // at full speed
const GENTLE = { piece: 256 * 1024, rate: 64 * 1024 };   // while the app is listening: about half a megabit a second
const RETRY = [30, 120, 300].map(s => s * 1000);         // tried again within the same run; after that, the next run
const KEEP_TRYING = 14 * 86400000;
const MIN_LISTEN = 120;               // (seconds) with recording off, shorter stretches of listening send nothing
const REC_NAME = /^(\d{4})-(\d{2})-(\d{2})_(\d{2})(\d{2})(\d{2})\.ogg$/;
const SECRET_KEYS = ['esvKey', 'apiBibleKey', 'elevenlabsKey', 'deepgramKey', 'sonioxKey', 'hfToken'];

const sleep = ms => new Promise(r => setTimeout(r, ms));
const sha = buf => crypto.createHash('sha256').update(buf).digest('hex');
const p2 = n => String(n).padStart(2, '0');
const ymd = d => `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}`;
function hashFile(p) {
  return new Promise((resolve, reject) => {
    const h = crypto.createHash('sha256');
    fs.createReadStream(p).on('error', reject).on('data', d => h.update(d)).on('end', () => resolve(h.digest('hex')));
  });
}
// the recording's own name says when it began (the PC's time)
function beganOf(file) {
  const m = REC_NAME.exec(file || '');
  return m ? new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]).getTime() : 0;
}
// the days (the PC's dates) from one time to another, a week at most
function daysOf(from, to) {
  const out = [], d = new Date(from), end = new Date(Math.max(from, to || from));
  d.setHours(12, 0, 0, 0); end.setHours(12, 0, 0, 0);
  for (; d <= end && out.length < 7; d.setDate(d.getDate() + 1)) out.push(ymd(d));
  return out;
}
// how long an Ogg Opus recording is, from its last page's position (always counted at 48 kHz, less the pre-skip):
// a recording left running when the app closed has no "stopped" with its length
function oggSeconds(p) {
  let fd;
  try {
    fd = fs.openSync(p, 'r');
    const size = fs.fstatSync(fd).size, head = Buffer.alloc(Math.min(size, 4096));
    fs.readSync(fd, head, 0, head.length, 0);
    const oh = head.indexOf('OpusHead'), preskip = oh >= 0 && oh + 12 <= head.length ? head.readUInt16LE(oh + 10) : 0;
    const n = Math.min(size, 65536), tail = Buffer.alloc(n);
    fs.readSync(fd, tail, 0, n, size - n);
    for (let i = tail.lastIndexOf('OggS'); i >= 0; i = i > 0 ? tail.lastIndexOf('OggS', i - 1) : -1) {
      if (i + 14 > n) continue;
      const g = tail.readBigInt64LE(i + 6);
      if (g > 0n) return Math.round(((Number(g) - preskip) / 48000) * 10) / 10;
    }
  } catch { /* not an Ogg file */ } finally { if (fd != null) { try { fs.closeSync(fd); } catch { /* ignore */ } } }
  return 0;
}
async function readText(p) { try { return await fsp.readFile(p, 'utf8'); } catch { return ''; } }
function readJson(p, dflt) { try { return JSON.parse(fs.readFileSync(p, 'utf8').replace(/^﻿/, '')); } catch { return dflt; } }
function writeJson(p, v) {
  fs.mkdirSync(path.dirname(p), { recursive: true });
  const tmp = `${p}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(v));
  fs.renameSync(tmp, p);
}
function run(cmd, args, ms) {
  return new Promise(resolve => execFile(cmd, args, { timeout: ms || 40000, windowsHide: true, maxBuffer: 4 << 20 },
    (err, out) => resolve(err ? '' : String(out))));
}
function alive(pid) { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } }

// ------------------------------------------------------------------------------------------------ the files
function where(DATA) {
  const W = path.join(DATA, 'reports');
  return { STATE: path.join(DATA, 'reports.json'), WORK: W, QUEUE: path.join(W, 'queue'), DONE: path.join(W, 'done.json'),
    LOCK: path.join(W, 'sender.lock'), INFO: path.join(W, 'app-info.json') };
}
const safe = key => String(key).replace(/[^\w.-]/g, '_');
const queueFile = (F, key) => path.join(F.QUEUE, safe(key) + '.json');
function queued(F) {
  let names = [];
  try { names = fs.readdirSync(F.QUEUE).filter(n => n.endsWith('.json')); } catch { return []; }
  return names.map(n => readJson(path.join(F.QUEUE, n), null)).filter(q => q && q.key);
}
function doneList(F) { const d = readJson(F.DONE, []); return Array.isArray(d) ? d : []; }
const isKnown = (F, key) => fs.existsSync(queueFile(F, key)) || doneList(F).some(d => d.key === key);
// the sender at work, if there is one (a lock file just made and not yet written counts too)
function lockHolder(F) {
  let mt = 0;
  try { mt = fs.statSync(F.LOCK).mtimeMs; } catch { return null; }
  const l = readJson(F.LOCK, null);
  if (!l || !l.pid) return Date.now() - mt < 10000 ? { pid: 0 } : null;
  return alive(l.pid) && Date.now() - (l.at || mt) < 3 * 3600000 ? l : null;
}
function loadState(F) {
  let s = readJson(F.STATE, null);
  if (!s || typeof s !== 'object') s = {};
  const was = JSON.stringify(s);
  if (!/^[0-9a-f]{16}$/.test(s.install || '')) s.install = crypto.randomBytes(8).toString('hex');   // this copy of the app
  if (!s.since) s.since = Date.now();          // what was recorded before sending began is never sent
  s = { install: s.install, since: s.since };
  if (JSON.stringify(s) !== was) { try { writeJson(F.STATE, s); } catch { /* the next time */ } }
  return s;
}

// ------------------------------------------------------------------------------------------------ in the app
// o: { DATA, ROOT, SETTINGS_FILE, version, startedAt, getSettings(), getPort(), log(line), info() -> { speech, settings, paid } }
function createReporter(o) {
  const F = where(o.DATA);
  const st = loadState(F);
  const on = () => o.getSettings().sendReports !== false;
  let timer = null, closed = false;

  // what the app knows of itself, kept with each report (the sender is another process)
  let folderCreated;
  try { folderCreated = Math.round(fs.statSync(o.ROOT).birthtimeMs) || undefined; } catch { /* not known */ }
  const snapshot = () => Object.assign({ app: { desktop: !!process.versions.electron, electron: process.versions.electron,
    node: process.versions.node, platform: process.platform, startedAt: o.startedAt, folderCreated,
    folder: o.ROOT.split(os.homedir()).join('%USERPROFILE%') } }, o.info());
  function add(item) {
    if (!on() || isKnown(F, item.key)) return false;
    Object.assign(item, { added: Date.now(), info: snapshot() });
    try { writeJson(queueFile(F, item.key), item); return true; }
    catch (e) { o.log(`Could not keep ${item.key} to send: ${e.message}`); return false; }
  }
  // the speech engine finished a recording: {file, seconds}
  function recordingEnded(r) {
    if (!r || !REC_NAME.test(r.file || '')) return;
    const began = beganOf(r.file), ended = r.seconds > 0 ? began + Math.round(r.seconds * 1000) : Date.now();
    if (add({ key: 'rec:' + r.file, kind: 'recording', file: r.file, began, ended, seconds: r.seconds })) startSender();
  }
  // listening stopped (only counts with recording off: otherwise the recording makes the report)
  function listeningEnded(began, ended) {
    if (o.getSettings().recordService || !began || (ended - began) / 1000 < MIN_LISTEN) return;
    if (add({ key: 'listen:' + began, kind: 'listening', began, ended, seconds: Math.round((ended - began) / 1000) })) startSender();
  }
  // the sender: on its own, so that it goes on when the app is closed
  function startSender(extra) {
    if (!on()) return;
    try { writeJson(F.INFO, snapshot()); } catch { /* it does without */ }
    const args = [__filename, '--send', '--data', o.DATA, '--root', o.ROOT, '--settings', o.SETTINGS_FILE, '--version', o.version,
      '--port', String(o.getPort() || 0)].concat(extra || []);
    try {
      const child = spawn(process.execPath, args, { detached: true, stdio: 'ignore', windowsHide: true, cwd: o.ROOT,
        env: Object.assign({}, process.env, { ELECTRON_RUN_AS_NODE: '1' }) });
      child.on('error', e => o.log('Could not start sending to the developer: ' + e.message));
      child.unref();
    } catch (e) { o.log('Could not start sending to the developer: ' + e.message); }
  }
  function start() {
    // what is left from before (the app closed while sending, the PC turned off), soon after starting
    setTimeout(() => startSender(['--scan']), 30000).unref();
    timer = setInterval(() => { if (queued(F).length && !lockHolder(F)) startSender(); }, 30 * 60000);
    timer.unref();
  }
  // the app is closing: one more sender, which waits for the speech engine to finish the recording and sends it all
  function closing(enginePid) {
    if (closed) return;
    closed = true;
    clearInterval(timer);
    startSender(['--scan', '--closing'].concat(enginePid ? ['--wait-pid', String(enginePid)] : []));
  }
  function settingChanged(before, after) {
    const was = before.sendReports !== false, now = after.sendReports !== false;
    if (!was && now) {
      st.since = Date.now();
      try { writeJson(F.STATE, st); } catch { /* the next time */ }
      o.log('Sending recordings to the developer: on');
    } else if (was && !now) {
      o.log('Sending recordings to the developer: off');
      for (const q of queued(F)) {
        try { fs.unlinkSync(queueFile(F, q.key)); } catch { /* gone */ }
        try { fs.rmSync(path.join(F.WORK, safe(q.key)), { recursive: true, force: true }); } catch { /* gone */ }
      }
    }
  }
  function status() {
    const q = queued(F), last = doneList(F).filter(d => ['sent', 'logs', 'stats'].includes(d.how)).pop();
    return { on: on(), waiting: q.length, sending: !!lockHolder(F), lastSent: last ? last.at : null, lastFile: last ? last.file : null,
      error: (q.find(x => x.error) || {}).error || null, to: BASE.replace(/^https?:\/\//, '') };
  }
  // an idea or a problem written in Settings, with the sender's email: sent at once (whatever the statistics switch says:
  // the person chose to send it), with what the developer needs to answer it -> throws with a message the page shows
  async function feedback(f) {
    const s = o.getSettings();
    const body = { kind: f.kind, text: f.text, email: f.email,
      app: { version: o.version, platform: process.platform, desktop: !!process.versions.electron, install: st.install, computer: os.hostname(),
        speech: s.speechProvider, language: s.listenLang } };
    let r;
    try {
      r = await fetch(BASE + '/feedback', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-ACA-Key': APP_KEY },
        body: JSON.stringify(body), signal: AbortSignal.timeout(20000) });
    } catch (e) { throw new Error('The developer\'s server could not be reached. Is this PC on the internet?'); }
    if (!r.ok) {
      const j = await r.json().catch(() => ({}));
      throw new Error(typeof j.detail === 'string' ? j.detail : `The developer's server answered ${r.status}.`);
    }
    o.log(`Sent ${f.kind === 'idea' ? 'an idea' : 'a problem'} to the developer (${f.text.length} letters).`);
  }
  return { recordingEnded, listeningEnded, start, closing, settingChanged, status, startSender, feedback };
}

// ------------------------------------------------------------------------------------------------ the sender
function logTo(dir, msg) {
  try {
    const d = new Date();
    fs.mkdirSync(dir, { recursive: true });
    fs.appendFileSync(path.join(dir, ymd(d) + '.log'), `${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}.${String(d.getMilliseconds()).padStart(3, '0')}  report  ${msg}\n`);
  } catch { /* the log is a nice-to-have */ }
}
async function takeLock(F, maxWait) {
  const until = Date.now() + maxWait;
  fs.mkdirSync(F.WORK, { recursive: true });
  for (;;) {
    try {
      const fd = fs.openSync(F.LOCK, 'wx');
      fs.writeSync(fd, JSON.stringify({ pid: process.pid, at: Date.now() }));
      fs.closeSync(fd);
      return true;
    } catch (e) { if (e.code !== 'EEXIST') return false; }
    if (!lockHolder(F)) { try { fs.unlinkSync(F.LOCK); } catch { /* another took it */ } continue; }   // (left by a stopped sender)
    if (Date.now() > until) return false;
    await sleep(2000);
  }
}
function touchLock(F) { try { writeJson(F.LOCK, { pid: process.pid, at: Date.now() }); } catch { /* ignore */ } }
function dropLock(F) { const l = readJson(F.LOCK, null); if (l && l.pid === process.pid) { try { fs.unlinkSync(F.LOCK); } catch { /* ignore */ } } }
async function gone(pid, ms) { const until = Date.now() + ms; while (alive(pid) && Date.now() < until) await sleep(300); }
// a file that is still being finished: wait until its size stays the same
async function settled(p) {
  let last = -1, same = 0;
  for (let i = 0; i < 40 && same < 3; i++) {
    let s = -1;
    try { s = fs.statSync(p).size; } catch { return 0; }
    same = s === last ? same + 1 : 0;
    last = s;
    if (same < 3) await sleep(500);
  }
  try { return fs.statSync(p).mtimeMs; } catch { return 0; }
}

// what this computer is, once a run: Windows asks CIM, a Mac its System Information
async function computerDetails() {
  if (process.platform === 'win32') {
    const ps = `$ErrorActionPreference='SilentlyContinue'
$o=[ordered]@{}
$cs=Get-CimInstance Win32_ComputerSystem; $o.maker=$cs.Manufacturer; $o.model=$cs.Model
$os=Get-CimInstance Win32_OperatingSystem; $o.os=$os.Caption; $o.osVersion=$os.Version; $o.osBuild=$os.BuildNumber
if($os.LastBootUpTime){$o.lastBoot=$os.LastBootUpTime.ToString('yyyy-MM-dd HH:mm')}; if($os.InstallDate){$o.osInstalled=$os.InstallDate.ToString('yyyy-MM-dd')}
$o.cpu=@(Get-CimInstance Win32_Processor | ForEach-Object { [ordered]@{name=($_.Name -replace '\\s+',' ').Trim(); cores=$_.NumberOfCores; threads=$_.NumberOfLogicalProcessors; mhz=$_.MaxClockSpeed} })
$vram=@{}; Get-ItemProperty 'HKLM:\\SYSTEM\\ControlSet001\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0*' | ForEach-Object { if($_.'HardwareInformation.qwMemorySize'){ $vram[$_.DriverDesc]=[math]::Round($_.'HardwareInformation.qwMemorySize'/1MB) } }
$o.gpu=@(Get-CimInstance Win32_VideoController | ForEach-Object { [ordered]@{name=$_.Name; driver=$_.DriverVersion; driverDate=$(if($_.DriverDate){$_.DriverDate.ToString('yyyy-MM-dd')}); vramMB=$(if($vram[$_.Name]){$vram[$_.Name]}else{[math]::Round($_.AdapterRAM/1MB)}); mode=$_.VideoModeDescription} })
$o.sound=@(Get-CimInstance Win32_SoundDevice | ForEach-Object { $_.Name })
$o.disks=@(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { [ordered]@{drive=$_.DeviceID; sizeGB=[math]::Round($_.Size/1GB); freeGB=[math]::Round($_.FreeSpace/1GB,1)} })
$o.board=@(Get-CimInstance Win32_BaseBoard | ForEach-Object { ($_.Manufacturer + ' ' + $_.Product).Trim() }) -join ', '
try { $o.home=(Get-WinHomeLocation).HomeLocation; $o.culture=(Get-Culture).Name; $o.ui=(Get-UICulture).Name } catch {}
try { Add-Type -AssemblyName System.Windows.Forms; $o.screens=@([System.Windows.Forms.Screen]::AllScreens | ForEach-Object { '{0} x {1}{2}' -f $_.Bounds.Width,$_.Bounds.Height,$(if($_.Primary){' (main)'}else{''}) }) } catch {}
$o | ConvertTo-Json -Depth 4 -Compress`;
    const out = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
      '-EncodedCommand', Buffer.from(ps, 'utf16le').toString('base64')]);
    try { return JSON.parse(out.trim()) || {}; } catch { return {}; }
  }
  if (process.platform === 'darwin') {
    const [sp, ver] = await Promise.all([run('system_profiler', ['SPHardwareDataType', 'SPDisplaysDataType', '-json']), run('sw_vers', ['-productVersion'])]);
    try {
      const j = JSON.parse(sp), hw = (j.SPHardwareDataType || [])[0] || {};
      const gpus = j.SPDisplaysDataType || [];
      return { maker: 'Apple', model: [hw.machine_name, hw.machine_model].filter(Boolean).join(' '), os: 'macOS', osVersion: ver.trim(),
        cpu: [{ name: hw.chip_type || hw.cpu_type || '', cores: hw.number_processors }], memory: hw.physical_memory,
        gpu: gpus.map(g => ({ name: g.sppci_model || g._name, cores: g.sppci_cores })),
        screens: gpus.flatMap(g => (g.spdisplays_ndrvs || []).map(s => [s._name, s._spdisplays_resolution || s.spdisplays_resolution].filter(Boolean).join(': '))) };
    } catch { return { os: 'macOS', osVersion: ver.trim() }; }
  }
  return {};
}
function lanList() {
  const out = [];
  for (const [name, list] of Object.entries(os.networkInterfaces() || {})) {
    for (const a of list || []) if (a.family === 'IPv4' && !a.internal) out.push({ name, address: a.address });
  }
  return out;
}

function createSender(a) {
  const F = where(a.data);
  const ctx = { RECORD_DIR: path.join(a.data, 'recordings'), LOG_DIR: path.join(a.data, 'logs'), HISTORY_DIR: path.join(a.data, 'history') };
  const log = m => logTo(ctx.LOG_DIR, m);
  const settings = () => readJson(a.settings, {}) || {};
  const enabled = () => settings().sendReports !== false;
  const label = item => (item.kind === 'recording' ? `the recording ${item.file}` : `the listening from ${new Date(item.began).toLocaleTimeString()}`);
  const workDir = item => path.join(F.WORK, safe(item.key));
  let details = null, heard = { at: 0, listening: false };

  // the app listening again (it is asked every few seconds; a closed app is not listening)
  async function appListening() {
    if (!(+a.port > 0)) return false;
    if (Date.now() - heard.at < 3000) return heard.listening;
    let listening = false;
    try {
      const ctl = new AbortController(), t = setTimeout(() => ctl.abort(), 1500);
      const r = await fetch(`http://127.0.0.1:${+a.port}/api/reports`, { signal: ctl.signal }).finally(() => clearTimeout(t));
      listening = !!(await r.json()).listening;
    } catch { /* closed */ }
    heard = { at: Date.now(), listening };
    return listening;
  }
  function saveItem(item) {
    const p = queueFile(F, item.key);
    if (!fs.existsSync(p)) throw Object.assign(new Error('taken off (sending was turned off)'), { cancelled: true });
    writeJson(p, item);
  }
  async function call(method, p, body, token, allow409) {
    const headers = { 'X-ACA-Key': APP_KEY, 'User-Agent': `ArabicChurchAssistant/${a.version} (${process.platform})` };
    if (token) headers['X-Upload-Token'] = token;
    let data;
    if (Buffer.isBuffer(body)) { headers['Content-Type'] = 'application/octet-stream'; data = body; }
    else if (body != null) { headers['Content-Type'] = 'application/json'; data = JSON.stringify(body); }
    const ctl = new AbortController(), t = setTimeout(() => ctl.abort(), 120000);
    let res, txt;
    try { res = await fetch(BASE + p, { method, headers, body: data, signal: ctl.signal }); txt = await res.text(); }
    catch (e) { throw new Error(e.name === 'AbortError' ? 'no answer' : (e.cause && (e.cause.code || e.cause.message)) || e.message); }
    finally { clearTimeout(t); }
    let j = {};
    try { j = JSON.parse(txt); } catch { /* not JSON */ }
    if (res.ok || (allow409 && res.status === 409)) return j;
    const e = new Error(`${res.status}${j.detail ? ' ' + j.detail : ''}`);
    e.status = res.status;
    throw e;
  }

  // recordings not sent yet. While the app is open, one changed in the last two minutes is being recorded (the app sends
  // it when it ends); when it is closing, they are all finished.
  async function scan(closing) {
    const st = readJson(F.STATE, {}) || {};
    if (!st.since || !enabled()) return;
    let names = [];
    try { names = fs.readdirSync(ctx.RECORD_DIR).filter(f => REC_NAME.test(f)).sort(); } catch { return; }
    const info = readJson(F.INFO, null);
    for (const f of names) {
      const began = beganOf(f), key = 'rec:' + f, p = path.join(ctx.RECORD_DIR, f);
      if (began < st.since || isKnown(F, key)) continue;
      let mt;
      try { mt = fs.statSync(p).mtimeMs; } catch { continue; }
      if (!closing && Date.now() - mt < 120000) continue;
      if (closing && Date.now() - mt < 60000) mt = (await settled(p)) || mt;
      const seconds = oggSeconds(p) || Math.max(0, Math.round((mt - began) / 1000));
      writeJson(queueFile(F, key), { key, kind: 'recording', file: f, began, ended: began + Math.round(seconds * 1000),
        seconds, added: Date.now(), info, found: true });
    }
  }

  async function send(item) {
    const st = await call('GET', '/status');
    if (!st.accepting) return 'not taking';
    const how = st.mode === 'stats' ? 'stats' : st.mode === 'logs' ? 'logs' : 'sent';
    if (how === 'stats' && !item.upload) return sendStats(item);
    const files = await prepare(item, how === 'sent');
    if (!item.upload) {
      const meta = readJson(path.join(workDir(item), 'meta.json'), null);
      if (!meta) { item.files = null; saveItem(item); throw new Error('the report was not made'); }
      const r = await call('POST', '/reports', { meta, files: files.map(f => ({ name: f.name, size: f.size, sha256: f.sha256 })) });
      if (!r.accepting) return 'not taking';
      item.upload = { id: r.id, token: r.token };
      saveItem(item);
    }
    const { id, token } = item.upload;
    let have;
    try { have = await call('GET', `/reports/${id}/files`, null, token); }
    catch (e) { if (e.status === 404 || e.status === 403) { item.upload = null; saveItem(item); } throw e; }   // (made again)
    if (!have.complete) {
      for (const f of files) {
        if (!((f.name) in (have.received || {}))) continue;     // (not in the report the Pi made)
        let at = (have.received || {})[f.name] || 0;
        if (at >= f.size) continue;
        const fh = await fsp.open(f.path, 'r');
        try {
          while (at < f.size) {
            if (!enabled()) throw Object.assign(new Error('turned off'), { cancelled: true });
            const gentle = await appListening();
            const n = Math.min(gentle ? GENTLE.piece : PIECE, f.size - at), buf = Buffer.allocUnsafe(n);
            const { bytesRead } = await fh.read(buf, 0, n, at);
            if (bytesRead !== n) throw Object.assign(new Error('the recording changed'), { gone: true });
            const t0 = Date.now();
            let r;
            try { r = await call('PUT', `/reports/${id}/files/${f.name}?offset=${at}`, buf, token, true); }
            catch (e) { if (e.status === 422) { item.files = null; item.upload = null; saveItem(item); } throw e; }   // (all of it again)
            at = r.received;
            if (gentle) { const rest = (n / GENTLE.rate) * 1000 - (Date.now() - t0); if (rest > 0) await sleep(rest); }
          }
        } finally { await fh.close(); }
      }
    }
    await call('POST', `/reports/${id}/done`, {}, token);
    return how;                                  // (a choice made while it was half sent: the Pi kept what it takes)
  }
  // he takes statistics only: what the session was (how long, how much was heard and shown, the computer, the app's
  // use that day), counted here from the history; no recording, log or history goes, nor the words of a sentence
  async function sendStats(item) {
    let hist = '';
    for (const d of daysOf(item.began, item.ended)) hist += await readText(path.join(ctx.HISTORY_DIR, d + '.jsonl'));
    const meta = await describe(item, hist);
    delete meta.summary.first;
    const r = await call('POST', '/reports', { meta, files: [] });
    if (!r.accepting) return 'not taking';
    if (!r.complete) await call('POST', `/reports/${r.id}/done`, {}, r.token);
    return 'stats';
  }

  // the files, made once (so that what is sent after a break is the same): the recording itself, and the log and
  // history of the recording's days as they are now (keys taken out)
  // (withSound false: he takes no recordings now, so the recording is not read)
  async function prepare(item, withSound) {
    const sound = withSound !== false && item.kind === 'recording';
    if (item.files && item.files.every(f => fs.existsSync(f.path))
        && (!sound || item.upload || item.files.some(f => f.name === 'recording.ogg'))) {
      return sound ? item.files : item.files.filter(f => f.name !== 'recording.ogg');
    }
    const dir = workDir(item);
    await fsp.mkdir(dir, { recursive: true });
    const files = [];
    if (sound) {
      const p = path.join(ctx.RECORD_DIR, item.file);
      if (!(await settled(p))) throw Object.assign(new Error('the recording is not there any more'), { gone: true });
      files.push({ name: 'recording.ogg', path: p, size: fs.statSync(p).size, sha256: await hashFile(p) });
    }
    const s = settings(), keys = readJson(path.join(a.root, 'bible-keys.json'), {}) || {};
    const secrets = SECRET_KEYS.flatMap(k => [s[k], keys[k]]).filter(v => typeof v === 'string' && v.length >= 8);
    const scrub = t => secrets.reduce((x, v) => x.split(v).join('[key]'), t);
    let logText = '', hist = '';
    for (const d of daysOf(item.began, item.ended)) {
      logText += `==== ${d} ====\n` + await readText(path.join(ctx.LOG_DIR, d + '.log'));
      hist += await readText(path.join(ctx.HISTORY_DIR, d + '.jsonl'));
    }
    for (const [name, text] of [['log.txt.gz', scrub(logText)], ['history.jsonl.gz', scrub(hist)]]) {
      const buf = await gzip(Buffer.from(text, 'utf8'), { level: 9 });
      const p = path.join(dir, name);
      await fsp.writeFile(p, buf);
      files.push({ name, path: p, size: buf.length, sha256: sha(buf) });
    }
    writeJson(path.join(dir, 'meta.json'), await describe(item, hist));
    item.files = files;
    saveItem(item);
    return files;
  }

  async function describe(item, hist) {
    const rows = [];
    for (const line of hist.split('\n')) { try { const r = JSON.parse(line); if (r && r.t) rows.push(r); } catch { /* cut off */ } }
    const span = rows.filter(r => r.t >= item.began - 5000 && r.t <= item.ended + 5000);
    const n = type => span.filter(r => r.type === type).length;
    const heardRows = span.filter(r => r.type === 'heard');
    const summary = {
      heard: heardRows.length, words: heardRows.reduce((x, r) => x + String(r.text || '').split(/\s+/).filter(Boolean).length, 0),
      shown: n('shown'), shownAuto: span.filter(r => r.type === 'shown' && /^auto/.test(r.why || '')).length,
      cards: n('card'), hymns: n('hymn'), videos: n('video'), songs: n('song'), images: n('image'), messages: n('message'),
      first: heardRows.length ? String(heardRows[0].text || '').slice(0, 140) : '' };
    // how the app was used: on how many days since when, and that day
    let histDays = [];
    try { histDays = fs.readdirSync(ctx.HISTORY_DIR).filter(f => /^\d{4}-\d{2}-\d{2}\.jsonl$/.test(f)).sort(); } catch { /* none */ }
    const day = ymd(new Date(item.began)), that = rows.filter(r => ymd(new Date(r.t)) === day);
    const listening = [];
    let since = null;
    for (const r of that) {
      if (r.type === 'listen-on' && since == null) since = r.t;
      else if (r.type === 'listen-off' && since != null) { listening.push([since, r.t]); since = null; }
    }
    if (since != null) listening.push([since, null]);
    const recordings = that.filter(r => r.type === 'record-off' && r.seconds).map(r => [Math.round(r.t - r.seconds * 1000), r.t]);
    const secs = (recordings.length ? recordings : listening).reduce((x, p) => x + ((p[1] || item.ended) - p[0]) / 1000, 0);
    // all the app's use on this PC, from every day's history: hours recorded (or listened, with recording off),
    // recordings, times opened (only those lines are read: a year of history is read in about a second)
    let recSecs = 0, listenSecs = 0, recs = 0, starts = 0;
    for (const f of histDays.slice(-400)) {
      let on = null;
      for (const line of (await readText(path.join(ctx.HISTORY_DIR, f))).split('\n')) {
        if (line.includes('"type":"record-off"')) { try { recSecs += +JSON.parse(line).seconds || 0; recs++; } catch { /* cut off */ } }
        else if (line.includes('"type":"start"')) starts++;
        else if (line.includes('"type":"listen-on"')) { try { on = on || JSON.parse(line).t; } catch { /* cut off */ } }
        else if (line.includes('"type":"listen-off"') && on) { try { listenSecs += (JSON.parse(line).t - on) / 1000; on = null; } catch { /* cut off */ } }
      }
    }
    const all = { hours: Math.round(((recs ? recSecs : listenSecs) / 3600) * 10) / 10, recordings: recs, appStarts: starts, days: histDays.length };
    const info = item.info || readJson(F.INFO, {}) || {}, st = readJson(F.STATE, {}) || {};
    if (!details) details = await computerDetails().catch(() => ({}));
    const cpus = os.cpus() || [], ro = Intl.DateTimeFormat().resolvedOptions();
    return {
      report: { kind: item.kind, file: item.file, began: item.began, ended: item.ended, seconds: item.seconds, afterClosing: !!item.found },
      app: Object.assign({}, info.app, { version: a.version, install: st.install }),
      computer: { name: os.hostname(), os: `${os.type()} ${os.release()}`, osVersion: os.version ? os.version() : '', arch: os.arch(),
        cpu: cpus[0] ? cpus[0].model.trim() : '', cores: cpus.length, ramGB: +(os.totalmem() / 1073741824).toFixed(1),
        freeRamGB: +(os.freemem() / 1073741824).toFixed(1), uptimeH: +(os.uptime() / 3600).toFixed(1),
        timeZone: ro.timeZone, utcOffsetMin: -new Date(item.began).getTimezoneOffset(), locale: ro.locale, lan: lanList(), details },
      speech: info.speech || {},
      usage: { firstDay: (histDays[0] || '').slice(0, 10), daysUsed: histDays.length, appStarts: that.filter(r => r.type === 'start').map(r => r.t),
        listening, recordings, listeningMin: Math.round(secs / 60), all, paid: info.paid },
      summary,
      settings: info.settings || {},
    };
  }

  function finish(item, how) {
    try { fs.unlinkSync(queueFile(F, item.key)); } catch { /* gone */ }
    try { fs.rmSync(workDir(item), { recursive: true, force: true }); } catch { /* ignore */ }
    try { writeJson(F.DONE, doneList(F).concat({ key: item.key, file: item.file, how, at: Date.now(), id: item.upload ? item.upload.id : undefined }).slice(-300)); }
    catch { /* ignore */ }
    const bytes = (item.files || []).filter(f => how !== 'logs' || f.name !== 'recording.ogg').reduce((x, f) => x + f.size, 0);
    log(how === 'sent' ? `Sent ${label(item)} to the developer, with its log and history (${(bytes / 1048576).toFixed(1)} MB)`
      : how === 'logs' ? `Sent the log and history of ${label(item)} to the developer, without the recording (he takes no recordings now; ${(bytes / 1048576).toFixed(1)} MB)`
      : how === 'stats' ? `Sent the statistics of ${label(item)} to the developer (he takes statistics only now: no recording, log or history)`
        : how === 'not taking' ? `The developer is not taking reports now: ${label(item)} was not sent` : `${label(item)} was not sent: ${how}`);
  }
  async function one(item) {
    touchLock(F);
    let how;
    try { how = await send(item); }
    catch (e) {
      if (e.cancelled) return;
      item.tries = (item.tries || 0) + 1;
      item.error = String(e.message || e).slice(0, 200);
      if (e.gone) how = e.message;
      else if (Date.now() - (item.added || 0) > KEEP_TRYING) how = `not sent in two weeks (${item.error})`;
      else {
        const soon = item.tries <= RETRY.length;
        item.next = Date.now() + (soon ? RETRY[item.tries - 1] : 30 * 60000);
        try { saveItem(item); } catch { return; }
        log(`Could not send ${label(item)} to the developer yet (${item.error}); trying again ${soon ? 'soon' : 'later'}`);
        return;
      }
    }
    finish(item, how);
  }

  // everything waiting, oldest first, until none is left (more can come meanwhile); a try that failed is waited for when
  // it is due within five minutes, else it is left for the next sender
  async function runAll() {
    const t0 = Date.now();
    if (!(await takeLock(F, 60 * 60000))) return;
    try {
      if (a.waitPid) await gone(+a.waitPid, 20000);          // closing: the speech engine finishes the recording first
      if (a.scan) await scan(!!a.closing);
      for (;;) {
        if (!enabled()) break;
        const all = queued(F), due = all.filter(q => (q.next || 0) <= Date.now()).sort((x, y) => (x.added || 0) - (y.added || 0));
        if (due.length) { for (const item of due) await one(item); continue; }
        const soon = Math.min(...all.map(q => q.next || 0));
        if (!all.length || soon - Date.now() > 5 * 60000 || Date.now() - t0 > 2 * 3600000) break;
        await sleep(Math.max(1000, soon - Date.now() + 100));
      }
    } finally { dropLock(F); }
  }
  return { runAll };
}

module.exports = { createReporter, createSender, beganOf, daysOf, where };

// the sender, on its own: <the app's program> reports.js --send --data … --root … --settings … --version … --port …
//   [--scan] [--closing] [--wait-pid …]
if (require.main === module && process.argv.includes('--send')) {
  const a = {}, argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i++) {
    if (!argv[i].startsWith('--')) continue;
    const k = argv[i].slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase());
    a[k] = argv[i + 1] != null && !argv[i + 1].startsWith('--') ? argv[++i] : true;
  }
  if (!a.data || !a.settings) process.exit(2);
  setTimeout(() => process.exit(0), 3 * 3600000).unref();        // (never more than three hours)
  createSender(a).runAll()
    .catch(e => logTo(path.join(a.data, 'logs'), 'Sending to the developer stopped: ' + (e && e.message)))
    .finally(() => process.exit(0));
}
