/* Arabic Church Assistant — operator console (desktop app or browser) */
(function () {
  'use strict';
  const VE = window.VerseEngine;
  const $ = s => document.querySelector(s);
  const esc = s => String(s == null ? '' : s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  // A word put into a text box where its cursor is, with a space before and after it where one is needed (and after it at
  // the end, ready for the next word); the cursor goes on after it.
  // (added to what is there, never in place of it: words that are selected stay, and the word goes after them; with the
  // box not in use, at the end. 29 Nov: "+ كلمه ولحن" took away what was typed.)
  function insertAtCursor(box, word) {
    const v = box.value, inUse = document.activeElement === box && box.selectionEnd != null;
    if (v.includes(word)) { box.focus(); return; }          // (there already)
    const a = inUse ? box.selectionEnd : v.length;
    const before = v.slice(0, a), after = v.slice(a);
    const text = (before && !/\s$/.test(before) ? ' ' : '') + word + (/^\s/.test(after) ? '' : ' ');
    box.value = before + text + after;
    box.focus();
    box.setSelectionRange(a + text.length, a + text.length);
    box.dispatchEvent(new Event('input', { bubbles: true }));
  }
  const desktop = window.vfDesktop || null;          // the desktop app's extras (electron/preload.js)

  // ================================================================ server API
  const api = {
    async get(p) {
      const r = await fetch(p, { cache: 'no-store' });
      const j = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(j.message || j.error || 'HTTP ' + r.status);
      return j;
    },
    async post(p, body) {
      const r = await fetch(p, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body || {}) });
      const j = await r.json().catch(() => ({}));
      if (!r.ok) { const e = new Error(j.message || j.error || 'HTTP ' + r.status); e.data = j; throw e; }
      return j;
    },
  };
  const lost = () => banner('Lost the connection to Arabic Church Assistant\'s server. If this keeps happening, close Arabic Church Assistant and open it again.', 'error', 'conn');

  // ================================================================ banner / status
  let bannerKey = null, bannerTimer = null;
  // (an info bar can be closed: 1 Dec 2026, "Updated to …" stayed for good with no way to close it)
  function banner(html, kind, key, ms) {
    const b = $('#banner');
    b.className = 'banner' + (kind === 'info' ? ' info' : '');
    b.innerHTML = html;
    if (kind === 'info') {
      const x = document.createElement('button');
      x.className = 'banner-x'; x.type = 'button'; x.title = 'Close'; x.setAttribute('aria-label', 'Close'); x.textContent = '×';
      x.onclick = () => clearBanner();
      b.appendChild(x);
    }
    b.hidden = false;
    bannerKey = key || null;
    clearTimeout(bannerTimer);
    if (ms) bannerTimer = setTimeout(() => clearBanner(key), ms);
  }
  function clearBanner(key) {
    if (key && bannerKey !== key) return;
    $('#banner').hidden = true;
    bannerKey = null;
  }
  let statusText = '';
  function setStatus(s) { if (s !== statusText) { statusText = s; const el = $('#status'); el.textContent = s; el.title = s; } }

  // ================================================================ settings (kept by the server in settings.json)
  const DEFAULTS = { listenLang: 'ar', autoShow: false, catchQuotes: true, autoShowQuotes: false, quoteLive: true, navFollow: true, readAlong: true, readEnd: true, readLead: 1, songFollow: false, songEarly: 1,
    cardOnly: [], tashkeel: true, videoDetect: true, videoAutoPlay: true, videoPlayOnce: true, englishVersion: 'kjv', englishForEnglish: true, showEnglish: false,
    apiBibleAbbr: '', inputKind: 'mic', micName: '', speakerName: '' };
  let settings = Object.assign({}, DEFAULTS);
  async function saveSettings(partial) {
    Object.assign(settings, partial);
    try { await api.post('/api/settings', partial); } catch (e) { banner('Could not save the setting: ' + esc(e.message), 'error', 'save'); }
  }
  function onServerSettings(s) {
    const ver0 = settings.englishVersion + '|' + settings.apiBibleId;
    settings = Object.assign({}, settings, s);
    toPreview({ vfSettings: settings });
    if (detector) detector.opts.quotes = settings.catchQuotes;
    syncControls();
    refreshInputs();
    if (ver0 !== settings.englishVersion + '|' + settings.apiBibleId) loadDisplayEnglish();
    updateStatusLine();
    // the app's language changed in Settings: open the console again in it (the welcome changes it by itself)
    const want = settings.uiLang === 'ar' ? 'ar' : 'en', have = document.documentElement.dataset.ui === 'ar' ? 'ar' : 'en';
    if (want !== have && !(window.ACAWelcome && window.ACAWelcome.open)) location.reload();
  }

  // ================================================================ Bible
  let bible = null, bibleEn = null, detector = null, director = null, bibleEdition = '', fuzzyIdx = null;
  let hold = false;       // Hold: detections still make cards, but nothing changes the screens by itself (kept by the server, for every console)
  async function loadBibles() {
    setStatus('Loading the Bible…');
    const r = await fetch('/api/bible/ar', { cache: 'no-store' });
    if (!r.ok) { const e = await r.json().catch(() => ({})); throw new Error(e.error || 'Could not load the Arabic Bible'); }
    bibleEdition = r.headers.get('X-Bible-Edition') || '';
    bible = new VE.Bible(await r.json());
    detector = new VE.Detector(bible, { quotes: settings.catchQuotes });
    // What goes on screen by itself is decided by the Director (public/engine.js): this page draws the cards and sends the screen.
    director = new VE.Director(bible, detector, { settings: () => settings, card: (c, info) => addCard(c, info), show: putOnScreen, english: () => enBibles,
      sighted: r => warmEnglish(r, r.lang === 'en') });      // a quote is being said: its English text is fetched before it is needed
    director.hold = hold;
    if (lastScreenState) director.onScreen(lastScreenState.type, lastScreenState.ref);
    loadPhrases();
    const qi = new VE.QuoteIndex();
    qi.build(bible).then(() => {
      detector.setQuoteIndex(qi);
      updateStatusLine();
      const fi = new VE.FuzzyQuoteIndex();
      fi.build(bible).then(() => { fuzzyIdx = fi; detector.setFuzzyQuoteIndex(fi); updateStatusLine(); loadEnglish(); });
    });
    loadDisplayEnglish();
  }
  // Set prayers and formulas (Settings -> Set prayers): their words are not quotations
  async function loadPhrases(list) {
    try { if (!list) list = (await api.get('/api/phrases')).phrases; } catch { return; }
    if (detector && Array.isArray(list)) detector.setPhrases(list);
  }
  // English quotes: every built-in translation on this PC (KJV, BSB, WEB, ASV) goes into one index so a
  // quote in any wording (even NIV/ESV-style) is recognized.
  const BUILT_IN_EN = ['kjv', 'bsb', 'web', 'asv'];
  let bibleEnVersion = '', enIndexReady = false;
  let enBibles = [];      // the same translations, kept for following a reading in English (the Director lines the words up with them)
  async function fetchEnglish(v) {
    const r = await fetch('/api/bible/en?v=' + v, { cache: 'no-store' });
    return r.ok ? new VE.Bible(await r.json()) : null;
  }
  async function loadEnglish() {
    let have = {};
    try { have = (await api.get('/api/status')).english || {}; } catch { /* use what we can get */ }
    const versions = BUILT_IN_EN.filter(v => have[v] || v === 'kjv');
    const qe = new VE.QuoteIndex({ tokenize: VE.enTokens }), kept = [];
    for (const v of versions) {
      try { const b = await fetchEnglish(v); if (b) { await qe.addBible(b); kept.push(b); } } catch { /* skip that one */ }
    }
    qe.finalize(); qe.ready = true;
    detector.setEnglishQuoteIndex(qe);
    // … and the tolerant one, for an English quote with a word or two misheard (2 Dec: "Forgot so love the world")
    const fe = new VE.FuzzyQuoteIndex({ tokenize: VE.enTokens }), list = [];
    for (const b of kept) b.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((t, vi) => list.push([bi + 1, ci + 1, vi + 1, t]))));
    await fe.buildFrom(list, 4000);
    detector.setEnglishFuzzyIndex(fe);
    enBibles = kept;
    enIndexReady = true;
    updateStatusLine();
    if (versions.length < BUILT_IN_EN.length && !loadEnglish.retried) { loadEnglish.retried = true; setTimeout(loadEnglish, 120000); }
  }
  async function loadDisplayEnglish() {
    // (an online translation's stand-in for when it can't be reached: the KJV for the NKJV and its kin, else the BSB)
    const v = BUILT_IN_EN.includes(settings.englishVersion) ? settings.englishVersion : /KJV/i.test(settings.apiBibleAbbr || '') && settings.englishVersion === 'apibible' ? 'kjv' : 'bsb';
    if (bibleEn && bibleEnVersion === v) return;
    let b = null;
    try { b = await fetchEnglish(v); } catch { /* fall back below */ }
    if (!b && v !== 'kjv') { try { b = await fetchEnglish('kjv'); } catch { /* none */ } bibleEnVersion = 'kjv'; } else bibleEnVersion = v;
    if (b) bibleEn = b;
  }
  const isOnlineEnglish = () => settings.englishVersion === 'esv' || settings.englishVersion === 'apibible';
  const onlineName = () => settings.englishVersion === 'esv' ? 'ESV' : (settings.apiBibleAbbr || 'API.Bible');
  function withTimeout(p, ms) { return Promise.race([p, new Promise((_, rej) => setTimeout(() => rej(new Error('took too long')), ms))]); }
  const enCache = new Map();
  async function englishFor(r, quiet) {
    const e = r.verseEnd || r.verse;
    if (isOnlineEnglish()) {
      const key = `${settings.englishVersion}|${settings.apiBibleId}|${r.book}.${r.chapter}.${r.verse}-${e}`;
      try {
        let j = enCache.get(key);
        if (!j) { j = await withTimeout(api.get(`/api/verse-en?b=${r.book}&c=${r.chapter}&v=${r.verse}&e=${e}`), 4000); enCache.set(key, j); if (enCache.size > 200) enCache.delete(enCache.keys().next().value); }
        if (j && j.verses && j.verses.length) { clearBanner('english'); return { verses: j.verses, version: j.version, fumsToken: j.fumsToken || null }; }
      } catch (err) {
        if (quiet) return null;
        banner(`Couldn't get the ${esc(onlineName())} text (${esc(err.message)}), so the ${esc(bibleEnVersion.toUpperCase())} is shown instead. Check Settings → English on screen.`, 'info', 'english', 12000);
      }
    }
    if (!bibleEn) return null;
    return { verses: rangeText(r, bibleEn), version: bibleEnVersion.toUpperCase() };
  }

  // An online translation takes a fifth to half a second to answer, and a verse waits for it before it goes up. So the
  // text is asked for as soon as it is likely to be wanted: when a quote is first heard, and for the verse after the
  // one on the screen (a reading goes there next).
  function warmEnglish(r, english) {
    if (!r || r.verse == null || !isOnlineEnglish() || !(settings.showEnglish || (english && settings.englishForEnglish !== false))) return;
    englishFor({ book: r.book, chapter: r.chapter, verse: r.verse }, true).catch(() => {});
  }

  // ================================================================ transcript
  const tEl = $('#transcript');
  let interimEl = null;
  function stickBottom(fn) {
    const atBottom = tEl.scrollHeight - tEl.scrollTop - tEl.clientHeight < 60;
    fn();
    if (atBottom) tEl.scrollTop = tEl.scrollHeight;
  }
  function addFinal(text, found, vids, lang) {
    stickBottom(() => {
      tEl.querySelectorAll('.empty').forEach(x => x.remove());
      const p = document.createElement('p');
      p.className = 'seg' + (lang === 'en' ? ' en' : '');
      p.dir = 'auto';
      p.textContent = text;
      for (const c of found) {
        const s = document.createElement('span');
        s.className = 'hit'; s.textContent = c.label; s.title = 'Show ' + c.labelEn;
        s.onclick = () => (c.verse != null ? show(c, 'transcript') : null);
        p.appendChild(s);
      }
      for (const m of vids || []) {
        const s = document.createElement('span');
        s.className = 'hit video'; s.textContent = '▶ ' + m.video.title; s.title = 'Play this video on screen';
        s.onclick = () => playVideo(m.video);
        p.appendChild(s);
      }
      tEl.insertBefore(p, interimEl && interimEl.parentNode ? interimEl : null);
      while (tEl.children.length > 400) tEl.removeChild(tEl.firstChild);
    });
  }
  function setInterim(text) {
    stickBottom(() => {
      if (!interimEl) { interimEl = document.createElement('p'); interimEl.className = 'seg interim'; interimEl.dir = 'auto'; }
      interimEl.textContent = text;
      if (text && !interimEl.parentNode) tEl.appendChild(interimEl);
      if (!text && interimEl.parentNode) interimEl.remove();
    });
  }
  // late: the sentence was heard a while ago (the speech model was loading): for the transcript and the cards, not the screen
  // seg: the engine's number for the sentence (the words still being said carry the same one)
  // The sentence the verse rules are looking at (the engine's number for it), so that a card they make marks it: its
  // words then make no song card (lyricsHeard). A quote goes up while it is still being said, before its sentence ends.
  let cardSeg = null;
  const verseSegs = [];
  function handleFinal(text, lang, late, seg) {
    text = (text || '').trim();
    if (!text || !director) return;
    setInterim('');
    // (hymns first: a hymn named in the sentence makes its verse-like words its name, not a verse quoted)
    const hymns = handleVideos(text);
    let found, quoted = false;
    cardSeg = seg;
    try { const r = director.final(text, late, seg, hymns.named ? { hymn: true } : null); found = r.found; quoted = !!r.quoted; }   // cards and screen changes come back through addCard / putOnScreen
    finally { cardSeg = null; }
    addFinal(text, found, hymns.found, lang || (VE.isEnglish(text) ? 'en' : 'ar'));
    if (!late) lyricsHeard(text, seg, found, quoted);   // the words of a song in it
  }
  function handleInterim(text, seg) {
    setInterim(text);
    if (!director || !text) return;
    cardSeg = seg;
    try { director.interim(text, seg); } finally { cardSeg = null; }
    songWords(text);
    songCardEarly(text, seg);
  }
  // (a screen that moved on at the end of a verse goes back when nothing follows: the rules look once a second)
  setInterval(() => { if (director) director.tick(); }, 1000);

  // ================================================================ cards
  const cardsEl = $('#cards');
  const cards = [];
  const SOURCE_LABEL = { reference: 'Mentioned', context: 'Same chapter', quote: 'Quoted', manual: 'Search', next: 'Next verse', prev: 'Previous verse', read: 'Read on', plan: 'Plan', phrase: 'Set prayer' };
  const isLong = r => r.verseEnd != null && r.verseEnd - r.verse + 1 > 3;   // more than 3 verses: one at a time
  const plain = s => VE.stripTashkeel(s || '');
  const timeStr = t => new Date(t || Date.now()).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit', second: '2-digit' });

  // info: from the Director for what it found ({ partial, auto }); absent for cards made by a search, the picker or the phone
  function addCard(c, info) {
    if (director) director.noteCard(c);
    if (cardSeg != null && !verseSegs.includes(Math.floor(cardSeg))) { verseSegs.push(Math.floor(cardSeg)); if (verseSegs.length > 40) verseSegs.shift(); }
    cardsEl.querySelectorAll('.empty').forEach(x => x.remove());
    const el = $('#cardTpl').content.firstElementChild.cloneNode(true);
    c.el = el;
    const badge = el.querySelector('.badge');
    badge.textContent = (SOURCE_LABEL[c.source] || c.source) + (c.probable ? ' · not sure' : '') + (c.lang === 'en' ? ' · English' : '') + (inPlan(c) ? ' · in the plan' : '');
    badge.classList.add(c.source);
    el.querySelector('.time').textContent = timeStr(c.time);
    el.querySelector('.card-label').textContent = c.label;
    el.querySelector('.card-label-en').textContent = c.labelEn;
    const textEl = el.querySelector('.card-text');
    const note = el.querySelector('.card-note');
    const showBtn = el.querySelector('.btn-show');
    if (c.verse != null && isLong(c)) {
      textEl.textContent = plain(bible.verse(c.book, c.chapter, c.verse)) + ' …';
      note.textContent = `${c.verseEnd - c.verse + 1} verses, one at a time (→)`;
      showBtn.textContent = 'Show verse ' + c.verse;
      showBtn.onclick = () => show({ book: c.book, chapter: c.chapter, verse: c.verse, verseEnd: c.verseEnd, lang: c.lang }, 'card');
    } else if (c.verse != null) {
      textEl.textContent = rangeText(c).map(v => plain(v.text)).join(' ');
      showBtn.onclick = () => show(c, 'card');
    } else {
      textEl.textContent = 'اختر العدد · pick the verse';
      const grid = el.querySelector('.verse-grid');
      grid.hidden = false;
      const n = bible.verseCount(c.book, c.chapter);
      for (let v = 1; v <= n; v++) {
        const b = document.createElement('button');
        b.textContent = v;
        b.onclick = () => show({ book: c.book, chapter: c.chapter, verse: v }, 'card');
        grid.appendChild(b);
      }
      showBtn.textContent = 'Show verse 1';
      showBtn.onclick = () => show({ book: c.book, chapter: c.chapter, verse: 1 }, 'card');
    }
    if (c.probable) note.textContent = 'Not sure of the place';
    // A colour says what happened (the user, 6 Dec: "instead of … explanations, just show a colour"): green, it went on
    // screen by itself; orange, it stayed a card. Why it stayed a card is in the colour's tooltip (and the log).
    if (info && 'auto' in info) {
      el.classList.add(info.auto ? 'went-up' : 'not-up');
      badge.title = info.auto ? 'Went on screen by itself' : 'Not on screen' + (info.held ? `: ${info.held}` : '');
    }
    // "Card only": quoted words never put this verse on screen by themselves (a line said every week)
    const never = el.querySelector('.btn-never');
    if (never && c.source === 'quote' && c.verse != null) {
      const key = `${c.book}:${c.chapter}:${c.verse}`;
      const paint = () => { const on = (settings.cardOnly || []).includes(key); never.textContent = on ? '✓ Card only' : 'Card only'; never.classList.toggle('on', on); };
      never.hidden = false;
      paint();
      never.onclick = () => {
        const list = (settings.cardOnly || []).filter(k => k !== key);
        if (list.length === (settings.cardOnly || []).length) list.push(key);
        saveSettings({ cardOnly: list }).then(paint);
      };
    }
    el.querySelector('.card-label').onclick = () => showBtn.click();
    el.querySelector('.btn-plan').onclick = () => { addPlanItems([planItemFor(c)]); el.querySelector('.btn-plan').textContent = '✓ In plan'; };
    if (c.verse != null && (c.lang === 'en' || settings.showEnglish)) {
      const enEl = document.createElement('div');
      enEl.className = 'card-en';
      enEl.dir = 'ltr';
      const r0 = isLong(c) ? { book: c.book, chapter: c.chapter, verse: c.verse } : c;
      if (bibleEn) enEl.textContent = rangeText(r0, bibleEn).map(v => v.text).join(' ') + '  · ' + bibleEnVersion.toUpperCase();
      textEl.after(enEl);
      if (isOnlineEnglish()) englishFor(r0).then(x => { if (x && x.verses.length) enEl.textContent = x.verses.map(v => v.text).join(' ') + '  · ' + x.version; });
      if (!c.lang || c.lang === 'ar') enEl.classList.add('dim');
    }
    if (c.alsoIn && c.alsoIn.length) {
      const also = el.querySelector('.card-also');
      also.append(c.match && c.match.fuzzy ? 'Or perhaps:' : 'Same words also in:');
      for (const r of c.alsoIn) {
        const b = document.createElement('button');
        b.textContent = r.label || VE.refLabel(r); b.title = r.labelEn || VE.refLabel(r, { lang: 'en' });
        b.onclick = () => show(r, 'card');
        also.appendChild(b);
      }
    }
    el.querySelector('.x').onclick = () => { el.remove(); const i = cards.indexOf(c); if (i >= 0) cards.splice(i, 1); };
    cardsEl.prepend(el);
    cards.unshift(c);
    el.classList.add('fresh');
    setTimeout(() => el.classList.remove('fresh'), 6000);
    while (cards.length > 80) { const old = cards.pop(); old.el.remove(); }
    // the record of the service (data\history): what was found, and whether it went up by itself
    if (info && 'auto' in info) {
      api.post('/api/card', { label: c.label, labelEn: c.labelEn, ref: { book: c.book, chapter: c.chapter, verse: c.verse, verseEnd: c.verseEnd || null }, source: c.source,
        auto: !!info.auto, partial: !!info.partial, probable: !!c.probable, held: info.held || undefined,
        match: c.match ? { hits: c.match.hits, fuzzy: !!c.match.fuzzy, fresh: c.match.fresh, block: c.match.block, coverage: c.match.coverage } : undefined }).catch(() => {});
    }
  }

  // ================================================================ YouTube videos
  let videoLib = { playlists: [] }, videoMatcher = null, mineIndex = null, videosById = new Map(), playingId = null;
  const mentioned = new Map();
  // when each video was last started or stopped: a hymn announced again plays again, but not one that is playing, and
  // not within 20 s of its start or stop (the same announcement heard twice, or the hymn's own first line)
  const lastPlayed = new Map();
  const mayAutoPlay = id => id !== playingId && Date.now() - (lastPlayed.get(id) || 0) > 20000;
  // the hymns that have played by themselves since the app was opened (Settings: each plays by itself once)
  const autoPlayed = new Set();
  const ytThumb = id => `https://i.ytimg.com/vi/${encodeURIComponent(id)}/mqdefault.jpg`;
  document.addEventListener('error', e => { if (e.target.tagName === 'IMG') e.target.style.visibility = 'hidden'; }, true);
  function setLibrary(lib) {
    videoLib = lib && Array.isArray(lib.playlists) ? lib : { playlists: [] };
    videosById = new Map();
    for (const p of videoLib.playlists) for (const v of p.videos || []) if (!videosById.has(v.id)) videosById.set(v.id, Object.assign({ playlist: p.title }, v));
    const all = [...videosById.values()];
    videoMatcher = all.length ? new VE.VideoMatcher(all) : null;
    mineIndex = all.length ? new VE.SongIndex(all) : null;          // (a song's video looked for by its title: songVideo)
    $('#videoCount').textContent = all.length ? String(all.length) : '';
    renderPlaylists();
    renderVideoList();
  }
  let hymnPrev = '';                          // the sentence before (a hymn announced at its end, named in the next)
  // -> { found: the playlist videos mentioned, named: a hymn was named or announced and found (a card was made for it) }
  function handleVideos(text) {
    if (settings.videoDetect === false) return { found: [], named: false };
    const found = videoMatcher ? videoMatcher.process(text) : [];
    // A hymn announced or named that is not in these playlists: what the video database has by that name, as a card to
    // pick from (it never plays by itself). Nothing in the database either, and it was clearly announced: the card
    // offers to look on YouTube.
    let said = songIndex.process(text);
    // a name that begins with a word for a hymn, or that came in the sentence after the announcement («هنرنم ترنيمة.» then
    // «تسبيح للرب هيعلى.», 5 Dec): asked for by the words after «ترنيمة» as they are, among the songs' titles (VE.hymnAsked)
    if (!said && songLines && !found.some(m => m.cued)) { const a = VE.hymnAsked(hymnPrev, text); if (a && songLines.named(a.words, true)) said = a; }
    hymnPrev = text;
    // The song it is, when what follows «ترنيمة» is a song's title or a line of it (Tasbe7na's songs): its words go on the
    // card, and the video database is asked for its title too (29 Nov: «حبيبي سباني بحبه سباني», a line of «أدنو إليك»;
    // «تكفيني نعمتك», which the video database did not have)
    const song = said && songLines && !found.some(m => m.cued) ? songLines.named(said.words, said.strong) : null;
    const s = song && lyrics ? lyrics.songs[song.song] : null;
    if (s && (!said.matches.length || said.close)) {
      const byTitle = songIndex.lookup(VE.normalize(s.title).split(' ').filter(Boolean), 12);
      if (byTitle.length) { said.matches = byTitle; said.close = false; }
    }
    // asked for as a hymn, by a name nothing begins like: the titles nearest to what was heard (2 Dec: «ترنيمة وص البحر
    // الهايش», for «وسط البحر الهايج», brought nothing)
    if (said && said.strong && !s && !said.matches.length && songIndex.nearTitles) {
      const near = songIndex.nearTitles(said.words, 8);
      if (near.length) { said.matches = near; said.close = true; }
    }
    // (a near title too when «ترنيمة» came right before the words: «ترنيمة باركي يا نفس الراب»). A hymn asked for by name
    // («ترنيمة …») has its card even when nothing by that name was found: it offers YouTube's search for what was heard. A
    // card nobody wanted is easily closed; a hymn asked for that does not come up is the one that matters.
    const saidShown = !!(said && !found.some(m => m.cued) && (s || (said.close ? said.kind === 'invite' || said.titled : said.matches.length || said.named || said.titled)));
    if (saidShown) {
      addSongsCard(said, s ? { song: s, slide: song.slide } : null, said.kind === 'invite' ? 'announced' : 'named');
      api.post('/api/hymn', { heard: said.heard, how: said.kind === 'invite' ? 'announced' : 'named', found: said.matches.length, title: said.matches.length ? said.matches[0].video.title : '',
        song: s ? s.title : undefined, songs: said.matches.slice(0, 6).map(m => ({ id: m.video.id, title: m.video.title })) }).catch(() => {});   // (the phone lists them too)
    }
    for (const m of found) {
      mentioned.set(m.video.id, Date.now());
      const old = m.repeat && cardsEl.querySelector(`.video-card[data-vid="${CSS.escape(m.video.id)}"]`);
      if (old) {
        cardsEl.prepend(old);
        old.classList.remove('fresh'); void old.offsetWidth; old.classList.add('fresh');
        clearTimeout(old._fresh); old._fresh = setTimeout(() => old.classList.remove('fresh'), 6000);
      } else addVideoCard(m);
      // (mentioned before is no reason not to play: it may not have been clear enough to play then. Played by itself
      //  before is one, unless that is turned off in Settings: the card is there, and its Play button)
      let played = false;
      // (not over a picture or the viewer's QR code: the card is there, with its Play button. 13 Dec 2026)
      const pictureUp = !!(lastScreenState && (lastScreenState.type === 'image' || lastScreenState.type === 'link'));
      if (settings.videoAutoPlay && m.sure && pictureUp) {
        const note = (old || cardsEl.querySelector(`.video-card[data-vid="${CSS.escape(m.video.id)}"]`) || document).querySelector('.card-note');
        if (note && !/a picture is on the screen/.test(note.textContent)) note.textContent += ' (it did not play by itself: a picture is on the screen)';
      } else if (settings.videoAutoPlay && m.sure && mayAutoPlay(m.video.id)) {
        if (settings.videoPlayOnce !== false && autoPlayed.has(m.video.id)) {
          const note = (old || cardsEl.querySelector(`.video-card[data-vid="${CSS.escape(m.video.id)}"]`) || document).querySelector('.card-note');
          if (note && !/already played/.test(note.textContent)) note.textContent += ' (mentioned again: it already played by itself once, so it was not played again)';
        } else { autoPlayed.add(m.video.id); playVideo(m.video, 'auto-video'); played = true; }
      }
      // the log: what was heard, how it was said, and whether it started by itself
      api.post('/api/hymn', { id: m.video.id, title: m.video.title, heard: m.phrase, how: m.invited ? 'announced' : m.cued ? 'named' : 'said', played, mine: true }).catch(() => {});
    }
    if (found.length) renderVideoList();
    return { found, named: found.some(m => m.cued) || (saidShown && said.matches.length > 0) };
  }
  // ---- the video database (data\songs.json): every title of whole playlists and channels
  // (empty, the database still notices a hymn announced: its name is looked for among the songs' words and on YouTube)
  let songIndex = new VE.SongIndex([]), songSources = [], songDbIds = new Set();
  async function loadSongs() {
    try {
      const r = await api.get('/api/songs');
      songSources = r.sources || [];
      const vids = (r.videos || []).map(([id, title, si]) => ({ id, title, playlist: (songSources[si] || {}).title || '' }));
      songIndex = new VE.SongIndex(vids);
      songDbIds = new Set(vids.map(v => v.id));
    } catch { /* the lists stay as they were */ }
    renderSongSources();
    renderVideoList();
  }
  function renderSongSources() {
    const box = $('#songSources'), wrap = $('#songDb');
    const n = songIndex ? songIndex.size : 0;
    $('#songCount').textContent = n ? n.toLocaleString() : '';
    wrap.hidden = !songSources.length;
    if (!songSources.length) return;
    wrap.querySelector('summary').textContent = `Video database: ${n.toLocaleString()} hymns from ${songSources.length} ${songSources.length === 1 ? 'list' : 'lists'}. Searched when an announced hymn is not in your playlists, and by the box below.`;
    box.innerHTML = '';
    for (const p of songSources) {
      const row = document.createElement('div');
      row.className = 'playlist-row';
      row.innerHTML = '<b dir="auto"></b><span class="n"></span><span class="err"></span><button title="Read the list again from YouTube">↻</button><button title="Take this list out of the video database">✕</button>';
      row.querySelector('b').textContent = p.title;
      row.querySelector('.n').textContent = `${p.count} videos` + (p.kind === 'channel' ? ' (a channel)' : '');
      row.querySelector('.err').textContent = p.error ? '⚠ ' + p.error : '';
      const [re, rm] = row.querySelectorAll('button');
      re.onclick = async () => { re.textContent = '…'; try { await api.post('/api/songs/refresh', { id: p.id }); } catch (e) { banner(esc(e.message), 'error', 'videos'); } re.textContent = '↻'; };
      rm.onclick = () => { if (confirm(`Take “${p.title}” out of the video database?`)) api.post('/api/songs/remove', { id: p.id }).catch(() => {}); };
      box.appendChild(row);
    }
  }
  // a row for a video that is not in the user's playlists: with "＋ My videos" (then it is listened for, and plays when announced)
  function outsideRow(v) {
    const row = videoRow(v);
    const add = document.createElement('button');
    add.className = 'btn btn-small btn-ghost';
    add.textContent = videosById.has(v.id) ? 'In our playlists' : '+ Our playlists';
    add.title = 'Add it to our playlists, so it is listened for and plays when it is announced';
    add.onclick = async () => {
      add.textContent = '…';
      try { await api.post('/api/videos/add', { url: 'https://www.youtube.com/watch?v=' + v.id }); add.textContent = 'In our playlists'; }
      catch (e) { add.textContent = '+ Our playlists'; banner(esc(e.message), 'error', 'videos', 6000); }
    };
    row.insertBefore(add, row.querySelector('.btn-primary'));
    return row;
  }
  // A hymn announced or named that is not in our playlists. On its card: the song's words when it is one of Tasbe7na's
  // (PowerPoint), what the video database has by its name (every key and version, «طبقة 1», «طبقة 2» …, with their whole
  // titles to tell them apart), and when the database has nothing, YouTube's videos with the words and music for it.
  // sg: { song, slide } (SongLines.named), or null. The song may come a sentence later (the name went on: hymnPending).
  let hymnPending = null;
  function addSongsCard(a, sg, how) {
    const key = a.matches.length ? a.matches[0].video.id : sg ? 'song:' + sg.song.id : a.heard;
    const old = a.repeat && [...cardsEl.querySelectorAll('.songs-card')].find(x => x.dataset.key === key);
    if (old) {
      cardsEl.prepend(old);
      old.classList.remove('fresh'); void old.offsetWidth; old.classList.add('fresh');
      clearTimeout(old._fresh); old._fresh = setTimeout(() => old.classList.remove('fresh'), 6000);
      if (old._card) hymnToPhone(old._card);       // (up again on the phone too)
      return;
    }
    cardsEl.querySelectorAll('.empty').forEach(x => x.remove());
    const el = $('#songsCardTpl').content.firstElementChild.cloneNode(true);
    el.dataset.key = key;
    el.querySelector('.time').textContent = timeStr();
    el.querySelector('.badge').textContent = a.kind === 'invite' ? 'Hymn announced' : 'Hymn mentioned';
    const card = { el, t: Date.now(), heard: a.heard, song: null, matches: a.matches.length, how: how || 'named', videos: a.matches.slice(0, 6).map(m => ({ id: m.video.id, title: m.video.title })) };
    el._card = card;
    hymnNote(card, a.close);
    const list = el.querySelector('.sc-list');
    for (const m of a.matches) list.appendChild(hymnRow(el, m.video));
    el.querySelector('.sc-yt').onclick = () => openHymnSearch((card.song ? card.song.title : a.heard) + ' ' + KALIMA);
    el.querySelector('.x').onclick = () => el.remove();
    cardsEl.prepend(el);
    el.classList.add('fresh');
    el._fresh = setTimeout(() => el.classList.remove('fresh'), 6000);
    hymnPending = card;
    if (sg) songToHymnCard(card, sg.song, sg.slide);
    else {
      hymnToPhone(card);
      if (!a.matches.length) setTimeout(() => { if (!card.song && !card.matches) hymnYoutube(card, a.heard); }, 1500);   // (unless its song comes next)
    }
  }
  // A hymn card in the phone's Found list too: its song's words (PowerPoint) and its videos, to choose from there (the
  // user, 5 Dec: «on the remote, I need to see the detected cards for songs and PowerPoint also and be able to choose
  // it»). Sent again when the card gets more: its song named a sentence later, YouTube's videos.
  function hymnToPhone(card) {
    api.post('/api/found/song', { key: 'h:' + card.heard, heard: card.heard, how: card.how,
      lyric: card.song ? { id: card.song.id, title: card.song.title, src: card.src } : null, songs: card.videos }).catch(() => {});
  }
  function hymnNote(card, close) {
    const n = card.matches;
    card.el.querySelector('.card-note').textContent = `Heard: “${card.heard}”. It is not in your playlists. ` +
      (card.song ? `It is the song «${card.song.title}». ` : '') +
      (!n ? (songIndex.size ? 'The video database has nothing by that name.' : '')
        : close ? 'Nothing in the video database begins exactly like that. The nearest: press Play if it is the one.'
        : (n === 1 ? 'The video database has it' : `The video database has ${n} by that name`) + ': press Play on the one you want.');
  }
  // a video on a hymn card: its picture, its whole title, and Play, + Our playlists, the plan
  function hymnRow(el, v) {
    const row = outsideRow(v);
    row.querySelector('.d').remove();
    row.querySelector('.btn-primary').addEventListener('click', () => el.classList.add('shown'));
    return row;
  }
  // The song of a hymn card: its words (PowerPoint), and its videos by its title when the card has none
  function songToHymnCard(card, s, src) {
    card.song = s;
    card.src = src;
    lyCarded.set(s.id, Date.now());              // (its words sung next make no second card)
    lyCardEl.set(s.id, card.el);
    const opt = card.el.querySelector('.sc-song');
    opt.hidden = false;
    fillSongOpt(opt, s, src, () => card.el.classList.add('shown'));
    const lyr = card.el.querySelector('.sc-lyrics');
    lyr.hidden = false;
    lyr.onclick = () => { selectView('lyrics'); chooseSong(s); };
    if (!card.matches) {
      const byTitle = songIndex.lookup(VE.normalize(s.title).split(' ').filter(Boolean), 12);
      card.matches = byTitle.length;
      card.videos = byTitle.slice(0, 6).map(m => ({ id: m.video.id, title: m.video.title }));
      const list = card.el.querySelector('.sc-list');
      for (const m of byTitle) list.appendChild(hymnRow(card.el, m.video));
      if (byTitle.length) card.el.querySelector('.sc-ytlist').hidden = true;
      else hymnYoutube(card, s.title);
    }
    hymnNote(card, false);
    hymnToPhone(card);
  }
  // YouTube's videos with the words and music for a hymn, on its card (when the video database has nothing for it)
  async function hymnYoutube(card, name) {
    const box = card.el.querySelector('.sc-ytlist'), seq = card.ytSeq = (card.ytSeq || 0) + 1;
    box.hidden = false;
    box.innerHTML = '<p class="sc-wait">Looking on YouTube…</p>';
    try {
      const vids = await lyricsVideos(name);
      if (seq !== card.ytSeq) return;
      box.innerHTML = '';
      if (!vids.length) { box.innerHTML = '<p class="sc-wait"></p>'; box.firstChild.textContent = `YouTube has no video with the words and music for «${name}».`; return; }
      const h = document.createElement('p'); h.className = 'sc-wait'; h.textContent = `On YouTube, with the words and music («${name} ${KALIMA}»):`; box.appendChild(h);
      for (const v of vids.slice(0, 4)) box.appendChild(hymnRow(card.el, v));
      card.videos = vids.slice(0, 4).map(v => ({ id: v.id, title: v.title }));
      hymnToPhone(card);
    } catch { if (seq === card.ytSeq) box.innerHTML = '<p class="sc-wait">YouTube could not be searched.</p>'; }
  }
  // YouTube's videos with the words and music: for the name and «كلمه ولحن», then for the name alone
  async function lyricsVideos(name) {
    const get = async q => ((await api.get('/api/youtube/search?q=' + encodeURIComponent(q))).videos || []).filter(isLyricsVideo);
    const v = await get(name + ' ' + KALIMA);
    return v.length ? v : get(name);
  }
  function addVideoCard(m) {
    cardsEl.querySelectorAll('.empty').forEach(x => x.remove());
    const el = $('#videoCardTpl').content.firstElementChild.cloneNode(true);
    el.dataset.vid = m.video.id;
    el.querySelector('.time').textContent = timeStr();
    el.querySelector('.vc-thumb').src = ytThumb(m.video.id);
    el.querySelector('.vc-title').textContent = m.video.title;
    el.querySelector('.card-note').textContent = `Heard: “${m.phrase}”` +
      (settings.videoAutoPlay && !m.sure ? (m.invited ? ' (not heard clearly enough to play by itself)' : ' (said, but not announced as a hymn we are about to sing, so it did not play by itself: press Play)') : '');
    const yt = 'https://www.youtube.com/watch?v=' + encodeURIComponent(m.video.id);
    const open = el.querySelector('.vc-open');
    open.href = yt;
    if (desktop) open.onclick = e => { e.preventDefault(); desktop.openExternal(yt); };
    el.querySelector('.btn-play').onclick = () => { playVideo(m.video); el.classList.add('shown'); };
    el.querySelector('.vc-thumb').onclick = () => el.querySelector('.btn-play').click();
    el.querySelector('.x').onclick = () => el.remove();
    cardsEl.prepend(el);
    el.classList.add('fresh');
    setTimeout(() => el.classList.remove('fresh'), 6000);
  }
  // why: 'auto-video' when its title was said and it started by itself (the log and the history say so)
  function playVideo(v, why) {
    lastPlayed.set(v.id, Date.now());
    api.post('/api/video', Object.assign({ action: 'play', id: v.id, title: v.title }, why ? { why } : {})).catch(lost);
    if (desktop && !displayOpen) desktop.openDisplay();
  }
  function renderPlaylists() {
    const box = $('#playlists');
    box.innerHTML = '';
    for (const p of videoLib.playlists) {
      const row = document.createElement('div');
      row.className = 'playlist-row';
      row.innerHTML = '<b dir="auto"></b><span class="n"></span><span class="err"></span><button title="Read the list again from YouTube">↻</button><button title="Remove this playlist">✕</button>';
      row.querySelector('b').textContent = p.title;
      row.querySelector('.n').textContent = `${(p.videos || []).length} videos` + (p.partial ? ' (YouTube gave the newest 15 only)' : '');
      row.querySelector('.err').textContent = p.error ? '⚠ ' + p.error : '';
      const [re, rm] = row.querySelectorAll('button');
      re.onclick = async () => { re.textContent = '…'; try { await api.post('/api/videos/refresh'); } catch (e) { banner(esc(e.message), 'error', 'videos'); } };
      rm.onclick = () => { if (confirm(`Remove the playlist “${p.title}”?`)) api.post('/api/videos/remove', { id: p.id }).catch(() => {}); };
      box.appendChild(row);
    }
  }
  // ---- Hymns: the search box and what it finds, as tiles over the whole work area. Where it looks: YouTube, our
  // playlists (their titles are listened for), or the video database (thousands of titles, never played by themselves).
  let hymnScope = 'yt', ytLast = null;          // ytLast: the last YouTube search { q, videos }, kept while a list is looked at
  const recentlyMentioned = id => Date.now() - (mentioned.get(id) || 0) < 10 * 60 * 1000;
  function setHymnScope(s) {
    hymnScope = s;
    document.querySelectorAll('#hymnScope button').forEach(b => b.classList.toggle('on', b.dataset.scope === s));
    $('#ytInput').placeholder = s === 'yt' ? 'Search YouTube: a hymn\'s name, ترنيمة…' : s === 'lists' ? 'Search our playlists…' : 'Search the video database…';
    $('#ytGo').textContent = s === 'yt' ? 'Search' : 'Find';
    renderVideoList();
  }
  function openHymnSearch(q) {
    selectView('hymns');
    $('#ytInput').value = q;
    youtubeSearch(q);
  }
  const tileGrid = box => { const g = document.createElement('div'); g.className = 'tile-grid'; box.appendChild(g); return g; };
  const tileHead = (box, text) => { const h = document.createElement('div'); h.className = 'tile-head'; h.textContent = text; box.appendChild(h); return h; };
  function renderVideoList() {
    const all = [...videosById.values()];
    // "Just mentioned": titles of our playlists said a moment ago, above whatever is being looked at
    const ment = all.filter(v => recentlyMentioned(v.id)).sort((a, b) => mentioned.get(b.id) - mentioned.get(a.id)).slice(0, 8);
    $('#videoMentioned').hidden = !ment.length;
    const mbox = $('#videoMentionedList');
    mbox.innerHTML = '';
    for (const v of ment) mbox.appendChild(videoTile(v, { recent: true }));
    $('#ytResults').hidden = hymnScope !== 'yt';
    $('#videoList').hidden = hymnScope === 'yt';
    if (hymnScope === 'yt') return renderYt();
    const box = $('#videoList');
    const q = $('#ytInput').value.trim(), f = VE.normalize(q);
    box.innerHTML = '';
    if (hymnScope === 'lists') {
      if (!all.length) { box.innerHTML = '<p class="empty">No playlists yet. Press <b>Playlists and channels</b> above and paste a YouTube playlist link. Its titles are saved on this PC, and when one of them is said it comes up under Live.</p>'; return; }
      const list = f ? all.filter(v => VE.normalize(v.title).includes(f)) : all;
      tileHead(box, f ? `${list.length} of the ${all.length} in our playlists match “${q}”` : `All ${all.length} in our playlists`);
      if (!list.length) { box.insertAdjacentHTML('beforeend', '<p class="empty">No title in our playlists matches that. Look in the video database or on YouTube.</p>'); return; }
      const g = tileGrid(box);
      for (const v of list.slice(0, 400)) g.appendChild(videoTile(v, { recent: recentlyMentioned(v.id) }));
      return;
    }
    const n = songIndex ? songIndex.size : 0;
    if (!n) { box.innerHTML = '<p class="empty">The video database is empty. Press <b>Playlists and channels</b> above, paste the link of a YouTube playlist or channel and choose <b>Add to the video database</b>: its titles are kept here to search, and nothing in it plays by itself.</p>'; return; }
    if (!f) { box.innerHTML = `<p class="empty">Type a hymn's name above to search the ${n.toLocaleString()} titles in the video database.</p>`; return; }
    const more = songIndex.search(q, 120);
    tileHead(box, `${more.length}${more.length === 120 ? '+' : ''} in the video database for “${q}”`);
    if (!more.length) { box.insertAdjacentHTML('beforeend', '<p class="empty">Nothing in the video database begins like that.</p>'); return; }
    const g = tileGrid(box);
    for (const v of more) g.appendChild(videoTile(v, { outside: !videosById.has(v.id) }));
  }
  function renderYt() {
    const box = $('#ytResults');
    box.innerHTML = '';
    if (!ytLast) { box.innerHTML = '<p class="empty">Search YouTube for a hymn: the results fill this space. <b>+ ترنيمه</b> and <b>+ كلمه ولحن</b> add those words to the search.</p>'; return; }
    // the videos with the words and the music first; a singer's own recordings only when asked for
    const lyr = ytLast.videos.filter(isLyricsVideo), other = ytLast.videos.filter(v => !isLyricsVideo(v));
    const head = tileHead(box, `${lyr.length} with the words and music for “${ytLast.corrected || ytLast.q}”`);
    if (ytLast.corrected) head.textContent += ` (YouTube had nothing for “${ytLast.q}” and searched this instead)`;
    if (!ytLast.videos.length) { box.insertAdjacentHTML('beforeend', '<p class="empty">Nothing found.</p>'); return; }
    if (!lyr.length) box.insertAdjacentHTML('beforeend', '<p class="empty">None of what YouTube found has the words and music (كلمة ولحن, موسيقى, كلمات…). Add <b>كلمه ولحن</b> to the search, or look at the other videos below.</p>');
    const g = tileGrid(box);
    for (const v of lyr) g.appendChild(videoTile(v, { outside: !videosById.has(v.id) }));
    if (!other.length) return;
    const more = document.createElement('button');
    more.type = 'button'; more.className = 'btn btn-small btn-ghost yt-others';
    more.textContent = ytLast.others ? `Hide the ${other.length} other videos` : `Show ${other.length} other ${other.length === 1 ? 'video' : 'videos'} (singers' recordings: not words and music)`;
    more.onclick = () => { ytLast.others = !ytLast.others; renderYt(); };
    box.appendChild(more);
    if (!ytLast.others) return;
    const g2 = tileGrid(box);
    for (const v of other) g2.appendChild(videoTile(v, { outside: !videosById.has(v.id) }));
  }
  // a video as a tile: its picture (click: play it on screen), its title, and buttons
  function videoTile(v, o) {
    o = o || {};
    const el = document.createElement('div');
    el.className = 'tile' + (v.id === playingId ? ' playing' : '') + (o.recent ? ' mentioned' : '');
    el.innerHTML = '<button type="button" class="tile-thumb" title="Play it on screen"><img loading="lazy" alt=""><span class="tile-dur"></span></button>' +
      '<div class="tile-t" dir="auto"></div><div class="tile-foot"><span class="tile-d" dir="auto"></span></div>';
    el.querySelector('img').src = ytThumb(v.id);
    el.querySelector('.tile-dur').textContent = v.duration || '';
    if (v.id === playingId) el.querySelector('.tile-thumb').insertAdjacentHTML('beforeend', '<span class="tile-on">On screen</span>');
    el.querySelector('.tile-t').textContent = v.title;
    el.querySelector('.tile-d').textContent = [o.recent ? 'mentioned just now' : '', v.channel || v.playlist].filter(Boolean).join(' · ');
    const foot = el.querySelector('.tile-foot');
    const btn = (cls, html, title, fn) => {
      const b = document.createElement('button');
      b.type = 'button'; b.className = 'btn ' + cls; b.innerHTML = html;
      if (title) { b.title = title; if (!/[a-z]/i.test(b.textContent)) b.setAttribute('aria-label', title); }
      b.onclick = fn; foot.appendChild(b); return b;
    };
    btn('btn-ghost icon', '<svg class="ic sm" aria-hidden="true"><use href="#i-list"/></svg>', 'Add it to the service plan', e => {
      addPlanItems([{ kind: 'video', id: v.id, title: v.title }]); e.currentTarget.title = 'In the plan'; e.currentTarget.classList.add('on'); });
    if (o.outside) {
      const add = btn('btn-ghost icon', '<svg class="ic sm" aria-hidden="true"><use href="#i-plus"/></svg>', 'Add it to our playlists, so it is listened for and plays when it is announced', async () => {
        add.disabled = true;
        try { await api.post('/api/videos/add', { url: 'https://www.youtube.com/watch?v=' + v.id }); add.title = 'In our playlists'; }
        catch (e) { add.disabled = false; banner(esc(e.message), 'error', 'videos', 6000); }
      });
    }
    const yt = 'https://www.youtube.com/watch?v=' + encodeURIComponent(v.id);
    btn('btn-ghost icon', '<svg class="ic sm" aria-hidden="true"><use href="#i-external"/></svg>', 'Open it on YouTube', () => (desktop ? desktop.openExternal(yt) : window.open(yt, '_blank', 'noopener')));
    btn('btn-strong', 'Play', 'Play it on screen', () => playVideo(v));
    el.querySelector('.tile-thumb').onclick = () => playVideo(v);
    return el;
  }
  function videoRow(v, recent) {
    const row = document.createElement('div');
    row.className = 'video-row' + (recent && recent(v.id) ? ' mentioned' : '') + (v.id === playingId ? ' playing' : '');
    row.innerHTML = '<img loading="lazy" alt=""><div><div class="t" dir="auto"></div><div class="d"></div></div><button class="btn btn-small btn-ghost" title="Add to the service plan" aria-label="Add to the service plan"><svg class="ic sm" aria-hidden="true"><use href="#i-list"/></svg></button><button class="btn btn-small btn-primary">Play</button>';
    row.querySelector('img').src = ytThumb(v.id);
    row.querySelector('.t').textContent = v.title;
    row.querySelector('.d').textContent = [recent && recent(v.id) ? 'mentioned just now' : '', v.duration, v.channel || v.playlist].filter(Boolean).join(' · ');
    const [planB, playB] = row.querySelectorAll('button');
    planB.onclick = () => { addPlanItems([{ kind: 'video', id: v.id, title: v.title }]); planB.textContent = '✓'; };
    playB.onclick = () => playVideo(v);
    return row;
  }

  // ================================================================ YouTube search: play now, add to the plan, add to my videos
  async function youtubeSearch(q) {
    if (hymnScope !== 'yt') setHymnScope('yt');
    const box = $('#ytResults');
    box.innerHTML = '<p class="empty">Searching YouTube…</p>';
    try {
      const r = await api.get('/api/youtube/search?q=' + encodeURIComponent(q));
      ytLast = { q, videos: r.videos || [], corrected: r.corrected || null, others: false };
      renderYt();
    } catch (e) { box.innerHTML = `<p class="empty">YouTube search didn't work: ${esc(e.message)}</p>`; }
  }
  // a video with the words and the music to sing with (the server tells by its title and channel), or one of ours (our
  // playlists and the video database hold only such videos)
  const isLyricsVideo = v => !!(v.lyrics || videosById.has(v.id) || songDbIds.has(v.id));
  function setPauseButton(paused) {
    const b = $('#vidPause');
    b.dataset.paused = paused ? '1' : '0';
    b.textContent = paused ? 'Resume' : 'Pause';
  }
  let vidDragging = false, volDragging = false, volTimer = null, vidMuted = false;
  function onVideoStatus(d) {
    if (!d || d.id !== playingId) return;
    if (mirrorOk && (d.state === 'playing' || d.state === 'paused')) toPreview({ vfVideoAt: { id: d.id, time: d.time, state: d.state } });
    const pr = $('#videoProgress');
    if (d.state === 'playing' || d.state === 'paused') {
      pr.hidden = false;
      const dur = Math.max(0, Math.floor(d.duration || 0));
      $('#vidPos').max = dur;
      if (!vidDragging) { $('#vidPos').value = Math.floor(d.time || 0); $('#vidTime').textContent = fmt(d.time); }
      $('#vidDur').textContent = fmt(dur);
      $('#vidState').textContent = d.state === 'paused' ? '⏸ Paused' : '▶ Playing';
      if (typeof d.volume === 'number' && !volDragging) setVolumeUi(d.volume, !!d.muted);
      clearBanner('video');
    } else if (d.state === 'error') banner(esc(d.message || 'The video could not be played.'), 'error', 'video');
    else if (d.state === 'blocked') banner(esc(d.message), 'info', 'video');
    else if (d.state === 'ended') pr.hidden = true;
  }
  function setVolumeUi(v, muted) {
    vidMuted = muted;
    $('#vidVol').value = v;
    $('#vidVolN').textContent = muted ? 'muted' : v + '%';
    $('#vidMute').querySelector('span').textContent = muted ? 'Unmute' : 'Mute';
    $('#vidMute').classList.toggle('on', muted);
  }
  function wireVideoControls() {
    const send = b => api.post('/api/video', b).catch(lost);
    const pos = $('#vidPos');
    pos.oninput = () => { vidDragging = true; $('#vidTime').textContent = fmt(+pos.value); };
    pos.onchange = () => { send({ action: 'seek', t: +pos.value }); setTimeout(() => { vidDragging = false; }, 1200); pos.blur(); };
    $('#vidBack').onclick = () => send({ action: 'skip', by: -10 });
    $('#vidFwd').onclick = () => send({ action: 'skip', by: 10 });
    $('#vidMute').onclick = () => { setVolumeUi(+$('#vidVol').value, !vidMuted); send({ action: 'mute', muted: vidMuted }); };
    const vol = $('#vidVol');
    vol.oninput = () => {
      volDragging = true;
      setVolumeUi(+vol.value, false);
      clearTimeout(volTimer);
      volTimer = setTimeout(() => send({ action: 'volume', volume: +vol.value }), 120);
    };
    vol.onchange = () => { clearTimeout(volTimer); send({ action: 'volume', volume: +vol.value }); setTimeout(() => { volDragging = false; }, 1200); vol.blur(); };
    $('#vidPause').onclick = () => {
      const paused = $('#vidPause').dataset.paused === '1';
      send({ action: paused ? 'resume' : 'pause' });
      setPauseButton(!paused);
    };
    $('#vidRestart').onclick = () => send({ action: 'restart' });
    $('#vidStop').onclick = () => send({ action: 'stop' });
  }

  // ================================================================ showing
  let current = null;
  function rangeText(ref, b) {
    b = b || bible;
    const out = [];
    const end = Math.min(ref.verseEnd || ref.verse, ref.verse + 7);
    for (let v = ref.verse; v <= end; v++) {
      const t = b.verse(ref.book, ref.chapter, v);
      if (t != null) out.push({ n: v, text: t });
    }
    return out;
  }
  // Everything shown goes through the Director, so its rules know what is up; it calls putOnScreen to send it out.
  // why: who or what put it up ('card', 'picker', 'search', 'plan', 'phone', 'arrows' …, or the Director's own reason)
  function show(ref, why) {
    if (!bible || !director || !ref || ref.verse == null) return;
    director.show(ref, why || 'operator');
  }
  async function putOnScreen(r, why) {
    const forceEnglish = r.lang === 'en' && settings.englishForEnglish !== false;
    current = r;
    for (const c of cards) if (c.verse != null && c.book === r.book && c.chapter === r.chapter && c.verse >= r.verse && c.verse <= (r.verseEnd || r.verse)) c.el.classList.add('shown');
    const wantEnglish = settings.showEnglish || forceEnglish;
    const en = wantEnglish ? await englishFor(r) : (bibleEn ? { verses: rangeText(r, bibleEn), version: bibleEnVersion.toUpperCase() } : null);
    if (current !== r) return;   // something else was shown while the English text was loading
    const payload = {
      ref: r, label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }),
      verses: rangeText(r), en: en ? en.verses : null, enVersion: en ? en.version : '', fumsToken: en && en.fumsToken || null,
      forceEnglish, why,
    };
    try { await api.post('/api/show', payload); } catch { lost(); }
    markPlan();
    const after = bible.next(r.book, r.chapter, r.verseEnd || r.verse);
    if (after && after.book === r.book && after.chapter === r.chapter) warmEnglish(after, r.lang === 'en');
  }
  function clearScreen() { api.post('/api/clear').catch(() => {}); }
  // Back: what was on the screen before (a verse, a message, or nothing), and the reading carries on from there
  async function goBack() {
    try { const r = await api.post('/api/back'); if (!r.ok) banner('Nothing to go back to.', 'info', 'back', 3000); } catch { lost(); }
  }
  function setHold(on) { api.post('/api/hold', { on: !!on }).catch(lost); }
  function onHold(on) {
    hold = !!on;
    if (director) director.hold = hold;
    $('#holdToggle').checked = hold;
    document.body.classList.toggle('holding', hold);
    if (hold) banner('<b>Hold is on.</b> Verses are still found and listed, but nothing goes on screen by itself. <button class="btn btn-small" id="holdOff">Turn Hold off</button>', 'info', 'hold');
    else clearBanner('hold');
    const b = document.getElementById('holdOff');
    if (b) b.onclick = () => setHold(false);
  }
  function step(dir, by) {
    if (!current || !bible) return;
    const base = dir > 0 ? (current.verseEnd || current.verse) : current.verse;
    const n = dir > 0 ? bible.next(current.book, current.chapter, base) : bible.prev(current.book, current.chapter, base);
    if (n) show(Object.assign(n, { lang: current.lang }), by || 'arrows');
  }
  function showNewest(by) { const c = cards.find(x => x.verse != null); if (c) show(c, by || 'newest'); }

  // ================================================================ search: a reference, or words from a verse
  let plainVerses = null;
  function findByWords(q) {
    if (!bible) return [];
    const english = /[a-z]/i.test(q) && !/[؀-ۿ]/.test(q);
    const words = english ? q.toLowerCase().replace(/[^a-z0-9\s]/g, ' ').split(/\s+/).filter(w => w.length > 1)
      : VE.normalize(q).split(' ').filter(w => w.length > 1);
    if (!words.length) return [];
    if (english) {
      const out = [];
      if (!bibleEn) return out;
      bibleEn.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((t, vi) => {
        if (out.length < 40) { const l = t.toLowerCase(); if (words.every(w => l.includes(w))) out.push({ book: bi + 1, chapter: ci + 1, verse: vi + 1, lang: 'en' }); }
      })));
      return out;
    }
    if (!plainVerses) {
      plainVerses = [];
      bible.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((t, vi) => plainVerses.push([bi + 1, ci + 1, vi + 1, ' ' + VE.normalize(t) + ' ']))));
    }
    const out = [];
    for (const [b, c, v, t] of plainVerses) {
      if (words.every(w => t.includes(w))) { out.push({ book: b, chapter: c, verse: v, lang: 'ar' }); if (out.length >= 40) break; }
    }
    // then the verses with the words spelt a little otherwise («ص» for «س», «ق» for «ك» …), or in another order (8 Dec 2026)
    if (out.length < 40 && fuzzyIdx && fuzzyIdx.search) {
      const have = new Set(out.map(r => r.book + ':' + r.chapter + ':' + r.verse));
      // (every word up to four, else four in five; and some of them in the order typed: a few common words scattered over a
      // verse are not it, «يا ابانا حمدن ليك» brought up Philemon 1:19)
      for (const r of fuzzyIdx.search(q, { limit: 40, allUpTo: 4, needRatio: 0.8 })) {
        const [b, c, v] = r.id;
        if (have.has(b + ':' + c + ':' + v) || (r.of > 2 && r.order < 0.3)) continue;
        out.push({ book: b, chapter: c, verse: v, lang: 'ar', fuzzy: true });
        if (out.length >= 40) break;
      }
    }
    if (!out.length && fuzzyIdx) {                     // nothing word for word: the closest verse
      const q2 = fuzzyIdx.query(VE.qtokens(q));
      if (q2) out.push({ book: q2.book, chapter: q2.chapter, verse: q2.verse, lang: 'ar', fuzzy: true });
    }
    return out;
  }
  function renderSearchResults(list, q) {
    const box = $('#searchResults');
    box.innerHTML = '';
    box.hidden = false;
    const head = document.createElement('div');
    head.className = 'sr-head';
    head.innerHTML = `<span>${list.length ? `${list.length >= 40 ? '40+' : list.length} verse${list.length === 1 ? '' : 's'} with “${esc(q)}”` : `No verse has all of “${esc(q)}”.`}</span><button class="btn btn-small btn-ghost">Close</button>`;
    head.querySelector('button').onclick = () => { box.hidden = true; };
    box.appendChild(head);
    for (const r of list) {
      const row = document.createElement('button');
      row.className = 'sr-row';
      const txt = r.lang === 'en' && bibleEn ? bibleEn.verse(r.book, r.chapter, r.verse) : plain(bible.verse(r.book, r.chapter, r.verse));
      row.innerHTML = '<b></b><span></span>';
      row.querySelector('b').textContent = (r.lang === 'en' ? VE.refLabel(r, { lang: 'en' }) : VE.refLabel(r)) + (r.fuzzy ? ' ≈' : '');
      row.querySelector('span').textContent = txt || '';
      row.querySelector('span').dir = r.lang === 'en' ? 'ltr' : 'rtl';
      row.onclick = () => {
        const c = Object.assign({}, r, { verseEnd: null, source: 'manual', time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
        addCard(c);
        show(c, 'search');
      };
      box.appendChild(row);
    }
  }

  // ================================================================ Bible picker: book → chapter → verse
  const picker = { book: null, chapter: null, anchor: null };
  function pickerShow(book, chapter, verse, verseEnd) {
    const r = { book, chapter, verse, verseEnd: verseEnd && verseEnd > verse ? verseEnd : null };
    const c = Object.assign({}, r, { source: 'manual', lang: 'ar', time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
    addCard(c);
    show(c, 'picker');
    markPicker();
  }
  function markPicker() {
    document.querySelectorAll('#pickerBody .pick-verse').forEach(row => {
      const v = +row.dataset.v;
      row.classList.toggle('on', !!(current && current.book === picker.book && current.chapter === picker.chapter && v >= current.verse && v <= (current.verseEnd || current.verse)));
      row.classList.toggle('anchor', picker.anchor === v);
    });
    const note = $('#pickerBody .picker-note');
    if (note) note.textContent = picker.anchor ? `Shift+click another verse to show ${picker.anchor} to it.` : 'Click a verse to show it. Shift+click a second verse for a passage.';
  }
  // a reference typed in the Bible tab: its chapter, with the verse marked, scrolled to and ready (Enter or a click shows it)
  function pickerFind(ref) {
    $('#pickerFilter').value = '';
    pickerGo(ref.book, ref.chapter);
    const row = ref.verse != null && $(`#pickerBody .pick-verse[data-v="${ref.verse}"]`);
    if (!row) return;
    row.classList.add('found');
    row.scrollIntoView({ block: 'center' });
    row.focus();
  }
  function pickerGo(book, chapter) {
    picker.book = book;
    picker.chapter = chapter || (book && bible.chapterCount(book) === 1 ? 1 : null);
    picker.anchor = null;
    renderPicker();
    $('#pickerBody').scrollTop = 0;
  }
  function renderPicker() {
    const body = $('#pickerBody'), crumbs = $('#pickerCrumbs');
    if (!bible) { body.innerHTML = '<p class="empty">The Bible is still loading…</p>'; return; }
    const B = VE.BOOKS;
    crumbs.innerHTML = '';
    const crumb = (label, fn) => {
      const b = document.createElement('button'); b.textContent = label;
      if (fn) b.onclick = fn; else b.className = 'here';
      crumbs.appendChild(b);
    };
    crumb('📖 الكتاب المقدس', picker.book ? () => pickerGo(null) : null);
    if (picker.book) crumb(`${B[picker.book - 1].ar} · ${B[picker.book - 1].en}`, picker.chapter && bible.chapterCount(picker.book) > 1 ? () => pickerGo(picker.book) : null);
    if (picker.chapter && bible.chapterCount(picker.book) > 1) crumb((picker.book === 19 ? 'مزمور ' : 'أصحاح ') + VE.toArabicDigits(picker.chapter), null);
    body.innerHTML = '';
    if (!picker.book) {
      const raw = $('#pickerFilter').value || '';
      // a reference typed (8 Dec 2026, the user: «Bible tab search should be able to find chapter and verse. John 3:16 or
      // John 3 or يوحنا 3:16»): it comes first, and Enter goes there; the books are filtered by its name alone
      const p = /\d|[٠-٩]/.test(raw) ? VE.parseQuery(raw, bible) : null;
      const ref = p && bible.valid(p.book, p.chapter, p.verse == null ? 1 : p.verse) ? p : null;
      if (ref) {
        const go = document.createElement('button');
        go.type = 'button'; go.className = 'pick-go';
        go.innerHTML = '<b dir="rtl"></b><small></small>';
        go.querySelector('b').textContent = VE.refLabel(ref);
        go.querySelector('small').textContent = VE.refLabel(ref, { lang: 'en' }) + ' · ' + (ref.verse != null ? 'Enter opens it, the verse ready to show' : 'Enter opens the chapter');
        go.onclick = () => pickerFind(ref);
        body.appendChild(go);
      }
      const f = VE.normalize(raw).replace(/(\s*\d+)+(\s+الي)?(\s*\d+)*$/, '').trim();
      let shown = 0, only = null;
      for (const [title, from, to] of [['العهد القديم · Old Testament', 1, 39], ['العهد الجديد · New Testament', 40, 66]]) {
        const list = B.slice(from - 1, to).filter(b => !f || VE.normalize(b.ar).includes(f) || VE.normalize(b.en).includes(f));
        if (!list.length) continue;
        const h = document.createElement('h3'); h.className = 'picker-group'; h.textContent = title; body.appendChild(h);
        const grid = document.createElement('div'); grid.className = 'picker-books';
        for (const b of list) {
          const btn = document.createElement('button');
          btn.className = 'pick-book' + (current && current.book === b.num ? ' on' : '');
          btn.innerHTML = '<b dir="rtl"></b><small></small>';
          btn.querySelector('b').textContent = b.ar;
          btn.querySelector('small').textContent = b.en;
          btn.onclick = () => pickerGo(b.num);
          grid.appendChild(btn);
          shown++; only = b.num;
        }
        body.appendChild(grid);
      }
      if (!shown && !ref) body.innerHTML = '<p class="empty">No book by that name.</p>';
      $('#pickerFilter').onkeydown = e => { if (e.key !== 'Enter') return; if (ref) pickerFind(ref); else if (shown === 1) pickerGo(only); };
      return;
    }
    if (!picker.chapter) {
      const grid = document.createElement('div'); grid.className = 'picker-nums';
      for (let c = 1; c <= bible.chapterCount(picker.book); c++) {
        const btn = document.createElement('button');
        btn.textContent = c;
        if (current && current.book === picker.book && current.chapter === c) btn.className = 'on';
        btn.onclick = () => pickerGo(picker.book, c);
        grid.appendChild(btn);
      }
      body.appendChild(grid);
      return;
    }
    const note = document.createElement('p'); note.className = 'picker-note';
    body.appendChild(note);
    const n = bible.verseCount(picker.book, picker.chapter);
    for (let v = 1; v <= n; v++) {
      const row = document.createElement('button');
      row.className = 'pick-verse';
      row.dataset.v = v;
      row.innerHTML = '<span class="n"></span><span class="t" dir="rtl" lang="ar"></span>';
      row.querySelector('.n').textContent = VE.toArabicDigits(v);
      row.querySelector('.t').textContent = VE.stripTashkeel(bible.verse(picker.book, picker.chapter, v) || '');
      row.onclick = e => {
        if (e.shiftKey && picker.anchor && picker.anchor !== v) {
          const a = Math.min(picker.anchor, v), z = Math.max(picker.anchor, v);
          picker.anchor = null;
          pickerShow(picker.book, picker.chapter, a, z);
        } else {
          picker.anchor = v;
          pickerShow(picker.book, picker.chapter, v);
        }
      };
      body.appendChild(row);
    }
    markPicker();
    const nav = document.createElement('div'); nav.className = 'picker-chapnav';
    const total = bible.chapterCount(picker.book);
    if (picker.chapter > 1) { const b = document.createElement('button'); b.className = 'btn btn-small'; b.textContent = '◀ Chapter ' + (picker.chapter - 1); b.onclick = () => pickerGo(picker.book, picker.chapter - 1); nav.appendChild(b); }
    if (picker.chapter < total) { const b = document.createElement('button'); b.className = 'btn btn-small'; b.textContent = 'Chapter ' + (picker.chapter + 1) + ' ▶'; b.onclick = () => pickerGo(picker.book, picker.chapter + 1); nav.appendChild(b); }
    body.appendChild(nav);
  }

  // ================================================================ service plan
  let plan = { items: [] }, planPos = -1;
  const planKey = it => it.kind === 'video' ? 'v:' + it.id : `${it.book}:${it.chapter}:${it.verse || 0}-${it.verseEnd || 0}`;
  function planItemFor(c) {
    return { kind: 'verse', book: c.book, chapter: c.chapter, verse: c.verse, verseEnd: c.verseEnd || null, label: c.label, labelEn: c.labelEn };
  }
  function inPlan(c) { return plan.items.some(it => it.kind !== 'video' && it.book === c.book && it.chapter === c.chapter && (it.verse == null || c.verse == null || (c.verse >= it.verse && c.verse <= (it.verseEnd || it.verse)))); }
  async function savePlan(items) {
    try { plan = await api.post('/api/plan', { items }); renderPlan(); } catch (e) { banner('Could not save the plan: ' + esc(e.message), 'error', 'plan'); }
  }
  function addPlanItems(items) {
    const keys = new Set(plan.items.map(planKey));
    savePlan(plan.items.concat(items.filter(it => !keys.has(planKey(it)))));
  }
  function parsePlanLines(text) {
    const items = [], bad = [];
    for (const line of String(text || '').split(/\r?\n|[؛;]/)) {
      const l = line.trim();
      if (!l) continue;
      const r = bible && VE.parseQuery(l, bible);
      if (r) {
        if (r.verse != null && !bible.valid(r.book, r.chapter, r.verse)) { r.verse = null; r.verseEnd = null; }
        items.push({ kind: 'verse', book: r.book, chapter: r.chapter, verse: r.verse, verseEnd: r.verseEnd || null, label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
        continue;
      }
      const n = VE.normalize(l);
      const v = n.length >= 4 && [...videosById.values()].find(x => VE.normalize(x.title).includes(n));
      if (v) { items.push({ kind: 'video', id: v.id, title: v.title }); continue; }
      bad.push(l);
    }
    return { items, bad };
  }
  function renderPlan() {
    scheduleNext();                                   // (the next in the plan, under the next-up preview)
    const box = $('#planList');
    $('#planCount').textContent = plan.items.length ? String(plan.items.length) : '';
    box.innerHTML = '';
    if (!plan.items.length) { box.innerHTML = '<p class="empty">No plan yet. Type or paste references above, or press <b>Add to plan</b> on any card.</p>'; return; }
    plan.items.forEach((it, i) => {
      const row = document.createElement('div');
      row.className = 'plan-row' + (i === planPos ? ' on' : '');
      row.innerHTML = '<span class="pn"></span><div class="pt"><b dir="auto"></b><small dir="auto"></small></div>' +
        '<button class="btn btn-small btn-ghost" title="Move up" aria-label="Move up"><svg class="ic sm" aria-hidden="true"><use href="#i-up"/></svg></button>' +
        '<button class="btn btn-small btn-ghost" title="Move down" aria-label="Move down"><svg class="ic sm" aria-hidden="true"><use href="#i-down"/></svg></button>' +
        '<button class="btn btn-small btn-ghost" title="Remove" aria-label="Remove"><svg class="ic sm" aria-hidden="true"><use href="#i-x"/></svg></button><button class="btn btn-small btn-primary"></button>';
      row.querySelector('.pn').textContent = i + 1;
      if (it.kind === 'video') {
        row.querySelector('b').textContent = it.title;
        row.querySelector('small').textContent = 'Hymn';
      } else {
        row.querySelector('b').textContent = it.label;
        const t = bible && it.verse != null ? plain(bible.verse(it.book, it.chapter, it.verse)) : '';
        row.querySelector('small').textContent = it.labelEn + (t ? ' — ' + t.slice(0, 80) + (t.length > 80 ? '…' : '') : '');
      }
      const [up, down, rm, go] = row.querySelectorAll('button');
      go.textContent = it.kind === 'video' ? 'Play' : 'Show';
      go.onclick = () => runPlanItem(i);
      up.disabled = i === 0; down.disabled = i === plan.items.length - 1;
      const move = d => { const a = plan.items.slice(); const [x] = a.splice(i, 1); a.splice(i + d, 0, x); savePlan(a); };
      up.onclick = () => move(-1); down.onclick = () => move(1);
      rm.onclick = () => savePlan(plan.items.filter((_, k) => k !== i));
      box.appendChild(row);
    });
  }
  function runPlanItem(i) {
    const it = plan.items[i];
    if (!it) return;
    planPos = i;
    if (it.kind === 'video') { const v = videosById.get(it.id) || { id: it.id, title: it.title }; playVideo(v); renderPlan(); return; }
    if (it.verse == null) { pickerGo(it.book, it.chapter); selectTab('bible'); renderPlan(); return; }
    show({ book: it.book, chapter: it.chapter, verse: it.verse, verseEnd: it.verseEnd }, 'plan');
    renderPlan();
  }
  function markPlan() {
    if (!current) return;
    const i = plan.items.findIndex(it => it.kind !== 'video' && it.book === current.book && it.chapter === current.chapter && it.verse != null &&
      current.verse >= it.verse && current.verse <= (it.verseEnd || it.verse));
    if (i >= 0 && i !== planPos) { planPos = i; renderPlan(); }
  }

  // ================================================================ history
  // why something went on the screen (the server keeps it with each row)
  const WHY = { 'auto-reference': 'by itself: reference heard', 'auto-context': 'by itself: verse number heard', 'auto-quote': 'by itself: quote heard',
    'auto-quote+': 'by itself: quote heard (with the verses before it)', 'auto-phrase': 'by itself: set prayer', 'auto-next': 'by itself: “next verse” said',
    'auto-prev': 'by itself: “previous verse” said', 'spoken-next': 'by itself: “next verse” said', 'spoken-prev': 'by itself: “previous verse” said',
    'read-along': 'by itself: followed the reading', 'read-on': 'by itself: followed the reading', 'end-of-verse': 'by itself: followed the reading (verse ended)',
    'reading-stopped': 'by itself: the reading stopped, back one verse', 'chapter-opening': 'by itself: chapter announced, opening words heard',
    card: 'operator: a card', picker: 'operator: Bible tab', search: 'operator: search', plan: 'operator: plan', phone: 'phone remote', arrows: 'operator: next / previous',
    newest: 'operator: Enter', transcript: 'operator: transcript', history: 'operator: history', operator: 'operator', back: 'Back', 'video-ended': 'the video ended', console: 'operator', 'auto-video': 'by itself: its title was said' };
  // one thing that went up, as a row of the History tab: when, what, how; a click puts it back on the screen (a song from
  // its first slide, as PowerPoint does). n: how many times it went up; inOrder: a row of the full order (a song's run of
  // slides)
  function histRow(x, n, inOrder) {
    const b = document.createElement('button');
    b.className = 'hist-row';
    b.innerHTML = '<span class="ht"></span><b dir="auto"></b><small dir="auto"></small>';
    b.querySelector('.ht').textContent = new Date(x.t).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit', second: '2-digit' });
    const set = (main, sub) => { b.querySelector('b').textContent = main || ''; b.querySelector('small').textContent = sub + (n > 1 ? ` · ${n} times` : ''); };
    const why = WHY[x.why] ? ' · ' + WHY[x.why] : '';
    b.title = 'Put it back on the screen';
    if (x.type === 'shown') { set(x.label, (x.labelEn || '') + why); b.onclick = () => x.ref && show(x.ref, 'history'); }
    else if (x.type === 'clear') { set('— screen cleared', WHY[x.why] || ''); b.disabled = true; b.title = ''; }
    else if (x.type === 'video') { set(x.title, 'Hymn' + why); b.onclick = () => playVideo({ id: x.id, title: x.title }); }
    else if (x.type === 'song') {
      const sl = inOrder && x.slides ? x.slides.filter(v => v != null) : [];
      set(x.title, 'Song' + (sl.length > 1 ? ` · slides ${Math.min(...sl) + 1} to ${Math.max(...sl) + 1}` : sl.length ? ` · slide ${sl[0] + 1}` : '') + why);
      b.title = 'Put it back on the screen, from its first slide';
      b.onclick = () => { const s = lyrics && lyrics.byId.get(x.id); if (s) showSlide(Object.assign({}, s, { slides: songSlides(s) }), 0, 'history'); };
    } else if (x.type === 'link') { set(LINK_NAMES[x.kind] || x.kind || '', 'QR code on the screen'); b.onclick = () => showLink(x.kind); }
    else if (x.type === 'image') { set(x.name, 'Picture' + why); b.title = 'Put it back on the screen, whole'; b.onclick = () => x.name && sendImage(x.name, { zoom: 1, x: 0.5, y: 0.5 }); }
    else { set('Message: ' + (x.title || ''), (x.text || '').slice(0, 80)); b.onclick = () => api.post('/api/message', { title: x.title, text: x.text }).catch(lost); }
    return b;
  }
  // the History tab open on today: kept up to date as things go up (where it was scrolled to, and the full order folded or not)
  let histTimer = null, histToday = '';
  function historyLive() {
    if (view !== 'history' || $('#historyDay').value !== histToday) return;
    clearTimeout(histTimer);
    histTimer = setTimeout(async () => {
      const body = $('#historyBody'), top = body.scrollTop, open = !!(body.querySelector('.hist-all') || {}).open;
      await loadHistory();
      const all = body.querySelector('.hist-all');
      if (all) all.open = open;
      body.scrollTop = top;
    }, 700);
  }
  async function loadHistory(day) {
    const sel = $('#historyDay'), body = $('#historyBody');
    try {
      const h = await api.get('/api/history');
      histToday = h.today;
      const days = h.days.length ? h.days : [{ day: h.today, shown: 0, heard: 0 }];
      if (!h.days.some(d => d.day === h.today)) days.unshift({ day: h.today, shown: 0, heard: 0 });
      const want = day || sel.value || h.today;
      sel.innerHTML = '';
      for (const d of days) {
        const o = document.createElement('option');
        o.value = d.day;
        o.textContent = `${new Date(d.day + 'T12:00').toLocaleDateString([], { weekday: 'short', year: 'numeric', month: 'short', day: 'numeric' })} · ${d.shown} shown`;
        sel.appendChild(o);
      }
      sel.value = days.some(d => d.day === want) ? want : days[0].day;
      const r = await api.get('/api/history/day?d=' + encodeURIComponent(sel.value));
      body.innerHTML = '';
      const rows = r.rows || [];
      const shown = rows.filter(x => x.type === 'shown' || x.type === 'video' || x.type === 'message' || x.type === 'clear' || x.type === 'image' || x.type === 'song' || x.type === 'link');
      // Everything that went up, once each, newest first, to put back with a click (the user, 8 Dec 2026: «history tab should
      // show a full list of songs and things the user pressed on, in case they want to go back to it during this session»)
      const keyOf = x => x.type === 'shown' ? 'v:' + (x.ref ? `${x.ref.book}:${x.ref.chapter}:${x.ref.verse}-${x.ref.verseEnd || x.ref.verse}` : x.label)
        : x.type === 'song' ? 's:' + x.id : x.type === 'video' ? 'y:' + x.id : x.type === 'image' ? 'i:' + x.name : x.type === 'link' ? 'l:' + x.kind
        : x.type === 'message' ? 'm:' + (x.title || '') + '|' + (x.text || '') : '';
      const once = new Map();
      for (const x of shown) { const k = keyOf(x); if (!k) continue; const o = once.get(k); if (o) { o.n++; o.last = x; } else once.set(k, { last: x, n: 1 }); }
      const items = [...once.values()].sort((a, b) => b.last.t - a.last.t);
      const h3 = document.createElement('h3'); h3.className = 'picker-group'; h3.textContent = `Went on the screen (${items.length})`; body.appendChild(h3);
      if (!items.length) body.insertAdjacentHTML('beforeend', '<p class="empty">Nothing was put on screen yet.</p>');
      else body.insertAdjacentHTML('beforeend', '<p class="hist-hint">The newest first, each once. Click one to put it back on the screen.</p>');
      for (const it of items) body.appendChild(histRow(it.last, it.n));
      // and all of it in its order (a song once for each run of its slides), folded
      const runs = [];
      for (const x of shown) {
        const r = runs[runs.length - 1];
        if (x.type === 'song' && r && r.type === 'song' && r.id === x.id) { r.slides.push(x.slide); continue; }
        runs.push(x.type === 'song' ? Object.assign({}, x, { slides: [x.slide] }) : x);
      }
      const all = document.createElement('details');
      all.className = 'hist-all';
      all.innerHTML = '<summary></summary>';
      all.querySelector('summary').textContent = `In the order it went up (${runs.length})`;
      for (const x of runs) all.appendChild(histRow(x, 1, true));
      if (runs.length) body.appendChild(all);
      const heard = rows.filter(x => x.type === 'heard');
      const h4 = document.createElement('h3'); h4.className = 'picker-group'; h4.textContent = `Transcript (${heard.length} sentences)`; body.appendChild(h4);
      const pre = document.createElement('div');
      pre.className = 'hist-transcript';
      pre.dir = 'auto';
      for (const x of heard.slice(-600)) {
        const p = document.createElement('p');
        p.dir = 'auto';
        p.textContent = x.text;
        // (when it was heard, and where it is in the sound recording of the service)
        p.title = new Date(x.t).toLocaleTimeString() + (x.rec ? ` · ${x.rec} at ${Math.floor(x.at / 60)}:${String(Math.floor(x.at % 60)).padStart(2, '0')}` : '');
        pre.appendChild(p);
      }
      body.appendChild(pre);
    } catch (e) { body.innerHTML = `<p class="empty">Could not read the history: ${esc(e.message)}</p>`; }
  }

  // ================================================================ preview / what is on screen
  let lastScreenState = null;
  // The live video in the On screen preview (13 Dec 2026, the user: «If the computer is able to, show the live YouTube video in
  // the preview instead of just the first picture of it»): a second, muted player there, kept at the projector's place. Only
  // on a PC with six processor threads or more and 8 GB of memory: on a weak laptop a second video would take from the
  // projector's own. (Elsewhere the preview keeps the video's picture.)
  const mirrorOk = (navigator.hardwareConcurrency || 2) >= 6 && (navigator.deviceMemory || 8) >= 8;
  function toPreview(msg) {
    const f = $('#preview');
    try { if (f && f.contentWindow) f.contentWindow.postMessage(msg, location.origin); } catch { /* not loaded yet */ }
    if (msg.vfSettings) toNext(msg);                 // (the next-up preview draws with the same settings)
  }

  // ---------------------------------------------------------------- what comes next (8 Dec 2026, the user: «Above "Put a
  // message on screen" I want a second preview that shows what comes next if there is a bible verse, plan, or slide, or
  // anything that has a next»): the song's next slide, or the verse after the one up (what → and Next do), drawn as the
  // display would draw it, with the next in the plan (N) under it; when nothing up has a next, the plan's next is the
  // picture. Its button does what → (or N) would.
  let nextSeq = 0, nextTimer = null, nextState = null;
  function toNext(msg) {
    const f = $('#nextPreview');
    try { if (f && f.contentWindow) f.contentWindow.postMessage(msg, location.origin); } catch { /* not loaded yet */ }
  }
  function fitNext() { const w = $('#nextWrap').clientWidth; if (w) $('#nextPreview').style.transform = `scale(${w / 1920})`; }
  function scheduleNext() { clearTimeout(nextTimer); nextTimer = setTimeout(() => updateNext().catch(() => {}), 120); }
  // a verse's screen, as the console sends it to the display (putOnScreen), to look at only
  async function verseState(r) {
    const forceEnglish = r.lang === 'en' && settings.englishForEnglish !== false, wantEnglish = settings.showEnglish || forceEnglish;
    const en = wantEnglish ? await englishFor(r, true) : (bibleEn ? { verses: rangeText(r, bibleEn), version: bibleEnVersion.toUpperCase() } : null);
    return { type: 'show', ref: r, label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }), verses: rangeText(r), en: en ? en.verses : null,
      enVersion: en ? en.version : '', forceEnglish };
  }
  // a reference in both languages, the app's own first (so the line reads the app's way)
  const both = (ar, en) => (document.documentElement.dataset.ui === 'ar' ? ar + ' · ' + en : en + ' · ' + ar);
  async function updateNext() {
    const seq = ++nextSeq, s = lastScreenState;
    let state = null, card = null, what = '', key = 'Next (→)', act = null;
    if (s && s.type === 'lyrics' && lyrics && lyrics.byId.has(s.song.id)) {          // the song up: its next slide
      const song = lyrics.byId.get(s.song.id), slides = lySel && lySel.id === song.id ? lySel.slides : songSlides(song), i = s.song.slide + 1, sl = slides[i];
      if (sl) {
        state = { type: 'lyrics', song: { id: song.id, title: song.title, slide: i, total: slides.length, tag: sl.chorus ? 'القرار' : '', lines: sl.lines,
          next: slides[i + 1] ? slides[i + 1].lines : [] } };
        what = slideName(sl, i, slides.length);
        act = () => stepSlide(1, 'arrows');
      }
    } else if (s && s.type === 'show' && current && bible) {                          // a verse up: the one after it
      const n = bible.next(current.book, current.chapter, current.verseEnd || current.verse);
      if (n) {
        state = await verseState(Object.assign(n, { lang: current.lang }));
        what = both(state.label, state.labelEn);
        act = () => step(1, 'arrows');
      }
    }
    const pi = plan.items[planPos + 1];                                               // the plan: its next
    let planText = pi ? 'Next in the plan (N): ' + (pi.kind === 'video' ? pi.title : both(pi.label, pi.labelEn)) : '';
    if (!state && pi) {
      key = 'Next in the plan (N)'; planText = '';
      what = pi.kind === 'video' ? pi.title : both(pi.label, pi.labelEn);
      if (pi.kind === 'video') card = { img: ytThumb(pi.id), title: pi.title };
      else if (pi.verse != null) state = await verseState({ book: pi.book, chapter: pi.chapter, verse: pi.verse, verseEnd: pi.verseEnd || null });
      else card = { img: '', title: what };                                           // (a chapter: it opens in the Bible tab)
      act = () => $('#planNext').click();
    }
    if (seq !== nextSeq) return;                                                      // (something newer is being drawn)
    const box = $('#nextBlock');
    box.hidden = !state && !card;
    nextState = state;
    if (box.hidden) return;
    $('#nextKey').textContent = key;
    $('#nextWhat').textContent = what;
    $('#nextPlan').textContent = planText;
    $('#nextPlan').hidden = !planText;
    const c = $('#nextCard');
    c.hidden = !card;
    if (card) { const im = c.querySelector('img'); im.hidden = !card.img; if (card.img) im.src = card.img; c.querySelector('span').textContent = card.title; }
    toNext({ vfScreen: state || { type: 'clear' } });
    $('#nextGo').onclick = () => act && act();
    fitNext();
  }
  function onScreenState(s) {
    scheduleNext();
    historyLive();
    lastScreenState = s;
    toPreview({ vfScreen: s });
    if (director) director.onScreen(s.type, s.ref, !!s.back);
    const pill = $('#livePill');
    const isVideo = s.type === 'video' && s.video, isImage = s.type === 'image' && s.image, isLyrics = s.type === 'lyrics' && s.song;
    pill.classList.toggle('video', !!isVideo);
    $('#videoControls').hidden = !isVideo;
    $('#imageControls').hidden = !isImage;
    $('#lyricsControls').hidden = !isLyrics;
    const before = lyOnScreen, beforeAt = lyUpAt;
    lyOnScreen = isLyrics ? s.song : null;
    if (!before || !lyOnScreen || before.id !== lyOnScreen.id || before.slide !== lyOnScreen.slide) lyUpAt = Date.now() / 1000;
    if (before && lyUpAt !== beforeAt) learnSlide(before, beforeAt, s);   // (before the clock hears of the move)
    clockScreen(isLyrics ? s.song : null);
    if (isLyrics) lyWhereText();
    if (lySel) renderSongSlides();
    imgOnScreen = isImage ? s.image : null;
    const linkWas = linkOnScreen && linkOnScreen.url;
    linkOnScreen = s.type === 'link' && s.link ? s.link : null;
    if ((linkOnScreen && linkOnScreen.url) !== linkWas) { if (linkOnScreen) loadLinks(); else renderLinks(); }
    if (isImage && imgSel === s.image.name && !imgDragging) { Object.assign(img, { zoom: s.image.zoom, x: s.image.x, y: s.image.y }); drawFrame(); }
    renderImages();
    if (!isVideo) { $('#videoProgress').hidden = true; clearBanner('video'); }
    const was = playingId;
    playingId = isVideo ? s.video.id : null;
    if (was && was !== playingId) lastPlayed.set(was, Date.now());
    if (isVideo) {
      pill.textContent = 'Video · ' + (s.video.title || '');
      pill.classList.add('on');
      setPauseButton(!!s.paused);
      if (was !== playingId) {
        $('#videoProgress').hidden = false;
        $('#vidPos').value = 0; $('#vidPos').max = 0; $('#vidTime').textContent = '0:00'; $('#vidDur').textContent = '0:00';
        $('#vidState').textContent = 'Starting…';
      }
      if (typeof s.volume === 'number') setVolumeUi(s.volume, !!s.muted);
    } else if (isImage) {
      pill.textContent = 'Picture · ' + s.image.name;
      pill.classList.add('on');
    } else if (isLyrics) {
      pill.textContent = `${s.song.title} · ${s.song.slide + 1}/${s.song.total}`;
      pill.classList.add('on');
    } else if (s.type === 'show') {
      pill.textContent = s.labelEn || s.label || '';
      pill.classList.add('on');
      if (s.ref) current = s.ref;
      if (!$('#viewBible').hidden) markPicker();
      markPlan();
    } else if (s.type === 'message') {
      pill.textContent = 'Message · ' + (s.title || (s.text || '').slice(0, 30));
      pill.classList.add('on');
    } else if (s.type === 'link') {
      pill.textContent = 'The viewer’s QR code';
      pill.classList.add('on');
    } else {
      pill.textContent = 'Nothing showing';
      pill.classList.remove('on');
    }
    if (was !== playingId) renderVideoList();
  }

  // ================================================================ speech engine (on this PC)
  let speech = { state: 'starting' }, devices = { mics: [], speakers: [] }, listening = false, lastLatency = null;
  function onSpeech(st) {
    speech = st || {};
    listening = !!speech.listening;
    setButton(listening ? 'on' : 'off');
    const s = speech.state;
    if (s === 'not-installed') banner('The speech engine isn\'t installed yet. Close Arabic Church Assistant and double-click <b>Setup.bat</b> in its folder (one time, about 10 minutes).', 'error', 'speech');
    else if (s === 'no-model' || s === 'error') banner('Speech engine: ' + esc(speech.message || 'a problem') + ' <button class="btn btn-small" id="engineRestart">Restart it</button> <a href="/settings#engine" target="vf-settings">Show the log</a>', 'error', 'speech');
    else if ((s === 'loading' || s === 'starting') && listening) banner(esc(speech.message || 'Starting the speech engine…') + ' You can start listening now; it begins as soon as the model is ready.', 'info', 'speech');
    else clearBanner('speech');
    // the sound desk's feed is muted or unplugged: said for as long as it lasts
    const inp = speech.inputState;
    if (listening && inp && inp.silent && s !== 'error' && s !== 'no-model') banner('<b>No sound is coming from “' + esc(inp.name || 'the microphone') + '”.</b> Is the sound desk’s feed to this PC muted or unplugged? Listening carries on by itself when the sound is back.', 'error', 'silent');
    else clearBanner('silent');
    // a paid service closed for a long silence (engine/live.py): said until it opens again
    if (listening && /^Paused — /.test(speech.message || '')) banner(esc(speech.message), 'info', 'doze');
    else clearBanner('doze');
    const rb = document.getElementById('engineRestart');
    if (rb) rb.onclick = () => api.post('/api/speech/restart').catch(lost);
    if (speech.file && (speech.file.state === 'playing' || speech.file.state === 'paused' || speech.file.state === 'starting')) onFile(speech.file);
    refreshInputs();
    updateStatusLine();
  }
  function setButton(state) {
    const b = $('#listenBtn');
    b.classList.toggle('on', state === 'on');
    b.classList.toggle('wait', state === 'wait');
    $('#listenLabel').textContent = state === 'on' ? 'Listening' : state === 'wait' ? 'Starting…' : 'Start listening';
    b.title = state === 'on' ? 'Listening: click to stop (L)' : 'Start listening (L)';
  }
  async function setListening(on) {
    setButton(on ? 'wait' : 'off');
    try { await api.post('/api/listening', { on }); } catch { lost(); setButton(listening ? 'on' : 'off'); }
  }
  function updateStatusLine() {
    if (!bible) return;
    const st = speech || {};
    const where = st.device === 'cuda' || st.device === 'xpu' ? 'graphics card' : st.device === 'cpu' ? 'processor' : st.device === 'cloud' ? (st.where || 'online') : '';
    const word = { 'not-installed': 'not installed', stopped: 'stopped', starting: 'starting…', loading: st.device === 'cloud' ? 'connecting…' : 'loading the model…', ready: 'ready', listening: 'listening', error: 'problem', 'no-model': 'no speech model' }[st.state] || st.state || '';
    const lang = { auto: 'Arabic + English', ar: 'Arabic', en: 'English' }[settings.listenLang] || 'Arabic';
    let s = `Speech: ${lang}${where ? ' · ' + where : ''} · ${listening && st.state === 'ready' ? 'listening' : word}`;
    const inp = st.inputState;
    if (inp && inp.name) s += ' · ' + (inp.kind === 'file' ? 'testing: ' : inp.kind === 'loopback' ? 'PC sound: ' : '') + inp.name + (inp.silent && listening ? ' — NO SOUND' : '');
    if (st.recording) s += ' · recording';
    $('#engineName').textContent = st.device === 'cloud' ? (st.where || 'an online service')
      : st.device === 'cuda' || st.device === 'xpu' ? 'the model on this PC (graphics card)' : st.device === 'cpu' ? 'the model on this PC (processor)' : (st.where || '…');
    s += ' · ' + (/vandyke/.test(bibleEdition) ? 'Van Dyke (with tashkeel)' : 'Van Dyke');
    if (detector && !detector.quoteIndex) s += ' · preparing quote search…';
    else if (detector && !enIndexReady) s += ' · preparing English quotes…';
    setStatus(s);
    const chip = $('#engineChip');
    chip.textContent = st.state === 'listening' || (listening && st.state === 'ready') ? `● ${where || 'on'}${lastLatency != null ? ' · ' + (lastLatency / 1000).toFixed(1) + ' s' : ''}` : '';
    chip.title = lastLatency != null ? (st.device === 'cloud' ? 'How long after the last pause its sentence arrived' : 'How long the speech model took for the last sentence') : '';
  }

  // input level (from the engine, 10 times a second)
  let level = { db: -100, speech: 0 }, shownLevel = 0;
  function meterLoop() {
    requestAnimationFrame(meterLoop);
    const pct = Math.max(0, Math.min(1, (level.db + 60) / 54));
    shownLevel = pct > shownLevel ? pct : shownLevel * 0.9 + pct * 0.1;
    const f = $('#meterFill');
    f.style.width = (shownLevel * 100).toFixed(1) + '%';
    f.classList.toggle('hot', shownLevel > 0.95);
    f.classList.toggle('voice', level.speech > 0.5 && listening);
  }

  // the list under "Listen to"
  function refreshInputs() {
    const sel = $('#inputSel');
    const opts = [];
    const add = (v, t, disabled) => opts.push({ v, t, disabled });
    const defMic = (devices.mics || []).find(m => m.default);
    add('mic:', (devices.os === 'darwin' ? 'The Mac\'s default microphone' : 'Windows default microphone') + (defMic ? ` (${defMic.name})` : ''));
    for (const m of devices.mics || []) add('mic:' + m.name, m.name);
    if (settings.micName && !(devices.mics || []).some(m => m.name === settings.micName)) add('mic:' + settings.micName, settings.micName + ' (not connected)');
    add('-', '──────────', true);
    if (devices.loopback !== false) {          // (a Mac can't listen to its own sound without extra software)
      const defSpk = (devices.speakers || []).find(s => s.default);
      add('loop:', 'This PC\'s sound (a video, YouTube, Zoom…)' + (defSpk ? ` — ${defSpk.name}` : ''));
      for (const s of devices.speakers || []) if (!s.default) add('loop:' + s.name, 'This PC\'s sound: ' + s.name);
    }
    add('file', 'Test with a recording or video…');
    let value;
    const f = speech.input && speech.input.kind === 'file' ? speech.file : null;
    if (f && f.name) { add('cur', 'Testing: ' + f.name); value = 'cur'; }
    else if (settings.inputKind === 'loopback') value = 'loop:' + (settings.speakerName || '');
    else value = 'mic:' + (settings.micName || '');
    if (sel.dataset.sig !== JSON.stringify(opts)) {
      sel.innerHTML = '';
      for (const o of opts) { const el = document.createElement('option'); el.value = o.v; el.textContent = o.t; el.disabled = !!o.disabled; sel.appendChild(el); }
      sel.dataset.sig = JSON.stringify(opts);
    }
    if (document.activeElement !== sel) { sel.value = value; if (sel.value !== value) sel.value = opts[0].v; }
    // its name at the top of the menu, and in the button's tooltip
    const cur = opts.find(o => o.v === sel.value) || opts[0];
    $('#inputName').textContent = cur.v === 'mic:' ? cur.t.replace(/ \(.*$/, '') : cur.t;
    inputTitle();
  }
  // the microphone button is small (a microphone and «AR+EN»): its tooltip says it all
  function inputTitle() {
    $('#inputBtn').title = `Listening to: ${$('#inputName').textContent}, in ${$('#langName').textContent}. Click to change.`;
  }
  async function onInputChange(e) {
    const v = e.target.value;
    if (v === 'file') { await pickTestFile(); refreshInputs(); return; }
    if (v === 'cur' || v === '-') return;
    const kind = v.startsWith('loop:') ? 'loopback' : 'mic';
    const name = v.slice(v.indexOf(':') + 1);
    try { await api.post('/api/speech/input', { kind, name }); } catch (err) { banner(esc(err.message), 'error', 'input'); }
  }
  async function pickTestFile() {
    if (desktop) {
      const p = await desktop.pickFile();
      if (p) startFile(p);
    } else $('#fileInput').click();
  }
  async function startFile(path) {
    try {
      await api.post('/api/speech/input', { kind: 'file', path });
      banner('Testing with the recording: it plays on this PC\'s speakers and is listened to like the pastor.', 'info', 'test', 6000);
    } catch (e) { banner('Could not play that file: ' + esc(e.message), 'error', 'test'); }
  }
  async function uploadFile(file) {
    banner(`Preparing “${esc(file.name)}”…`, 'info', 'test');
    try {
      const r = await fetch('/api/upload', { method: 'POST', headers: { 'X-File-Name': encodeURIComponent(file.name) }, body: file });
      const j = await r.json();
      if (!r.ok) throw new Error(j.error || 'upload failed');
      startFile(j.path);
    } catch (e) { banner('Could not use that file: ' + esc(e.message), 'error', 'test'); }
  }

  // the test-recording bar
  function fmt(s) { return isFinite(s) && s >= 0 ? `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}` : '0:00'; }
  let seeking = false;
  function onFile(f) {
    const bar = $('#testBar');
    if (!f || f.state === 'ended' || f.state === 'stopped' || f.state === 'error') {
      bar.hidden = true;
      if (f && f.state === 'ended') banner('Finished the recording.', 'info', 'test', 5000);
      if (f && f.state === 'error') banner('The recording could not be played: ' + esc(f.message || ''), 'error', 'test');
      refreshInputs();
      return;
    }
    bar.hidden = false;
    $('#testName').textContent = f.name || '';
    $('#testTime').textContent = `${fmt(f.t)} / ${fmt(f.dur)}`;
    if (!seeking && f.dur) $('#testSeek').value = (100 * f.t / f.dur).toFixed(1);
    $('#testPause').textContent = f.state === 'paused' ? 'Play' : 'Pause';
    $('#testPause').dataset.paused = f.state === 'paused' ? '1' : '0';
    bar.dataset.dur = f.dur || 0;
  }

  // ================================================================ display window
  let displayOpen = false;
  function onDisplayState(st) {
    displayOpen = !!(st && st.open);
    $('#displayLabel').textContent = desktop ? 'Display options' : displayOpen ? 'Projector' : 'Open the display';
    $('#displayDot').classList.toggle('on', displayOpen);
    $('#displayBtn').title = desktop ? (displayOpen ? 'Display options (the display is open)' : 'Display options (the display is closed)')
      : displayOpen ? 'The display is open on the projector: click to close it' : 'Open the display on the projector (or a window, with one screen)';
    if (desktop && !$('#displayMenu').hidden) renderDisplayMenu();
  }
  // Display options (13 Dec 2026, the user: «For the "Projector" button, instead of this, I want a "Display Options" which can
  // quickly change the screens to extend instead of mirroring the display, and selecting which screen the controls are on and
  // the projector screen goes on»). The screens are numbered from the left, as "Show each screen's number" shows them.
  async function renderDisplayMenu() {
    if (!desktop) return;
    let list = [];
    try { list = await desktop.displays(); } catch { /* the app is closing */ }
    const one = list.length < 2;
    $('#dmSummary').textContent = one ? 'One screen: the projector shows the same as this screen, or it is not plugged in' : `${list.length} screens, extended`;
    $('#dmModeRow').hidden = desktop.platform !== 'win32';            // (a Mac: System Settings → Displays)
    document.querySelectorAll('#dmMode button').forEach(b => b.classList.toggle('on', !one && b.dataset.mode === 'extend'));
    const row = (box, key, pick) => {
      box.innerHTML = '';
      for (const d of list) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = d[key] ? 'on' : '';
        b.title = d.label;
        b.innerHTML = '<b></b><span><span></span><small></small></span>';
        b.querySelector('b').textContent = d.number;
        b.querySelector('span span').textContent = `${d.width}×${d.height}`;
        b.querySelector('small').textContent = d.primary ? 'main screen' : 'second screen';
        b.onclick = () => pick(d);
        box.appendChild(b);
      }
    };
    row($('#dmConsole'), 'console', async d => { await saveSettings({ consoleDisplayId: d.id }); await desktop.consoleTo(d.id); setTimeout(renderDisplayMenu, 700); });
    row($('#dmDisplay'), 'display', async d => { await saveSettings({ displayId: d.id }); if (!displayOpen) await desktop.openDisplay(); setTimeout(renderDisplayMenu, 900); });
    $('#dmOpen').textContent = displayOpen ? 'Close the display' : 'Open the display';
  }
  function wireDisplayMenu() {
    if (!desktop) { $('#displayBtn').onclick = toggleDisplay; $('#displayLabel').textContent = 'Open the display'; return; }   // (a browser: no screens to choose)
    $('#displayCaret').hidden = false;
    $('#dmOpen').onclick = async () => {
      if (displayOpen) await desktop.closeDisplay(); else await desktop.openDisplay();
      onDisplayState(await desktop.displayState());
    };
    $('#dmNumbers').onclick = () => desktop.showScreenNumbers();
    document.querySelectorAll('#dmMode button').forEach(b => {
      b.onclick = async () => {
        if (!(await desktop.screenMode(b.dataset.mode))) return;
        $('#dmSummary').textContent = 'Windows is changing the screens…';
        setTimeout(renderDisplayMenu, 3000);                          // (and again when the screens have changed: onScreens)
      };
    });
    desktop.onScreens(() => { if (!$('#displayMenu').hidden) renderDisplayMenu(); });
  }
  async function toggleDisplay() {
    if (desktop) {
      if (displayOpen) await desktop.closeDisplay(); else await desktop.openDisplay();
      onDisplayState(await desktop.displayState());
      return;
    }
    let features = 'popup,width=1280,height=720';
    if ('getScreenDetails' in window) {
      try {
        const sd = await window.getScreenDetails();
        const other = sd.screens.find(s => s !== sd.currentScreen && !s.isPrimary) || sd.screens.find(s => s !== sd.currentScreen);
        if (other) features = `popup,left=${other.availLeft},top=${other.availTop},width=${other.availWidth},height=${other.availHeight}`;
      } catch { /* permission declined */ }
    }
    const w = window.open('/display?video=1', 'verse-display', features);
    if (!w) banner('The display window was blocked. Click <b>Open display</b> again.', 'info', 'popup', 6000);
    else banner('Display opened. Double-click it (or press F11) for full screen.', 'info', 'popup', 6000);
  }

  // ================================================================ wiring
  const LANG_NAME = { auto: 'Arabic + English', ar: 'Arabic', en: 'English' };
  const LANG_SHORT = { auto: 'AR+EN', ar: 'AR', en: 'EN' };
  const AUTO_BOXES = ['#autoShow', '#autoShowQuotes', '#quoteToggle', '#readAlong', '#songFollow', '#videoAutoPlay'];
  function syncControls() {
    const lang = settings.listenLang || 'ar';
    document.querySelectorAll('#langSeg button').forEach(b => b.classList.toggle('on', b.dataset.lang === lang));
    $('#langName').textContent = LANG_NAME[lang] || LANG_NAME.ar;
    $('#langShort').textContent = LANG_SHORT[lang] || LANG_SHORT.ar;
    inputTitle();
    $('#autoShow').checked = !!settings.autoShow;
    $('#autoShowQuotes').checked = !!settings.autoShowQuotes;
    $('#quoteToggle').checked = !!settings.catchQuotes;
    $('#readAlong').checked = settings.readAlong !== false;
    $('#songFollow').checked = !!settings.songFollow;
    if (document.activeElement !== $('#songEarly')) $('#songEarly').value = settings.songEarly != null ? settings.songEarly : 1;
    $('#songEarlyVal').textContent = earlyText($('#songEarly').value);
    $('#songEarlyRow').classList.toggle('off', !settings.songFollow);
    $('#holdToggle').checked = hold;
    $('#videoDetect').checked = settings.videoDetect !== false;
    $('#videoAutoPlay').checked = !!settings.videoAutoPlay;
    updateAutoCount();
  }
  function updateAutoCount() { $('#autoCount').textContent = AUTO_BOXES.filter(s => $(s).checked).length + ' on'; }

  // ---- the views of the work area (the rail on the left): Live, Bible, Hymns, Images, Plan, History
  let view = 'live', liveNew = 0;
  const VIEWS = ['live', 'bible', 'lyrics', 'hymns', 'images', 'plan', 'history'];
  function selectView(name) {
    name = { detected: 'live', videos: 'hymns' }[name] || name;
    if (!VIEWS.includes(name)) return;
    view = name;
    document.querySelectorAll('.rail-item').forEach(x => {
      const on = x.dataset.view === name;
      x.classList.toggle('on', on);
      if (on) x.setAttribute('aria-current', 'page'); else x.removeAttribute('aria-current');
    });
    for (const v of VIEWS) $('#view' + v[0].toUpperCase() + v.slice(1)).hidden = v !== name;
    if (name === 'live') { liveNew = 0; $('#liveBadge').textContent = ''; clearPeeks(); }
    if (name === 'bible') renderPicker();
    if (name === 'plan') renderPlan();
    if (name === 'history') loadHistory();
    if (name === 'hymns') renderVideoList();
    if (name === 'images') { renderImages(); loadLinks(); loadPhoneAdd(); requestAnimationFrame(drawFrame); }
    if (name === 'lyrics' && lyrics && !$('#lyResults').children.length) renderLyrics();
  }
  const selectTab = selectView;          // (the names the rest of this file uses)
  // A card found while another view is open (the user, 5 Dec: looking for a song in Lyrics, the right one was found in
  // Live but not seen): a copy of it at the bottom right, sliding in from the right, wherever one is in the app. Its
  // button does what the card's own does (show the verse, put the song's slides up, play the hymn); Live opens the card.
  // Three at most; each goes after 15 s (not while the mouse is on it), or when Live is opened. Only the title and the
  // buttons (the user, 5 Dec: «I don't want all that text. Just simply the video and powerpoint with the title of the
  // song»): a song's card, Video and PowerPoint; a verse's, Show; a click on the title opens the card in Live.
  function peekCard(el) {
    el._peeked = true;
    const box = $('#peeks');
    if (!box || view === 'live') return;
    const q = s => el.querySelector(s);
    const song = el.classList.contains('song-card') || el.classList.contains('songs-card');
    // (a hymn card: the song's name once its words are found, else the first video's, else what was heard)
    const titleEl = q('.so-title') || q('.so-opt:not([hidden]) .so-name') || q('.card-label') || q('.vc-title') || q('.sc-list .t, .sc-list b');
    let title = ((titleEl || {}).textContent || '').trim();
    if (!title && song) { const m = ((q('.card-note') || {}).textContent || '').match(/“([^”]+)”/); title = m ? m[1] : ''; }
    if (!title) return;
    const p = document.createElement('div');
    p.className = 'peek' + (el.classList.contains('went-up') ? ' went-up' : el.classList.contains('not-up') ? ' not-up' : '');
    p.setAttribute('role', 'status');
    const live = () => { selectView('live'); el.scrollIntoView({ block: 'nearest', behavior: 'smooth' }); el.classList.add('fresh'); setTimeout(() => el.classList.remove('fresh'), 4000); };
    const top = document.createElement('div');
    top.className = 'peek-top';
    const h = document.createElement('button');
    h.className = 'peek-title'; h.dir = 'auto'; h.textContent = title; h.title = 'Open the card in Live';
    h.onclick = () => { live(); gone(); };
    const x = document.createElement('button');
    x.className = 'x'; x.title = 'Dismiss'; x.setAttribute('aria-label', 'Dismiss'); x.textContent = '×';
    top.append(h, x);
    p.appendChild(top);
    const btns = document.createElement('div');
    btns.className = 'peek-btns';
    const add = (text, strong, fn) => {
      const b = document.createElement('button');
      b.className = 'btn btn-small' + (strong ? ' btn-primary' : '');
      b.textContent = text;
      b.onclick = () => { fn(); gone(); };
      btns.appendChild(b);
    };
    // The video the card chose, seen before it is played (the user, 8 Dec 2026: «I would like to see the video it chose
    // before I click on it to play it»): its picture and title, kept up to date while the card looks for it; a click plays it.
    const chosen = () => {
      const so = q('.so-play:not([disabled])');
      if (so) return { play: so, img: (q('.so-thumb img') || {}).src, title: (q('.so-vt') || {}).textContent };
      const vb = q('.sc-list .video-row .btn-primary') || q('.sc-ytlist .video-row .btn-primary');
      if (vb) { const row = vb.closest('.video-row'); return { play: vb, img: (row.querySelector('img') || {}).src, title: (row.querySelector('.t') || {}).textContent }; }
      const vc = q('.vc-title') && q('.btn-play');
      if (vc) return { play: vc, img: (q('.vc-thumb') || {}).src, title: q('.vc-title').textContent };
      const wait = q('.so-vt');                     // (a song card still looking: what it says)
      return wait ? { play: null, img: '', title: wait.textContent } : null;
    };
    const vid = document.createElement('button');
    vid.type = 'button'; vid.className = 'peek-vid'; vid.hidden = true;
    vid.innerHTML = '<span class="pv-th"><img alt=""><svg class="ic" aria-hidden="true"><use href="#i-play"/></svg></span><span class="pv-t" dir="auto"></span>';
    const paintVid = () => {
      const c = chosen();
      vid.hidden = !c || !(c.title || '').trim();
      if (vid.hidden) return;
      const im = vid.querySelector('img');
      if (c.img) { if (im.src !== c.img) im.src = c.img; im.hidden = false; } else im.hidden = true;
      vid.querySelector('.pv-t').textContent = c.title.trim();
      vid.disabled = !c.play;
      vid.title = c.play ? 'Play this video' : '';
      vid.onclick = () => { if (c.play) { c.play.click(); gone(); } };
    };
    paintVid();
    p.appendChild(vid);
    const watch = new MutationObserver(paintVid);
    watch.observe(el, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['src', 'disabled', 'hidden'] });
    if (song) {
      // the video: the card's own (its first, when it lists several), as it is when pressed (it may still be looked for)
      add('Video', false, () => {
        const play = q('.so-play:not([disabled])') || q('.sc-list .btn-primary') || q('.sc-ytlist .btn-primary');
        if (play) play.click(); else live();
      });
      // the words (PowerPoint), when the song's words were found
      const show = q('.so-opt:not([hidden]) .so-show');
      if (show) add('PowerPoint', true, () => show.click());
    } else {
      const act = q('.btn-show') || q('.btn-play');
      if (act) add(q('.btn-play') && !q('.btn-show') ? 'Play' : 'Show', true, () => act.click());
    }
    p.appendChild(btns);
    let timer = null;
    function gone() { clearTimeout(timer); watch.disconnect(); if (p.classList.contains('out')) return; p.classList.add('out'); setTimeout(() => p.remove(), 320); }
    const wait = () => { clearTimeout(timer); timer = setTimeout(gone, 15000); };
    p.onmouseenter = () => clearTimeout(timer);
    p.onmouseleave = wait;
    x.onclick = gone;
    box.appendChild(p);
    wait();
    const all = [...box.querySelectorAll('.peek:not(.out)')];
    for (const old of all.slice(0, Math.max(0, all.length - 3))) old.querySelector('.x').click();
  }
  function clearPeeks() { document.querySelectorAll('#peeks .peek').forEach(p => p.remove()); }
  // the menus under the top bar's buttons: one open at a time, closed by a click elsewhere or Esc
  function wireMenus() {
    const pairs = [['#inputBtn', '#inputMenu'], ['#autoBtn', '#autoMenu']].concat(desktop ? [['#displayBtn', '#displayMenu']] : []);
    const close = () => { for (const [b, m] of pairs) { $(m).hidden = true; $(b).setAttribute('aria-expanded', 'false'); } };
    for (const [b, m] of pairs) {
      $(b).onclick = e => {
        e.stopPropagation();
        const open = $(m).hidden;
        close();
        $(m).hidden = !open;
        $(b).setAttribute('aria-expanded', String(open));
        if (open && b === '#inputBtn') api.post('/api/speech/devices').catch(() => {});   // (a device plugged in a moment ago is listed at once)
        if (open && b === '#displayBtn') renderDisplayMenu();
      };
    }
    document.addEventListener('click', e => { if (!e.target.closest('.menu-wrap')) close(); });
    // (Esc closes the menu, and does not also clear the screen)
    document.addEventListener('keydown', e => { if (e.key === 'Escape' && pairs.some(([, m]) => !$(m).hidden)) { close(); e.stopPropagation(); e.preventDefault(); } }, true);
  }

  // ================================================================ pictures (data\images): added by choosing, dropping or pasting them,
  // shown whole or zoomed in on a part. The frame over the chosen picture is what the projector shows (16:9).
  let images = [], imgSel = null, imgOnScreen = null, imgDragging = false;
  const img = { zoom: 1, x: 0.5, y: 0.5 };            // the framing of the chosen picture
  const imgUrl = name => '/images/' + encodeURIComponent(name);
  async function loadImages() { try { setImages((await api.get('/api/images')).images); } catch { /* the list stays as it was */ } }
  function setImages(list) {
    images = Array.isArray(list) ? list : [];
    if (imgSel && !images.some(i => i.name === imgSel)) selectImage(null);
    renderImages();
  }
  let imgFresh = null;                                  // a part just cropped: marked in the list for a moment
  function renderImages() {
    $('#imgCount').textContent = images.length ? String(images.length) : '';
    const box = $('#imgList');
    if (!box) return;
    box.innerHTML = '';
    linkTiles(box);                                     // (the viewer's QR code first, a tile like the pictures: 13 Dec 2026)
    for (const it of images) {
      const t = document.createElement('div');
      t.className = 'img-tile' + (it.name === imgSel ? ' on' : '') + (it.name === imgFresh ? ' fresh' : '');
      t.innerHTML = '<button type="button" class="pick" title="Show it on the screen"><span class="th"><img alt="" loading="lazy"></span><span class="nm" dir="auto"></span><span class="st"></span></button>' +
        '<button type="button" class="del" title="Delete this picture" aria-label="Delete this picture"><svg class="ic sm" aria-hidden="true"><use href="#i-trash"/></svg></button>';
      t.querySelector('img').src = imgUrl(it.name);
      t.querySelector('.nm').textContent = it.name;
      const up = imgOnScreen && imgOnScreen.name === it.name;
      t.querySelector('.st').textContent = up ? (imgOnScreen.zoom > 1.001 ? 'On screen, zoomed in' : 'On screen') : it.name === imgFresh ? 'Just cropped' : '';
      t.querySelector('.pick').onclick = () => pickImage(it.name);
      t.querySelector('.del').onclick = () => deleteImage(it.name);
      box.appendChild(t);
    }
  }
  // a picture pressed in the list goes on the screen at once: as it is framed when it is the one chosen already (or up
  // already), else whole
  function pickImage(name) {
    if (name !== imgSel) selectImage(name);
    sendImage(name, img);
  }
  // taken out of the pictures on this PC without showing it, once the operator says yes (off the screen too if it is up)
  async function deleteImage(name) {
    const up = imgOnScreen && imgOnScreen.name === name;
    if (!confirm(`Delete “${name}” from the pictures on this PC?` + (up ? '\n\nIt is on the screen now and will be taken off.' : ''))) return;
    try { await api.post('/api/images/remove', { name }); } catch (e) { banner(esc(e.message), 'error', 'image', 5000); }
  }
  function selectImage(name) {
    imgSel = name;
    const up = name && imgOnScreen && imgOnScreen.name === name;
    Object.assign(img, up ? { zoom: imgOnScreen.zoom, x: imgOnScreen.x, y: imgOnScreen.y } : { zoom: 1, x: 0.5, y: 0.5 });
    $('#imgName').textContent = name || 'No picture chosen';
    $('#imgCrop').disabled = true;                     // (until the picture is in and a part of it is chosen)
    $('#imgShow').disabled = !name;
    $('#imgEmpty').hidden = !!name;
    $('#imgHolder').hidden = !name;
    const v = $('#imgView');
    if (name) { v.onload = drawFrame; v.src = imgUrl(name); } else v.removeAttribute('src');
    renderImages();
    drawFrame();
  }
  // ================================================================ "Quit?" when the console window is closed (8 Dec 2026, the user: "change
  // the "Quit Arabic Church Assistant" to something that looks better and built in"): the desktop app asks here
  function askQuit(d) {
    let dlg = $('#quitAsk');
    if (!dlg) {
      dlg = document.createElement('dialog');
      dlg.id = 'quitAsk'; dlg.className = 'quit-ask';
      dlg.innerHTML = '<div class="qa-body"><span class="qa-ic"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v8"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/></svg></span>' +
        '<div class="qa-text"><h2 id="quitTitle"></h2><p>The display window and the display links (OBS, other PCs) close too.</p></div></div>' +
        '<div class="qa-btns"><button type="button" class="btn" id="quitNo">Cancel</button><button type="button" class="btn btn-quit" id="quitYes"></button></div>';
      document.body.appendChild(dlg);
      const answer = yes => { if (dlg.open) dlg.close(); if (desktop && desktop.quitAnswer) desktop.quitAnswer(yes); };
      $('#quitNo').onclick = () => answer(false);
      $('#quitYes').onclick = () => answer(true);
      dlg.addEventListener('cancel', e => { e.preventDefault(); answer(false); });          // (Esc)
      dlg.addEventListener('click', e => { if (e.target === dlg) answer(false); });         // (a click outside the box)
      window.addEventListener('keydown', e => { if (dlg.open) e.stopPropagation(); }, true);  // (the console's keys rest meanwhile: Esc would clear the screen)
    }
    const listening = !!(d && d.listening);
    dlg.classList.toggle('listening', listening);
    $('#quitTitle').textContent = listening ? 'Arabic Church Assistant is listening. Stop listening and quit?' : 'Quit Arabic Church Assistant?';
    $('#quitYes').textContent = listening ? 'Stop and quit' : 'Quit';
    if (!dlg.open) dlg.showModal();
    (listening ? $('#quitNo') : $('#quitYes')).focus();
  }

  // ================================================================ Display links (8 Dec 2026, the user: "show the Viewer QR code as an
  // image on screen so anyone can open it"): pressed, its QR code goes on the screen, big, for every phone in church.
  // The address comes from the PC: from any network while that is on, else on the church Wi-Fi.
  let links = [], linkOnScreen = null;
  const LINK_NAMES = { viewer: 'Viewer: follow along on a phone' };
  async function loadLinks() { try { links = (await api.get('/api/links')).links || []; } catch { /* the list stays as it was */ } renderLinks(); }
  // the links' tiles, among the pictures (Images)
  function linkTiles(box) {
    for (const l of links) {
      const up = !!(linkOnScreen && linkOnScreen.kind === l.kind), t = document.createElement('div');
      t.className = 'img-tile link' + (up ? ' on' : '');
      t.innerHTML = '<button type="button" class="pick" title="Show its QR code on the screen"><span class="th"></span><span class="nm"></span><span class="st"></span></button>';
      if (l.url && window.QR) t.querySelector('.th').innerHTML = QR.svg(l.url, { border: 2 });
      else t.querySelector('.th').innerHTML = '<span class="none">This PC is not on a network</span>';
      t.querySelector('.nm').textContent = LINK_NAMES[l.kind] || l.kind;
      t.querySelector('.st').textContent = up ? 'On screen' : l.web ? 'Its QR code: works on any network' : 'Its QR code: works on the church Wi-Fi';
      t.querySelector('.pick').onclick = () => showLink(l.kind);
      box.appendChild(t);
    }
  }
  function renderLinks() {
    renderImages();
    // and in the On screen panel's Display links
    const v = links.find(l => l.kind === 'viewer');
    $('#vlQr').innerHTML = v && v.url && window.QR ? QR.svg(v.url, { border: 2 }) : '';
    $('#vlWhere').textContent = !v ? '' : !v.url ? 'This PC is not on a network' : linkOnScreen && linkOnScreen.kind === 'viewer' ? 'On screen'
      : v.web ? 'Works on any network' : 'Works on the church Wi-Fi';
  }
  const showLink = kind => api.post('/api/links/show', { kind }).catch(e => banner(esc(e.message), 'error', 'link', 8000));
  // Pictures from a phone (13 Dec 2026, the user: «Add a feature in the images tab that tells the user they can add an image
  // with their phone, and point them to a QR Code for it ... to a place to add the images right away»): beside the drop
  // zone, the QR code of the phone remote's link, opening at its Pictures (from any network while that is on; else on the
  // church Wi-Fi, where the phone asks for the PIN the first time). Clicked, the code is made larger.
  async function loadPhoneAdd() {
    const box = $('#phoneAdd');
    if (!box || !window.QR) return;
    let l = null;
    try { l = await api.get('/api/remote/pictures-link'); } catch { /* the next time the tab is opened */ }
    if (!l) return;
    box.hidden = false;
    const url = l.url || '';
    if (box.dataset.url !== url) { box.dataset.url = url; $('#paQr').innerHTML = url ? QR.svg(url, { border: 2 }) : ''; }
    $('#paQr').hidden = !url;
    $('#paWhere').textContent = !url ? 'This PC is not on a network, so a phone cannot reach it. Connect it to the church Wi-Fi.'
      : l.web ? "Scan this with the phone's camera: the phone remote opens at Pictures, to add them right away. Works on any network."
      : "Scan this with the phone's camera on the church Wi-Fi: the phone remote opens at Pictures. The first time, it asks for the PIN (Settings → Phone remote).";
  }
  $('#paQr').onclick = () => $('#phoneAdd').classList.toggle('big');
  // casting (the user, 8 Dec 2026: «Inside "Display links" it should have an option to cast to a device or tv»): the cast
  // page in the PC's own browser, as from Settings (Chrome and Edge can cast; the app's own window cannot)
  const openCast = () => { if (desktop && desktop.openInBrowser) desktop.openInBrowser('/cast'); else window.open('/cast', '_blank'); };
  $('#castBtn').onclick = openCast;
  $('#vlShow').onclick = () => showLink('viewer');
  $('#vlShow').closest('details').addEventListener('toggle', e => { if (e.target.open) loadLinks(); });
  // the part of a picture (in its own pixels) that the projector shows at a zoom: the whole of it at zoom 1
  function imgRegion(zoom, iw, ih) {
    const fit = Math.min(1920 / iw, 1080 / ih);
    return { vw: Math.min(iw, 1920 / (fit * zoom)), vh: Math.min(ih, 1080 / (fit * zoom)) };
  }
  // the middle of what shows is kept where the picture still fills the screen around it
  function fitFraming(f, iw, ih) {
    const zoom = Math.max(1, Math.min(6, f.zoom || 1)), { vw, vh } = imgRegion(zoom, iw, ih);
    const at = (c, v, size) => (v >= size ? 0.5 : Math.max(v / 2 / size, Math.min(1 - v / 2 / size, c)));
    return { zoom, x: at(f.x, vw, iw), y: at(f.y, vh, ih) };
  }
  function drawFrame() {
    const v = $('#imgView'), fr = $('#imgFrame'), st = $('#imgStage');
    if (!imgSel || !v.naturalWidth || !st.clientWidth) return;
    const iw = v.naturalWidth, ih = v.naturalHeight;
    const k = Math.max(0.01, Math.min((st.clientWidth - 36) / iw, (st.clientHeight - 36) / ih));
    v.style.width = Math.round(iw * k) + 'px';
    v.style.height = Math.round(ih * k) + 'px';
    Object.assign(img, fitFraming(img, iw, ih));
    const { vw, vh } = imgRegion(img.zoom, iw, ih), whole = img.zoom <= 1.001;
    fr.classList.toggle('whole', whole);
    fr.style.left = (img.x * iw - vw / 2) * k + 'px';
    fr.style.top = (img.y * ih - vh / 2) * k + 'px';
    fr.style.width = vw * k + 'px';
    fr.style.height = vh * k + 'px';
    fr.querySelector('span').textContent = whole ? 'All of it shows' : 'This part shows';
    $('#imgZoom').value = Math.round(img.zoom * 100);
    $('#imgZoomN').textContent = Math.round(img.zoom * 100) + '%';
    $('#imgWhole').classList.toggle('on', whole);
    $('#imgPart').classList.toggle('on', !whole);
    $('#imgCrop').disabled = whole;
  }
  // Crop: the part in the frame, saved as a picture of its own in its own pixels (the picture itself stays as it is). It
  // comes first in the list, marked for a moment; the chosen picture stays chosen, for another part of it.
  async function cropImage() {
    const v = $('#imgView'), from = imgSel;
    if (!from || img.zoom <= 1.001 || !v.naturalWidth) return;
    const iw = v.naturalWidth, ih = v.naturalHeight, { vw, vh } = imgRegion(img.zoom, iw, ih);
    const sx = Math.max(0, Math.round(img.x * iw - vw / 2)), sy = Math.max(0, Math.round(img.y * ih - vh / 2));
    const sw = Math.max(1, Math.min(iw - sx, Math.round(vw))), sh = Math.max(1, Math.min(ih - sy, Math.round(vh)));
    const c = document.createElement('canvas');
    c.width = sw; c.height = sh;
    c.getContext('2d').drawImage(v, sx, sy, sw, sh, 0, 0, sw, sh);
    const jpg = /\.jpe?g$/i.test(from), type = jpg ? 'image/jpeg' : 'image/png';
    const blob = await new Promise(r => c.toBlob(r, type, 0.92));
    const name = from.replace(/\.[^.]+$/, '').replace(/ \(crop\)( \(\d+\))?$/, '') + ' (crop)' + (jpg ? '.jpg' : '.png');
    $('#imgCrop').disabled = true;
    try {
      if (!blob) throw new Error('the picture could not be made');
      const r = await fetch('/api/images', { method: 'POST', headers: { 'X-File-Name': encodeURIComponent(name), 'Content-Type': type }, body: blob });
      const j = await r.json();
      if (!r.ok) throw new Error(j.error || 'it could not be saved');
      imgFresh = j.name;
      await loadImages();
      const t = [...$('#imgList').children].find(x => x.querySelector('.nm').textContent === j.name);
      if (t) t.scrollIntoView({ block: 'nearest' });
      banner(`The part is saved as a new picture: “${esc(j.name)}”`, 'info', 'image', 4000);
      setTimeout(() => { if (imgFresh === j.name) { imgFresh = null; renderImages(); } }, 4000);
    } catch (e) { banner(`Could not crop “${esc(from)}”: ${esc(e.message)}`, 'error', 'image', 7000); }
    drawFrame();
  }
  function sendImage(name, f) { return api.post('/api/image', { name, zoom: f.zoom, x: f.x, y: f.y }).catch(e => banner(esc(e.message), 'error', 'image', 5000)); }
  function showImage() { if (imgSel) sendImage(imgSel, img); }
  // while the chosen picture is on the screen, the screen follows its frame (a few times a second at most)
  let liveTimer = null, liveAt = 0;
  function liveImage(now) {
    if (!imgOnScreen || imgOnScreen.name !== imgSel) return;
    clearTimeout(liveTimer);
    const go = () => { liveAt = Date.now(); sendImage(imgSel, img); };
    if (now || Date.now() - liveAt > 150) go(); else liveTimer = setTimeout(go, 150);
  }
  // the controls under the preview, and the keys, act on the picture on the screen
  function changeShown(f) {
    if (!imgOnScreen) return;
    let nf = Object.assign({ zoom: imgOnScreen.zoom, x: imgOnScreen.x, y: imgOnScreen.y }, f);
    const v = $('#imgView');
    if (imgSel === imgOnScreen.name && v.naturalWidth) { nf = fitFraming(nf, v.naturalWidth, v.naturalHeight); Object.assign(img, nf); drawFrame(); }
    else nf = { zoom: Math.max(1, Math.min(6, nf.zoom)), x: Math.max(0, Math.min(1, nf.x)), y: Math.max(0, Math.min(1, nf.y)) };
    sendImage(imgOnScreen.name, nf);
  }
  const zoomShown = by => imgOnScreen && changeShown({ zoom: imgOnScreen.zoom * by });
  const panShown = (dx, dy) => imgOnScreen && changeShown({ x: imgOnScreen.x + dx * 0.12 / imgOnScreen.zoom, y: imgOnScreen.y + dy * 0.12 / imgOnScreen.zoom });
  async function addImages(files) {
    const list = [...files].filter(f => /^image\//.test(f.type) || /\.(png|jpe?g|gif|webp|bmp)$/i.test(f.name || ''));
    if (!list.length) { banner('Only pictures can be added here: PNG, JPG, GIF, WebP or BMP.', 'info', 'image', 5000); return; }
    let last = null;
    for (const f of list) {
      // (a pasted screenshot comes as "image.png": named by when it was pasted instead)
      const name = f.name && f.name !== 'image.png' ? f.name : 'Pasted ' + new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' }).replace(/:/g, '.') + '.png';
      try {
        const r = await fetch('/api/images', { method: 'POST', headers: { 'X-File-Name': encodeURIComponent(name), 'Content-Type': f.type || 'application/octet-stream' }, body: f });
        const j = await r.json();
        if (!r.ok) throw new Error(j.error || 'it could not be added');
        last = j.name;
      } catch (e) { banner(`Could not add “${esc(name)}”: ${esc(e.message)}`, 'error', 'image', 7000); }
    }
    await loadImages();
    if (last) { selectView('images'); selectImage(last); }
  }
  function wireImages() {
    $('#imgUpload').onclick = () => $('#imgFile').click();
    $('#imgFile').onchange = () => { const f = [...$('#imgFile').files]; $('#imgFile').value = ''; if (f.length) addImages(f); };
    // dropped on the window, or pasted (Ctrl+V) when the cursor is not in a box that takes text
    const lib = $('.images-lib');
    const files = e => [...((e.dataTransfer && e.dataTransfer.types) || [])].includes('Files');
    for (const t of ['dragenter', 'dragover']) document.addEventListener(t, e => { if (files(e)) { e.preventDefault(); lib.classList.add('over'); } });
    document.addEventListener('dragleave', e => { if (!e.relatedTarget) lib.classList.remove('over'); });
    document.addEventListener('drop', e => {
      lib.classList.remove('over');
      if (!files(e)) return;
      e.preventDefault();
      addImages(e.dataTransfer.files);
    });
    document.addEventListener('paste', e => {
      const fl = [...((e.clipboardData && e.clipboardData.files) || [])].filter(f => /^image\//.test(f.type));
      if (!fl.length) return;
      e.preventDefault();
      addImages(fl);
    });
    $('#imgZoom').oninput = e => { img.zoom = +e.target.value / 100; drawFrame(); liveImage(); };
    $('#imgZoom').onchange = () => liveImage(true);
    $('#imgZoomIn').onclick = () => { img.zoom = Math.min(6, img.zoom * 1.25); drawFrame(); liveImage(true); };
    $('#imgZoomOut').onclick = () => { img.zoom = Math.max(1, img.zoom / 1.25); drawFrame(); liveImage(true); };
    $('#imgWhole').onclick = () => { Object.assign(img, { zoom: 1, x: 0.5, y: 0.5 }); drawFrame(); liveImage(true); };
    $('#imgPart').onclick = () => { if (img.zoom <= 1.001) img.zoom = 2; drawFrame(); liveImage(true); };
    $('#imgShow').onclick = showImage;
    $('#imgCrop').onclick = cropImage;
    $('#imgStage').addEventListener('wheel', e => {
      if (!imgSel) return;
      e.preventDefault();
      img.zoom = Math.max(1, Math.min(6, img.zoom * (e.deltaY < 0 ? 1.12 : 1 / 1.12)));
      drawFrame(); liveImage();
    }, { passive: false });
    // the frame is dragged to the part that should show
    const fr = $('#imgFrame');
    fr.addEventListener('pointerdown', e => {
      const v = $('#imgView');
      if (img.zoom <= 1.001 || !v.naturalWidth) return;
      e.preventDefault();
      fr.setPointerCapture(e.pointerId);
      imgDragging = true;
      const k = v.clientWidth / v.naturalWidth, start = { px: e.clientX, py: e.clientY, x: img.x, y: img.y };
      const move = ev => { img.x = start.x + (ev.clientX - start.px) / k / v.naturalWidth; img.y = start.y + (ev.clientY - start.py) / k / v.naturalHeight; drawFrame(); liveImage(); };
      const up = () => { imgDragging = false; fr.removeEventListener('pointermove', move); fr.removeEventListener('pointerup', up); fr.removeEventListener('pointercancel', up); liveImage(true); };
      fr.addEventListener('pointermove', move);
      fr.addEventListener('pointerup', up);
      fr.addEventListener('pointercancel', up);
    });
    $('#imgIn').onclick = () => zoomShown(1.25);
    $('#imgOut').onclick = () => zoomShown(0.8);
    $('#imgAll').onclick = () => changeShown({ zoom: 1, x: 0.5, y: 0.5 });
    window.addEventListener('resize', drawFrame);
  }

  // ================================================================ song lyrics (data\lyrics.json, from Tasbe7na's song database: data\songs.db)
  // Found by a song's name or words, shown a slide at a time in the order they are sung (the chorus after each verse), and
  // listened for: a song whose words are heard gets a card in Live, with its words and its video (YouTube: its name and
  // «كلمه ولحن»); while its words are up, the screen follows the slide being sung.
  let lyrics = null, lyIndex = null, lyTitles = null, songLines = null, lySel = null, lyOnScreen = null;
  // The song clock (VE.SongClock): with Follow the song on, a song's slides go on in time with the singing, from the words
  // still being said and the band heard playing (the engine's music meter, twice a second), the next slide as its first
  // words are due (settings.songEarly 1; each 1 more, a second sooner: Automatic menu and Settings → Detection).
  const songClock = new VE.SongClock();
  let clockMove = null, musicLevel = null, musicOnSince = 0;     // (since when the music meter has said music, 0: not now)
  let lyUpAt = 0;                                                 // (when the slide on the screen went up, in seconds)
  // Each song's slides as they are sung, for the song clock (VE.SongClock.patterns): from the song database (lyrics.json's
  // passes: 372 YouTube performances of 223 songs) and from this church's own singing (data\slide-passes.json, learnSlide),
  // which counts twice; and over all the database's songs, how often a slide is sung again after its 1st, 2nd and 3rd time,
  // with «×N» in it or not.
  let lyPasses = {}, churchPasses = null;
  function songPatterns(passes) {
    if (passes) lyPasses = passes;
    if (!lyrics) return;
    const songs = {}, cnt = { marked: [0, 0, 0, 0, 0, 0], unmarked: [0, 0, 0, 0, 0, 0] };   // (sung a 1st time, again; a 2nd, again; …)
    const add = (id, key, list) => { const s = songs[id] || (songs[id] = { slides: {} }); (s.slides[key] || (s.slides[key] = [])).push(...list); };
    for (const [sid, list] of Object.entries(lyPasses || {})) {
      const s = lyrics.byId.get(+sid);
      if (!s || !Array.isArray(list)) continue;
      const flat = s.verses.flatMap(v => v[1]), seen = new Set();
      for (const [k, times] of list) {
        const lines = flat[k], key = lines && VE.SongClock.slideKey(lines);
        if (!lines || !Array.isArray(times) || seen.has(key)) continue;   // (the same words twice in the song: one slide)
        seen.add(key);
        add(s.id, key, times);
        const c = cnt[lines.some(l => / ×\d+\s*$/.test(l)) ? 'marked' : 'unmarked'];
        for (const x of times) for (let n = 1; n <= 3; n++) if (x >= n) { c[2 * n - 2]++; if (x > n) c[2 * n - 1]++; }
      }
    }
    for (const [id, c] of Object.entries((churchPasses && churchPasses.songs) || {})) {
      for (const [key, times] of Object.entries((c && c.slides) || {})) if (Array.isArray(times)) add(id, key, times.flatMap(x => [x, x]));
    }
    const rate = c => ({ again1: c[0] ? Math.round(c[1] / c[0] * 1000) / 1000 : null, again2: c[2] ? Math.round(c[3] / c[2] * 1000) / 1000 : null,
      again3: c[4] ? Math.round(c[5] / c[4] * 1000) / 1000 : null, n: c[0] });
    VE.SongClock.patterns = { songs, overall: { marked: rate(cnt.marked), unmarked: rate(cnt.unmarked) } };
  }
  // (the user, 12 Dec 2026: "implement learning for each song to know for the slide how many times it is used") A person
  // moving a song on (the arrows, a click, the phone; not Follow the song) says the slide before was sung to its end. How
  // many times in a row it was sung, as the song clock heard it, is kept for that song (data\slide-passes.json) and used
  // from the next time it is sung. Only a move on to a later slide (or off the song after its last slide), the slide up for
  // 4 seconds or more, and its words heard well enough to count: 4 in 10 of them, each time it was sung.
  function learnSlide(before, at, s) {
    if (!lyrics || songClock.id !== before.id || !/^(operator|arrows|phone|card|search|history)$/.test(s.by || '')) return;
    const same = s.type === 'lyrics' && s.song && s.song.id === before.id;
    if (same ? s.song.slide <= before.slide : before.slide !== before.total - 1) return;
    if (Date.now() / 1000 - at < 4) return;
    const r = songClock.passesOf(before.slide, at - 10), key = songClock.keys && songClock.keys[before.slide], song = lyrics.byId.get(before.id);
    if (!r || !key || !song || r.passes < 1 || r.passes > 6 || r.words < Math.max(3, 0.4 * r.len) * r.passes) return;
    api.post('/api/song-passes', { song: before.id, key, passes: r.passes, words: r.words, title: song.title, slide: before.slide }).catch(() => {});
    const P = VE.SongClock.patterns || (VE.SongClock.patterns = { songs: {}, overall: null });
    const ps = P.songs[before.id] || (P.songs[before.id] = { slides: {} });
    (ps.slides[key] || (ps.slides[key] = [])).push(r.passes, r.passes);
  }
  // the screen's song changed: a song went up, a slide was moved (by the clock, the words heard, or the arrows), or it went
  function clockScreen(song) {
    const now = Date.now() / 1000;
    if (!song || !lyrics || !lyrics.byId.get(song.id)) { if (songClock.id != null) songClock.stop(); clockMove = null; return; }
    const by = clockMove && clockMove.id === song.id && clockMove.slide === song.slide && now - clockMove.t < 5 ? clockMove.why : 'operator';
    clockMove = null;
    if (songClock.id !== song.id) songClock.start(song.id, songSlides(lyrics.byId.get(song.id)), song.slide, now);
    else songClock.moved(song.slide, now, by === 'music' ? 'clock' : by);
  }
  // a slide put up by Follow the song (why: 'music' when the clock moved it on, 'sung' / 'back' when words heard did)
  // autoStep: that move, for the arrows pressed as it is made (see stepSlide)
  let autoStep = null;
  function clockShow(s, slides, i, why) {
    clockMove = { id: s.id, slide: i, why, t: Date.now() / 1000 };
    autoStep = { id: s.id, from: lyOnScreen && lyOnScreen.id === s.id ? lyOnScreen.slide : null, to: i, t: Date.now() };
    showSlide(Object.assign({}, s, { slides }), i, why === 'music' ? 'song-clock' : 'sung');
  }
  // the slider's words: how long before (or after) the next slide's first words are sung it goes up (1: as they are)
  function earlyText(v) { v = +v - 1; return v > 0 ? v + ' s before' : v < 0 ? -v + ' s after' : 'as it is sung'; }
  function clockOn() { return settings.songFollow && !hold && lyOnScreen && lyrics && songClock.id === lyOnScreen.id; }
  function songWords(text) {
    if (!lyOnScreen || songClock.id !== lyOnScreen.id) return;
    const r = songClock.words(text, Date.now() / 1000);   // (heard also with Follow off: the clock knows the pace when it is turned on)
    if (r && clockOn()) { const s = lyrics.byId.get(lyOnScreen.id); clockShow(s, songSlides(s), r.to, r.why); }
  }
  setInterval(() => {
    Object.assign(songClock.opts, VE.SongClock.tuning(speech.model));   // (how the words of the service in use come)
    songClock.opts.early = settings.songEarly != null ? Math.max(-2, Math.min(4, +settings.songEarly || 0)) : 1;
    if (!clockOn()) return;
    const r = songClock.tick(Date.now() / 1000);
    if (r) { const s = lyrics.byId.get(lyOnScreen.id); clockShow(s, songSlides(s), r.to, r.why); }
  }, 250);
  const lyCarded = new Map();                 // song id -> when it last got a card (one card in ten minutes)
  const lyCardEl = new Map();                 // song id -> its card (a song card, or a hymn card with that song)
  const arDigits = n => String(n).replace(/\d/g, d => '٠١٢٣٤٥٦٧٨٩'[d]);
  const noRep = l => l.replace(/ ×\d+$/, '');
  // (since 3.4.26, first found in the AI model test copy, 12 Dec 2026, the user: «the lyrics are not working and it is not
  // searching them». On the first start after data\songs.db had changed, no song was found all through: the songs are
  // made ready again then, three seconds after the app starts, and the console had asked while that was going on, left the
  // songs out, and waited for the word that they were ready, which came before it was listening for it. Every PC meets
  // that once with 3.4.26, whose songs come with each slide's times sung. Now the songs already there are loaded meanwhile
  // (the new file only takes the old one's place when it is whole), the console asks again every two seconds until the new
  // ones are ready, and one load runs at a time.)
  let lyLoading = false, lyAgain = false, lyRetry = null, lyFails = 0;
  async function loadLyrics() {
    if (lyLoading) { lyAgain = true; return; }
    lyLoading = true;
    clearTimeout(lyRetry);
    try { await loadLyricsNow(); } catch { /* (said where it failed) */ }
    lyLoading = false;
    if (lyAgain) { lyAgain = false; loadLyrics(); }
  }
  async function loadLyricsNow() {
    let st = null;
    try { st = await api.get('/api/lyrics/status'); } catch { if (!lyrics) lyRetry = setTimeout(loadLyrics, 3000); return; }
    if (st.importing) lyRetry = setTimeout(loadLyrics, 2000);   // (being made ready: asked again until they are)
    if (st.importing && st.have && lyrics) return;   // a newer copy being added: the songs as they are until it is ready
    const busy = !!st.importing;                  // (the first time: from data\songs.db, a few seconds after the app starts)
    $('#lyImport').hidden = !!st.have;
    $('#lyImportText').hidden = busy;
    $('#lyImportBtn').hidden = busy;
    if (busy) $('#lyImportNote').textContent = 'Getting the songs ready: a few seconds…';
    else if (!st.have) $('#lyImportNote').textContent = st.error ? 'The song database could not be read: ' + st.error : '';
    $('#lySearchBox').hidden = !st.have;
    $('#lyReplace').hidden = !st.have;
    if (!st.have) { lyrics = null; lyIndex = null; lyTitles = null; songLines = null; $('#lyCount').textContent = ''; renderLyrics(); return; }
    try {
      const j = await (await fetch('/api/lyrics', { cache: 'no-store' })).json();
      const songs = (j.songs || []).map(([id, title, author, verses]) => ({ id, title, author, verses, key: VE.normalize(title) }));
      lyrics = { songs, byId: new Map(songs.map(s => [s.id, s])), at: new Map(songs.map((s, i) => [s.id, i])) };
      lyIndex = null; songLines = null; lyTitles = null;   // (those were of the songs before: made again below)
      lyFails = 0;
      lyTextCache.clear();
      $('#lyCount').textContent = songs.length.toLocaleString() + ' songs';
      try { songPatterns(j.passes || {}); } catch (e) { console.warn('song patterns', e); }
      api.get('/api/song-passes').then(p => { churchPasses = p; try { songPatterns(); } catch { /* (the database's patterns stay) */ } }).catch(() => {});
    } catch (e) {
      banner('The song database could not be read: ' + esc(e.message), 'error', 'lyrics', 8000);
      if (!lyrics && ++lyFails <= 5) lyRetry = setTimeout(loadLyrics, 5000);
      return;
    }
    renderLyrics();
    // every slide's words, to notice a song being sung (built in the background: a few seconds)
    const list = [];
    lyrics.songs.forEach((s, si) => { let k = 0; for (const v of s.verses) for (const sl of v[1]) list.push([si, k++, 0, sl.map(noRep).join(' ')]); });
    const fi = new VE.FuzzyQuoteIndex();
    await fi.buildFrom(list, 4000);
    lyIndex = fi;
    songLines = new VE.SongLines(fi, lyrics.songs.map(s => s.title));
    // and the songs' names, for the search boxes (the slides' words are in lyIndex)
    const ti = new VE.FuzzyQuoteIndex();
    await ti.buildFrom(lyrics.songs.map((s, si) => [si, -1, 0, s.title]), 4000);
    lyTitles = ti;
    if (view === 'lyrics' && $('#lySearch').value.trim()) renderLyrics();
  }
  // A song's slides in the order they are sung, by the rule of Tasbe7na's own app (its main.dart.js, 29 November 2026):
  // the chorus again after each verse; a newer chorus takes the older one's place; after a bridge or an "other" part (an
  // ending) the chorus is not repeated until a chorus comes again. One difference: Tasbe7na drops a chorus that comes
  // straight before another one (2 songs, whose stanzas are marked as choruses); here every part is kept.
  // v[0], Tasbe7na's kind of part: 0 verse, 1 chorus, 2 bridge, 3 translation, 4 other, null not said. Tags as Tasbe7na
  // puts them: the verses numbered, the chorus ق (ق٢ for a second chorus), nothing on the rest.
  // src: the slide's place in the database (the song's slides in their own order)
  function songSlides(s) {
    let k = 0;
    const parts = s.verses.map(v => ({ kind: v[0], slides: v[1].map(lines => ({ lines, src: k++ })) }));
    const order = [];
    let chorus = null, repeated = false;           // the chorus sung after each verse; the last part is that repeat
    for (const p of parts) {
      if (p.kind === 1) { if (repeated) order.pop(); order.push(p); chorus = p; repeated = false; }
      else if (p.kind === 2 || p.kind === 4) { order.push(p); chorus = null; repeated = false; }
      else { order.push(p); repeated = !!chorus; if (chorus) order.push(chorus); }
    }
    const out = [], seen = new Set();
    let verses = 0;
    // part: the place of its part in the order sung (the song clock: after a part sung again out of order, the slides of
    // that part go on in turn, then what has not been sung yet)
    order.forEach((p, part) => {
      if (p.kind === 1) seen.add(p);
      const tag = p.kind === 1 ? 'ق' + (seen.size > 1 ? arDigits(seen.size) : '') : p.kind === 0 ? arDigits(++verses) : '';
      for (const sl of p.slides) out.push({ lines: sl.lines, src: sl.src, chorus: p.kind === 1, tag, part });
    });
    return out;
  }
  const lyTextCache = new Map();
  function lyText(s) {
    let t = lyTextCache.get(s.id);
    if (t == null) { t = VE.normalize(s.verses.map(v => v[1].map(l => l.map(noRep).join(' ')).join(' ')).join(' ')); lyTextCache.set(s.id, t); }
    return t;
  }
  function renderLyrics() {
    const box = $('#lyResults'), sum = $('#lySum');
    box.innerHTML = '';
    if (!lyrics) { sum.textContent = ''; return; }
    const q = $('#lySearch').value.trim(), f = VE.normalize(q);
    let list;
    if (!f) {
      list = lyrics.songs.slice(0, 80);
      sum.textContent = 'Type a song\'s name or a few of its words.';
    } else {
      const byName = lyrics.songs.filter(s => s.key.includes(f));
      const seen = new Set(byName.map(s => s.id)), byWords = [];
      if (f.length >= 3) for (const s of lyrics.songs) { if (!seen.has(s.id) && lyText(s).includes(f)) { byWords.push(s); if (byWords.length >= 150) break; } }
      list = byName.concat(byWords).slice(0, 220);
      // spelt otherwise, or the words in another order (a letter missed, swapped or wrong, «هعدي» for «هاعدي», «ص» for «س»):
      // the slides with words near the ones typed (the user, 8 Dec: «يا ابانا حمدن ليك حبتا في» found nothing)
      const have = new Set(list.map(s => s.id));
      const close = f.length >= 3 ? songSearch(q, 40).filter(x => !have.has(x.song.id)) : [];
      sum.textContent = (list.length ? `${byName.length} with «${q}» in the name` + (byWords.length ? `, ${byWords.length}${byWords.length >= 150 ? '+' : ''} in the words` : '')
        : `No song has «${q}» just as typed`) + (close.length ? `${list.length ? ';' : ':'} ${close.length} close to it${list.length ? ' below' : ''}` : list.length ? '' : ' in its name or words.');
      // (each row: the slide with the words, else its first lines)
      list = list.map(s => ({ song: s, src: seen.has(s.id) ? -1 : exactSlide(s, f) })).concat(close);
    }
    for (const x of list) {
      const s = x.song || x, src = x.song ? x.src : -1, b = document.createElement('button');
      b.type = 'button';
      b.className = 'ly-row' + (lySel && lySel.id === s.id ? ' on' : '');
      b.innerHTML = '<b dir="rtl" lang="ar"></b><small dir="rtl" lang="ar"></small>';
      b.querySelector('b').textContent = s.title;
      b.querySelector('small').textContent = ((src >= 0 && slideBySrc(s, src)) || (s.verses[0] && s.verses[0][1][0]) || []).slice(0, 2).map(noRep).join(' · ');
      b.onclick = () => chooseSong(s, src);
      box.appendChild(b);
    }
  }
  // The song search, forgiving spelling and word order (8 Dec 2026, the user: «more lenient searching», «ص» for «س»,
  // «ك» for «ق», «ز» for «ذ», «ط» for «ت», words in another order; and a search for words of a slide should show that
  // slide, not the song's first lines): every slide's words (lyIndex) and every song's name (lyTitles), through the
  // index's forgiving search (VE: FuzzyQuoteIndex.search). A song's best place: its name, or the slide with the most of
  // the words, in the order typed; the words just as typed in a slide count most.
  // -> [{ song, src: the slide's place in the database (-1: by its name) }] best first
  function songSearch(q, limit) {
    if (!lyrics || !lyIndex || !lyIndex.ready) return [];
    const f = VE.normalize(q), by = new Map();
    const put = (si, src, score) => { const o = by.get(si); if (!o || score > o.score) by.set(si, { si, src, score }); };
    const score = r => (r.matched / r.of) * 10 + r.order + r.sim;
    if (lyTitles && lyTitles.ready) for (const r of lyTitles.search(q, { limit: 60 })) put(r.id[0], -1, score(r) + 0.5);
    for (const r of lyIndex.search(q, { limit: 300 })) {
      const s = lyrics.songs[r.id[0]], sl = slideBySrc(s, r.id[1]);
      put(r.id[0], r.id[1], score(r) + (f.length >= 4 && sl && VE.normalize(sl.map(noRep).join(' ')).includes(f) ? 3 : 0));
    }
    return [...by.values()].sort((a, b) => b.score - a.score).slice(0, limit || 10).map(x => ({ song: lyrics.songs[x.si], src: x.src }));
  }
  // where a slide is in its song, in words
  const slideName = (sl, i, n) => (sl && sl.chorus ? `The chorus, slide ${i + 1} of ${n}` : `Slide ${i + 1} of ${n}`);
  // a song's slide by its place in the database (its lines), or null
  function slideBySrc(s, src) {
    let k = 0;
    for (const v of s.verses) for (const sl of v[1]) if (k++ === src) return sl;
    return null;
  }
  // the first slide whose words hold f (normalized) just as typed: its place, or -1
  function exactSlide(s, f) {
    let k = 0;
    for (const v of s.verses) for (const sl of v[1]) { if (VE.normalize(sl.map(noRep).join(' ')).includes(f)) return k; k++; }
    return -1;
  }
  // found: the slide a search found the words in (its place in the database): marked in the list, and scrolled to
  function chooseSong(s, found) {
    lySel = Object.assign({}, s, { slides: songSlides(s), found: found != null && found >= 0 ? found : null });
    const verses = s.verses.filter(v => v[0] !== 1 && v[0] !== 2 && v[0] !== 4).length, chorus = s.verses.some(v => v[0] === 1);
    $('#lyTitle').textContent = s.title;
    $('#lyMeta').textContent = [s.author, `${verses} ${verses === 1 ? 'verse' : 'verses'}${chorus ? ' and a chorus' : ''}`, `${lySel.slides.length} slides`].filter(Boolean).join(' · ');
    $('#lyYoutube').disabled = $('#lyStart').disabled = false;
    document.querySelectorAll('#lyResults .ly-row').forEach(b => b.classList.toggle('on', b.querySelector('b').textContent === s.title));
    renderSongSlides(true);
    const at = lySel.found != null ? lySel.slides.findIndex(sl => sl.src === lySel.found) : -1, el = at >= 0 && $('#lySlides').children[at];
    if (el) el.scrollIntoView({ block: 'center' });
  }
  function renderSongSlides(top) {
    const box = $('#lySlides');
    if (!lySel) return;
    box.innerHTML = '';
    const up = lyOnScreen && lyOnScreen.id === lySel.id ? lyOnScreen.slide : -1;
    lySel.slides.forEach((sl, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'ly-slide' + (sl.chorus ? ' chorus' : '') + (i === up ? ' on' : '') + (lySel.found != null && sl.src === lySel.found ? ' found' : '');
      b.innerHTML = '<span class="ln" dir="rtl" lang="ar"></span><span class="tag"><b></b><span></span></span>';
      const ln = b.querySelector('.ln');
      for (const l of sl.lines) {
        const m = / ×(\d+)$/.exec(l), d = document.createElement('span');
        d.textContent = m ? l.slice(0, m.index) : l;
        if (m) { const x = document.createElement('span'); x.className = 'rep'; x.textContent = '×' + m[1]; d.appendChild(x); }
        ln.appendChild(d);
      }
      b.querySelector('.tag b').textContent = sl.tag;
      b.querySelector('.tag b').hidden = !sl.tag;
      b.querySelector('.tag span').textContent = i + 1;
      if (i === up) b.insertAdjacentHTML('beforeend', '<span class="on-chip">On screen</span>');
      b.onclick = () => showSlide(lySel, i);
      box.appendChild(b);
    });
    if (top) box.scrollTop = 0;
    else if (up >= 0 && box.children[up]) box.children[up].scrollIntoView({ block: 'nearest' });
  }
  function showSlide(song, i, why) {
    const slides = song.slides || songSlides(song), sl = slides[i];
    if (!sl) return;
    // (next: the slide after it, which the phone shows under its picture of the screen and translates ahead)
    api.post('/api/lyrics/show', { id: song.id, title: song.title, slide: i, total: slides.length, lines: sl.lines, next: slides[i + 1] ? slides[i + 1].lines : [],
      tag: sl.chorus ? 'القرار' : '', why: why || 'operator' })
      .catch(e => banner(esc(e.message), 'error', 'lyrics', 5000));
  }
  // where the song on the screen is, under its controls (and whether the slide being sung is followed)
  function lyWhereText() {
    if (!lyOnScreen) return;
    $('#lyWhere').textContent = `Slide ${lyOnScreen.slide + 1} of ${lyOnScreen.total}. ← → move between slides` +
      (settings.songFollow ? '; the slide being sung is followed when it is heard.' : '.');
  }
  function stepSlide(d, by) {
    const s = lyOnScreen && lyrics && lyrics.byId.get(lyOnScreen.id);
    if (!s) return false;
    // The arrows (or the phone's) pressed as Follow the song moved the slide the same way, the person at the computer and
    // the app moving on together (the user, 5 Dec): one move, not two. Pressed again, it moves.
    const a = autoStep;
    if (a && a.id === s.id && Date.now() - a.t < 2000 && a.from != null && a.to - a.from === d) {
      autoStep = null;
      if (lyOnScreen.slide === a.to) return true;
    }
    const slides = lySel && lySel.id === s.id ? lySel.slides : songSlides(s);
    const i = Math.max(0, Math.min(slides.length - 1, lyOnScreen.slide + d));
    if (i !== lyOnScreen.slide) showSlide(Object.assign({}, s, { slides }), i, by || 'arrows');
    return true;
  }
  // A song's words heard (VE.SongLines: the sentences of the last 20 seconds together, as a line is often sung or said in
  // pieces, with pauses between them): its card, with its words and its video. While its words are up, the screen follows
  // the slide being sung, when Automatic → Follow the song is on (off unless turned on, since 3.4.16: on 4 Dec it kept
  // going to the wrong slide, the user saw; the slides then move with ← → or a click). Since 3.4.17 the slide is the one
  // the line just sung is from, found among the slides of the song that is up (before, all songs' slides were looked at
  // with the 20 seconds before it: a line of the song up went to another song, and a verse still being sung to the chorus).
  // seg, found: the sentence's number and the verse cards made at its end (see handleFinal); quoted: its words were a verse
  // found or shown a moment ago, so no card came of them (1 Dec: John 3:16 read while it was on the screen made a song card)
  function lyricsHeard(text, seg, found, quoted) {
    if (!songLines || !lyrics) return;
    // The verse rules found a verse (or a set prayer) in the same sentence: the Bible was what was said, and a song made of
    // those words is not offered. (29 November: John 3:16 quoted also brought «لأنه هكذا أحب الله العالم» as a song, with its
    // YouTube video; John 1:1, a creed sung in a song.) Of 3,000 verses quoted, 134 made song cards and all of them
    // are stopped; of 3,000 song slides sung, about 7% are scripture enough to make a verse card, and wait for the next one.
    // (Its words are let go, with the sentences before them; while a song's words are up, they still move its slides.)
    const verse = !!((found && found.length) || quoted || (seg != null && verseSegs.includes(Math.floor(seg))));
    // A song's words up: a line of it first (VE.SongLines.follow: the line just sung, with that song's slides only). It is
    // that song still being sung, not another song: no card comes of it, and its words are not kept to find one.
    const up = lyOnScreen && lyrics.at.get(lyOnScreen.id);
    if (up != null) {
      // The sentence, finished, to the song clock as well: the slide being sung from its words lined up with every slide's
      // (misheard ones too), the newest words with the end of the sentence before (since 3.4.19: on 5 Dec, songs played
      // through a speaker, a line was seldom heard three words right in a row, a slide's words were; the slides now follow
      // a singer who goes back to a part sung before, then on to what has not been sung yet)
      const s = lyrics.songs[up];
      if (songClock.id === s.id) {
        const r = songClock.words(text, Date.now() / 1000);
        songClock.ended(text);
        if (r && clockOn()) clockShow(s, songSlides(s), r.to, r.why);
      }
      if (songLines.follow(text, Date.now(), up).length) {
        if (director) director.songHeard();              // (it is still being sung: verses stay cards meanwhile)
        return;
      }
    }
    const now = Date.now();
    let hit = songLines.heard(text, now, verse && !lyOnScreen);
    // The band playing and no song up: also a title sung, or a song heard a few words at a time over the last minute
    // (Google gets few words of a sung line right; 6 Dec, 22 YouTube songs: the card a median 8 s after the first words,
    // not 20 s). Not in talk: a sermon says a title, or a few words of a song, now and then. Last, the sentences of the
    // last 15 s together, looked for as the search boxes do (since 3.4.25; VE.SongLines.searched).
    if (!lyOnScreen && !verse && musicOn()) { const ev = songLines.evidence(text, now); hit = hit || songLines.title(text) || ev || songLines.searched(now); }
    const s = hit && lyrics.songs[hit.song];
    if (!s) return;
    if (lyOnScreen && lyOnScreen.id === s.id) {          // (heard over the sentences before: the song, not which slide)
      if (director) director.songHeard();
      return;
    }
    if (verse) return;
    if (songCardAgain(s, hit.slide, text) || Date.now() - (lyCarded.get(s.id) || 0) < 10 * 60 * 1000) return;
    lyCarded.set(s.id, Date.now());
    // a hymn announced a moment ago whose card has no song yet: this is it (its name went on in this sentence, or it is
    // being sung now)
    const p = hymnPending;
    if (p && !p.song && Date.now() - p.t < 20000 && p.el.isConnected) { songToHymnCard(p, s, hit.slide); return; }
    addSongCard(s, hit.slide, text, hit.searched ? 'the sentences heard together, as the search finds them' : undefined);
  }
  // Words still being sung, the band playing and no song up: the song's card as soon as a line of it is plain, before the
  // sentence ends (VE.SongLines.partial; 6 Dec, 20 YouTube songs: 5 s sooner through Google and Soniox alike, no wrong
  // card more). Only with music for the last 3 s: a sermon says songs' words too, and its finished sentences are enough.
  const musicOn = () => !!musicOnSince && Date.now() - musicOnSince >= 3000;
  function songCardEarly(text, seg) {
    if (!songLines || !lyrics || lyOnScreen || !musicOn()) return;
    if (seg != null && verseSegs.includes(Math.floor(seg))) return;      // (a verse was found in these words: the Bible)
    const hit = songLines.partial(text, Date.now());
    const s = hit && lyrics.songs[hit.song];
    if (!s || songCardAgain(s, hit.slide, text) || Date.now() - (lyCarded.get(s.id) || 0) < 10 * 60 * 1000) return;
    lyCarded.set(s.id, Date.now());
    const p = hymnPending;
    if (p && !p.song && Date.now() - p.t < 20000 && p.el.isConnected) { songToHymnCard(p, s, hit.slide); return; }
    addSongCard(s, hit.slide, text);
  }
  // a song's words as a choice on a card: the slide heard, small, the song's name, and PowerPoint (its words on the
  // screen, a slide at a time). PowerPoint starts at the first slide, also for a song found by a slide further on (the
  // user, 8 Dec 2026: «If a slide song was found by one of its verses, clicking powerpoint should still play the first
  // slide only»); the card says where the words heard are.
  function fillSongOpt(opt, s, src, shown) {
    const slides = songSlides(s), at = Math.max(0, slides.findIndex(sl => sl.src === src)), sl = slides[at] || { lines: [] };
    const mini = opt.querySelector('.so-mini');
    mini.innerHTML = '';
    for (const l of sl.lines) { const d = document.createElement('span'); d.textContent = noRep(l); mini.appendChild(d); }
    opt.querySelector('.so-name').textContent = s.title;
    opt.querySelector('.so-sub').textContent = at > 0 || sl.chorus ? `Heard in ${sl.chorus ? 'the chorus' : 'slide ' + (at + 1)} · ${slides.length} slides` : `From slide 1 · ${slides.length} slides`;
    opt.querySelector('.so-show').onclick = () => { showSlide(Object.assign({}, s, { slides }), 0, 'card'); if (shown) shown(); };
    return sl;
  }
  // A song heard again that has its card still: that card back at the top, with the slide and words heard now, on the
  // phone too (since 3.4.25: on 10 Dec a song with a card at 2:49 was sung again from 2:55 and found 13 times, and no card
  // came, one card a song in ten minutes; its card was under five newer ones). At most every 30 s; its card closed, a new
  // one after ten minutes as before. -> whether the song has its card
  function songCardAgain(s, src, heard) {
    const el = lyCardEl.get(s.id);
    if (!el || !el.isConnected) return false;
    if (cardsEl.firstElementChild === el || Date.now() - (el._again || 0) < 30000) return true;
    el._again = Date.now();
    el.querySelector('.time').textContent = timeStr();
    const opt = el.querySelector('.so-opt') || el.querySelector('.sc-song');
    const sl = opt ? fillSongOpt(opt, s, src, () => el.classList.add('shown')) : {};
    if (el._card) el._card.src = src;
    const h = el.querySelector('.so-heard');
    if (h) h.textContent = `Heard again: “${heard.length > 90 ? heard.slice(0, 90) + '…' : heard}”` + (sl.chorus ? ', the chorus' : '');
    el._peeked = false;                         // (its pop-up again, on another view)
    cardsEl.prepend(el);
    el.classList.remove('fresh'); void el.offsetWidth; el.classList.add('fresh');
    clearTimeout(el._fresh); el._fresh = setTimeout(() => el.classList.remove('fresh'), 6000);
    if (el._toPhone) el._toPhone(src, heard); else if (el._card) hymnToPhone(el._card);
    api.post('/api/card', { label: s.title, labelEn: 'Song: ' + s.title, source: 'lyrics', again: true }).catch(() => {});
    return true;
  }
  function addSongCard(s, src, heard, via) {
    cardsEl.querySelectorAll('.empty').forEach(x => x.remove());
    const el = $('#songCardTpl').content.firstElementChild.cloneNode(true);
    lyCardEl.set(s.id, el);
    el.querySelector('.time').textContent = timeStr();
    el.querySelector('.so-title').textContent = s.title;
    el.querySelector('.so-meta').textContent = [s.author, 'Song lyrics'].filter(Boolean).join(' · ');
    const sl = fillSongOpt(el.querySelector('.so-opt'), s, src, () => el.classList.add('shown'));
    el.querySelector('.so-heard').textContent = `Heard: “${heard.length > 90 ? heard.slice(0, 90) + '…' : heard}”` + (sl.chorus ? ', the chorus' : '');
    el.querySelector('.so-open').onclick = () => { selectView('lyrics'); chooseSong(s); };
    el.querySelector('.so-more').onclick = () => openHymnSearch(s.title + ' ' + KALIMA);
    el.querySelector('.x').onclick = () => el.remove();
    cardsEl.prepend(el);
    el.classList.add('fresh');
    el._fresh = setTimeout(() => el.classList.remove('fresh'), 6000);
    api.post('/api/card', { label: s.title, labelEn: 'Song: ' + s.title, source: 'lyrics', via }).catch(() => {});   // (the log: for checking afterwards)
    // (the phone's Found list: PowerPoint, and Video once found; sent again with the slide heard when its card comes back up)
    let video = null, at = src, said = heard;
    const toPhone = (a, h) => {
      if (a != null) { at = a; said = h; }
      api.post('/api/found/song', { key: 'l:' + s.id, heard: said, how: 'sung', lyric: { id: s.id, title: s.title, src: at },
        songs: video ? [{ id: video.id, title: video.title }] : [] }).catch(() => {});
    };
    el._toPhone = toPhone;
    toPhone();
    songVideo(s.title).then(v => {
      if (!v) { el.querySelector('.so-vt').textContent = 'No video with the words and music found'; return; }
      video = v;
      toPhone();
      el.querySelector('.so-thumb img').src = ytThumb(v.id);
      el.querySelector('.so-vt').textContent = v.title;
      const play = el.querySelector('.so-play');
      play.disabled = false;
      play.onclick = () => { playVideo(v); el.classList.add('shown'); };
    }).catch(() => { el.querySelector('.so-vt').textContent = 'YouTube could not be searched'; });
  }
  // A song's video: ours first (our playlists, then the video database, by its title: they have the words and music),
  // else YouTube's first with the words and music for its name and «كلمه ولحن»
  async function songVideo(title) {
    const w = VE.normalize(title).split(' ').filter(Boolean);
    const ours = (mineIndex && mineIndex.lookup(w, 3)[0]) || songIndex.lookup(w, 3)[0];
    if (ours) return ours.video;
    return (await lyricsVideos(title))[0] || null;
  }
  async function importLyrics(file) {
    const note = $('#lyImportNote');
    $('#lyImport').hidden = false;
    note.textContent = `Adding “${file.name}” (${Math.round(file.size / 1e6)} MB): this takes a few seconds…`;
    $('#lyImportBtn').disabled = true;
    try {
      const r = await fetch('/api/lyrics/import', { method: 'POST', headers: { 'X-File-Name': encodeURIComponent(file.name) }, body: file });
      const j = await r.json();
      if (!r.ok) throw new Error(j.error || 'it could not be added');
      note.textContent = '';
      banner(`Added the song database: ${j.count.toLocaleString()} songs.`, 'info', 'lyrics', 6000);
    } catch (e) { note.textContent = 'It could not be added: ' + e.message; }
    finally { $('#lyImportBtn').disabled = false; }
  }
  function wireLyrics() {
    $('#lyImportBtn').onclick = () => $('#lyFile').click();
    $('#lyReplace').onclick = () => $('#lyFile').click();
    $('#lyFile').onchange = () => { const f = $('#lyFile').files[0]; $('#lyFile').value = ''; if (f) importLyrics(f); };
    let t = null;
    $('#lySearch').oninput = () => { clearTimeout(t); t = setTimeout(renderLyrics, 180); };
    $('#lyStart').onclick = () => lySel && showSlide(lySel, 0);
    $('#lyYoutube').onclick = () => lySel && openHymnSearch(lySel.title + ' كلمه ولحن');
    $('#lyPrev').onclick = () => stepSlide(-1);
    $('#lyNext').onclick = () => stepSlide(1);
    // the song on the screen in Lyrics, every slide of it (the user, 5 Dec: a song started from its card, to see it all)
    $('#lyAll').onclick = () => {
      const s = lyOnScreen && lyrics && lyrics.byId.get(lyOnScreen.id);
      if (!s) return;
      selectView('lyrics');
      chooseSong(s);
      const b = $('#lySlides').children[lyOnScreen.slide];
      if (b) b.scrollIntoView({ block: 'center' });
    };
  }

  // ================================================================ search everything (the top bar): song lyrics, the Bible, our videos, YouTube
  // A reference goes straight to its verse. A song's name finds its words (Lyrics), its video in our lists (the playlists
  // and the video database) and YouTube's version of it, looked for as «… كلمه ولحن».
  const KALIMA = 'كلمه ولحن';
  let gsItems = [], gsPos = -1, gsSeq = 0, gsTimer = null, gsYtTimer = null;
  const gsQuery = () => $('#gsInput').value.trim();
  function closeSearch() { $('#gsDrop').hidden = true; }
  function gsSection(col, title, color, note) {
    const h = document.createElement('div');
    h.className = 'gs-sec';
    h.innerHTML = '<span class="gs-dot"></span><span class="gs-t"></span><div class="sp"></div><span class="gs-n"></span>';
    h.querySelector('.gs-dot').style.background = color;
    h.querySelector('.gs-t').textContent = title;
    h.querySelector('.gs-n').textContent = note || '';
    col.appendChild(h);
    return h;
  }
  // our playlists' videos whose titles have the words spelt a little otherwise, or in another order (8 Dec 2026)
  let mineIx = null, mineIxKey = '';
  function mineSearch(q) {
    const vids = [...videosById.values()], key = vids.length + ':' + (vids[0] ? vids[0].id : '');
    if (!vids.length) return [];
    if (mineIxKey !== key) { mineIx = new VE.FuzzyQuoteIndex(); mineIx.buildFrom(vids.map((v, i) => [i, 0, 0, v.title]), 1e9); mineIxKey = key; mineIx.vids = vids; }
    return mineIx.ready ? mineIx.search(q, { limit: 4 }).map(r => mineIx.vids[r.id[0]]) : [];
  }
  // a result: its line, and what Enter, a click or its button does
  function gsRow(col, o, label, act, before) {
    const row = document.createElement('div');
    row.className = 'gs-row';
    if (o.thumb) { const t = document.createElement('img'); t.className = 'gs-thumb'; t.alt = ''; t.loading = 'lazy'; t.src = o.thumb; row.appendChild(t); }
    const m = document.createElement('div');
    m.className = 'gs-main';
    const a = document.createElement('span');
    a.className = 'gs-a' + (o.verse ? ' verse' : '');
    a.dir = 'auto'; a.textContent = o.main;
    m.appendChild(a);
    if (o.sub) { const s = document.createElement('small'); s.className = 'gs-s' + (o.subAr ? ' ar' : ''); s.dir = 'auto'; s.textContent = o.sub; m.appendChild(s); }
    if (o.note) { const s = document.createElement('small'); s.className = 'gs-note'; s.textContent = o.note; m.appendChild(s); }
    row.appendChild(m);
    // (a second button: a song found by a slide's words goes up from its first slide, or from that slide)
    if (o.extra) {
      const x = document.createElement('button');
      x.type = 'button'; x.className = 'btn btn-small btn-ghost'; x.textContent = o.extra.label;
      x.onclick = e => { e.stopPropagation(); closeSearch(); $('#gsInput').blur(); o.extra.act(); };
      row.appendChild(x);
    }
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'btn btn-small' + (o.strong ? ' btn-strong' : ''); b.textContent = label;
    row.appendChild(b);
    const item = { row, act };
    const go = e => { e.stopPropagation(); closeSearch(); $('#gsInput').blur(); act(); };
    b.onclick = go; row.onclick = go;
    row.onmousemove = () => { const i = gsItems.indexOf(item); if (i !== gsPos) gsMark(i); };
    if (before) col.insertBefore(row, before); else col.appendChild(row);
    gsItems = [...document.querySelectorAll('#gsDrop .gs-row')].map(r => r === row ? item : gsItems.find(x => x.row === r)).filter(Boolean);
    return row;
  }
  function gsMark(i) {
    gsPos = i;
    gsItems.forEach((x, k) => x.row.classList.toggle('on', k === i));
    if (i >= 0 && gsItems[i]) gsItems[i].row.scrollIntoView({ block: 'nearest' });
  }
  function runSearch() {
    const q = gsQuery(), seq = ++gsSeq;
    clearTimeout(gsYtTimer);
    if (!q) { closeSearch(); return; }
    $('#gsDrop').hidden = false;
    const f = VE.normalize(q), left = $('#gsLeft'), right = $('#gsRight');
    left.innerHTML = ''; right.innerHTML = '';
    gsItems = []; gsPos = -1;
    const forEl = $('#gsFor');
    forEl.textContent = 'Results for ';
    const qb = document.createElement('b'); qb.dir = 'auto'; qb.textContent = `«${q}»`; forEl.appendChild(qb);
    const counts = [];
    // a reference: its verse, or its chapter in the Bible view
    const ref = bible ? VE.parseQuery(q, bible) : null;
    const isRef = !!(ref && bible.valid(ref.book, ref.chapter, ref.verse == null ? 1 : ref.verse));
    if (isRef) {
      gsSection(left, 'BIBLE', 'var(--gold)', 'Enter shows it');
      const en = VE.isEnglish(q);
      if (ref.verse != null) {
        const c = Object.assign({}, ref, { verseEnd: ref.verseEnd && bible.valid(ref.book, ref.chapter, ref.verseEnd) ? ref.verseEnd : null });
        gsRow(left, { main: VE.refLabel(c) + ' · ' + VE.refLabel(c, { lang: 'en' }), sub: plain(bible.verse(c.book, c.chapter, c.verse)), subAr: true, strong: true }, 'Show', () => {
          const card = Object.assign({}, c, { source: 'manual', lang: en ? 'en' : 'ar', time: Date.now(), label: VE.refLabel(c), labelEn: VE.refLabel(c, { lang: 'en' }) });
          addCard(card);
          show(card, 'search');
        });
      } else gsRow(left, { main: VE.refLabel(ref) + ' · ' + VE.refLabel(ref, { lang: 'en' }), sub: 'Open the chapter in the Bible view' }, 'Open', () => { pickerGo(ref.book, ref.chapter); selectView('bible'); });
      counts.push(ref.verse != null ? 'a verse' : 'a chapter');
    }
    // song lyrics: by name first, then by words (just as typed, then spelt otherwise or in another order). A song found by
    // the words of one of its slides shows that slide (the user, 8 Dec: «make it show what it found in that slide, instead
    // of just the name of the song and the first verse in it»). It goes up from its first slide (as PowerPoint does on a
    // card); This slide puts up the one with the words.
    if (lyrics && f.length >= 2) {
      const list = lyrics.songs.filter(s => s.key.includes(f)).slice(0, 5).map(s => ({ song: s, src: -1 }));
      const seen = new Set(list.map(x => x.song.id));
      if (list.length < 5 && f.length >= 3) {
        for (const s of lyrics.songs) { if (list.length >= 5) break; if (!seen.has(s.id) && lyText(s).includes(f)) { list.push({ song: s, src: exactSlide(s, f) }); seen.add(s.id); } }
        for (const x of list.length < 5 ? songSearch(q, 10) : []) { if (list.length >= 5) break; if (!seen.has(x.song.id)) { list.push(x); seen.add(x.song.id); } }
      }
      if (list.length) {
        gsSection(left, 'SONG LYRICS', '#5fb3a1', 'Enter shows the words');
        for (const { song: s, src } of list) {
          const slides = songSlides(s), at = src >= 0 ? Math.max(0, slides.findIndex(sl => sl.src === src)) : 0;
          const lines = ((src >= 0 && slideBySrc(s, src)) || (s.verses[0] && s.verses[0][1][0]) || []).slice(0, 2).map(noRep).join(' · ');
          // (opened from here, no slide is marked as found: the user, 9 Dec 2026, «I don't want this»)
          const open = i => { selectView('lyrics'); chooseSong(s); showSlide(lySel, i, 'search'); };
          gsRow(left, { main: s.title, sub: lines, subAr: true, strong: true, note: at > 0 ? slideName(slides[at], at, slides.length) : '',
            extra: at > 0 ? { label: 'This slide', act: () => open(at) } : null }, 'Show the words', () => open(0));
        }
        counts.push(list.length + (list.length === 1 ? ' song' : ' songs'));
      }
    }
    // verses with the words (when it is not a reference)
    if (!isRef && bible && f.length >= 3) {
      const vs = findByWords(q).slice(0, 3);
      if (vs.length) {
        gsSection(left, 'BIBLE', 'var(--gold)');
        for (const r of vs) {
          const txt = r.lang === 'en' && bibleEn ? bibleEn.verse(r.book, r.chapter, r.verse) : plain(bible.verse(r.book, r.chapter, r.verse));
          gsRow(left, { main: txt, verse: true, sub: VE.refLabel(r) + ' · ' + VE.refLabel(r, { lang: 'en' }) + (r.fuzzy ? ' ≈' : '') }, 'Show', () => {
            const c = Object.assign({}, r, { verseEnd: null, source: 'manual', time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
            addCard(c);
            show(c, 'search');
          });
        }
        counts.push(vs.length + (vs.length === 1 ? ' verse' : ' verses'));
      }
    }
    if (!left.children.length) left.innerHTML = '<p class="gs-empty">No song or verse has that.</p>';
    // our videos: the playlists, then the video database (thousands of titles saved from YouTube)
    const mine = f.length >= 2 ? [...videosById.values()].filter(v => VE.normalize(v.title).includes(f)) : [];
    const ids = new Set(mine.map(v => v.id));
    if (mine.length < 4 && f.length >= 3) for (const v of mineSearch(q)) if (!ids.has(v.id)) { mine.push(v); ids.add(v.id); }   // (spelt otherwise)
    const more = f.length >= 2 && songIndex ? songIndex.search(q, 8).filter(v => !ids.has(v.id) && ids.add(v.id)) : [];
    const ours = mine.concat(more).slice(0, 4);
    if (ours.length) {
      gsSection(right, 'OUR VIDEOS', 'var(--coral)', `our playlists${songIndex.size ? ' and ' + songIndex.size.toLocaleString() + ' saved titles' : ''}`);
      for (const v of ours) gsRow(right, { main: v.title, sub: videosById.has(v.id) ? (v.playlist || 'Our playlists') : 'Video database', thumb: ytThumb(v.id), strong: true }, 'Play', () => playVideo(v));
      counts.push(ours.length + ' of our videos');
    }
    // YouTube, a moment after the typing stops: a song's name with «كلمه ولحن» added
    if (!isRef) {
      const yq = VE.normalize(q).includes(VE.normalize(KALIMA)) ? q : q + ' ' + KALIMA;
      const sec = gsSection(right, 'YOUTUBE', 'var(--red)', '');
      const n = sec.querySelector('.gs-n');
      n.textContent = `searched as «${yq}»`;
      const wait = document.createElement('p'); wait.className = 'gs-empty'; wait.textContent = 'Looking on YouTube…'; right.appendChild(wait);
      counts.push('YouTube');
      gsYtTimer = setTimeout(async () => {
        try {
          const r = await api.get('/api/youtube/search?q=' + encodeURIComponent(yq));
          if (seq !== gsSeq) return;
          wait.remove();
          // (the videos with the words and music only: a singer's own recordings are in the Videos view, asked for)
          const vids = (r.videos || []).filter(v => !ids.has(v.id) && isLyricsVideo(v)).slice(0, 4);
          if (r.corrected) n.textContent = `searched as «${r.corrected}» (YouTube had nothing for «${yq}»)`;
          if (!vids.length) { wait.textContent = 'No video with the words and music on YouTube.'; right.appendChild(wait); }
          for (const v of vids) gsRow(right, { main: v.title, sub: [v.channel, v.duration].filter(Boolean).join(' · '), thumb: ytThumb(v.id), strong: true }, 'Play', () => playVideo(v));
          gsRow(right, { main: 'More on YouTube', sub: `All the results for «${yq}», in the Videos view` }, 'Open', () => openHymnSearch(yq));
        } catch (e) { if (seq === gsSeq) wait.textContent = 'YouTube could not be searched: ' + e.message; }
      }, 450);
    }
    if (!right.children.length) right.innerHTML = '<p class="gs-empty">No video matches that.</p>';
    $('#gsCounts').textContent = counts.join(' · ');
    if (gsItems.length) gsMark(0);
  }
  function wireSearch() {
    const box = $('#gsInput');
    box.addEventListener('input', () => { clearTimeout(gsTimer); gsTimer = setTimeout(runSearch, 140); });
    box.addEventListener('focus', () => { if (gsQuery()) { $('#gsDrop').hidden = false; if (!gsItems.length) runSearch(); } });
    box.addEventListener('keydown', e => {
      if (e.key === 'ArrowDown') { e.preventDefault(); if (gsItems.length) gsMark(Math.min(gsItems.length - 1, gsPos + 1)); }
      else if (e.key === 'ArrowUp') { e.preventDefault(); if (gsItems.length) gsMark(Math.max(0, gsPos - 1)); }
      else if (e.key === 'Enter') {
        e.preventDefault();
        clearTimeout(gsTimer);
        if (!gsItems.length) runSearch();
        const it = gsItems[gsPos >= 0 ? gsPos : 0];
        if (it) it.row.click();
      } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeSearch(); box.blur(); }
    });
    document.addEventListener('click', e => { if (!e.target.closest('#gsWrap')) closeSearch(); });
    // Ctrl+K (or /, from anywhere but a box that takes text): to the search
    document.addEventListener('keydown', e => {
      if ((e.ctrlKey || e.metaKey) && (e.key === 'k' || e.key === 'K')) { e.preventDefault(); box.focus(); box.select(); }
    });
  }
  function wire() {
    $('#listenBtn').onclick = () => setListening(!listening);
    $('#inputSel').onchange = onInputChange;
    document.querySelectorAll('#langSeg button').forEach(b => {
      b.onclick = () => { settings.listenLang = b.dataset.lang; syncControls(); saveSettings({ listenLang: b.dataset.lang }).then(updateStatusLine); };
    });
    $('#fileInput').onchange = () => { const f = $('#fileInput').files[0]; $('#fileInput').value = ''; if (f) uploadFile(f); };
    $('#autoShow').onchange = e => { saveSettings({ autoShow: e.target.checked }); updateAutoCount(); };
    $('#autoShowQuotes').onchange = e => { saveSettings({ autoShowQuotes: e.target.checked }); updateAutoCount(); };
    $('#quoteToggle').onchange = e => { saveSettings({ catchQuotes: e.target.checked }); if (detector) detector.opts.quotes = e.target.checked; updateAutoCount(); };
    $('#readAlong').onchange = e => { saveSettings({ readAlong: e.target.checked }); updateAutoCount(); };
    $('#songFollow').onchange = e => { saveSettings({ songFollow: e.target.checked }); updateAutoCount(); lyWhereText(); $('#songEarlyRow').classList.toggle('off', !e.target.checked); };
    $('#songEarly').oninput = e => { $('#songEarlyVal').textContent = earlyText(e.target.value); };
    $('#songEarly').onchange = e => saveSettings({ songEarly: parseFloat(e.target.value) });
    $('#holdToggle').onchange = e => setHold(e.target.checked);
    $('#backBtn').onclick = goBack;
    wireDisplayMenu();

    $('#testPause').onclick = () => api.post('/api/speech/file', { action: $('#testPause').dataset.paused === '1' ? 'resume' : 'pause' }).catch(lost);
    $('#testStop').onclick = () => api.post('/api/speech/file', { action: 'stop' }).catch(lost);
    $('#testSeek').oninput = () => { seeking = true; };
    $('#testSeek').onchange = e => {
      const dur = +$('#testBar').dataset.dur || 0;
      if (dur) api.post('/api/speech/file', { action: 'seek', t: dur * e.target.value / 100 }).catch(lost);
      setTimeout(() => { seeking = false; }, 800);
    };

    document.querySelectorAll('.rail-item').forEach(t => { t.onclick = () => selectView(t.dataset.view); });
    // new cards while another view is open: counted on Live in the rail
    new MutationObserver(ms => {
      if (view === 'live') return;
      let n = 0;
      for (const m of ms) for (const x of m.addedNodes) if (x.nodeType === 1 && x.classList.contains('card')) n++;
      if (n) { liveNew += n; $('#liveBadge').textContent = String(liveNew); }
      for (const m of ms) for (const x of m.addedNodes) if (x.nodeType === 1 && x.classList.contains('card') && !x._peeked) peekCard(x);
    }).observe(cardsEl, { childList: true });
    document.querySelectorAll('#hymnScope button').forEach(b => { b.onclick = () => setHymnScope(b.dataset.scope); });
    $('#hymnListsBtn').onclick = () => {
      const box = $('#hymnLists');
      box.hidden = !box.hidden;
      $('#hymnListsBtn').setAttribute('aria-expanded', String(!box.hidden));
    };
    $('#playlistForm').onsubmit = async e => {
      e.preventDefault();
      const url = $('#playlistInput').value.trim();
      if (!url) return;
      const btn = $('#playlistAdd');
      btn.disabled = true; btn.textContent = 'Loading…';
      try {
        const r = await api.post('/api/videos/add', { url });
        $('#playlistInput').value = '';
        banner(`Added “${esc(r.playlist.title)}”: ${r.playlist.count} videos.` + (r.playlist.partial ? ' (YouTube only gave the newest 15.)' : ''), 'info', 'videos', 7000);
      } catch (err) { banner(esc(err.message), 'error', 'videos'); }
      finally { btn.disabled = false; btn.textContent = 'Add to our playlists'; }
    };
    // one box for all three: YouTube is searched when asked (Enter); our playlists and the video database as it is typed
    $('#ytForm').onsubmit = e => { e.preventDefault(); const q = $('#ytInput').value.trim(); if (hymnScope !== 'yt') renderVideoList(); else if (q) youtubeSearch(q); };
    $('#ytInput').addEventListener('input', () => { if (hymnScope !== 'yt') renderVideoList(); });
    // «ترنيمه» and «كلمه ولحن»: put in where the cursor is (the box keeps the cursor)
    {
      const box = $('#ytInput'), words = $('#ytWords');
      words.addEventListener('mousedown', e => { if (e.target.closest('button')) e.preventDefault(); });
      words.addEventListener('click', e => { const b = e.target.closest('button[data-w]'); if (b) { insertAtCursor(box, b.dataset.w); if (hymnScope !== 'yt') renderVideoList(); } });
    }
    $('#songsAdd').onclick = async () => {
      const url = $('#playlistInput').value.trim();
      if (!url) { banner('Paste the link of a YouTube playlist or channel first.', 'info', 'videos', 5000); return; }
      const btn = $('#songsAdd');
      btn.disabled = true; btn.textContent = 'Reading the list…';
      try {
        const r = await api.post('/api/songs/add', { url });
        $('#playlistInput').value = '';
        banner(`Added “${esc(r.source.title)}” to the video database: ${r.source.count} videos.`, 'info', 'videos', 7000);
      } catch (err) { banner(esc(err.message), 'error', 'videos'); }
      finally { btn.disabled = false; btn.textContent = 'Add to the video database'; }
    };
    $('#videoDetect').onchange = e => saveSettings({ videoDetect: e.target.checked });
    $('#videoAutoPlay').onchange = e => { saveSettings({ videoAutoPlay: e.target.checked }); updateAutoCount(); };

    // plan
    $('#planAdd').onclick = () => {
      const { items, bad } = parsePlanLines($('#planInput').value);
      if (items.length) addPlanItems(items);
      $('#planInput').value = bad.join('\n');
      if (bad.length) banner(`Couldn't understand: ${bad.map(esc).join(' · ')} — write a reference like “يوحنا ٣: ١٦” or “John 3:16”, or part of a video title.`, 'info', 'plan', 9000);
    };
    $('#planNext').onclick = () => runPlanItem(Math.min(plan.items.length - 1, planPos + 1));
    $('#planClear').onclick = () => { if (plan.items.length && confirm('Remove everything from the plan?')) { planPos = -1; savePlan([]); } };

    // history
    $('#historyDay').onchange = () => loadHistory($('#historyDay').value);
    $('#historyExport').onclick = () => { const d = $('#historyDay').value; if (d) location.href = '/api/history/export?d=' + encodeURIComponent(d); };
    $('#historyFolder').onclick = () => (desktop ? desktop.openFolder('history') : banner('The history is in the data\\history folder inside the Arabic Church Assistant folder.', 'info', 'hist', 6000));
    if (!desktop) $('#historyFolder').hidden = true;

    // message
    $('#msgShow').onclick = () => api.post('/api/message', { title: $('#msgTitle').value, text: $('#msgText').value }).catch(e => banner(esc(e.message), 'error', 'msg', 5000));

    $('#clearTranscript').onclick = () => { tEl.innerHTML = ''; interimEl = null; if (detector) detector.reset(); if (videoMatcher) videoMatcher.reset(); };
    $('#clearCards').onclick = () => { cards.length = 0; cardsEl.innerHTML = ''; $('#searchResults').hidden = true; api.post('/api/found/clear').catch(() => {}); };
    $('#prevBtn').onclick = () => step(-1);
    $('#nextBtn').onclick = () => step(1);
    $('#clearBtn').onclick = clearScreen;

    $('#simForm').onsubmit = e => { e.preventDefault(); const v = $('#simInput').value; $('#simInput').value = ''; handleFinal(v); };
    $('#searchForm').onsubmit = e => {
      e.preventDefault();
      if (!bible) return;
      const q = $('#searchInput').value.trim();
      if (!q) return;
      const r = VE.parseQuery(q, bible);
      if (!r) { renderSearchResults(findByWords(q), q); return; }
      $('#searchResults').hidden = true;
      if (r.verse != null && !bible.valid(r.book, r.chapter, r.verse)) { r.verse = null; r.verseEnd = null; }
      const c = Object.assign({}, r, { source: 'manual', lang: /[a-z]/i.test(q) && !/[؀-ۿ]/.test(q) ? 'en' : 'ar',
        time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
      addCard(c);
      if (c.verse != null) show(c, 'search');
      $('#searchInput').value = '';
    };

    document.addEventListener('click', e => { const b = e.target.closest('button'); if (b) b.blur(); });
    document.addEventListener('change', e => { if (e.target.matches('select')) e.target.blur(); });
    document.addEventListener('keydown', e => {
      if (e.target.matches('input, select, textarea') || e.ctrlKey || e.altKey || e.metaKey) {
        if (e.key === 'Escape' && e.target.matches('input, textarea')) e.target.blur();
        return;
      }
      const k = e.key;
      // the words of a song on the screen: the arrows go from slide to slide
      if (lyOnScreen) {
        const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[k];
        if (d) { stepSlide(d); e.preventDefault(); return; }
      }
      // a picture on the screen: the arrows move the zoomed part, + and − zoom, 0 shows all of it
      if (imgOnScreen) {
        const pan = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[k];
        if (pan && imgOnScreen.zoom > 1.001) { panShown(pan[0], pan[1]); e.preventDefault(); return; }
        if (k === '+' || k === '=') { zoomShown(1.25); e.preventDefault(); return; }
        if (k === '-' || k === '_') { zoomShown(0.8); e.preventDefault(); return; }
        if (k === '0') { changeShown({ zoom: 1, x: 0.5, y: 0.5 }); e.preventDefault(); return; }
      }
      if (k === 'Escape') clearScreen();
      else if (k === 'Backspace') goBack();
      else if (k === 'h' || k === 'H') setHold(!hold);
      else if (k === 'ArrowRight') step(1);
      else if (k === 'ArrowLeft') step(-1);
      else if (k === 'Enter') showNewest();
      else if (k === 'l' || k === 'L') setListening(!listening);
      else if (k === 'n' || k === 'N') $('#planNext').click();
      else if (k === 'b' || k === 'B') selectView('bible');
      else if (k === '/') { e.preventDefault(); $('#gsInput').focus(); $('#gsInput').select(); }
      else return;
      e.preventDefault();
    });

    const lb = () => {
      const p = new URLSearchParams();
      if ($('#lbLayout').value) p.set('layout', $('#lbLayout').value);
      if ($('#lbBg').value) p.set('bg', $('#lbBg').value);
      if ($('#lbEn').checked) p.set('en', '1');
      p.set('obs', '1');
      $('#lbUrl').value = location.origin + '/display?' + p.toString();
    };
    ['#lbLayout', '#lbBg', '#lbEn'].forEach(s => { $(s).onchange = lb; });
    $('#lbUrl').onclick = e => e.target.select();
    lb();

    const fit = () => { const w = $('.preview-wrap').clientWidth; $('#preview').style.transform = `scale(${w / 1920})`; fitNext(); };
    window.addEventListener('resize', fit); fit();
    $('#nextPreview').addEventListener('load', () => { toNext({ vfSettings: settings }); if (nextState) toNext({ vfScreen: nextState }); });
    $('#preview').addEventListener('load', () => {
      toPreview({ vfSettings: settings });
      toPreview({ vfMirror: mirrorOk });             // (the live video in the preview, on a PC that can)
      if (lastScreenState) toPreview({ vfScreen: lastScreenState });
    });
    wireVideoControls();
    wireImages();
    wireLyrics();
    wireSearch();
    wireMenus();
    // (typing while a book is open goes back to the books: a reference or another book is being looked for)
    $('#pickerFilter').oninput = () => { if (picker.book && $('#pickerFilter').value.trim()) { picker.book = null; picker.chapter = null; picker.anchor = null; } renderPicker(); };
    if (desktop) {
      desktop.onDisplayState(onDisplayState);
      desktop.displayState().then(onDisplayState).catch(() => {});
    }
  }

  function connectEvents() {
    const es = new EventSource('/api/events');
    es.addEventListener('settings', e => onServerSettings(JSON.parse(e.data)));
    es.addEventListener('screen', e => onScreenState(JSON.parse(e.data)));
    es.addEventListener('hold', e => onHold(JSON.parse(e.data).on));
    es.addEventListener('phrases', e => loadPhrases(JSON.parse(e.data)));
    es.addEventListener('videos', e => setLibrary(JSON.parse(e.data)));
    es.addEventListener('songs', () => loadSongs());
    loadSongs();
    es.addEventListener('images', e => setImages(JSON.parse(e.data).images));
    es.addEventListener('tunnel', () => { if (!$('#viewImages').hidden || $('#vlShow').closest('details').open) loadLinks(); if (!$('#viewImages').hidden) loadPhoneAdd(); });
    loadImages();
    es.addEventListener('lyrics', () => loadLyrics());
    loadLyrics();
    es.addEventListener('video-status', e => onVideoStatus(JSON.parse(e.data)));
    es.addEventListener('plan', e => { plan = JSON.parse(e.data) || { items: [] }; renderPlan(); });
    es.addEventListener('speech', e => onSpeech(JSON.parse(e.data)));
    es.addEventListener('devices', e => { devices = JSON.parse(e.data) || devices; refreshInputs(); });
    es.addEventListener('level', e => { level = JSON.parse(e.data); });
    es.addEventListener('music', e => {
      musicLevel = JSON.parse(e.data);
      musicOnSince = musicLevel && musicLevel.music >= 0.5 ? musicOnSince || Date.now() : 0;
      songClock.music(musicLevel, Date.now() / 1000);
    });
    es.addEventListener('file', e => onFile(JSON.parse(e.data)));
    es.addEventListener('speech-warn', e => banner(esc(JSON.parse(e.data).message), 'info', 'warn', 10000));
    // (listening stopped when the PC went to sleep: said until it is turned on again)
    es.addEventListener('model', e => renderDl(JSON.parse(e.data)));
    es.addEventListener('notice', e => {                // (a notice may carry a button: open a page, or ask the server for something)
      const n = JSON.parse(e.data), a = n.action;
      if (n.clear) return clearBanner(n.key);
      banner(esc(n.message) + (a ? ` <button class="btn btn-small" id="noticeAct">${esc(a.label)}</button>` : ''), 'info', n.key, n.ms);
      if (a) $('#noticeAct').onclick = async ev => {
        if (a.open) return desktop ? desktop.openExternal(a.open) : window.open(a.open, '_blank', 'noopener');
        if (!/^\/api\//.test(a.post || '')) return;
        ev.currentTarget.disabled = true;
        const r = await fetch(a.post, { method: 'POST' }).catch(() => null);
        if (!r || !r.ok) banner(esc(((r && await r.json().catch(() => null)) || {}).error || 'That did not work.'), 'info', n.key);
      };
    });
    es.addEventListener('transcript', e => {
      const d = JSON.parse(e.data);
      if (d.final) { if (d.ms != null) lastLatency = d.ms; handleFinal(d.text, d.lang, !!d.late, d.seg); updateStatusLine(); } else handleInterim(d.text, d.seg);
    });
    es.addEventListener('voice-command', e => runVoiceCommand(JSON.parse(e.data)));
    es.addEventListener('remote', e => {
      const d = JSON.parse(e.data), a = d.action;
      if (a === 'next' || a === 'prev') { if (lyOnScreen) stepSlide(a === 'next' ? 1 : -1, 'phone'); else step(a === 'next' ? 1 : -1, 'phone'); }   // (a song up: its slides)
      else if (a === 'show-latest') showNewest('phone');
      else if (a === 'plan-next') $('#planNext').click();
      else if (a === 'show-song' && lyrics && lyrics.byId.has(d.id)) {                    // PowerPoint on a song in the phone's Found list
        const s = lyrics.byId.get(d.id), slides = songSlides(s);
        showSlide(Object.assign({}, s, { slides }), 0, 'phone');           // (from its first slide, as on the console's cards)
      }
      else if (a === 'slide' && lyOnScreen && lyrics && lyrics.byId.has(lyOnScreen.id)) {   // a slide tapped in the phone's strip under the song
        const s = lyrics.byId.get(lyOnScreen.id), slides = lySel && lySel.id === s.id ? lySel.slides : songSlides(s);
        if (slides[d.index]) showSlide(Object.assign({}, s, { slides }), d.index, 'phone');
      }
      else if (a === 'plan-go') runPlanItem(d.index);                                       // tapped in the phone's plan list
      else if (a === 'show-ref' && bible && bible.valid(d.book, d.chapter, d.verse)) {   // picked in the phone's Bible tab
        const r = { book: d.book, chapter: d.chapter, verse: d.verse, verseEnd: d.verseEnd && bible.valid(d.book, d.chapter, d.verseEnd) ? d.verseEnd : null };
        const c = Object.assign({}, r, { source: 'manual', lang: 'ar', time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
        addCard(c);
        show(c, 'phone');
      }
    });
    es.onopen = () => clearBanner('conn');
    es.onerror = () => lost();
  }

  // ================================================================ spoken commands from the phone remote
  // "next verse" -> the next one; «يوحنا ٣ ١٦» -> show it; a hymn from the playlists -> play it; a hymn from the song
  // database -> the phone lists the matches to choose from (it is not played by itself); words of a verse -> show it.
  function runVoiceCommand(cmd) {
    const text = (cmd.text || '').trim();
    let message = `Didn't understand “${text}”.`, songs = null, verse = null;
    banner('📱 Remote: “' + esc(text) + '”', 'info', 'voice', 6000);
    try {
      let done = false;
      const nav = VE.detectNavDetail(text);
      if (nav && current) {
        step(nav.dir === 'next' ? 1 : -1, 'phone');
        message = (nav.dir === 'next' ? 'Next: ' : 'Back one: ') + VE.refLabel(current, { lang: 'en' });
        done = true;
      }
      const r = !done && bible && VE.parseQuery(text, bible);
      if (r) {
        if (r.verse != null && !bible.valid(r.book, r.chapter, r.verse)) { r.verse = null; r.verseEnd = null; }
        const c = Object.assign({}, r, { source: 'manual', lang: VE.isEnglish(text) ? 'en' : 'ar', time: Date.now(), label: VE.refLabel(r), labelEn: VE.refLabel(r, { lang: 'en' }) });
        addCard(c);
        if (c.verse != null) { show(c, 'phone'); message = 'On screen: ' + c.labelEn; }
        else { pickerGo(c.book, c.chapter); selectTab('bible'); message = 'Opened ' + c.labelEn + ' in the Bible tab (say the verse too to show it).'; }
        done = true;
      }
      if (!done && videoMatcher) {
        const words = VE.normalize('ترنيمة ' + text).split(' ').filter(Boolean);
        const m = videoMatcher.match(words, 0)[0];
        if (m) { playVideo(m.video); addVideoCard(m); message = 'Playing: ' + m.video.title; done = true; }
      }
      // the words of a verse, and the video database (the titles of a thousand hymns)
      const q = !done && fuzzyIdx ? (detector && detector.quoteIndex && detector.quoteIndex.query(VE.qtokens(text)) || fuzzyIdx.query(VE.qtokens(text))) : null;
      const found = !done && songIndex ? findSongs(text) : [];
      if (found.length) {
        // a hymn by its title: the phone lists the matches and one is chosen there (as on a card here)
        const hit = songLines && lyrics ? songLines.named(VE.normalize(text).split(' ').filter(Boolean), true) : null;
        addSongsCard({ kind: 'cue', heard: text, matches: found, close: false, named: true, repeat: false },
          hit && lyrics.songs[hit.song] ? { song: lyrics.songs[hit.song], slide: hit.slide } : null, 'phone');
        songs = found.map(m => ({ id: m.video.id, title: m.video.title }));
        api.post('/api/hymn', { heard: text, how: 'phone', found: found.length, title: found[0].video.title, songs }).catch(() => {});
        message = found.length === 1 ? 'Found in the video database: press ▶ to play it.' : `Found ${found.length} in the video database: press ▶ on the one you want.`;
        if (q) verse = { book: q.book, chapter: q.chapter, verse: q.verse, label: VE.refLabel(q), labelEn: VE.refLabel(q, { lang: 'en' }) };   // (the words are a verse too)
        done = true;
      } else if (q) {
        const c = Object.assign({}, q, { verseEnd: null, source: 'quote', lang: 'ar', time: Date.now(), label: VE.refLabel(q), labelEn: VE.refLabel(q, { lang: 'en' }) });
        addCard(c); show(c, 'phone'); message = 'On screen: ' + c.labelEn; done = true;
      }
    } catch (e) { message = 'Problem: ' + e.message; }
    api.post('/api/remote/voice-result', { id: cmd.id, message, songs, verse }).catch(() => {});
  }
  // A hymn asked for by its title (from the phone): the video database's titles that begin with the words, or sound like
  // them, best first; failing that, the titles that hold all the words.
  function findSongs(text) {
    const words = VE.normalize(text).split(' ').filter(Boolean);
    if (words.length < 2) return [];
    const ids = new Set();
    let found = songIndex.lookup(words, 8);
    if (!found.length) found = songIndex.lookup(words, 6, true);
    found = found.concat(songIndex.near(words, 6)).filter(m => !ids.has(m.video.id) && ids.add(m.video.id)).sort((a, b) => b.score - a.score);
    if (!found.length) found = songIndex.search(text, 6).map(video => ({ video, score: 0 }));
    return found.slice(0, 6);
  }

  // the tutorial again, from Settings (7 Dec 2026): with a ✕ and no waits; its Soniox steps' Write to the developer opens
  // Settings at the form
  // ---- the speech model downloading: the church model by itself where this PC runs it (since 3.4.25; 3.4.26: the church model), or a model
  // chosen in Settings. Its progress in a card at the bottom right (the user, 10 Dec 2026: «Show a progress bar in the
  // bottom right for this, not just in the settings»): the speech engine's parts first (no sizes known), then the model's
  // megabytes. ✕ hides it (the download goes on, and Settings shows it); its next state brings it back.
  const dl = { m: null, hidden: false, was: '', doneAt: 0 };
  function renderDl(m) {
    const box = $('#modelDl');
    if (!box || !m) return;
    if (m.state !== dl.was) {
      if (m.state === 'done' && dl.was === 'running') { dl.doneAt = Date.now(); setTimeout(() => renderDl(dl.m), 20500); }
      dl.hidden = false; dl.was = m.state;
    }
    dl.m = m;
    const st = m.state, q = s => box.querySelector(s);
    const show = !dl.hidden && (st === 'running' || (st === 'done' && Date.now() - dl.doneAt < 20000) || ((st === 'failed' || st === 'needs-token') && m.auto));
    box.hidden = !show;
    $('#peeks').style.bottom = show ? box.offsetHeight + 28 + 'px' : '';
    if (!show) return;
    box.classList.toggle('done', st === 'done');
    box.classList.toggle('bad', st === 'failed' || st === 'needs-token');
    const running = st === 'running', mb = running ? m.modelMB || 0 : 0;
    q('.md-title').textContent = st === 'done' ? 'The speech model is ready' : st === 'failed' ? 'The speech model did not download'
      : st === 'needs-token' ? 'The speech model needs a sign-in' : m.auto ? 'This PC can listen by itself' : 'Downloading the speech model';
    q('.md-sub').textContent = st === 'done' ? `${m.label} ${listening ? 'takes over when listening stops.' : 'listens from now on.'}`
      : st === 'failed' ? `${m.error || 'The download stopped.'} Google keeps listening.`
        : st === 'needs-token' ? 'Hugging Face asks for a sign-in first: Settings → Speech recognition.'
          : `${m.label}: free, and no internet needed while listening. Google listens until it is ready.`;
    const bar = q('.md-bar');
    bar.hidden = !running && st !== 'done';
    bar.classList.toggle('busy', running && !mb);
    bar.querySelector('i').style.width = st === 'done' ? '100%' : mb ? Math.min(99, Math.round(mb / (m.expectMB || 1) * 100)) + '%' : '';
    q('.md-line').hidden = !running;
    q('.md-step').textContent = mb ? 'Downloading the model' : 'Getting the speech engine ready';
    q('.md-mb').textContent = mb ? `${mb.toLocaleString('en')} of ${(m.expectMB || 0).toLocaleString('en')} MB` : '';
    q('.md-retry').hidden = st !== 'failed';
    q('.md-google').hidden = !(m.auto && m.provider === 'auto' && st !== 'done');
    $('#peeks').style.bottom = box.offsetHeight + 28 + 'px';
  }
  function wireDl() {
    const box = $('#modelDl');
    if (!box) return;
    box.querySelector('.md-x').onclick = () => { dl.hidden = true; renderDl(dl.m); };
    box.querySelector('.md-set').onclick = () => window.open('/settings#engine', 'vf-settings');
    box.querySelector('.md-retry').onclick = () => api.post('/api/model/install').then(renderDl).catch(e => banner(esc(e.message), 'error', 'model', 8000));
    // (Automatic back to Google: the download stops, and nothing is downloaded by itself again)
    box.querySelector('.md-google').onclick = async () => {
      await api.post('/api/model/cancel').catch(() => {});
      await saveSettings({ speechProvider: 'google' });
    };
  }
  function writeToDev() { window.open('/settings#feedback', 'vf-settings'); }
  function replayWelcome() {
    if (window.ACAWelcome && !window.ACAWelcome.open) window.ACAWelcome.show({ replay: true, save: saveSettings, write: writeToDev, speech: () => dl.m });
  }

  // ================================================================ start
  (async function boot() {
    wire();
    wireDl();
    api.get('/api/model').then(renderDl).catch(() => {});
    if (desktop && desktop.onAskQuit) desktop.onAskQuit(askQuit);       // (the console's own "Quit?")
    try { settings = Object.assign({}, settings, await api.get('/api/settings')); } catch { /* the event stream brings them */ }
    // the first start: the welcome (language, what the app does, where to ask for help), until it is read to the end
    // (speech: what the speech model is doing, for the line about Nano: this PC can listen by itself, and it is downloading)
    if (settings.welcomeSeen === false && window.ACAWelcome) window.ACAWelcome.show({ save: saveSettings, write: writeToDev, speech: () => dl.m });
    // Settings → Show the tutorial again (7 Dec 2026): Settings closes and it plays here, over the app. The desktop app
    // asks through its preload; a browser's Settings tab through a message to this tab, or by opening /#tutorial
    else if (location.hash === '#tutorial') { history.replaceState(null, '', location.pathname + location.search); replayWelcome(); }
    if (desktop && desktop.onTutorial) desktop.onTutorial(replayWelcome);
    window.addEventListener('message', e => { if (e.origin === location.origin && e.data && e.data.vfTutorial) replayWelcome(); });
    syncControls();
    setHymnScope('yt');
    connectEvents();
    refreshInputs();
    requestAnimationFrame(meterLoop);
    try {
      const st = await api.get('/api/status');
      if (st.addresses && st.addresses.length) $('#lanNote').textContent = 'From another PC on this network: ' + st.addresses[0] + '/display';
    } catch { /* not important */ }
    try {
      await loadBibles();
      $('#listenBtn').disabled = false;
      updateStatusLine();
      renderPlan();
    } catch (e) {
      banner(esc(e.message), 'error', 'bible');
      setStatus('Bible not loaded');
    }
  })();
})();
