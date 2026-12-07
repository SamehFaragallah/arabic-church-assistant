/* The welcome at the first start (6 Dec 2026): the app's language, what it does, and where to ask for help. It cannot
   be closed or skipped: there is no ×, Esc and clicks outside do nothing, and each page of explanation keeps its button
   off for 5 seconds. It comes back at the next start until it was read to the end (settings.welcomeSeen). */
(function () {
  const AR_DIGITS = '٠١٢٣٤٥٦٧٨٩';
  const ICON = {
    book: '<path d="M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2z"/><path d="M22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z"/>',
    music: '<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
    quote: '<path d="M10 11H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2-1 3.5-3 4"/><path d="M19 11h-4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v6c0 2-1 3.5-3 4"/>',
    monitor: '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>',
    sliders: '<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>',
    mic: '<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4"/>',
    phone: '<rect x="6.5" y="2" width="11" height="20" rx="2"/><path d="M11 18h2"/>',
    translate: '<path d="M4 5h9M8.5 3v2M6 5c.6 3.4 2.6 6 5.5 7.5M11 5c-.8 3.8-3.2 6.7-6.5 8M13 21l4-9 4 9M14.5 18h5"/>',
  };
  const svg = (k, cls) => `<svg class="${cls || 'wc-ic'}" viewBox="0 0 24 24" aria-hidden="true">${ICON[k]}</svg>`;
  // a QR code's look (not a real code), for the picture of Settings
  const QR_PIC = '<svg class="wc-qr" viewBox="0 0 21 21" aria-hidden="true"><path fill="#111" d="M0 0h7v7H0zM14 0h7v7h-7zM0 14h7v7H0zM9 1h2v2H9zM8 8h2v2H8zM12 9h3v2h-3zM9 12h2v3H9zM15 15h2v2h-2zM18 13h2v4h-2zM13 18h3v2h-3zM10 17h2v2h-2z"/>' +
    '<path fill="#fff" d="M1 1h5v5H1zM15 1h5v5h-5zM1 15h5v5H1z"/><path fill="#111" d="M2 2h3v3H2zM16 2h3v3h-3zM2 16h3v3H2z"/></svg>';
  const GENESIS = 'فِي ٱلْبَدْءِ خَلَقَ ٱللهُ ٱلسَّمَاوَاتِ وَٱلْأَرْضَ';
  const TEXT = {
    en: {
      whatTitle: 'What the app does',
      whatSub: 'It listens to the service and puts the right thing on the screen.',
      items: [
        { icon: 'book', text: 'Shows a Bible verse by itself when someone quotes it, with or without the reference.', ex: [['John 3:16', 'ltr'], [GENESIS, 'naskh']] },
        { icon: 'music', text: 'Say “Tarneemet” (<span lang="ar">ترنيمة</span>) and a song’s name, and it finds the song.', ex: [['ترنيمة ياللي مت بدالي', 'ar']] },
        { icon: 'quote', text: 'Say a line from a song, and it finds that song too.', ex: [['يا إلهي أنا قلبي يُسجد لِيك', 'ar']] },
      ],
      like: 'Like', read: 'Take a moment to read this.', next: 'Continue',
      remoteTitle: 'Phone remote',
      remoteSub: 'Run the screen from your phone, and let people follow along in English.',
      cards: [
        { icon: 'phone', title: 'Remote', tag: 'with a PIN', text: 'For whoever runs the screen: verses, songs, the next slide, videos and messages.' },
        { icon: 'translate', title: 'Viewer', tag: 'no PIN', text: 'For anyone in church: what is on the screen and what is said, in English. It changes nothing.' },
      ],
      howRemote: 'Settings → Phone remote: turn on From any network, then scan the code.',
      howViewer: 'Settings → Viewer: people scan its code.',
      pin: 'PIN', anyNet: 'From any network', viewer: 'Viewer', noPin: 'No PIN',
      howNote: 'On the church Wi-Fi, the remote also opens with the address and PIN shown there.',
      helpTitle: 'Help and ideas',
      helpSub: 'Something not working, or an idea? Tell the developer from Settings.',
      one: 'Open Settings, top right', two: 'Click Write to the developer', projector: 'Projector',
      section: 'Ideas and problems', sectionNote: 'Something not working, or an idea that would help?', write: 'Write to the developer',
      caption: 'Settings opens in its own window. Listening carries on.',
      soniox: 'Soniox hears much better than Google’s speech recognition, but costs 12 cents an hour. Need help setting it up? Write to the developer the same way.',
      start: 'Start',
    },
    ar: {
      whatTitle: 'ماذا يفعل البرنامج',
      whatSub: 'يسمع الخدمة ويعرض الشيء المناسب على الشاشة.',
      items: [
        { icon: 'book', text: 'يعرض الآية وحده عندما يقرأها أحد، بالشاهد أو بدونه.', ex: [['يوحنا ٣: ١٦', 'ar'], [GENESIS, 'naskh']] },
        { icon: 'music', text: 'قل «ترنيمة» واسم الترنيمة، فيجدها.', ex: [['ترنيمة ياللي مت بدالي', 'ar']] },
        { icon: 'quote', text: 'قل سطراً من ترنيمة، فيجدها أيضاً.', ex: [['يا إلهي أنا قلبي يُسجد لِيك', 'ar']] },
      ],
      like: 'مثل', read: 'خذ لحظة لقراءة هذا.', next: 'التالي',
      remoteTitle: 'ريموت الموبايل',
      remoteSub: 'تحكّم في الشاشة من موبايلك، ودع الناس يتابعون بالإنجليزية.',
      cards: [
        { icon: 'phone', title: 'الريموت', tag: 'برقم سري', text: 'للمسؤول عن الشاشة: الآيات والترانيم والشريحة التالية والفيديوهات والرسائل.' },
        { icon: 'translate', title: 'صفحة المتابعة', tag: 'بدون رقم سري', text: 'لأي شخص في الكنيسة: ما على الشاشة وما يُقال، بالإنجليزية. لا تغيّر شيئاً.' },
      ],
      howRemote: 'الإعدادات ← ريموت الموبايل: فعّل «من أي شبكة» ثم امسح الرمز.',
      howViewer: 'الإعدادات ← صفحة المتابعة: يمسح الناس الرمز.',
      pin: 'الرقم السري', anyNet: 'من أي شبكة', viewer: 'صفحة المتابعة', noPin: 'بدون رقم سري',
      howNote: 'على واي فاي الكنيسة، يفتح الريموت أيضاً بالعنوان والرقم السري الظاهرين هناك.',
      helpTitle: 'المساعدة والأفكار',
      helpSub: 'شيء لا يعمل، أو عندك فكرة؟ أخبر المطوّر من الإعدادات.',
      one: 'افتح الإعدادات، أعلى اليمين', two: 'اضغط «راسل المطوّر»', projector: 'الداتا شو',
      section: 'أفكار ومشاكل', sectionNote: 'شيء لا يعمل، أو فكرة تفيد؟', write: 'راسل المطوّر',
      caption: 'الإعدادات تفتح في نافذة وحدها، والاستماع يستمر.',
      soniox: 'خدمة Soniox تسمع أفضل بكثير من Google، لكنها تكلّف ١٢ سنتاً في الساعة. تحتاج مساعدة في إعدادها؟ راسل المطوّر بنفس الطريقة.',
      start: 'ابدأ',
    },
  };

  // opts: { save(partial) → Promise, done() }
  function open(opts) {
    if (api.open) return;
    api.open = true;
    let lang = null, timer = null;
    const wrap = document.createElement('div');
    wrap.className = 'welcome';
    wrap.dataset.noI18n = '';
    wrap.innerHTML = '<div class="wc-box" role="dialog" aria-modal="true" aria-labelledby="wcTitle"></div>';
    const box = wrap.firstChild;
    document.body.appendChild(wrap);

    // nothing of the console works while it is up: not its keys (L, Esc, the arrows …), not a click beside it
    const focusables = () => [...box.querySelectorAll('button:not([disabled]), a[href]')];
    const onKey = e => {
      e.stopPropagation();
      if (e.type !== 'keydown') return;
      if (e.key === 'Tab') {
        const f = focusables(); if (!f.length) { e.preventDefault(); return; }
        const i = f.indexOf(document.activeElement);
        if (e.shiftKey ? i <= 0 : i === f.length - 1) { e.preventDefault(); f[e.shiftKey ? f.length - 1 : 0].focus(); }
      } else if (e.key === 'Escape' || !box.contains(e.target)) e.preventDefault();
    };
    const onFocus = e => { if (!box.contains(e.target)) { const f = focusables(); if (f[0]) f[0].focus(); } };
    for (const k of ['keydown', 'keyup', 'keypress']) window.addEventListener(k, onKey, true);
    document.addEventListener('focusin', onFocus, true);

    const dots = n => `<div class="wc-dots" aria-hidden="true">${[1, 2, 3, 4].map(i => `<span class="${i <= n ? 'on' : ''}"></span>`).join('')}</div>`;
    const digits = n => (lang === 'ar' ? String(n).replace(/\d/g, d => AR_DIGITS[d]) : String(n));
    // the button of a page of explanation: off, counting down from 5, then on
    function wait(btn, label, onGo) {
      let n = 5;
      const tick = () => {
        btn.disabled = n > 0;
        btn.textContent = n > 0 ? `${label} (${digits(n)})` : label;
        if (n-- > 0) timer = setTimeout(tick, 1000);
        else btn.focus();
      };
      tick();
      btn.onclick = () => { if (!btn.disabled) onGo(); };
    }

    function stepLanguage() {
      box.removeAttribute('dir');
      box.innerHTML = `${dots(1)}<div class="wc-langhead"><h1 id="wcTitle">Choose a language</h1><div lang="ar" dir="rtl" class="wc-ar">اختر اللغة</div></div>
        <div class="wc-langs">
          <button type="button" data-l="en" lang="en"><b>English</b><span>Titles and help in English</span></button>
          <button type="button" data-l="ar" lang="ar" dir="rtl"><b>عربي</b><span>العناوين والشرح بالعربي</span></button>
        </div>
        <div class="wc-langfoot"><span>You can change it later in Settings.</span><span lang="ar" dir="rtl">يمكنك تغييرها لاحقاً من الإعدادات.</span></div>`;
      box.querySelectorAll('[data-l]').forEach(b => { b.onclick = () => pick(b.dataset.l); });
      box.querySelector('[data-l]').focus();
    }
    function pick(l) {
      lang = l;
      opts.save({ uiLang: l });
      if (l === 'ar' && window.I18N) window.I18N.use('ar');           // the console behind it changes at once
      stepWhat();
    }
    function stepWhat() {
      const T = TEXT[lang];
      box.setAttribute('dir', lang === 'ar' ? 'rtl' : 'ltr');
      box.innerHTML = `${dots(2)}<div class="wc-head"><h1 id="wcTitle">${T.whatTitle}</h1><p>${T.whatSub}</p></div>
        <ul class="wc-list">${T.items.map(it => `<li><span class="wc-tile">${svg(it.icon)}</span><div>
          <span class="wc-text">${it.text}</span>
          <div class="wc-ex"><small>${T.like}</small>${it.ex.map(([s, k]) => `<span class="wc-chip ${k}" ${k === 'ltr' ? 'dir="ltr"' : 'lang="ar" dir="rtl"'}>${s}</span>`).join('')}</div>
        </div></li>`).join('')}</ul>
        <div class="wc-foot"><small>${T.read}</small><button type="button" class="wc-go"></button></div>`;
      wait(box.querySelector('.wc-go'), T.next, stepRemote);
    }
    // the phone remote (the user, 6 Dec 2026: "a screen showing that there is a remote offering translation, and admin
    // features. Show how to turn it on"): the remote and the viewer, and where each is turned on in Settings
    function stepRemote() {
      const T = TEXT[lang];
      box.innerHTML = `${dots(3)}<div class="wc-head"><h1 id="wcTitle">${T.remoteTitle}</h1><p>${T.remoteSub}</p></div>
        <div class="wc-two">${T.cards.map(c => `<div class="wc-card"><b><span class="wc-tile sm">${svg(c.icon)}</span>${c.title}<small>${c.tag}</small></b><p>${c.text}</p></div>`).join('')}</div>
        <figure class="wc-fig">
          <div><div class="wc-step"><span class="wc-num">${digits(1)}</span>${T.howRemote}</div>
            <div class="wc-sec" aria-hidden="true"><div class="wc-sech">${T.remoteTitle}</div><div class="wc-secb wc-split"><div class="wc-rows">
              <div class="wc-row">${T.pin}<span class="wc-pinbox">••••••</span></div>
              <div class="wc-row"><span class="wc-tog wc-ring"></span>${T.anyNet}</div></div>${QR_PIC}</div></div></div>
          <div><div class="wc-step"><span class="wc-num">${digits(2)}</span>${T.howViewer}</div>
            <div class="wc-sec" aria-hidden="true"><div class="wc-sech">${T.viewer}</div><div class="wc-secb wc-split"><div class="wc-rows">
              <div class="wc-row">${T.noPin}</div></div><span class="wc-ring wc-qrring">${QR_PIC}</span></div></div></div>
          <figcaption>${T.howNote}</figcaption>
        </figure>
        <div class="wc-foot"><small>${T.read}</small><button type="button" class="wc-go"></button></div>`;
      wait(box.querySelector('.wc-go'), T.next, stepHelp);
    }
    function stepHelp() {
      const T = TEXT[lang];
      box.innerHTML = `${dots(4)}<div class="wc-head"><h1 id="wcTitle">${T.helpTitle}</h1><p>${T.helpSub}</p></div>
        <figure class="wc-fig">
          <div><div class="wc-step"><span class="wc-num">${digits(1)}</span>${T.one}</div>
            <div class="wc-bar" dir="ltr" aria-hidden="true"><span class="wc-tb">${svg('monitor', 'wc-ic sm')}${T.projector}<i></i></span><span class="wc-tb icon wc-ring">${svg('sliders', 'wc-ic sm')}</span></div></div>
          <div><div class="wc-step"><span class="wc-num">${digits(2)}</span>${T.two}</div>
            <div class="wc-sec" aria-hidden="true"><div class="wc-sech">${T.section}</div><div class="wc-secb"><small>${T.sectionNote}</small><span class="wc-btn wc-ring">${T.write}</span></div></div></div>
          <figcaption>${T.caption}</figcaption>
        </figure>
        <div class="wc-note">${svg('mic')}<p>${T.soniox}</p></div>
        <div class="wc-foot"><small>${T.read}</small><button type="button" class="wc-go"></button></div>`;
      wait(box.querySelector('.wc-go'), T.start, finish);
    }
    function finish() {
      clearTimeout(timer);
      for (const k of ['keydown', 'keyup', 'keypress']) window.removeEventListener(k, onKey, true);
      document.removeEventListener('focusin', onFocus, true);
      wrap.remove();
      api.open = false;
      Promise.resolve(opts.save({ welcomeSeen: true })).finally(() => {
        // English chosen on a page that opened in Arabic (the welcome was left half-way before): open it again in English
        if (lang === 'en' && document.documentElement.dataset.ui === 'ar') location.reload();
        if (opts.done) opts.done();
      });
    }
    stepLanguage();
  }
  const api = { open: false, show: open };
  window.ACAWelcome = api;
})();
