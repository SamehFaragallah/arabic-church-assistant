// Runs inside an app page (injected by capture.js): one part of the page as plain HTML, with every element's
// look written out as its own list of styles, so the website can show the part as text instead of a picture.
// Only the styles the app's own stylesheets set are written (with the values the browser worked out), plus the
// inherited ones on the part's outer element; the rest is the browser's default, the same in both places.
window.__grab = function (opts) {
  const root = typeof opts.root === 'string' ? document.querySelector(opts.root) : opts.root;
  if (!root) throw new Error('no part: ' + opts.root);
  const SKIP = /^(transition|animation|cursor|will-change|caret-color|outline|user-select|-webkit-user-select|pointer-events|scroll-|overscroll|resize|touch-action|-webkit-app-region|-webkit-tap-highlight-color|content-visibility|contain-intrinsic|view-transition|interpolate-size|scrollbar-)/;
  const INHERITED = ['color', 'font-family', 'font-size', 'font-style', 'font-weight', 'font-stretch', 'font-variant-ligatures', 'font-variant-numeric',
    'font-feature-settings', 'font-variation-settings', 'font-kerning', 'line-height', 'letter-spacing', 'word-spacing', 'text-align', 'text-indent',
    'text-transform', 'text-shadow', 'white-space-collapse', 'text-wrap-mode', 'word-break', 'overflow-wrap', 'direction', 'visibility',
    'list-style-type', 'list-style-position', 'text-rendering', '-webkit-font-smoothing', 'hyphens', 'quotes', 'border-collapse', 'border-spacing'];
  const BOX = ['display', 'position', 'margin-top', 'margin-bottom', 'margin-left', 'margin-right', 'padding-top', 'padding-bottom', 'padding-left',
    'padding-right', 'border-top-width', 'border-bottom-width', 'border-left-width', 'border-right-width', 'border-top-style', 'border-bottom-style',
    'border-left-style', 'border-right-style', 'border-top-color', 'border-bottom-color', 'border-left-color', 'border-right-color', 'font-size',
    'font-weight', 'font-family', 'line-height', 'background-color', 'color', 'text-align', 'vertical-align', 'border-top-left-radius',
    'border-top-right-radius', 'border-bottom-left-radius', 'border-bottom-right-radius', 'box-shadow', 'letter-spacing', 'list-style-type'];
  // the website's own rules on plain tags, undone where they reach a part
  const ALWAYS = { img: ['display', 'width', 'height', 'max-width', 'vertical-align'], a: ['color', 'text-decoration-line', 'text-decoration-color'],
    p: ['margin-top', 'margin-bottom'], figure: ['margin-top', 'margin-bottom', 'margin-left', 'margin-right'], bdi: ['white-space-collapse', 'text-wrap-mode'],
    code: ['font-family', 'font-size', 'background-color', 'padding-top', 'padding-bottom', 'padding-left', 'padding-right', 'border-top-left-radius',
      'border-top-right-radius', 'border-bottom-left-radius', 'border-bottom-right-radius', 'unicode-bidi'] };
  // tags the website styles (or that would make headings in its outline) become plain boxes
  const RETAG = { section: 'div', header: 'div', footer: 'div', nav: 'div', main: 'div', aside: 'div', article: 'div', h1: 'div', h2: 'div', h3: 'div',
    h4: 'div', h5: 'div', h6: 'div', body: 'div', form: 'div', fieldset: 'div', legend: 'div', dialog: 'div', details: 'div', summary: 'div', label: 'span' };
  const DROP = new Set(['script', 'style', 'template', 'noscript', 'link', 'meta', 'video', 'audio', 'object', 'embed', 'datalist', 'option']);
  const TEXTISH = el => /^(input|textarea|select)$/i.test(el.tagName) && !/^(checkbox|radio|range|hidden)$/.test(el.type || '');
  const warnings = [], urls = new Set(), frames = [];

  // ---- the elements that show, in order
  const els = [], idx = new Map(), blank = new Set();
  const consider = el => {
    const tag = el.tagName.toLowerCase();
    if (DROP.has(tag) || (el.type === 'hidden' && tag === 'input')) return;
    if (getComputedStyle(el).display === 'none') return;
    if (el !== root && el.checkVisibility && !el.checkVisibility()) return;   // (inside a closed <details>, and the like)
    if (opts.skip && el !== root && el.matches(opts.skip)) return;
    if (opts.clip != null && el !== root && el.getBoundingClientRect().top >= opts.clip) return;   // (below where the picture ended)
    if (tag === 'svg' && el !== root) { const r = el.getBoundingClientRect(); if (!r.width && !r.height) return; }   // (an icon sheet: its icons are copied where they are used)
    idx.set(el, els.length); els.push(el);
    const ecs = getComputedStyle(el);
    if (el !== root && (ecs.opacity === '0' || ecs.visibility === 'hidden')) { blank.add(el); return; }   // (kept for its room, without its unseen words)
    if (tag === 'svg' || TEXTISH(el) || tag === 'canvas' || tag === 'iframe') return;          // (an svg is copied as it is; a box's inside is its text)
    for (const c of el.children) consider(c);
  };
  consider(root);

  // ---- which properties the app's stylesheets set on each element (and on its ::before, ::after, ::placeholder)
  const rules = [];
  const walk = list => { for (const r of list) {
    if (r.type === 1) rules.push(r);
    else if (r.type === 4) { if (matchMedia(r.media.mediaText).matches) walk(r.cssRules); }
    else if (r.type === 12) { if (CSS.supports(r.conditionText)) walk(r.cssRules); }
    else if (r.cssRules && r.type !== 7) walk(r.cssRules);
  } };
  for (const s of document.styleSheets) { let l; try { l = s.cssRules; } catch (e) { continue; } walk(l); }
  const split = sel => { const out = []; let depth = 0, cur = ''; for (const ch of sel) { if (ch === '(' || ch === '[') depth++; if (ch === ')' || ch === ']') depth--; if (ch === ',' && !depth) { out.push(cur.trim()); cur = ''; } else cur += ch; } if (cur.trim()) out.push(cur.trim()); return out; };
  const decl = els.map(() => ({ main: new Set(), before: new Set(), after: new Set(), placeholder: new Set(), auto: new Set() }));
  const PSEUDO = /::?(before|after|placeholder|-webkit-input-placeholder)$/;
  for (const r of rules) {
    const names = [];
    for (let i = 0; i < r.style.length; i++) { const n = r.style[i]; if (!n.startsWith('--') && !SKIP.test(n)) names.push(n); }
    if (!names.length) continue;
    for (const part of split(r.selectorText)) {
      let base = part, kind = 'main';
      const m = part.match(PSEUDO);
      if (m) { base = part.slice(0, m.index); kind = /placeholder/.test(m[1]) ? 'placeholder' : m[1]; }
      if (/::/.test(base) || /:(before|after)\b/.test(base)) continue;      // (other pseudo-elements: scrollbars, slider parts)
      if (!base.trim() || /[\s>+~]$/.test(base)) base += '*';
      let hits; try { hits = [...root.querySelectorAll(base)]; if (root.matches(base)) hits.push(root); } catch (e) { continue; }
      const autos = kind === 'main' ? names.filter(n => /^margin/.test(n) && r.style.getPropertyValue(n).trim() === 'auto') : [];
      for (const h of hits) { const i = idx.get(h); if (i === undefined) continue; for (const n of names) decl[i][kind].add(n); for (const n of autos) decl[i].auto.add(n); }
    }
  }

  // (and what the app's own code put in an element's style attribute)
  els.forEach((el, i) => { for (let k = 0; k < el.style.length; k++) { const n = el.style[k]; if (!n.startsWith('--') && !SKIP.test(n)) decl[i].main.add(n); } });

  // ---- the values
  const val = (cs, n) => {
    let v = cs.getPropertyValue(n);
    if (/^overflow/.test(n)) v = v.replace(/auto|scroll/g, 'hidden');      // (no scroll bars in a picture)
    if (n === 'position' && v === 'fixed') v = 'absolute';
    if (/url\(/.test(v)) { (v.match(/url\("?([^")]+)"?\)/g) || []).forEach(u => urls.add(u)); }
    return v;
  };
  // what a plain element of each tag gets from the browser alone, in an empty page: a value the same as that is not written
  const isInherited = n => /^(color|font|line-height|letter-spacing|word-spacing|text-(align|indent|transform|shadow|wrap|rendering|underline|decoration-skip|emphasis|orientation|size-adjust|spacing)|white-space|word-break|overflow-wrap|line-break|hyphen|tab-size|direction|visibility|cursor|list-style|quotes|border-collapse|border-spacing|caption-side|empty-cells|writing-mode|-webkit-font-smoothing|-webkit-text-fill-color|-webkit-text-stroke|orphans|widows|paint-order|accent-color|caret-color|fill|stroke|image-rendering|forced-color-adjust|print-color-adjust|ruby-position|math-)/.test(n);
  const frame = document.createElement('iframe');
  frame.style.cssText = 'position:absolute;left:-9999px;top:0;width:800px;height:600px;border:0;visibility:hidden';
  document.documentElement.appendChild(frame);
  const bdoc = frame.contentDocument;
  bdoc.open(); bdoc.write('<!doctype html><html><head><style>.ps::before{content:""}</style></head><body><div id="p" style="font:italic 600 23px/2 Foo,serif;color:rgb(1,2,3);letter-spacing:3px;word-spacing:4px;text-transform:uppercase;text-indent:5px;text-align:right;white-space:pre;list-style-type:square;direction:rtl;text-shadow:1px 1px red;word-break:break-all;visibility:visible"></div></body></html>'); bdoc.close();
  const bwin = frame.contentWindow, parentP = bdoc.getElementById('p'), pcsBlank = bwin.getComputedStyle(parentP), defCache = new Map();
  const outTag = el => { const t = el.tagName.toLowerCase(); return RETAG[t] || (TEXTISH(el) || t === 'canvas' || t === 'iframe' ? 'span' : t); };
  const defaults = el => {
    const tag = outTag(el), type = tag === 'input' ? el.type : '', key = tag + '|' + type;
    if (defCache.has(key)) return defCache.get(key);
    const e = tag === 'svg' ? bdoc.createElementNS('http://www.w3.org/2000/svg', 'svg') : bdoc.createElement(tag);
    if (type) e.type = type;
    e.className = 'ps'; parentP.appendChild(e);
    const cs = bwin.getComputedStyle(e), ps = bwin.getComputedStyle(e, '::before');   // (asked one property at a time: not every one is listed)
    const r = { o: n => cs.getPropertyValue(n), p: n => ps.getPropertyValue(n), ua: n => cs.getPropertyValue(n) !== pcsBlank.getPropertyValue(n) };
    defCache.set(key, r); return r;
  };
  // (a border, rule or underline colour with nothing drawn is left out)
  const unseen = (cs, n) => { const m = n.match(/^border-(top|right|bottom|left)-color$/); if (m) return cs.getPropertyValue(`border-${m[1]}-style`) === 'none';
    if (n === 'column-rule-color') return cs.getPropertyValue('column-rule-style') === 'none'; if (n === 'text-decoration-color') return cs.getPropertyValue('text-decoration-line') === 'none'; return false; };
  // (sizes read differently outside a flex row or grid, e.g. min-width: 0 and auto both read 0px: always written when the app sets them)
  const CONTEXT = /^((min-|max-)?(width|height|inline-size|block-size)|transform-origin|perspective-origin)$/;
  const rootBox = root.getBoundingClientRect();
  const styles = els.map((el, i) => {
    const tag = el.tagName.toLowerCase(), cs = getComputedStyle(el), d = decl[i], names = new Set(d.main);
    const forced = new Set([...(ALWAYS[tag] || []), ...(el === root ? INHERITED : [])]);
    forced.forEach(n => names.add(n));
    if (RETAG[tag] || TEXTISH(el) || tag === 'canvas' || tag === 'iframe') BOX.forEach(n => names.add(n));
    if (el === root) { BOX.forEach(n => names.add(n)); names.add('width'); if (opts.page) names.add('height'); }
    const def = defaults(el), pcs = el === root ? null : getComputedStyle(el.parentElement);
    const o = {};
    for (const n of names) {
      const v = val(cs, n);
      if (v === '' || n === 'box-sizing') continue;
      if (!forced.has(n)) {
        if (unseen(cs, n)) continue;
        if (isInherited(n) ? (!def.ua(n) && pcs && val(pcs, n) === v) : (!CONTEXT.test(n) && def.o(n) === v)) continue;
      }
      o[n] = d.auto.has(n) && v !== '0px' ? 'auto' : v;      // (a margin the app set to auto stays auto: it takes up whatever room is left)
    }
    if (cs.boxSizing !== 'border-box') o['box-sizing'] = cs.boxSizing;   // (the website makes everything border-box)
    if (('white-space-collapse' in o) !== ('text-wrap-mode' in o)) { o['white-space-collapse'] = val(cs, 'white-space-collapse'); o['text-wrap-mode'] = val(cs, 'text-wrap-mode'); }
    if (TEXTISH(el)) {
      const ta = cs.textAlign, rtl = cs.direction === 'rtl';
      Object.assign(o, { display: /inline/.test(cs.display) ? 'inline-flex' : 'flex', 'align-items': tag === 'textarea' ? 'flex-start' : 'center',
        'justify-content': ta === 'center' ? 'center' : (ta === 'right' || (ta === 'end' && !rtl) || (ta === 'start' && rtl)) ? 'flex-end' : 'flex-start',
        'white-space-collapse': tag === 'textarea' ? 'preserve' : 'collapse', 'text-wrap-mode': tag === 'textarea' ? 'wrap' : 'nowrap',
        'overflow-x': 'hidden', 'overflow-y': 'hidden', 'text-overflow': 'ellipsis', width: cs.width, height: cs.height, direction: cs.direction });
      if (!el.value && el.placeholder) o.color = getComputedStyle(el, '::placeholder').color;
    }
    if (tag === 'canvas') Object.assign(o, { display: 'inline-block', width: cs.width, height: cs.height });
    if (tag === 'iframe') Object.assign(o, { display: cs.display === 'inline' ? 'inline-block' : cs.display, width: cs.width, height: cs.height, overflow: 'hidden' });
    if (el === root && !opts.page) {                                         // (placed where it was in the box the picture had)
      Object.assign(o, { position: 'absolute', left: (rootBox.left - opts.box.x) + 'px', top: (rootBox.top - opts.box.y) + 'px', width: rootBox.width + 'px',
        'margin-top': '0px', 'margin-bottom': '0px', 'margin-left': '0px', 'margin-right': '0px' });
    }
    const pseudo = {};
    for (const k of ['before', 'after']) {
      if (!d[k].size) continue;
      const ps = getComputedStyle(el, '::' + k);
      if (ps.content === 'none' || ps.content === 'normal') continue;
      const p = { content: ps.content };
      if (ps.boxSizing !== 'border-box') p['box-sizing'] = ps.boxSizing;
      for (const n of d[k]) {
        const v = val(ps, n);
        if (v === '' || n === 'content' || n === 'box-sizing' || unseen(ps, n)) continue;
        if (isInherited(n) ? val(cs, n) === v : def.p(n) === v) continue;
        p[n] = v;
      }
      pseudo[k] = p;
    }
    return { o, pseudo };
  });
  frame.remove();

  // ---- the HTML
  const esc = s => s.replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]);
  const q = s => String(s).replace(/&/g, '&amp;').replace(/"/g, '&quot;');
  const svgCopy = (el, i) => {
    const c = el.cloneNode(true);
    c.querySelectorAll('use').forEach(u => {
      const ref = (u.getAttribute('href') || u.getAttribute('xlink:href') || '').replace(/^#/, '');
      const sym = ref && document.getElementById(ref);
      if (!sym) { warnings.push('svg use without its symbol: ' + ref); u.remove(); return; }
      const g = document.createElementNS('http://www.w3.org/2000/svg', 'g');
      for (const a of sym.attributes) if (!/^(id|viewBox|class|style)$/i.test(a.name)) g.setAttribute(a.name, a.value);
      g.innerHTML = sym.innerHTML;
      if (!c.getAttribute('viewBox') && sym.getAttribute('viewBox')) c.setAttribute('viewBox', sym.getAttribute('viewBox'));
      u.replaceWith(g);
    });
    c.querySelectorAll('*').forEach(n => [...n.attributes].forEach(a => { if (/^(class|id|style|on|data-|aria-|tabindex|role)/i.test(a.name)) n.removeAttribute(a.name); }));
    [...c.attributes].forEach(a => { if (/^(class|id|style|on|data-|aria-|tabindex|role|focusable)/i.test(a.name)) c.removeAttribute(a.name); });
    c.setAttribute('aria-hidden', 'true'); c.setAttribute('class', 'k' + i);
    return c.outerHTML;
  };
  const KEEP = { img: ['alt', 'width', 'height'], td: ['colspan', 'rowspan'], th: ['colspan', 'rowspan'], ol: ['start', 'reversed'] };
  const render = n => {
    if (n.nodeType === 3) return esc(n.data);
    if (n.nodeType !== 1 || !idx.has(n)) return '';
    const i = idx.get(n), tag0 = n.tagName.toLowerCase();
    if (tag0 === 'svg') return svgCopy(n, i);
    let tag = RETAG[tag0] || tag0, attrs = ` class="k${i}"`, inner = null;
    if (n.getAttribute('dir')) attrs += ` dir="${q(n.getAttribute('dir'))}"`;
    if (n.getAttribute('lang')) attrs += ` lang="${q(n.getAttribute('lang'))}"`;
    for (const a of KEEP[tag0] || []) if (n.hasAttribute(a)) attrs += ` ${a}="${q(n.getAttribute(a))}"`;
    if (tag0 === 'img') { urls.add(n.currentSrc || n.src); return `<img${attrs} src="${q(n.currentSrc || n.src)}">`; }
    if (tag0 === 'br') return '<br>';
    if (tag0 === 'input') {
      if (/^(checkbox|radio|range)$/.test(n.type)) {
        attrs += ` type="${n.type}"` + (n.checked ? ' checked' : '');
        if (n.type === 'range') attrs += ` min="${q(n.min)}" max="${q(n.max)}" step="${q(n.step)}" value="${q(n.value)}"`;
        return `<input${attrs}>`;
      }
    }
    if (TEXTISH(n)) { tag = 'span'; inner = esc(tag0 === 'select' ? (n.selectedOptions[0] ? n.selectedOptions[0].text : '') : (n.value || n.placeholder || '')); }
    if (tag0 === 'canvas') { tag = 'span'; inner = ''; }
    // a frame of this app's own (the console's previews): what is inside it, taken the same way (9 Dec 2026: the next-up
    // preview showed the main preview's verse on the website)
    if (tag0 === 'iframe') {
      const r = getComputedStyle(n);
      let sub = '';
      try {
        const w = n.contentWindow;
        if (w && w.document && w.document.body) {
          if (!w.__grab) w.eval('window.__grab = ' + window.__grab.toString());
          frames.push(w.__grab({ root: 'body', page: true, box: { x: 0, y: 0, w: w.innerWidth, h: w.innerHeight } }));
          sub = ` data-mk-sub="${frames.length - 1}"`;
        }
      } catch (e) { warnings.push('frame not taken: ' + e.message); }
      return `<span${attrs} data-mk-frame="${Math.round(parseFloat(r.width))}x${Math.round(parseFloat(r.height))}"${sub}></span>`;
    }
    if (tag0 === 'hr') return `<hr${attrs}>`;
    if (inner === null) inner = blank.has(n) ? '' : [...n.childNodes].map(render).join('');
    return `<${tag}${attrs}>${inner}</${tag}>`;
  };
  const html = render(root);
  // the box's own colour: the first one behind the part
  let bg = 'transparent';
  for (let a = opts.page ? document.documentElement : root.parentElement; a; a = a.parentElement) { const c = getComputedStyle(a).backgroundColor; if (c && c !== 'rgba(0, 0, 0, 0)' && c !== 'transparent') { bg = c; break; } }
  if (opts.page) { const c = getComputedStyle(document.body).backgroundColor; if (c && c !== 'rgba(0, 0, 0, 0)') bg = c; }
  return { html, styles, bg, w: Math.round(opts.box.w), h: Math.round(opts.box.h), urls: [...urls], warnings, count: els.length, frames };
};
true;
