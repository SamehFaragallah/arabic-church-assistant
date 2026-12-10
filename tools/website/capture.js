// The website's pictures as page elements (8 Dec 2026): the same parts shoot.js took pictures of, taken instead as HTML
// with their styles (grab-page.js), from the test copy on port 5079 in headless Chrome over its DevTools protocol.
// Usage: node capture.js <out folder> ar|en [projector <settest dir>]. Writes <out>/<lang>/<part>.json.
// The English Bible is the KJV (public domain): no API.Bible text goes on the web.
const { spawn } = require('child_process'), fs = require('fs'), path = require('path'), crypto = require('crypto');
const LANG = process.argv[3] === 'en' ? 'en' : 'ar', PROJ = process.argv[4] === 'projector';
const OUT = path.join(path.resolve(process.argv[2]), PROJ ? 'projector' : LANG);
const BASE = 'http://localhost:5079', PORT = 9333;
const CHROME = 'C:/Program Files/Google/Chrome/Application/chrome.exe';
const PROFILE = path.join(require('os').tmpdir(), 'aca-website-chrome-' + LANG);   // (a Chrome profile of its own, outside the code)
const GRAB = fs.readFileSync(path.join(__dirname, 'grab-page.js'), 'utf8');
const sleep = ms => new Promise(r => setTimeout(r, ms));
const post = async (p, body) => (await fetch(BASE + p, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body || {}) })).json();
const get = async p => (await fetch(BASE + p)).json();
fs.mkdirSync(OUT, { recursive: true });

// one declaration list per element, named by what it holds (the same look gets the same name on every page)
const WS = { 'collapse wrap': 'normal', 'collapse nowrap': 'nowrap', 'preserve wrap': 'pre-wrap', 'preserve nowrap': 'pre', 'preserve-breaks wrap': 'pre-line',
  'preserve-breaks nowrap': 'nowrap', 'break-spaces wrap': 'break-spaces', 'break-spaces nowrap': 'pre' };
const decls = o => {
  o = { ...o };
  if (o['white-space-collapse'] || o['text-wrap-mode']) {
    o['white-space'] = WS[(o['white-space-collapse'] || 'collapse') + ' ' + (o['text-wrap-mode'] || 'wrap')] || 'normal';
    delete o['white-space-collapse']; delete o['text-wrap-mode'];
  }
  return Object.keys(o).sort().map(k => k + ':' + o[k]).join(';');
};
let secret = [];
// a part's looks into css, and its HTML with their names
const looks = (r, css) => {
  const names = r.styles.map(s => {
    const main = decls(s.o), before = s.pseudo.before ? decls(s.pseudo.before) : '', after = s.pseudo.after ? decls(s.pseudo.after) : '';
    const cls = 'x' + crypto.createHash('sha1').update(main + '|' + before + '|' + after).digest('hex').slice(0, 7);
    css[cls] = { main, before, after };
    return cls;
  });
  return r.html.replace(/class="k(\d+)"/g, (m, i) => `class="${names[+i]}"`);
};
const save = (name, r) => {
  const css = {};
  // (the frames inside it, the console's previews: each its own copy, made small as the app makes it)
  const subs = (r.frames || []).map(f => ({ html: looks(f, css), w: f.w, h: f.h, bg: f.bg }));
  const html = looks(r, css).replace(/<span class="([^"]+)" data-mk-frame="(\d+)x(\d+)" data-mk-sub="(\d+)"><\/span>/g, (m, cls, w, h, i) => {
    const s = subs[+i];
    return `<div class="${cls}"><div class="mk" style="width:${s.w}px;height:${s.h}px;background:${s.bg};zoom:${(+w / s.w).toFixed(4)}">${s.html}</div></div>`;
  });
  for (const s of secret) if (s && html.includes(s)) throw new Error(name + ' holds something private');
  if (/\b(?:10|172|192)\.\d+\.\d+\.\d+/.test(html.replace(/192\.168\.1\.20/g, ''))) console.log('  ! ' + name + ': an address is in it');
  if (/trycloudflare|samehf\.com/.test(html)) throw new Error(name + ' holds the tunnel address');
  fs.writeFileSync(path.join(OUT, name + '.json'), JSON.stringify({ name, lang: PROJ ? '' : LANG, w: r.w, h: r.h, bg: r.bg, html, css, urls: r.urls }, null, 1));
  console.log('saved', name, r.count, 'elements,', Object.keys(css).length, 'looks,', Math.round(html.length / 1024) + ' KB', r.warnings.length ? r.warnings : '', r.urls.length ? r.urls : '');
};

(async () => {
  await post('/api/settings', { uiLang: LANG, welcomeSeen: true, englishVersion: 'kjv', showEnglish: true, autoShow: true, catchQuotes: true,
    autoShowQuotes: false, sendReports: false, recordService: false, layout: 'full', background: 'dark' });
  await post('/api/hold', { on: false });
  const chrome = spawn(CHROME, ['--headless=new', `--remote-debugging-port=${PORT}`, `--user-data-dir=${PROFILE}`, '--no-first-run',
    '--no-default-browser-check', '--hide-scrollbars', '--mute-audio', `--lang=${LANG === 'ar' ? 'ar' : 'en-US'}`, `--accept-lang=${LANG === 'ar' ? 'ar' : 'en-US'}`, 'about:blank'], { stdio: 'ignore' });
  let page = null;
  for (let i = 0; i < 50 && !page; i++) {
    await sleep(200);
    try { page = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find(t => t.type === 'page'); } catch { /* not up yet */ }
  }
  if (!page) throw new Error('Chrome did not start');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let seq = 0; const pending = new Map();
  ws.onmessage = e => { const m = JSON.parse(e.data); const p = m.id && pending.get(m.id); if (!p) return; pending.delete(m.id); m.error ? p.rej(new Error(m.error.message)) : p.res(m.result); };
  const cdp = (method, params = {}) => new Promise((res, rej) => { const i = ++seq; pending.set(i, { res, rej }); ws.send(JSON.stringify({ id: i, method, params })); });
  const js = async expr => {
    const r = await cdp('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error((r.exceptionDetails.exception && r.exceptionDetails.exception.description) || r.exceptionDetails.text);
    return r.result.value;
  };
  const waitFor = async (expr, ms = 20000) => { const t = Date.now(); while (Date.now() - t < ms) { try { if (await js(expr)) return true; } catch { /* not yet */ } await sleep(250); } console.log('  (waited too long for: ' + expr.slice(0, 80) + ')'); return false; };
  const view = (width, height, deviceScaleFactor, mobile) => cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor, mobile: !!mobile });
  const go = async url => { await cdp('Page.navigate', { url }); await sleep(400); await waitFor('document.readyState === "complete"'); await sleep(900); await js(GRAB); };
  // a part: the whole page (page: true), or one element in the box an expression gives ({x, y, w, h}, in the view's pixels)
  const grab = async (name, opts) => {
    const o = opts.page ? `{ root: 'body', page: true, box: { x: 0, y: 0, w: innerWidth, h: innerHeight } }`
      : `(async () => { const b = await (${opts.box}); return { root: ${opts.root}, box: b, skip: ${JSON.stringify(opts.skip || '')} || null, clip: b.clip }; })()`;
    save(name, await js(`(async () => __grab(await (${o})))()`));
  };
  await cdp('Page.enable'); await cdp('Runtime.enable');

  if (!PROJ) {
    // ---- the console: a few sentences "heard" (typed into its test box), the last a reference that goes up by itself
    await view(1360, 850, 1);
    await go(BASE + '/');
    await waitFor(`!!document.querySelector('#simInput') && window.getComputedStyle(document.body).visibility !== 'hidden'`);
    await sleep(5000);                                                   // (the Bible and the quote search get ready)
    const say = async (t, wait) => { await js(`(() => { const i = document.querySelector('#simInput'); i.value = ${JSON.stringify(t)}; document.querySelector('#simForm').requestSubmit(); return true; })()`); await sleep(wait || 1800); };
    await say('As Jesus said in John 14:6, I am the way, the truth and the life');
    await say('ربنا عايزنا نرتاح فيه مهما كانت الظروف صعبة');
    await say('زي ما المسيح قال تعالوا إلي يا جميع المتعبين والثقيلي الأحمال وأنا أريحكم', 2500);
    await say('خلونا نرنم مع بعض ترنيمة الرب راعي وهو كفايتي', 2500);
    await say('وبعد كده نقرا من إنجيل يوحنا الأصحاح التالت والعدد ستاشر', 2500);
    await sleep(8000);                                                   // (the song card's videos from YouTube)
    await js(`document.activeElement && document.activeElement.blur()`);
    await js(`document.querySelector('#simInput').value = '', true`);
    await grab('console', { page: true });
    // (each card on its own, scrolled to the top of its list; a tall card is cut where the list ends, as in the pictures)
    for (const [name, test] of [['card-reference', `/John 3:16|يوحنا ٣: ١٦/.test(e.textContent)`], ['card-quote', `/Matthew 11:28|متى ١١: ٢٨/.test(e.textContent)`], ['card-song', `/الرب راعي وهو كفايتي/.test(e.textContent) && /PowerPoint/.test(e.textContent)`]]) {
      const find = `[...document.querySelectorAll('#cards .card')].find(e => e.offsetHeight && (${test}))`;
      try {
        await grab(name, { root: find, box: `(async () => { const e = ${find}; if (!e) throw new Error('no card'); e.scrollIntoView({ block: 'start' }); await new Promise(r => setTimeout(r, 400));
          const r = e.getBoundingClientRect(), list = document.querySelector('#cards').getBoundingClientRect(), bottom = Math.min(r.bottom, list.bottom, innerHeight);
          return { x: r.left - 6, y: r.top - 6, w: r.width + 12, h: bottom - r.top + 12, clip: bottom }; })()` });
      } catch (e) { console.log('  (' + name + ': ' + e.message + ')'); }
    }
    await js(`document.querySelector('#cards').scrollTop = 0, true`);
    await js(`document.querySelector('#autoBtn').click(), true`); await sleep(600);
    await grab('automatic', { root: `document.querySelector('#autoBtn').parentElement`, box: `(() => { const b = document.querySelector('#autoBtn').getBoundingClientRect(), m = document.querySelector('#autoMenu').getBoundingClientRect(); const x = Math.min(b.left, m.left) - 8, r = Math.max(b.right, m.right) + 8; return { x, y: b.top - 8, w: r - x, h: m.bottom - b.top + 16 }; })()` });
    await js(`document.querySelector('#autoBtn').click(), true`);

    // ---- the phone: the remote (with the PIN, never shown) and the viewer with Spanish
    const pin = String((await get('/api/remote/pin')).pin || '');
    secret = [pin.length >= 4 ? pin : ''];
    await view(390, 844, 1, true);
    await go(BASE + '/remote');
    await js(`localStorage.setItem('vf.remotePin', ${JSON.stringify(pin)}), true`);
    await go(BASE + '/remote');
    await waitFor(`!document.body.classList.contains('locked')`);
    await sleep(1500);
    await grab('phone-remote', { page: true });
    await go(BASE + '/viewer');
    await waitFor(`!!document.querySelector('.tl-sel')`); await sleep(1200);
    await js(`(() => { const s = [...document.querySelectorAll('.tl-sel')].find(x => x.offsetParent) || document.querySelector('.tl-sel'); s.value = 'es'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
    await sleep(6000);
    await grab('phone-viewer', { page: true });

    // ---- Settings: the four ways to hear, as cards
    await view(1280, 900, 1);
    await go(BASE + '/settings');
    await sleep(1500);
    await js(`document.querySelector('#speechProvider').scrollIntoView({ block: 'center' }), true`); await sleep(500);
    await grab('settings-speech', { root: `document.querySelector('#speechProvider')`, box: `(() => { const r = document.querySelector('#speechProvider').getBoundingClientRect(); return { x: r.left - 14, y: r.top - 14, w: r.width + 28, h: r.height + 28 }; })()` });
  } else {
    // ---- the projector (one set: the same in both languages). First John 3:16 goes up, said as in a sermon.
    await view(1360, 850, 1);
    await go(BASE + '/');
    await waitFor(`!!document.querySelector('#simInput')`); await sleep(5000);
    await js(`(() => { const i = document.querySelector('#simInput'); i.value = 'وبعد كده نقرا من إنجيل يوحنا الأصحاح التالت والعدد ستاشر'; document.querySelector('#simForm').requestSubmit(); return true; })()`);
    await sleep(3000);
    await view(1920, 1080, 1);
    await go(BASE + '/display?cast=1');
    await sleep(2500);
    await grab('display-verse', { page: true });
    await go(BASE + '/display?layout=lower&bg=green&cast=1');
    await sleep(2500);
    await grab('display-lower', { page: true });
    const lyr = JSON.parse(fs.readFileSync(path.join(process.argv[5], 'lyrics.json'), 'utf8')).songs.find(s => s[0] === 345);
    const slides = lyr[3].flatMap(p => p[1].map(sl => ({ chorus: p[0] === 1, lines: sl })));
    await post('/api/lyrics/show', { id: 345, title: lyr[1], slide: 0, total: slides.length, tag: slides[0].chorus ? 'القرار' : '', lines: slides[0].lines, next: slides[1] ? slides[1].lines : [] });
    await go(BASE + '/display?cast=1');
    await sleep(2500);
    await grab('display-song', { page: true });
    await post('/api/links/show', { kind: 'viewer' });
    await sleep(1500);
    // (an address like a church's, not this PC's)
    await js(`(() => { const u = 'http://192.168.1.20:5050/viewer'; document.getElementById('linkUrl').textContent = u.replace(/^https?:\\/\\//, ''); document.getElementById('linkQr').innerHTML = QR.svg(u, { border: 2 }); return true; })()`);
    await sleep(500);
    await grab('display-qr', { page: true });
  }
  ws.close();
  chrome.kill();
  console.log('done');
})().catch(e => { console.error('FAILED', e.message); process.exit(1); });
