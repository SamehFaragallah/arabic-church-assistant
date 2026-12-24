// Makes the sample display states from the Bibles in data/ (node crates/display/tests/states/make_states.js).
// Each file is {"screen": <the server's screen event>, "settings": <the settings the display honours>}.
const fs = require('fs'), path = require('path'), zlib = require('zlib');
const data = path.join(__dirname, '..', '..', '..', '..', 'data');
const ar = JSON.parse(fs.readFileSync(path.join(data, 'ar_vandyke.json'), 'utf8').replace(/^\uFEFF/, ''));
const en = JSON.parse(fs.readFileSync(path.join(data, 'en_kjv.json'), 'utf8').replace(/^\uFEFF/, ''));
const toAr = n => String(n).replace(/\d/g, d => '٠١٢٣٤٥٦٧٨٩'[d]);
const vs = (b, book, ch, v1, v2) => { const o = []; for (let v = v1; v <= v2; v++) o.push({ n: v, text: b[book].chapters[ch - 1][v - 1] }); return o; };
const show = (book, name, nameEn, ch, v1, v2, extra) => Object.assign({ type: 'show', at: 1766300000000, by: 'operator',
  ref: { book: book + 1, chapter: ch, verse: v1, verseEnd: v2 === v1 ? undefined : v2 },
  label: `${name} ${toAr(ch)}: ${toAr(v1)}${v2 !== v1 ? '-' + toAr(v2) : ''}`, labelEn: `${nameEn} ${ch}:${v1}${v2 !== v1 ? '-' + v2 : ''}`,
  verses: vs(ar, book, ch, v1, v2), en: vs(en, book, ch, v1, v2), enVersion: 'KJV', fumsToken: null, forceEnglish: false, why: 'card' }, extra || {});
const john316 = show(42, 'يوحنا', 'John', 3, 16, 16);
const base = { font: 'naskh', layout: 'full', background: 'dark', showEnglish: false, textSize: 1, lineSpacing: 1, tashkeel: true,
  transition: 'rise', transitionMs: 450, showReference: true };
const st = (screen, settings) => ({ screen, settings: Object.assign({}, base, settings || {}) });
const song = lines => ({ type: 'lyrics', at: 1766300000000, by: 'operator', song: { id: 'sample-1', title: 'سبحوا الرب', slide: 0, total: 4,
  tag: 'القرار', lines, next: [] } });
const states = {
  'verse-ar': st(john316),
  'verse-en': st(john316, { showEnglish: true }),
  'passage-long': st(show(42, 'يوحنا', 'John', 3, 16, 23)),
  'verse-short': st(show(42, 'يوحنا', 'John', 11, 35, 35)),
  'song-4lines': st(song(['سَبِّحُوا الرَّبَّ يَا كُلَّ الأُمَمِ', 'بَارِكُوا اسْمَهُ القُدُّوسَ', 'لأَنَّ رَحْمَتَهُ إِلَى الأَبَدِ', 'وَأَمَانَتَهُ فِي كُلِّ جِيلٍ'])),
  'song-repeat': st(song(['سَبِّحُوا الرَّبَّ يَا كُلَّ الأُمَمِ', 'هَلِّلُويَا هَلِّلُويَا ×2', 'لأَنَّ رَحْمَتَهُ إِلَى الأَبَدِ'])),
  'picture': st({ type: 'image', at: 1766300000000, image: { name: 'sample.png', url: '/images/sample.png', zoom: 1, x: 0.5, y: 0.5 } }),
  'picture-zoom': st({ type: 'image', at: 1766300000000, image: { name: 'sample.png', url: '/images/sample.png', zoom: 2.5, x: 0.25, y: 0.3 } }),
  'qr-viewer': st({ type: 'link', at: 1766300000000, link: { kind: 'viewer', url: 'http://192.168.1.20:5050/viewer', web: false } }),
  'message': st({ type: 'message', at: 1766300000000, title: 'إعلان', text: 'اجتماع الصلاة يوم الأربعاء الساعة السابعة مساءً\nPrayer meeting on Wednesday at 7 PM' }),
  'empty': st({ type: 'clear', at: 1766300000000 }),
  'video': st({ type: 'video', at: 1766300000000, video: { id: 'abcdefghijk', title: 'ترنيمة' }, paused: false, volume: 80, muted: false }),
  'lower-verse-en': st(john316, { layout: 'lower', showEnglish: true, background: 'green' }),
  'verse-light-passage': st(show(18, 'مزمور', 'Psalm', 23, 1, 3), { background: 'light', showEnglish: true }),
  'bad-fields': { screen: { type: 'show', at: 'soon', label: 42, verses: [{ n: null, text: 7 }, 'x', { text: 'بَكَى يَسُوعُ.' }], en: 'none' },
                  settings: { font: 3, textSize: 'big', lineSpacing: 'x', transitionMs: 'slow', background: null, showReference: 0 } },
};
for (const k of ['naskh', 'scheherazade', 'cairo', 'tajawal', 'readex', 'kufi']) states['font-' + k] = st(john316, { font: k });
for (const [name, s] of Object.entries(states)) fs.writeFileSync(path.join(__dirname, name + '.json'), JSON.stringify(s, null, 1) + '\n');
// a small picture: 320 x 200, a gradient with a light disc
const W = 320, H = 200, raw = Buffer.alloc((W * 3 + 1) * H);
for (let y = 0; y < H; y++) { raw[y * (W * 3 + 1)] = 0; for (let x = 0; x < W; x++) {
  const d = Math.hypot(x - 110, y - 90) < 50, o = y * (W * 3 + 1) + 1 + x * 3;
  raw[o] = d ? 240 : 40 + x * 0.6; raw[o + 1] = d ? 220 : 70 + y * 0.5; raw[o + 2] = d ? 160 : 120; } }
const crc = b => { let c, t = []; for (let n = 0; n < 256; n++) { c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; }
  let r = 0xffffffff; for (const x of b) r = t[(r ^ x) & 255] ^ (r >>> 8); return (r ^ 0xffffffff) >>> 0; };
const chunk = (ty, d) => { const l = Buffer.alloc(4); l.writeUInt32BE(d.length); const td = Buffer.concat([Buffer.from(ty), d]); const c = Buffer.alloc(4); c.writeUInt32BE(crc(td)); return Buffer.concat([l, td, c]); };
const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(W, 0); ihdr.writeUInt32BE(H, 4); ihdr[8] = 8; ihdr[9] = 2;
fs.mkdirSync(path.join(__dirname, 'images'), { recursive: true });
fs.writeFileSync(path.join(__dirname, 'images', 'sample.png'), Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]));
console.log(Object.keys(states).length + ' states');
