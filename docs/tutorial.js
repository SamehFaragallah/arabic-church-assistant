/* The welcome at the first start (6 Dec 2026): the app's language, what it does, searching from the top bar, images,
   the phone remote and where to ask for help (7 Dec 2026: pictures that show each, the user: "show images to explain
   things, especially the search bar"). It cannot be closed or skipped: there is no ×, Esc and clicks outside do
   nothing, and each page of explanation keeps its button off for 3 seconds (5 until 13 Dec 2026). It comes back at the next start until it
   was read to the end (settings.welcomeSeen).
   Settings → Language (at the top) → Show the tutorial again closes Settings and opens it over the console (7 Dec
   2026): then it has a ✕, Esc closes it, and its buttons don't wait.
   The Soniox steps (7 Dec 2026, the user: "Need help setting up soniox? Press here ... a step by step with images"):
   real pictures of Soniox's pages, with the account's details blurred (public/img/soniox-*.jpg). They open from the
   last page of the welcome and by themselves from Settings → Speech recognition (opts.guide). */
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
    search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
    image: '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/>',
    upload: '<path d="M12 16V4M7 9l5-5 5 5M4 20h16"/>',
    live: '<circle cx="12" cy="12" r="3"/><path d="M6.3 6.3a8 8 0 0 0 0 11.4M17.7 6.3a8 8 0 0 1 0 11.4"/>',
    video: '<rect x="2" y="5" width="20" height="14" rx="2"/><path d="m10 9 5 3-5 3z"/>',
    list: '<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>',
    globe: '<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15 15 0 0 1 0 20M12 2a15 15 0 0 0 0 20"/>',
    arrow: '<path d="M5 12h14M13 6l6 6-6 6"/>',
    ext: '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
    info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>',
    chev: '<path d="m6 9 6 6 6-6"/>',
  };
  const svg = (k, cls) => `<svg class="${cls || 'wc-ic'}" viewBox="0 0 24 24" aria-hidden="true">${ICON[k]}</svg>`;
  const PLAY = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5v14l11-7z"/></svg>';
  // a QR code's look (not a real code), for the pictures of Settings
  const QR_PIC = '<svg class="wc-qr" viewBox="0 0 21 21" aria-hidden="true"><path fill="#111" d="M0 0h7v7H0zM14 0h7v7h-7zM0 14h7v7H0zM9 1h2v2H9zM8 8h2v2H8zM12 9h3v2h-3zM9 12h2v3H9zM15 15h2v2h-2zM18 13h2v4h-2zM13 18h3v2h-3zM10 17h2v2h-2z"/>' +
    '<path fill="#fff" d="M1 1h5v5H1zM15 1h5v5h-5zM1 15h5v5H1z"/><path fill="#111" d="M2 2h3v3H2zM16 2h3v3h-3zM2 16h3v3H2z"/></svg>';
  // a picture in the Images library, drawn: a sun over hills, or hills alone
  const HILLS = sun => `<svg viewBox="0 0 100 56" preserveAspectRatio="none" aria-hidden="true">${sun ? '<circle cx="74" cy="17" r="7" fill="#d9b26a"/><path d="M0 56 32 24l18 18 14-12 36 26z" fill="#3f4d5e"/>' : '<path d="M0 56 20 30l16 14 22-26 42 38z" fill="#35574a"/>'}</svg>`;
  const GENESIS = 'فِي ٱلْبَدْءِ خَلَقَ ٱللهُ ٱلسَّمَاوَاتِ وَٱلْأَرْضَ';
  // the Soniox pictures' sizes (public/img/soniox-1..5.jpg)
  const SHOT = [[1110, 330], [380, 300], [1110, 318], [1568, 470], [568, 304]];
  const CHIPS = ['English', 'Español', 'Français', 'Deutsch', 'Português', 'Русский', 'Kiswahili', '한국어', '中文'];
  const TEXT = {
    en: {
      whatTitle: 'What the app does',
      whatSub: 'It listens to the service and puts the right thing on the screen.',
      items: [
        { icon: 'book', text: 'Shows a Bible verse by itself when someone quotes it, with or without the reference.', ex: [['John 3:16', 'ltr'], [GENESIS, 'naskh']] },
        { icon: 'music', text: 'Say “Tarneemet” (<span lang="ar">ترنيمة</span>) and a song’s name, and it finds the song.', ex: [['ترنيمة ياللي مت بدالي', 'ar']] },
        { icon: 'quote', text: 'Say a line from a song, and it finds that song too.', ex: [['يا إلهي أنا قلبي يُسجد لِيك', 'ar']] },
        { icon: 'mic', text: 'It listens for Arabic, and can understand Arabic and English at once, even in one sentence. Choose it by the microphone button at the top.', seg: true },
      ],
      like: 'Like', langWord: 'Language', seg: ['Arabic + English', 'Arabic', 'English'], segNote: 'It starts in Arabic.',
      read: 'Take a moment to read this.', next: 'Continue',
      nanoGet: '<b>This computer can listen by itself</b>, free and without internet, with Sameh\'s AI Speech Model, trained on Arabic and English church sermons, Bible readings and worship. It is downloading now (about 0.3 GB): the bar at the bottom right shows how far it has got. Google listens until it is ready.',
      nanoHave: '<b>This computer listens by itself</b>, free and without internet, with Sameh\'s AI Speech Model, trained on Arabic and English church sermons, Bible readings and worship.',
      searchTitle: 'Search from the top bar',
      searchSub: 'One search for song lyrics, the Bible and YouTube. It works while the app listens.',
      searchSteps: [
        'Click the search bar, or press <b>/</b>. Type a song, a verse, or a few of its words.',
        '<b>Show the words</b> puts a song’s lyrics on the screen, a slide at a time.',
        '<b>Play</b> shows a YouTube video with the words and music.',
      ],
      imagesTitle: 'Images',
      imagesSub: 'Put a picture on the screen: an announcement, a poster or a photo.',
      imagesSteps: [
        'Open <b>Images</b>, in the bar on the left.',
        'Drop pictures in, paste one, or press <b>Upload</b>. They stay on this PC.',
        'Press a picture and it goes on the screen. <b>Part of it</b> shows one part; <b>Crop</b> keeps it.',
      ],
      pic: {
        projector: 'Projector', resultsFor: 'Results for', counts: '2 songs · a verse · YouTube', lyrics: 'SONG LYRICS', bible: 'BIBLE',
        youtube: 'YOUTUBE', searchedAs: 'searched as «الرب راعي كلمه ولحن»', showWords: 'Show the words', show: 'Show', play: 'Play', open: 'Open',
        more: 'More on YouTube', moreSub: 'All the results, in the Videos view',
        live: 'Live', bible2: 'Bible', lyrics2: 'Lyrics', videos: 'Videos', images: 'Images', plan: 'Plan', upload: 'Upload',
        drop: 'Drop pictures here, or choose files', whole: 'Whole picture', part: 'Part of it', onScreen: 'On screen', crop: 'Crop', showOn: 'Show on screen',
        screen: 'Screen', translateInto: 'Translate into',
      },
      remoteTitle: 'Phone remote and live translation',
      remoteSub: 'Run the screen from your phone. Anyone in church can follow on theirs, in their own language.',
      cards: [
        { icon: 'phone', title: 'Remote', tag: 'with a PIN', text: 'For whoever runs the screen: verses, songs, the next slide, videos and messages.' },
        { icon: 'translate', title: 'Viewer', tag: 'no PIN', text: 'For anyone in church: what is on the screen and what is said, translated as it is said. It changes nothing.' },
      ],
      langsTitle: 'Live translation in 21 languages', langsMore: 'and 12 more', langsNote: 'Each phone picks its own language under Translate into.',
      how: 'Settings → Phone remote (turn on From any network) or Settings → Viewer, then scan the code with the phone.',
      helpTitle: 'Help and ideas',
      helpSub: 'Something not working, or an idea? Tell the developer from Settings.',
      one: 'Open Settings, top right', two: 'Click Write to the developer', projector: 'Projector',
      section: 'Ideas and problems', sectionNote: 'Something not working, or an idea that would help?', write: 'Write to the developer',
      caption: 'Settings opens in its own window. Listening carries on.',
      soniox: '<b>Soniox hears much better than Google’s speech recognition</b>, and understands Arabic and English at once, but costs 12 cents an hour.',
      sonioxBtn: 'Need help setting up Soniox? Press here',
      start: 'Start', close: 'Close',
      guide: {
        kicker: 'SET UP SONIOX', count: 'Step {n} of 6', backTour: 'Back to the tutorial', stuck: 'Need more help?', write: 'Write to the developer',
        site: 'Open soniox.com', back: 'Back', next: 'Next', done: 'Done',
        labels: ['The site', 'Sign up', 'Add funds', 'API keys', 'Copy key', 'Paste key'],
        steps: [
          { title: 'Open soniox.com and press Build with API', text: 'It is at the top right of Soniox’s page, and opens their sign-up page.', alt: 'Soniox’s page, with Build with API at the top right' },
          { title: 'Sign up: press Continue with Google', text: 'Then pick your Google account. An email and a password work too.', alt: 'Soniox’s Create your account box, with Continue with Google' },
          { title: 'Add money: press Add funds', text: 'Soniox’s console opens on its Dashboard. Add funds with a card. Listening costs about 12 cents an hour, so $10 is about 80 hours.', tip: 'Limits, in the list on the left, sets the most it may spend in a month.', alt: 'Soniox’s Dashboard, with Add funds' },
          { title: 'Open API keys, then press Create API key', text: 'API keys is in the list on the left, under your project.', alt: 'Soniox’s API keys page, with Create API key' },
          { title: 'Name the key, create it and copy it', text: 'Type a name, like Church laptop, and press Create API key. Copy the key it shows and keep it somewhere safe.', alt: 'Soniox’s Create API key box: a name, then Create API key' },
          { title: 'Paste the key in this app', text: 'Settings → Speech recognition → Soniox. Paste the key and press Save key, then press Listen.' },
        ],
        set: {
          title: 'Speech recognition', save: 'Save key', then: 'Then press Listen at the top of the app.',
          choices: [['Google', 'Free · online · needs Google Chrome'], ['On this PC', 'Free · offline · most PCs of the last 8 years'], ['Automatic', 'This PC’s model where it runs, otherwise Google'], ['Soniox', 'Paid, about $0.12 an hour · Arabic and English']],
        },
      },
    },
    ar: {
      whatTitle: 'ماذا يفعل البرنامج',
      whatSub: 'يستمع إلى الخدمة ويعرض ما يناسبها على الشاشة.',
      items: [
        { icon: 'book', text: 'يعرض الآية تلقائيًا عندما يقرؤها أحد، سواء ذكر الشاهد أم لا.', ex: [['يوحنا ٣: ١٦', 'ar'], [GENESIS, 'naskh']] },
        { icon: 'music', text: 'قل «ترنيمة» ثم اسمها، وسيعثر عليها البرنامج.', ex: [['ترنيمة ياللي مت بدالي', 'ar']] },
        { icon: 'quote', text: 'قل سطرًا من ترنيمة، وسيعثر عليها أيضًا.', ex: [['يا إلهي أنا قلبي يُسجد لِيك', 'ar']] },
        { icon: 'mic', text: 'يستمع إلى العربية، ويمكنه فهم العربية والإنجليزية معًا، حتى في الجملة نفسها. اختر ذلك من زر الميكروفون في الأعلى.', seg: true },
      ],
      like: 'مثل', langWord: 'اللغة', seg: ['العربية + الإنجليزية', 'العربية', 'الإنجليزية'], segNote: 'يبدأ بالعربية.',
      read: 'خذ دقيقة لقراءة هذا.', next: 'التالي',
      nanoGet: '<b>يستطيع هذا الكمبيوتر الاستماع بنفسه</b>، مجانًا ودون إنترنت، بنموذج سامح للكلام بالذكاء الاصطناعي، المدرَّب على العظات وقراءات الكتاب المقدس والترانيم في الكنائس، بالعربية والإنجليزية. يُنزَّل الآن (نحو ٠٫٣ جيجابايت)، ويوضح الشريط في أسفل اليمين مدى تقدّمه. وإلى أن يكتمل، يتولى Google الاستماع.',
      nanoHave: '<b>يستمع هذا الكمبيوتر بنفسه</b>، مجانًا ودون إنترنت، بنموذج سامح للكلام بالذكاء الاصطناعي، المدرَّب على العظات وقراءات الكتاب المقدس والترانيم في الكنائس، بالعربية والإنجليزية.',
      searchTitle: 'البحث من الشريط العلوي',
      searchSub: 'بحث واحد في كلمات الترانيم والكتاب المقدس ويوتيوب، ويعمل أثناء استماع البرنامج.',
      searchSteps: [
        'انقر على شريط البحث، أو اضغط <b>/</b>. اكتب ترنيمة أو آية أو جزءًا من كلماتها.',
        '<b>اعرض الكلمات</b> يعرض كلمات الترنيمة على الشاشة، شريحةً تلو الأخرى.',
        '<b>شغّل</b> يعرض فيديو من يوتيوب بالكلمات والموسيقى.',
      ],
      imagesTitle: 'الصور',
      imagesSub: 'اعرض صورة على الشاشة: إعلانًا أو ملصقًا أو أي صورة.',
      imagesSteps: [
        'افتح <b>الصور</b> من الشريط الأيسر.',
        'اسحب الصور وأفلتها، أو الصق صورة، أو اضغط <b>رفع</b>. تبقى محفوظة على هذا الكمبيوتر.',
        'اضغط على صورة لتظهر على الشاشة. <b>جزء منها</b> يعرض جزءًا فقط، و<b>قص</b> يحفظه.',
      ],
      pic: {
        projector: 'جهاز العرض', resultsFor: 'نتائج', counts: 'ترنيمتان · آية · يوتيوب', lyrics: 'كلمات الترانيم', bible: 'الكتاب المقدس',
        youtube: 'يوتيوب', searchedAs: 'بُحث عنها بـ«الرب راعي كلمه ولحن»', showWords: 'اعرض الكلمات', show: 'اعرض', play: 'شغّل', open: 'افتح',
        more: 'المزيد على يوتيوب', moreSub: 'كل النتائج، في صفحة الفيديوهات',
        live: 'مباشر', bible2: 'الكتاب المقدس', lyrics2: 'الكلمات', videos: 'الفيديوهات', images: 'الصور', plan: 'الترتيب', upload: 'رفع',
        drop: 'اسحب الصور وأفلتها هنا، أو اختر ملفات', whole: 'الصورة كاملة', part: 'جزء منها', onScreen: 'على الشاشة', crop: 'قص', showOn: 'اعرض على الشاشة',
        screen: 'الشاشة', translateInto: 'الترجمة إلى',
      },
      remoteTitle: 'ريموت الموبايل والترجمة المباشرة',
      remoteSub: 'تحكّم في الشاشة من موبايلك. ويمكن لأي شخص في الكنيسة المتابعة على موبايله، بلغته.',
      cards: [
        { icon: 'phone', title: 'الريموت', tag: 'برقم سري', text: 'للمسؤول عن الشاشة: الآيات والترانيم والشريحة التالية والفيديوهات والرسائل.' },
        { icon: 'translate', title: 'صفحة المتابعة', tag: 'دون رقم سري', text: 'لأي شخص في الكنيسة: ما على الشاشة وما يُقال، مترجمًا أثناء قوله. ولا تغيّر شيئًا.' },
      ],
      langsTitle: 'ترجمة مباشرة إلى ٢١ لغة', langsMore: 'و١٢ لغة أخرى', langsNote: 'يختار كل موبايل لغته من «الترجمة إلى».',
      how: 'الإعدادات ← ريموت الموبايل (فعّل «من أي شبكة») أو الإعدادات ← صفحة المتابعة، ثم امسح الرمز بالموبايل.',
      helpTitle: 'المساعدة والأفكار',
      helpSub: 'هل هناك ما لا يعمل، أو لديك فكرة؟ أخبر المبرمج من الإعدادات.',
      one: 'افتح الإعدادات، في أعلى اليمين', two: 'اضغط «راسل المبرمج»', projector: 'جهاز العرض',
      section: 'أفكار ومشكلات', sectionNote: 'هل هناك ما لا يعمل، أو لديك فكرة مفيدة؟', write: 'راسل المبرمج',
      caption: 'تُفتح الإعدادات في نافذة مستقلة، ويستمر الاستماع.',
      soniox: '<b>يسمع Soniox أفضل بكثير من Google</b>، ويفهم العربية والإنجليزية معًا، لكنه يكلّف ١٢ سنتًا في الساعة.',
      sonioxBtn: 'تحتاج إلى مساعدة في إعداد Soniox؟ اضغط هنا',
      start: 'لنبدأ', close: 'إغلاق',
      guide: {
        kicker: 'إعداد Soniox', count: 'الخطوة {n} من ٦', backTour: 'ارجع إلى الشرح', stuck: 'تحتاج إلى مساعدة أكثر؟', write: 'راسل المبرمج',
        site: 'افتح soniox.com', back: 'السابق', next: 'التالي', done: 'تم',
        labels: ['الموقع', 'التسجيل', 'شحن الرصيد', 'مفاتيح API', 'نسخ المفتاح', 'لصق المفتاح'],
        steps: [
          { title: 'افتح soniox.com واضغط Build with API', text: 'تجده في أعلى يمين صفحة Soniox، ويفتح صفحة التسجيل.', alt: 'صفحة Soniox، وزر Build with API في أعلى اليمين' },
          { title: 'سجّل: اضغط Continue with Google', text: 'ثم اختر حسابك في Google. ويمكنك أيضًا التسجيل ببريد إلكتروني وكلمة مرور.', alt: 'مربع إنشاء الحساب في Soniox، وزر Continue with Google' },
          { title: 'اشحن الرصيد: اضغط Add funds', text: 'تُفتح لوحة Soniox على صفحة Dashboard. اشحن الرصيد ببطاقة. يكلّف الاستماع نحو ١٢ سنتًا في الساعة، أي إن ١٠ دولارات تكفي نحو ٨٠ ساعة.', tip: 'يحدد خيار Limits في القائمة اليسرى أقصى مبلغ يُصرف في الشهر.', alt: 'صفحة Dashboard في Soniox، وزر Add funds' },
          { title: 'افتح API keys ثم اضغط Create API key', text: 'تجد API keys في القائمة اليسرى، تحت مشروعك.', alt: 'صفحة API keys في Soniox، وزر Create API key' },
          { title: 'سمِّ المفتاح وأنشئه وانسخه', text: 'اكتب اسمًا مثل Church laptop واضغط Create API key. انسخ المفتاح الذي يظهر واحفظه في مكان آمن.', alt: 'مربع Create API key في Soniox: اسم، ثم Create API key' },
          { title: 'الصق المفتاح في البرنامج', text: 'الإعدادات ← التعرف على الكلام ← Soniox. الصق المفتاح واضغط «احفظ المفتاح»، ثم اضغط «ابدأ الاستماع».' },
        ],
        set: {
          title: 'التعرف على الكلام', save: 'احفظ المفتاح', then: 'ثم اضغط «ابدأ الاستماع» في أعلى البرنامج.',
          choices: [['Google', 'مجاني · عبر الإنترنت · يحتاج إلى Google Chrome'], ['على هذا الكمبيوتر', 'مجاني · دون إنترنت · أغلب أجهزة السنوات الثماني الأخيرة'], ['تلقائي', 'نموذج هذا الكمبيوتر إن كان يعمل عليه، وإلا Google'], ['Soniox', 'مدفوع، نحو ١٢ سنتًا في الساعة · العربية والإنجليزية']],
        },
      },
    },
  };

  // opts: { save(partial) → Promise, done(), replay (opened again from Settings), write() (Write to the developer, from
  //         the Soniox steps), guide: 'soniox' with lang 'en' | 'ar' (the Soniox steps by themselves, from Settings),
  //         into: an element, with lang (the website, 8 Dec 2026: the tutorial drawn in the page, Back and Next, no
  //         waiting; img: where the Soniox pictures are, lastLabel: the last page's button, which calls done()) }
  function open(opts) {
    const inline = !!opts.into;
    if (api.open && !inline) return;
    if (!inline) api.open = true;
    const alone = opts.guide === 'soniox', closable = !inline && !!(opts.replay || alone);
    let lang = alone || inline ? (opts.lang === 'ar' ? 'ar' : 'en') : null, timer = null, saving = null, helpRead = false, drawn = false;
    const IMG = opts.img || 'img/';
    const wrap = document.createElement('div');
    wrap.className = inline ? 'welcome inline' : 'welcome';
    wrap.dataset.noI18n = '';
    wrap.innerHTML = inline ? '<div class="wc-box" role="region" aria-labelledby="wcTitle"></div>' : '<div class="wc-box" role="dialog" aria-modal="true" aria-labelledby="wcTitle"></div>';
    const box = wrap.firstChild;
    (inline ? opts.into : document.body).appendChild(wrap);

    // nothing of the page behind works while it is up: not its keys (L, Esc, the arrows …), not a click beside it
    const focusables = () => [...box.querySelectorAll('button:not([disabled]), a[href]')];
    // (except the app's own question over it: "Quit?" when the window is closed, 8 Dec 2026)
    const over = e => !!(e.target && e.target.closest && e.target.closest('dialog[open]'));
    const onKey = e => {
      if (over(e)) return;
      e.stopPropagation();
      if (e.type !== 'keydown') return;
      if (e.key === 'Escape' && closable) { e.preventDefault(); finish(); return; }
      if (e.key === 'Tab') {
        const f = focusables(); if (!f.length) { e.preventDefault(); return; }
        const i = f.indexOf(document.activeElement);
        if (e.shiftKey ? i <= 0 : i === f.length - 1) { e.preventDefault(); f[e.shiftKey ? f.length - 1 : 0].focus(); }
      } else if (e.key === 'Escape' || !box.contains(e.target)) e.preventDefault();
    };
    const onFocus = e => { if (!box.contains(e.target) && !over(e)) { const f = focusables(); if (f[0]) f[0].focus(); } };
    if (!inline) {                              // (in a page, the page's keys and focus are its own)
      for (const k of ['keydown', 'keyup', 'keypress']) window.addEventListener(k, onKey, true);
      document.addEventListener('focusin', onFocus, true);
    }
    box.addEventListener('click', e => { if (e.target.closest('.wc-x')) finish(); });

    const digits = n => (lang === 'ar' ? String(n).replace(/\d/g, d => AR_DIGITS[d]) : String(n));
    const num = n => `<span class="wc-num">${digits(n)}</span>`;
    const badge = n => `<span class="wm-n">${digits(n)}</span>`;
    const xBtn = () => {
      if (!closable) return '';
      const x = lang ? TEXT[lang].close : 'Close · إغلاق';
      return `<button type="button" class="wc-x" aria-label="${x}" title="${x}">✕</button>`;
    };
    // the page's place in the six (and, opened again from Settings, the ✕ that closes it)
    const top = n => inline        // (in a page: the five pages after the language, each dot goes to its page)
      ? `<div class="wc-top"><div class="wc-dots">${[2, 3, 4, 5, 6].map(i => `<button type="button" data-go="${i}" aria-label="${digits(i - 1)}"${i === n ? ' aria-current="step"' : ''}><span class="${i <= n ? 'on' : ''}"></span></button>`).join('')}</div></div>`
      : `<div class="wc-top"><div class="wc-dots" aria-hidden="true">${[1, 2, 3, 4, 5, 6].map(i => `<span class="${i <= n ? 'on' : ''}"></span>`).join('')}</div>${xBtn()}</div>`;
    const head = (title, sub) => `<div class="wc-head"><h1 id="wcTitle">${title}</h1><p>${sub}</p></div>`;
    const foot = (T, prev) => `<div class="wc-foot">${!inline ? `<small>${T.read}</small>` : prev ? `<button type="button" class="wc-btn2" data-prev>${T.guide.back}</button>` : '<small></small>'}<button type="button" class="wc-go"></button></div>`;
    const back = fn => { const b = box.querySelector('[data-prev]'); if (b) b.onclick = fn; };
    const steps = list => `<ol class="wc-steps">${list.map((s, i) => `<li>${num(i + 1)}<span>${s}</span></li>`).join('')}</ol>`;
    function page(html, guide) {
      clearTimeout(timer);
      box.className = guide ? 'wc-box wc-guide' : 'wc-box';
      box.setAttribute('dir', lang === 'ar' ? 'rtl' : 'ltr');
      box.innerHTML = html;
      box.scrollTop = 0;
      if (!inline) return;
      box.querySelectorAll('[data-go]').forEach(b => { b.onclick = () => [stepWhat, stepSearch, stepImages, stepRemote, stepHelp][b.dataset.go - 2](); });
      if (drawn && box.getBoundingClientRect().top < 0) box.scrollIntoView({ block: 'start' });   // (its top in view after Next)
      drawn = true;
    }
    // the button of a page of explanation: off, counting down (3 seconds: the user, 13 Dec 2026), then on (at once when opened again)
    function wait(btn, label, onGo, secs) {
      let n = opts.replay || inline ? 0 : (secs == null ? 3 : secs);
      const tick = () => {
        btn.disabled = n > 0;
        btn.textContent = n > 0 ? `${label} (${digits(n)})` : label;
        if (n-- > 0) timer = setTimeout(tick, 1000);
        else if (!inline) btn.focus();
      };
      tick();
      btn.onclick = () => { if (!btn.disabled) onGo(); };
    }
    const openSite = url => {
      const d = window.vfDesktop;
      if (d && d.openExternal) d.openExternal(url); else window.open(url, '_blank', 'noopener');
    };

    function stepLanguage() {
      box.removeAttribute('dir');
      box.className = 'wc-box';
      box.innerHTML = `${top(1)}<div class="wc-langhead"><h1 id="wcTitle">Choose a language</h1><div lang="ar" dir="rtl" class="wc-ar">اختر اللغة</div></div>
        <div class="wc-langs">
          <button type="button" data-l="en" lang="en"><b>English</b><span>Titles and help in English</span></button>
          <button type="button" data-l="ar" lang="ar" dir="rtl"><b>عربي</b><span>العناوين والشرح بالعربية</span></button>
        </div>
        <div class="wc-langfoot"><span>You can change it later in Settings.</span><span lang="ar" dir="rtl">يمكنك تغييرها لاحقًا من الإعدادات.</span></div>`;
      box.querySelectorAll('[data-l]').forEach(b => { b.onclick = () => pick(b.dataset.l); });
      box.querySelector('[data-l]').focus();
    }
    function pick(l) {
      lang = l;
      saving = opts.save({ uiLang: l });
      if (l === 'ar' && window.I18N) window.I18N.use('ar');           // the console behind it changes at once
      stepWhat();
    }
    // This PC can listen by itself with Nano (since 3.4.25): said while it downloads, or once it is here, where Automatic
    // (or On this PC) uses it. opts.speech: the app's latest word on the speech model (/api/model); none on the website.
    function nanoNote(T) {
      const m = opts.speech && opts.speech();
      if (!m || !m.nano || !m.nano.auto || m.which !== 'nano' || (m.provider !== 'auto' && m.provider !== 'local')) return '';
      const text = m.ready || m.state === 'done' ? T.nanoHave : m.state === 'running' || m.state === 'idle' ? T.nanoGet : '';
      return text ? `<div class="callout wc-nano"><span class="wc-tile">${svg('mic')}</span><div class="callout-body"><p>${text}</p></div></div>` : '';
    }
    function stepWhat() {
      const T = TEXT[lang];
      // (the last: it listens for Arabic, and Arabic + English is one press away; the user, 7 Dec 2026)
      const ex = it => it.seg
        ? `<div class="wc-ex"><small>${T.langWord}</small><span class="wc-seg" dir="ltr" aria-hidden="true"><span class="wm-ring">${T.seg[0]}</span><span class="on">${T.seg[1]}</span><span>${T.seg[2]}</span></span><small>${T.segNote}</small></div>`
        : `<div class="wc-ex"><small>${T.like}</small>${it.ex.map(([s, k]) => `<span class="wc-chip ${k}" ${k === 'ltr' ? 'dir="ltr"' : 'lang="ar" dir="rtl"'}>${s}</span>`).join('')}</div>`;
      page(`${top(2)}${head(T.whatTitle, T.whatSub)}
        <ul class="wc-list">${T.items.map(it => `<li><span class="wc-tile">${svg(it.icon)}</span><div><span class="wc-text">${it.text}</span>${ex(it)}</div></li>`).join('')}</ul>
        ${nanoNote(T)}${foot(T)}`);
      wait(box.querySelector('.wc-go'), T.next, stepSearch);
    }
    // the search in the top bar (the user, 7 Dec 2026: "how it shows youtube videos as well as lyrics"), as it looks
    function stepSearch() {
      const T = TEXT[lang], P = T.pic;
      const row = (main, sub, btn, o = {}) => `<div class="wm-row${o.on ? ' on' : ''}">${o.thumb ? `<span class="wm-thumb" style="background:${o.thumb}">${PLAY}</span>` : ''}` +
        `<div class="wm-main" dir="auto"><span class="wm-a${o.verse ? ' verse' : ''}">${main}</span><span class="wm-s${o.subAr ? ' ar' : ''}">${sub}</span></div>` +
        `<span class="wm-btn${o.ring ? ' wm-ring' : ''}">${btn}${o.ring ? badge(o.ring) : ''}</span></div>`;
      page(`${top(3)}${head(T.searchTitle, T.searchSub)}
        <figure class="wc-pic" dir="ltr" aria-hidden="true">
          <div class="wm-bar"><span class="wm-pill"><i class="red"></i>AR</span>
            <div class="wm-mid"><span class="wm-search">${svg('search', 'wm-ic')}<span class="wm-q" lang="ar" dir="rtl">الرب راعي<i></i></span><kbd>/</kbd>${badge(1)}</span></div>
            <span class="wm-pill">${P.projector}<i></i></span></div>
          <div class="wm-drop">
            <div class="wm-dhead">${P.resultsFor} <b lang="ar">«الرب راعي»</b><span class="sp"></span>${P.counts}</div>
            <div class="wm-cols">
              <div class="wm-col">
                <div class="wm-sec"><i style="background:#5fb3a1"></i>${P.lyrics}</div>
                ${row('الرب راعي فلا يعوزني شيء', 'الرَّبُّ رَاعِيَّ فَلَا يُعْوِزنِي شَيْء · فِي مَرَاعٍ خُضْرٍ يُرْبِضُنِي', P.showWords, { on: true, ring: 2, subAr: true })}
                ${row('الرب راعي مكفيني', 'الرب راعيَّ مكفيني · وفايض بالخير', P.showWords, { subAr: true })}
                <div class="wm-sec"><i style="background:var(--gold)"></i>${P.bible}</div>
                ${row('اَلرَّبُّ رَاعِيَّ فَلاَ يُعْوِزُنِي شَيْءٌ.', 'مزمور ٢٣: ١ · Psalm 23:1', P.show, { verse: true })}
              </div>
              <div class="wm-col">
                <div class="wm-sec"><i style="background:var(--red)"></i>${P.youtube}<small dir="auto">${P.searchedAs}</small></div>
                ${row('ترنيمة الرب راعي فلا يعوزني شيء - كلمات', '4:31', P.play, { thumb: '#1c2b33', ring: 3 })}
                ${row('الرب راعي مكفيني | كلمة ولحن', '5:02', P.play, { thumb: '#2e2a1f' })}
                ${row(P.more, P.moreSub, P.open)}
              </div>
            </div>
          </div>
        </figure>
        ${steps(T.searchSteps)}${foot(T, true)}`);
      back(stepWhat);
      wait(box.querySelector('.wc-go'), T.next, stepImages);
    }
    // Images (the user, 7 Dec 2026: "Then show an image feature")
    function stepImages() {
      const T = TEXT[lang], P = T.pic;
      const ri = (ic, label, on) => `<span class="wm-ri${on ? ' on wm-ring' : ''}">${svg(ic, 'wm-ic')}${label}${on ? badge(1) : ''}</span>`;
      page(`${top(4)}${head(T.imagesTitle, T.imagesSub)}
        <figure class="wc-pic wm-app" dir="ltr" aria-hidden="true">
          <div class="wm-rail">${ri('live', P.live)}${ri('book', P.bible2)}${ri('music', P.lyrics2)}${ri('video', P.videos)}${ri('image', P.images, true)}${ri('list', P.plan)}</div>
          <div class="wm-lib">
            <div class="wm-head">${P.images}<span class="dim">4</span><span class="sp"></span><span class="wm-btn">${svg('upload', 'wm-ic xs')}${P.upload}</span></div>
            <div class="wm-libb">
              <span class="wm-dz">${svg('upload', 'wm-ic')}${P.drop}${badge(2)}</span>
              <div class="wm-tiles">
                <span class="wm-tile wm-ring"><span style="background:#2b3440">${HILLS(true)}</span>${badge(3)}</span>
                <span class="wm-tile"><span class="wm-poster" style="background:#3a2f24"><i></i><i></i><i></i></span></span>
                <span class="wm-tile"><span style="background:#23382f">${HILLS(false)}</span></span>
                <span class="wm-tile"><span class="wm-circ" style="background:#34283a"><i></i></span></span>
              </div>
            </div>
          </div>
          <div class="wm-frame">
            <div class="wm-head">announcements.png<span class="sp"></span><span class="wm-seg"><span>${P.whole}</span><span class="on">${P.part}</span></span></div>
            <div class="wm-stage"><span class="wm-pv">${HILLS(true)}<span class="wm-on"><b>${P.onScreen}</b></span></span></div>
            <div class="wm-tbar"><span class="wm-sq">−</span><span class="wm-sl"><i></i></span><span class="wm-sq">+</span>190%<span class="sp"></span><span class="wm-btn">${P.crop}</span><span class="wm-btn gold">${P.showOn}</span></div>
          </div>
        </figure>
        ${steps(T.imagesSteps)}${foot(T, true)}`);
      back(stepSearch);
      wait(box.querySelector('.wc-go'), T.next, stepRemote);
    }
    // the phone remote (the user, 6 Dec 2026: "a screen showing that there is a remote offering translation, and admin
    // features. Show how to turn it on"; 7 Dec: "say how it has live translation", in the phone's own language)
    function stepRemote() {
      const T = TEXT[lang], P = T.pic;
      page(`${top(5)}${head(T.remoteTitle, T.remoteSub)}
        <div class="wc-rm">
          <div class="wc-rml">
            ${T.cards.map(c => `<div class="wc-card"><b><span class="wc-tile sm">${svg(c.icon)}</span>${c.title}<small>${c.tag}</small></b><p>${c.text}</p></div>`).join('')}
            <div class="wc-tl"><b>${svg('globe', 'wm-ic')}${T.langsTitle}</b>
              <div class="wc-chips" dir="ltr">${CHIPS.map(c => `<span${c === 'Español' ? ' class="on"' : ''}>${c}</span>`).join('')}<span class="more" dir="auto">${T.langsMore}</span></div>
              <small>${T.langsNote}</small></div>
            <div class="wc-how">${num(1)}<span>${T.how}</span>${QR_PIC}</div>
          </div>
          <div class="wc-phone" dir="ltr" aria-hidden="true"><div class="wc-screen">
            <div class="wm-tabs"><span>${P.screen}</span><span class="on">${P.live}</span></div>
            <div class="wm-tl">${svg('globe', 'wm-ic')}${P.translateInto}<span class="wm-sel">Español${svg('chev', 'wm-ic xs')}</span></div>
            <div class="wm-lines">
              <div class="wm-line"><small>10:42</small><span class="ar" lang="ar" dir="rtl">الله محبة</span><i>Allah mahabba</i><b lang="es">Dios es amor.</b></div>
              <div class="wm-line"><small>10:42</small><span class="ar" lang="ar" dir="rtl">وهو يحبنا كما نحن</span><b lang="es">Y él nos ama tal como somos.</b></div>
              <div class="wm-line verse"><small>يوحنا ٣: ١٦ · John 3:16</small><span class="ar sm" lang="ar" dir="rtl">لأَنَّهُ هكَذَا أَحَبَّ اللهُ الْعَالَمَ</span><b lang="es">Porque Dios amó tanto al mundo…</b></div>
            </div>
          </div></div>
        </div>
        ${foot(T, true)}`);
      back(stepImages);
      wait(box.querySelector('.wc-go'), T.next, stepHelp);
    }
    function stepHelp() {
      const T = TEXT[lang];
      page(`${top(6)}${head(T.helpTitle, T.helpSub)}
        <figure class="wc-fig">
          <div><div class="wc-step">${num(1)}${T.one}</div>
            <div class="wc-bar" dir="ltr" aria-hidden="true"><span class="wc-tb">${svg('monitor', 'wc-ic sm')}${T.projector}<i></i></span><span class="wc-tb icon wc-ring">${svg('sliders', 'wc-ic sm')}</span></div></div>
          <div><div class="wc-step">${num(2)}${T.two}</div>
            <div class="wc-sec" aria-hidden="true"><div class="wc-sech">${T.section}</div><div class="wc-secb"><small>${T.sectionNote}</small><span class="wc-btn wc-ring">${T.write}</span></div></div></div>
          <figcaption>${T.caption}</figcaption>
        </figure>
        <div class="callout"><span class="wc-tile">${svg('mic')}</span><div class="callout-body"><p>${T.soniox}</p>
          <button type="button" class="wc-gbtn" data-guide>${T.sonioxBtn}${svg('arrow', 'wc-arr')}</button></div></div>
        ${foot(T, true)}`);
      back(stepRemote);
      box.querySelector('[data-guide]').onclick = () => { helpRead = true; stepGuide(0); };
      wait(box.querySelector('.wc-go'), inline && opts.lastLabel ? opts.lastLabel : T.start, finish, helpRead ? 0 : 3);
    }
    // the Soniox steps: one real picture of Soniox's site a step, and the last drawn from Settings
    function stepGuide(i) {
      const T = TEXT[lang], G = T.guide, S = G.steps[i], last = i === G.steps.length - 1;
      const shot = !last
        ? `<img src="${IMG}soniox-${i + 1}.jpg" alt="${S.alt}" width="${SHOT[i][0]}" height="${SHOT[i][1]}">`
        : `<div class="wc-set" dir="ltr" aria-hidden="true"><b>${G.set.title}</b>
            <div class="wc-chs">${G.set.choices.map(([t, s], k) => `<span class="wc-ch${k === 3 ? ' on' : ''}"><b>${t}</b><small>${s}</small>${k === 3 ? badge(1) : ''}</span>`).join('')}</div>
            <div class="wc-key"><span>••••••••••••••••••••</span><span class="wm-btn wm-ring">${G.set.save}${badge(2)}</span></div>
            <small>${G.set.then}</small></div>`;
      page(`<div class="wc-top wc-gtop"><span class="wc-gmark">${svg('mic')}</span><b class="wc-kick">${G.kicker}</b><small>${G.count.replace('{n}', digits(i + 1))}</small><span class="sp"></span>
          ${alone ? '' : `<button type="button" class="wc-back" data-tour>${G.backTour}</button>`}${xBtn()}</div>
        <ol class="wc-gsteps">${G.labels.map((l, k) => `<li><button type="button" data-k="${k}" class="${k < i ? 'done' : k === i ? 'on' : ''}"${k === i ? ' aria-current="step"' : ''}><i></i><span>${digits(k + 1)} · ${l}</span></button></li>`).join('')}</ol>
        ${head(S.title, S.text)}
        <div class="wc-shot">${shot}</div>
        ${S.tip ? `<p class="wc-tip">${svg('info', 'wc-ic sm')}${S.tip}</p>` : ''}
        <div class="wc-foot"><small>${opts.write ? `${G.stuck} <button type="button" class="wc-link" data-write>${G.write}</button>` : ''}</small>
          ${i === 0 ? `<button type="button" class="wc-btn2" data-site>${G.site}${svg('ext', 'wc-ic sm')}</button>` : `<button type="button" class="wc-btn2" data-back>${G.back}</button>`}
          <button type="button" class="wc-go" data-next>${!last ? G.next : alone ? G.done : G.backTour}</button></div>`, true);
      const q = s => box.querySelector(s);
      box.querySelectorAll('[data-k]').forEach(b => { b.onclick = () => stepGuide(+b.dataset.k); });
      if (q('[data-tour]')) q('[data-tour]').onclick = stepHelp;
      if (q('[data-site]')) q('[data-site]').onclick = () => openSite('https://soniox.com');
      if (q('[data-back]')) q('[data-back]').onclick = () => stepGuide(i - 1);
      if (q('[data-write]')) q('[data-write]').onclick = () => { if (alone) finish(); opts.write(); };
      q('[data-next]').onclick = () => (!last ? stepGuide(i + 1) : alone ? finish() : stepHelp());
      if (!inline) q('[data-next]').focus();
    }
    function finish() {
      clearTimeout(timer);
      if (inline) { if (opts.done) opts.done(); return; }      // (in a page it stays: the website's Download)
      for (const k of ['keydown', 'keyup', 'keypress']) window.removeEventListener(k, onKey, true);
      document.removeEventListener('focusin', onFocus, true);
      wrap.remove();
      api.open = false;
      if (alone) { if (opts.done) opts.done(); return; }
      // (opened again from Settings, it was read before: only the language, if one was chosen, is waited for)
      Promise.resolve(opts.replay ? saving : Promise.all([saving, opts.save({ welcomeSeen: true })])).catch(() => {}).finally(() => {
        // English chosen on a page that opened in Arabic (the welcome was left half-way before): open it again in English
        if (lang === 'en' && document.documentElement.dataset.ui === 'ar') location.reload();
        if (opts.done) opts.done();
      });
    }
    if (alone) stepGuide(0); else if (inline) stepWhat(); else stepLanguage();
  }
  const api = { open: false, show: open };
  window.ACAWelcome = api;
})();
