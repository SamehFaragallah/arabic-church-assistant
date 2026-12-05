'use strict';
// Reports to the developer: recordings of one stretch of listening joined into one (3.4.15 and 3.4.16 began a new one
// each time the microphone was opened again), and the Pi's "no more today" (429) waited for instead of tried again.
// The pieces in test/fixtures/pieces are tones made by the app's own recorder (engine/audio_io.py, Recorder).
const fs = require('fs'), path = require('path'), os = require('os'), http = require('http'), zlib = require('zlib');
const assert = require('assert');

let pass = 0, fail = 0;
async function t(name, fn) {
  try { await fn(); pass++; console.log('  ok  ', name); }
  catch (e) { fail++; console.log('  FAIL', name, '\n       ', e.message); }
}

// the Pi, here: what it was sent
const got = { reports: [], files: {}, requests: 0, full: false };
const pi = http.createServer((req, res) => {
  got.requests++;
  const chunks = [];
  req.on('data', c => chunks.push(c));
  req.on('end', () => {
    const body = Buffer.concat(chunks), u = new URL(req.url, 'http://x');
    const send = (code, j, headers) => { res.writeHead(code, Object.assign({ 'Content-Type': 'application/json' }, headers)); res.end(JSON.stringify(j)); };
    if (req.method === 'GET' && u.pathname === '/status') return send(200, { accepting: true, mode: 'full' });
    if (req.method === 'POST' && u.pathname === '/reports') {
      if (got.full) return send(429, { detail: 'Too many reports today.' }, { 'Retry-After': '600' });
      const j = JSON.parse(body);
      const id = 'r' + (got.reports.length + 1);
      got.reports.push({ id, meta: j.meta, files: j.files });
      got.files[id] = {};
      return send(201, { accepting: true, id, token: 'tok', complete: false });
    }
    let m = /^\/reports\/(r\d+)\/files$/.exec(u.pathname);
    if (m && req.method === 'GET') {
      const r = got.reports.find(x => x.id === m[1]);
      return send(200, { complete: false, received: Object.fromEntries(r.files.map(f => [f.name, (got.files[m[1]][f.name] || Buffer.alloc(0)).length])) });
    }
    m = /^\/reports\/(r\d+)\/files\/([\w.]+)$/.exec(u.pathname);
    if (m && req.method === 'PUT') {
      const have = got.files[m[1]][m[2]] || Buffer.alloc(0);
      got.files[m[1]][m[2]] = Buffer.concat([have, body]);
      return send(200, { received: got.files[m[1]][m[2]].length });
    }
    if (/^\/reports\/r\d+\/done$/.test(u.pathname)) return send(200, { ok: true });
    send(404, { detail: 'no' });
  });
});

(async () => {
  await new Promise(r => pi.listen(0, '127.0.0.1', r));
  process.env.ACA_REPORTS_URL = `http://127.0.0.1:${pi.address().port}`;
  const R = require('../reports.js');
  const pieces = [1, 2, 3].map(k => fs.readFileSync(path.join(__dirname, 'fixtures', 'pieces', `piece-${k}.ogg`)));
  const crcOf = page => { const c = Buffer.from(page); const want = c.readUInt32LE(22); c.writeUInt32LE(0, 22); return [R.oggCrc(c), want]; };

  console.log('joining recordings');
  await t('the checksum is Ogg\'s (the pages the recorder wrote check out)', () => {
    for (const b of pieces) for (const p of R.oggPages(b)) { const [c, w] = crcOf(p.page); assert.strictEqual(c, w); }
  });
  const j = R.joinOgg(pieces);
  const jp = R.oggPages(j.buf);
  await t('one stream: headers once, one serial, pages numbered on, the end marked once, every checksum right', () => {
    assert.strictEqual(jp.filter(p => p.flags & 2).length, 1);
    assert.strictEqual(jp.filter(p => p.flags & 4).length, 1);
    assert.ok(jp[jp.length - 1].flags & 4);
    assert.strictEqual(new Set(jp.map(p => p.page.readUInt32LE(14))).size, 1);
    jp.forEach((p, i) => assert.strictEqual(p.page.readUInt32LE(18), i));
    for (const p of jp) { const [c, w] = crcOf(p.page); assert.strictEqual(c, w); }
    const head = jp.filter(p => p.body.toString('latin1', 0, 8) === 'OpusTags' || p.body.toString('latin1', 0, 8) === 'OpusHead');
    assert.strictEqual(head.length, 2);
  });
  await t('positions only rise, and the whole is as long as the pieces together', () => {
    let last = -1n;
    for (const p of jp) if (p.granule !== -1n) { assert.ok(p.granule >= last); last = p.granule; }
    const sum = pieces.map((b, k) => { const f = path.join(os.tmpdir(), `aca-piece-${process.pid}-${k}.ogg`); fs.writeFileSync(f, b); const s = R.oggSeconds(f); fs.unlinkSync(f); return s; });
    const total = sum.reduce((x, s) => x + s, 0);
    assert.ok(Math.abs(j.seconds - total) < 0.1, `${j.seconds} s joined, ${total} s in the pieces`);
    const f = path.join(os.tmpdir(), `aca-joined-${process.pid}.ogg`);
    fs.writeFileSync(f, j.buf);
    assert.ok(Math.abs(R.oggSeconds(f) - j.seconds) < 0.05);
    fs.unlinkSync(f);
  });
  await t('each piece\'s place in the whole: where the pieces before it end', () => {
    assert.strictEqual(j.offsets[0], 0);
    assert.ok(Math.abs(j.offsets[1] - 2.0) < 0.03 && Math.abs(j.offsets[2] - 3.48) < 0.03, j.offsets.join(', '));
  });
  await t('what is not an Ogg Opus recording is not joined', () => {
    assert.throws(() => R.joinOgg([pieces[0], Buffer.from('not a recording at all, not even close to one')]));
  });

  // a copy of the app's data folder: three pieces, one after another, waiting to be sent as 3.4.16 left them
  console.log('sending');
  const DATA = fs.mkdtempSync(path.join(os.tmpdir(), 'aca-reports-')), F = R.where(DATA);
  const REC = path.join(DATA, 'recordings'), HIST = path.join(DATA, 'history'), LOGS = path.join(DATA, 'logs');
  [REC, HIST, LOGS, F.QUEUE].forEach(d => fs.mkdirSync(d, { recursive: true }));
  fs.writeFileSync(path.join(DATA, 'settings.json'), '{}');
  fs.writeFileSync(F.STATE, JSON.stringify({ install: '0123456789abcdef', since: 1 }));
  const p2 = n => String(n).padStart(2, '0');
  const nameOf = d => `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}_${p2(d.getHours())}${p2(d.getMinutes())}${p2(d.getSeconds())}.ogg`;
  const t0 = new Date(Date.now() - 3600000); t0.setMilliseconds(0);
  const lengths = [1.98, 1.46, 2.48], files = [];
  let at = t0.getTime();
  const day = `${t0.getFullYear()}-${p2(t0.getMonth() + 1)}-${p2(t0.getDate())}`;
  const rows = [];
  lengths.forEach((s, k) => {
    const began = Math.floor(at / 1000) * 1000, file = nameOf(new Date(began));
    files.push(file);
    fs.writeFileSync(path.join(REC, file), pieces[k]);
    const item = { key: 'rec:' + file, kind: 'recording', file, began, ended: began + s * 1000, seconds: s, added: began + s * 1000 + 50, tries: 5, next: 0 };
    fs.writeFileSync(path.join(F.QUEUE, `rec_${file}.json`), JSON.stringify(item));
    rows.push({ t: began + 600, type: 'heard', text: `sentence ${k + 1}`, rec: file, at: 0.5 });
    at = began + s * 1000 + 150;
  });
  rows.push({ t: at, type: 'shown', ref: 'John 3:16', why: 'auto' });
  fs.writeFileSync(path.join(HIST, day + '.jsonl'), rows.map(r => JSON.stringify(r)).join('\n') + '\n');
  fs.writeFileSync(path.join(LOGS, day + '.log'), 'a line\n');
  const sender = () => R.createSender({ data: DATA, settings: path.join(DATA, 'settings.json'), version: '0.0.0-test', root: DATA, port: '0' });

  await t('the Pi saying no more today: everything waits, nothing counted as failed, nothing tried again meanwhile', async () => {
    got.full = true;
    await sender().runAll();
    const full = JSON.parse(fs.readFileSync(F.FULL, 'utf8'));
    assert.ok(full.until > Date.now() + 590000 && full.until < Date.now() + 610000, 'waits what the Pi said (600 s)');
    const q = fs.readdirSync(F.QUEUE);
    assert.strictEqual(q.length, 1, 'the three pieces wait as one: ' + q.join(', '));
    const item = JSON.parse(fs.readFileSync(path.join(F.QUEUE, q[0]), 'utf8'));
    assert.ok(!item.tries && !item.error, 'not counted as a failure');
    assert.strictEqual(got.reports.length, 0);
    const before = got.requests;
    await sender().runAll();
    assert.strictEqual(got.requests, before, 'a sender started meanwhile asks nothing');
    got.full = false;
    fs.unlinkSync(F.FULL);
  });

  await t('the pieces go as one report: one recording, each sentence placed in it', async () => {
    await sender().runAll();
    assert.strictEqual(got.reports.length, 1, `${got.reports.length} reports`);
    const r = got.reports[0], rep = r.meta.report;
    assert.strictEqual(rep.file, files[0]);
    assert.deepStrictEqual(rep.parts.map(x => x.file), files);
    assert.strictEqual(rep.parts[0].at, 0);
    assert.ok(Math.abs(rep.seconds - j.seconds) < 0.11, `${rep.seconds} s`);
    assert.strictEqual(r.meta.summary.heard, 3);
    assert.ok(got.files.r1['recording.ogg'].equals(j.buf), 'the joined recording, as joined here');
    const hist = zlib.gunzipSync(got.files.r1['history.jsonl.gz']).toString('utf8').split('\n').filter(Boolean).map(l => JSON.parse(l));
    const heard = hist.filter(h => h.type === 'heard');
    assert.deepStrictEqual(heard.map(h => h.rec), [files[0], files[0], files[0]]);
    heard.forEach((h, k) => assert.ok(Math.abs(h.at - (rep.parts[k].at + 0.5)) < 0.011, `${h.at}`));
    assert.strictEqual(fs.readdirSync(F.QUEUE).length, 0, 'nothing left to send');
    const done = JSON.parse(fs.readFileSync(F.DONE, 'utf8'));
    assert.strictEqual(done.filter(d => d.how === 'joined').length, 3);
    assert.strictEqual(done.filter(d => d.how === 'sent').length, 1);
    assert.ok(!fs.existsSync(path.join(F.WORK, `rec_${files[0]}_2`)), 'the joined recording is cleared once sent');
  });

  await t('the pieces are not found again and sent on their own (after the app closes)', async () => {
    const before = got.reports.length;
    for (const f of files) fs.utimesSync(path.join(REC, f), new Date(Date.now() - 600000), new Date(Date.now() - 600000));
    await R.createSender({ data: DATA, settings: path.join(DATA, 'settings.json'), version: '0.0.0-test', root: DATA, port: '0', scan: true, closing: true }).runAll();
    assert.strictEqual(got.reports.length, before);
  });

  fs.rmSync(DATA, { recursive: true, force: true });
  pi.close();
  console.log(`\n${pass} passed, ${fail} failed`);
  process.exit(fail ? 1 : 0);
})();
