// Puts the parts capture.js took into the website (8 Dec 2026): docs/mock.css (every look, the app's fonts) and each part's
// HTML in docs/index.html (Arabic) and docs/en/index.html, between <!--mock:NAME--> and <!--/mock--> (or in place of the
// picture it replaces, the first time). Usage: node build-mock.js <mock folder> <settest dir> <docs dir>
const fs = require('fs'), path = require('path');
const [MOCK, SETTEST, DOCS] = process.argv.slice(2).map(p => path.resolve(p));
const read = (lang, name) => JSON.parse(fs.readFileSync(path.join(MOCK, lang, name + '.json'), 'utf8'));
const PARTS = ['console', 'card-reference', 'card-quote', 'card-song', 'automatic', 'phone-remote', 'phone-viewer', 'settings-speech'];
const SCREENS = ['display-verse', 'display-song', 'display-lower', 'display-qr'];

// ---- the looks, once each
const looks = new Map();
const all = [];
for (const lang of ['ar', 'en']) for (const n of PARTS) all.push(read(lang, n));
for (const n of SCREENS) all.push(read('projector', n));
for (const p of all) for (const [cls, c] of Object.entries(p.css)) looks.set(cls, c);

// ---- the app's fonts (Google Fonts, SIL Open Font License): only the Latin and Arabic sets
const FONT_DIR = path.join(DOCS, 'fonts', 'app');
fs.mkdirSync(FONT_DIR, { recursive: true });
let faces = '';
const used = new Set();
for (const f of ['ui.css', 'naskh.css', 'en.css']) {
  const css = fs.readFileSync(path.join(SETTEST, 'fonts', f), 'utf8');
  for (const m of css.matchAll(/\/\* ([\w-]+) \*\/\s*(@font-face \{[^}]+\})/g)) {
    if (!/^(latin|arabic)$/.test(m[1])) continue;
    if (/font-style: italic/.test(m[2])) continue;
    const file = (m[2].match(/url\(\/fonts\/files\/([^)]+)\)/) || [])[1];
    if (!file) continue;
    const short = file.replace(/^s_/, '').replace(/_v\d+_/, '-').slice(0, 40) + '.woff2';
    if (!used.has(short)) { fs.copyFileSync(path.join(SETTEST, 'fonts', 'files', file), path.join(FONT_DIR, short)); used.add(short); }
    faces += m[2].replace(/url\([^)]+\)/, `url(fonts/app/${short})`).replace(/\n\s*/g, ' ').replace(/\s*\}$/, ' }') + '\n';
  }
}
for (const f of fs.readdirSync(FONT_DIR)) if (!used.has(f)) fs.unlinkSync(path.join(FONT_DIR, f));

// ---- docs/mock.css
let css = `/* The app's screens drawn as page elements (made by a script from the app itself; see the note in index.html).
   Each class is one element's look; .mk is the screen's box, scaled to fit by site.js. Fonts: IBM Plex Sans and IBM Plex Sans
   Arabic, Noto Naskh Arabic, EB Garamond (SIL Open Font License). */
${faces}.mk { position: relative; overflow: hidden; flex: none; margin-inline: auto; text-align: start; }
.mk .yt { display: block; background: linear-gradient(135deg, #2a2d33, #16181c); position: relative; }
.mk .yt::after { content: ''; position: absolute; inset: 0; margin: auto; width: 0; height: 0; border-style: solid; border-width: 9px 0 9px 15px; border-color: transparent transparent transparent rgba(255, 255, 255, .8); }
`;
// (longhands written as one shorthand where all of them are there: a smaller file, the same look)
const fold = s => {
  const o = new Map(s.split(';').filter(Boolean).map(d => { const i = d.indexOf(':'); return [d.slice(0, i), d.slice(i + 1)]; }));
  const four = (names, short) => {
    if (!names.every(n => o.has(n))) return null;
    const v = names.map(n => o.get(n));
    if (short === 'border-radius' && v.some(x => / /.test(x))) return null;
    names.forEach(n => o.delete(n));
    let out = v;
    if (v[1] === v[3]) { out = v.slice(0, 3); if (v[0] === v[2]) { out = v.slice(0, 2); if (v[0] === v[1]) out = [v[0]]; } }
    o.set(short, out.join(' '));
    return out.length === 1 ? out[0] : null;
  };
  const two = (names, short) => { if (!names.every(n => o.has(n))) return; const v = names.map(n => o.get(n)); names.forEach(n => o.delete(n)); o.set(short, v[0] === v[1] ? v[0] : v.join(' ')); };
  const sides = p => ['top', 'right', 'bottom', 'left'].map(x => p.replace('*', x));
  four(sides('padding-*'), 'padding'); four(sides('margin-*'), 'margin'); four(sides('*'), 'inset');
  const w = four(sides('border-*-width'), 'border-width'), st = four(sides('border-*-style'), 'border-style'), c = four(sides('border-*-color'), 'border-color');
  if (w && st && c) { o.delete('border-width'); o.delete('border-style'); o.delete('border-color'); o.set('border', w + ' ' + st + ' ' + c); }
  four(['border-top-left-radius', 'border-top-right-radius', 'border-bottom-right-radius', 'border-bottom-left-radius'], 'border-radius');
  two(['row-gap', 'column-gap'], 'gap'); two(['overflow-x', 'overflow-y'], 'overflow'); two(['background-position-x', 'background-position-y'], 'background-position');
  return [...o].map(([k, v]) => k + ':' + v).join(';');
};
for (const cls of [...looks.keys()].sort()) {
  const c = looks.get(cls);
  css += `.mk .${cls}{${fold(c.main)}}\n`;
  if (c.before) css += `.mk .${cls}::before{${fold(c.before)}}\n`;
  if (c.after) css += `.mk .${cls}::after{${fold(c.after)}}\n`;
}
fs.writeFileSync(path.join(DOCS, 'mock.css'), css);
console.log('mock.css', Math.round(css.length / 1024) + ' KB,', looks.size, 'looks,', used.size, 'font files');

// ---- each part's HTML in the pages
const snippet = p => {
  let html = p.html
    .replace(/<img class="([^"]+)"([^>]*?) src="https:\/\/i\.ytimg\.com\/[^"]*">/g, '<span class="$1 yt"></span>')   // (no YouTube pictures on the site)
    .replace(/\n\s*\n/g, '\n')
    // (the console's small view of the screen is a frame of the projector page: the projector's own copy, made small)
    .replace(/<span class="([^"]+)" data-mk-frame="(\d+)x(\d+)"[^>]*><\/span>/g, (m, cls, w) => {
      const d = read('projector', 'display-verse');
      return `<div class="${cls}"><div class="mk" style="width:${d.w}px;height:${d.h}px;background:${d.bg};zoom:${(+w / d.w).toFixed(4)}">${d.html}</div></div>`;
    });
  if (/src="http:\/\/localhost/.test(html)) throw new Error(p.name + ': a picture from the app is in it');
  return `<!--mock:${p.name}--><div class="mk" data-w="${p.w}" data-h="${p.h}" style="width:${p.w}px;height:${p.h}px;background:${p.bg}" inert>${html}</div><!--/mock-->`;
};
for (const [file, lang, img] of [['index.html', 'ar', 'img/'], ['en/index.html', 'en', '../img/']]) {
  const f = path.join(DOCS, file);
  let page = fs.readFileSync(f, 'utf8');
  for (const n of [...PARTS, ...SCREENS]) {
    const p = SCREENS.includes(n) ? read('projector', n) : read(lang, n);
    const s = snippet(p);
    const marked = new RegExp(`<!--mock:${n}-->[\\s\\S]*?<!--/mock-->`);
    if (marked.test(page)) page = page.replace(marked, () => s);
    else {
      const src = img + n + (SCREENS.includes(n) ? '' : '-' + lang) + '.webp';
      const tag = new RegExp(`<img src="${src.replace(/[.]/g, '\\.')}"[^>]*>`);
      if (!tag.test(page)) throw new Error(file + ': no place for ' + n);
      page = page.replace(tag, () => s);
    }
  }
  fs.writeFileSync(f, page);
  console.log(file, Math.round(page.length / 1024) + ' KB');
}
