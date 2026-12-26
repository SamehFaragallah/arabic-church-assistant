/* Arabic display fonts. The server keeps a copy of each font in data\fonts after the first
   download, so the display still looks right without internet. Shared by the display and
   settings pages. */
(function () {
  // bolder: how much thicker its bold's strokes are, in em (Settings → Display → Boldness)
  // lh: the line height on the display (1 Dec 2026: lowered by about a seventh, so the verse can be larger; Settings →
  // Display → Line spacing changes it)
  const FONTS = {
    naskh:        { name: 'Noto Naskh Arabic', scale: 1.0,  lh: 1.55, bolder: 0.030, label: 'Noto Naskh',   note: 'Classic Naskh, very readable (default)' },
    scheherazade: { name: 'Scheherazade New',  scale: 1.12, lh: 1.5, bolder: 0.034,  label: 'Scheherazade', note: 'Traditional, large letters' },
    cairo:        { name: 'Cairo',             scale: 0.92, lh: 1.5, bolder: 0.050,  label: 'Cairo',        note: 'Modern, clean' },
    tajawal:      { name: 'Tajawal',           scale: 1.0,  lh: 1.45, bolder: 0.059, label: 'Tajawal',      note: 'Modern, light' },
    readex:       { name: 'Readex Pro',        scale: 0.9,  lh: 1.5, bolder: 0.038,  label: 'Readex Pro',   note: 'Modern, wide' },
    kufi:         { name: 'Noto Kufi Arabic',  scale: 0.88, lh: 1.6, bolder: 0.050,  label: 'Noto Kufi',    note: 'Geometric Kufi' },
    jomhuria:     { name: 'Jomhuria',          scale: 1.35, lh: 1.15, bolder: 0.030, bold: false, label: 'Jomhuria',     note: 'Heavy; Tasbe7na’s slides' },
  };
  // 21 Dec 2026: no Amiri (the program draws a saved "amiri" in Noto Naskh): not offered, and a saved value still works
  const ALIAS = { amiri: 'naskh' };
  // The server answers immediately (empty when the font isn't saved yet, e.g. no internet), so a
  // page never waits for fonts; we retry a few times while the server downloads them.
  const loaded = new Set();
  async function loadCss(key, attempt) {
    attempt = attempt || 0;
    if (!attempt) { if (loaded.has(key)) return; loaded.add(key); }
    try {
      const r = await fetch('/fonts/' + key + '.css', { cache: 'no-store' });
      const css = r.ok ? await r.text() : '';
      if (css.indexOf('@font-face') >= 0) {
        const st = document.createElement('style');
        st.textContent = css;
        document.head.appendChild(st);
        // let pages re-measure text once the font has arrived
        setTimeout(() => window.dispatchEvent(new Event('vf-font-loaded')), 300);
        if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => window.dispatchEvent(new Event('vf-font-loaded')));
        return;
      }
    } catch (e) { /* server not reachable */ }
    const wait = [4000, 10000, 30000, 90000][attempt];
    if (wait) setTimeout(() => loadCss(key, attempt + 1), wait);
  }
  function loadFont(key) {
    key = ALIAS[key] || key;
    const k = FONTS[key] ? key : 'naskh';
    loadCss(k);
    return FONTS[k];
  }
  window.VF_FONTS = FONTS;
  window.VF_loadFont = loadFont;
  window.VF_loadCss = loadCss;
})();
