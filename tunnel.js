// The phone remote from any network (the user, 5 Dec 2026: "use try cloudflare to set up a temporary tunnel so the user can
// connect even if they are not on the same network"; the QR code in Settings → Phone remote opens it).
//
// A Cloudflare quick tunnel (trycloudflare.com: no account, a new address each time it starts) leads to a small server of
// its own on this PC, on 127.0.0.1 only, which answers the remote's page and its two calls and nothing else, and only for
// the long random code in the link (made afresh each time; the PIN is not taken there: four digits are guessed too easily
// from the internet). The app's own server is never reached through it: cloudflared's requests come from 127.0.0.1,
// which that server takes for this PC.
//
// cloudflared: the one installed on this PC (Program Files, Homebrew, the PATH), else downloaded once from Cloudflare's
// releases on GitHub into data\tools; on Windows its signature must be Cloudflare's, on a Mac too (codesign).
const http = require('http');
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { spawn, execFile } = require('child_process');
const { Readable } = require('stream');
const { pipeline } = require('stream/promises');

const RELEASES = 'https://github.com/cloudflare/cloudflared/releases/latest/download/';
const EXE = process.platform === 'win32' ? 'cloudflared.exe' : 'cloudflared';

// o: { dataDir, log(text), handle(req, res, isToken), onChange(status), releases, system: false (for tests) }
function createTunnel(o) {
  const log = o.log || (() => {});
  const tools = path.join(o.dataDir, 'tools');
  let state = 'off', message = '', base = null, token = null, proc = null, srv = null, job = null, wanted = false, restarts = 0;

  function status() {
    return { state, message, url: state === 'on' && base && token ? `${base}/remote#t=${token}` : null };
  }
  function set(s, m) { state = s; message = m || ''; if (o.onChange) o.onChange({ state, message }); }
  const isToken = t => typeof t === 'string' && !!token && t.length === token.length && crypto.timingSafeEqual(Buffer.from(t), Buffer.from(token));

  function installed() {
    const c = [path.join(tools, EXE)];
    if (o.system === false) return fs.existsSync(c[0]) ? c[0] : null;   // (tests: only its own copy)
    if (process.platform === 'win32') {
      for (const pf of [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, 'C:\\Program Files (x86)', 'C:\\Program Files']) if (pf) c.push(path.join(pf, 'cloudflared', EXE));
    } else c.push('/opt/homebrew/bin/cloudflared', '/usr/local/bin/cloudflared', '/usr/bin/cloudflared');
    for (const d of (process.env.PATH || '').split(path.delimiter)) if (d && path.isAbsolute(d)) c.push(path.join(d, EXE));
    return c.find(f => { try { return fs.statSync(f).isFile(); } catch { return false; } }) || null;
  }
  const run = (cmd, args) => new Promise(resolve => execFile(cmd, args, { windowsHide: true, timeout: 60000 }, (e, out, err) => resolve({ code: e ? (e.code || 1) : 0, out: String(out || ''), err: String(err || '') })));
  // the file's signature is Cloudflare's -> true, else throws
  async function signed(file) {
    if (process.platform === 'win32') {
      const q = file.replace(/'/g, "''");
      const r = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
        `$s = Get-AuthenticodeSignature -LiteralPath '${q}'; Write-Output ([string]$s.Status + '|' + $s.SignerCertificate.Subject)`]);
      const [st, subject] = r.out.trim().split('|');
      if (st !== 'Valid') throw new Error(`the file downloaded is not signed as it should be (${(st || 'no signature').trim()})`);
      if (!/\bO="?Cloudflare, Inc\.?"?/.test(subject || '')) throw new Error('the file downloaded is signed by someone other than Cloudflare');
      return true;
    }
    if (process.platform === 'darwin') {
      const v = await run('codesign', ['--verify', '--strict', file]);
      const d = await run('codesign', ['-dv', '--verbose=2', file]);
      if (v.code !== 0 || !/Authority=Developer ID Application: Cloudflare/.test(d.err + d.out)) throw new Error("its signature is not Cloudflare's");
      return true;
    }
    return true;
  }
  async function download() {
    fs.mkdirSync(tools, { recursive: true });
    const arch = process.arch === 'arm64' ? 'arm64' : 'amd64';
    const name = process.platform === 'win32' ? 'cloudflared-windows-amd64.exe' : process.platform === 'darwin' ? `cloudflared-darwin-${arch}.tgz` : `cloudflared-linux-${arch}`;
    const part = path.join(tools, name + '.part');
    set('starting', 'Getting cloudflared from Cloudflare (once, about 40 MB)…');
    log(`Tunnel: downloading ${name}`);
    const res = await fetch((o.releases || RELEASES) + name, { redirect: 'follow' });
    if (!res.ok || !res.body) throw new Error(`the download failed (HTTP ${res.status})`);
    try {
      await pipeline(Readable.fromWeb(res.body), fs.createWriteStream(part));
      const out = path.join(tools, EXE);
      if (name.endsWith('.tgz')) {
        const r = await run('tar', ['-xzf', part, '-C', tools, 'cloudflared']);
        if (r.code !== 0) throw new Error('it could not be unpacked');
        fs.chmodSync(out, 0o755);
        await signed(out).catch(e => { fs.rmSync(out, { force: true }); throw e; });
      } else {
        if (process.platform !== 'win32') fs.chmodSync(part, 0o755);
        await signed(part);
        fs.renameSync(part, out);
      }
      log('Tunnel: cloudflared is in data\\tools');
      return out;
    } finally { fs.rmSync(part, { force: true }); }
  }

  // the tunnel's own server: the remote and nothing else
  function listen() {
    return new Promise((resolve, reject) => {
      const s = http.createServer((req, res) => {
        Promise.resolve(o.handle(req, res, isToken)).catch(e => { try { res.writeHead(500, { 'Content-Type': 'text/plain' }); res.end(String(e.message)); } catch { /* gone */ } });
      });
      s.on('error', reject);
      s.listen(0, '127.0.0.1', () => resolve(s));
    });
  }

  async function begin() {
    let bin = installed();
    if (!bin) bin = await download();
    srv = await listen();
    token = crypto.randomBytes(24).toString('base64url');
    const empty = path.join(tools, 'cloudflared-quick.yml');   // (not the config of a tunnel set up on this PC for something else)
    fs.mkdirSync(tools, { recursive: true });
    fs.writeFileSync(empty, '');
    set('starting', 'Opening a temporary address on trycloudflare.com…');
    const port = srv.address().port;
    // (no folder names in the log: they hold the Windows user's name)
    log(`Tunnel: starting cloudflared (${bin === path.join(tools, EXE) ? 'its copy in data\\tools' : 'the one installed on this PC'})`);
    const p = spawn(bin, ['tunnel', '--no-autoupdate', '--config', empty, '--url', `http://127.0.0.1:${port}`], { windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
    proc = p;
    await new Promise((resolve, reject) => {
      let seen = '';
      const timer = setTimeout(() => reject(new Error('Cloudflare did not give an address in 45 s (is there internet?)')), 45000);
      const read = d => {
        seen = (seen + d).slice(-4000);
        const m = /https:\/\/[a-z0-9-]+\.trycloudflare\.com/.exec(seen);
        if (m && !base) { base = m[0]; clearTimeout(timer); resolve(); }
      };
      p.stdout.on('data', read);
      p.stderr.on('data', read);
      p.on('error', e => { clearTimeout(timer); reject(e); });
      p.on('exit', code => {
        clearTimeout(timer);
        if (proc !== p) return;
        proc = null;
        if (!base) return reject(new Error(`cloudflared stopped (${code}): ${seen.split('\n').filter(l => /ERR|error/i.test(l)).slice(-1)[0] || ''}`.trim()));
        log(`Tunnel: cloudflared stopped (${code})`);
        close();
        if (wanted && restarts++ < 3) { set('starting', 'The tunnel dropped: opening a new address…'); setTimeout(() => { if (wanted) start(); }, 3000); }
        else set('error', 'The tunnel stopped. Turn it on again.');
      });
    });
    restarts = 0;
    set('on', '');
    log(`Tunnel: ${base}`);
  }
  function close() {
    if (proc) { const p = proc; proc = null; try { p.kill(); } catch { /* gone */ } }
    if (srv) { try { srv.close(); } catch { /* closed */ } srv = null; }
    base = null; token = null;
  }
  function start() {
    wanted = true;
    if (job) return job;
    if (state === 'on' && proc) return Promise.resolve(status());
    job = begin().catch(e => { close(); log('Tunnel: ' + e.message); set('error', e.message); })
      .then(() => status()).finally(() => { job = null; });
    return job;
  }
  function stop() { wanted = false; close(); set('off', ''); return status(); }
  async function renew() { stop(); return start(); }
  return { start, stop, renew, status, installed, isToken };
}

module.exports = { createTunnel };
