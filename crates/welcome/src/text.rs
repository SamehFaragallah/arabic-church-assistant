//! The welcome's words in English and Arabic, as public/welcome.js had them in its TEXT (formal Arabic since 10 Dec
//! 2026). Inside a string `<b>…</b>` is bold and `<ar>…</ar>` is an Arabic word in an English line.
//!
//! Changed in the rewrite (21 Dec 2026: no Google listening, no Chrome, the speech model comes with the app): the line
//! about the model downloading (nanoGet) is gone; the Soniox note no longer compares Soniox with Google; the drawn
//! Settings of the last Soniox step shows the three ways Settings offers now (On this PC, Automatic, Soniox).

/// Genesis 1:1, a sample of what goes on the screen
pub const GENESIS: &str = "فِي ٱلْبَدْءِ خَلَقَ ٱللهُ ٱلسَّمَاوَاتِ وَٱلْأَرْضَ";

/// The first page speaks both languages: (English, Arabic)
pub const CHOOSE: (&str, &str) = ("Choose a language", "اختر اللغة");
/// The two big buttons: the language's name and what it changes
pub const LANGS: [(&str, &str); 2] = [("English", "Titles and help in English"), ("عربي", "العناوين والشرح بالعربية")];
pub const LATER: (&str, &str) = ("You can change it later in Settings.", "يمكنك تغييرها لاحقًا من الإعدادات.");

/// The languages shown on the remote page (Español chosen)
pub const CHIPS: [&str; 9] = ["English", "Español", "Français", "Deutsch", "Português", "Русский", "Kiswahili", "한국어", "中文"];

/// How a sample is written: a reference in English, a verse in Naskh, Arabic words in the interface's letters
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Ltr,
    Naskh,
    Ar,
}

pub struct Item {
    pub icon: &'static str,
    pub text: &'static str,
    pub ex: &'static [(&'static str, Chip)],
    /// the last item shows the Language choice instead of samples
    pub seg: bool,
}

/// The words in the pictures of the app
pub struct Pic {
    pub projector: &'static str,
    pub results_for: &'static str,
    pub counts: &'static str,
    pub lyrics: &'static str,
    pub bible: &'static str,
    pub youtube: &'static str,
    pub searched_as: &'static str,
    pub show_words: &'static str,
    pub show: &'static str,
    pub play: &'static str,
    pub open: &'static str,
    pub more: &'static str,
    pub more_sub: &'static str,
    pub live: &'static str,
    pub bible2: &'static str,
    pub lyrics2: &'static str,
    pub videos: &'static str,
    pub images: &'static str,
    pub plan: &'static str,
    pub upload: &'static str,
    pub drop: &'static str,
    pub whole: &'static str,
    pub part: &'static str,
    pub on_screen: &'static str,
    pub crop: &'static str,
    pub show_on: &'static str,
    pub screen: &'static str,
    pub translate_into: &'static str,
}

pub struct Card {
    pub icon: &'static str,
    pub title: &'static str,
    pub tag: &'static str,
    pub text: &'static str,
}

pub struct Step {
    pub title: &'static str,
    pub text: &'static str,
    /// "" for none
    pub tip: &'static str,
    /// what the picture shows (the page's alt text)
    pub alt: &'static str,
}

/// The Soniox steps
pub struct Guide {
    pub kicker: &'static str,
    /// "{n}" is the step's number
    pub count: &'static str,
    pub back_tour: &'static str,
    pub stuck: &'static str,
    pub write: &'static str,
    pub site: &'static str,
    pub back: &'static str,
    pub next: &'static str,
    pub done: &'static str,
    pub labels: [&'static str; 6],
    pub steps: [Step; 6],
    pub set_title: &'static str,
    pub set_save: &'static str,
    pub set_then: &'static str,
    /// the ways to listen, as Settings → Speech recognition shows them (the last, Soniox, chosen)
    pub choices: [(&'static str, &'static str); 3],
}

pub struct Text {
    pub what_title: &'static str,
    pub what_sub: &'static str,
    pub items: [Item; 4],
    pub like: &'static str,
    pub lang_word: &'static str,
    pub seg: [&'static str; 3],
    pub seg_note: &'static str,
    pub read: &'static str,
    pub next: &'static str,
    /// said where the model on this computer listens (Automatic or On this PC)
    pub nano_have: &'static str,
    pub search_title: &'static str,
    pub search_sub: &'static str,
    pub search_steps: [&'static str; 3],
    pub images_title: &'static str,
    pub images_sub: &'static str,
    pub images_steps: [&'static str; 3],
    pub pic: Pic,
    pub remote_title: &'static str,
    pub remote_sub: &'static str,
    pub cards: [Card; 2],
    pub langs_title: &'static str,
    pub langs_more: &'static str,
    pub langs_note: &'static str,
    pub how: &'static str,
    pub help_title: &'static str,
    pub help_sub: &'static str,
    pub one: &'static str,
    pub two: &'static str,
    pub projector: &'static str,
    pub section: &'static str,
    pub section_note: &'static str,
    pub write: &'static str,
    pub caption: &'static str,
    pub soniox: &'static str,
    pub soniox_btn: &'static str,
    pub start: &'static str,
    pub close: &'static str,
    pub guide: Guide,
}

/// The words in a language
pub fn of(l: aca_ui::i18n::Lang) -> &'static Text {
    match l {
        aca_ui::i18n::Lang::Ar => &AR,
        aca_ui::i18n::Lang::En => &EN,
    }
}

pub static EN: Text = Text {
    what_title: "What the app does",
    what_sub: "It listens to the service and puts the right thing on the screen.",
    items: [
        Item { icon: "book", text: "Shows a Bible verse by itself when someone quotes it, with or without the reference.", ex: &[("John 3:16", Chip::Ltr), (GENESIS, Chip::Naskh)], seg: false },
        Item { icon: "music", text: "Say “Tarneemet” (<ar>ترنيمة</ar>) and a song’s name, and it finds the song.", ex: &[("ترنيمة ياللي مت بدالي", Chip::Ar)], seg: false },
        Item { icon: "quote", text: "Say a line from a song, and it finds that song too.", ex: &[("يا إلهي أنا قلبي يُسجد لِيك", Chip::Ar)], seg: false },
        Item { icon: "mic", text: "It listens for Arabic, and can understand Arabic and English at once, even in one sentence. Choose it by the microphone button at the top.", ex: &[], seg: true },
    ],
    like: "Like",
    lang_word: "Language",
    seg: ["Arabic + English", "Arabic", "English"],
    seg_note: "It starts in Arabic.",
    read: "Take a moment to read this.",
    next: "Continue",
    nano_have: "<b>This computer listens by itself</b>, free and without internet, with Sameh's AI Speech Model, trained on Arabic and English church sermons, Bible readings and worship.",
    search_title: "Search from the top bar",
    search_sub: "One search for song lyrics, the Bible and YouTube. It works while the app listens.",
    search_steps: ["Click the search bar, or press <b>/</b>. Type a song, a verse, or a few of its words.", "<b>Show the words</b> puts a song’s lyrics on the screen, a slide at a time.", "<b>Play</b> shows a YouTube video with the words and music."],
    images_title: "Images",
    images_sub: "Put a picture on the screen: an announcement, a poster or a photo.",
    images_steps: ["Open <b>Images</b>, in the bar on the left.", "Drop pictures in, paste one, press <b>Upload</b>, or scan the QR code to add them from your phone. They stay on this PC.", "Press a picture and it goes on the screen. <b>Part of it</b> shows one part; <b>Crop</b> keeps it."],
    pic: Pic {
        projector: "Projector",
        results_for: "Results for",
        counts: "2 songs · a verse · YouTube",
        lyrics: "SONG LYRICS",
        bible: "BIBLE",
        youtube: "YOUTUBE",
        searched_as: "searched as «الرب راعي كلمه ولحن»",
        show_words: "Show the words",
        show: "Show",
        play: "Play",
        open: "Open",
        more: "More on YouTube",
        more_sub: "All the results, in the Videos view",
        live: "Live",
        bible2: "Bible",
        lyrics2: "Lyrics",
        videos: "Videos",
        images: "Images",
        plan: "Plan",
        upload: "Upload",
        drop: "Drop pictures here, or choose files",
        whole: "Whole picture",
        part: "Part of it",
        on_screen: "On screen",
        crop: "Crop",
        show_on: "Show on screen",
        screen: "Screen",
        translate_into: "Translate into",
    },
    remote_title: "Phone remote and live translation",
    remote_sub: "Run the screen from your phone. Anyone in church can follow on theirs, in their own language.",
    cards: [
        Card { icon: "phone", title: "Remote", tag: "with a PIN", text: "For whoever runs the screen: verses, songs, the next slide, videos and messages." },
        Card { icon: "translate", title: "Viewer", tag: "no PIN", text: "For anyone in church: what is on the screen and what is said, translated as it is said. It changes nothing." },
    ],
    langs_title: "Live translation in 21 languages",
    langs_more: "and 12 more",
    langs_note: "Each phone picks its own language under Translate into.",
    how: "Settings → Phone remote (turn on From any network) or Settings → Viewer, then scan the code with the phone.",
    help_title: "Help and ideas",
    help_sub: "Something not working, or an idea? Tell the developer from Settings.",
    one: "Open Settings, top right",
    two: "Click Write to the developer",
    projector: "Projector",
    section: "Ideas and problems",
    section_note: "Something not working, or an idea that would help?",
    write: "Write to the developer",
    caption: "Settings opens in its own window. Listening carries on.",
    // (was: "Soniox hears much better than Google’s speech recognition, and understands Arabic and English at once, but
    // costs 12 cents an hour.")
    soniox: "<b>Soniox understands Arabic and English at once</b>, needs the internet, and costs about 12 cents an hour.",
    soniox_btn: "Need help setting up Soniox? Press here",
    start: "Start",
    close: "Close",
    guide: Guide {
        kicker: "SET UP SONIOX",
        count: "Step {n} of 6",
        back_tour: "Back to the tutorial",
        stuck: "Need more help?",
        write: "Write to the developer",
        site: "Open soniox.com",
        back: "Back",
        next: "Next",
        done: "Done",
        labels: ["The site", "Sign up", "Add funds", "API keys", "Copy key", "Paste key"],
        steps: [
            Step { title: "Open soniox.com and press Build with API", text: "It is at the top right of Soniox’s page, and opens their sign-up page.", tip: "", alt: "Soniox’s page, with Build with API at the top right" },
            Step { title: "Sign up: press Continue with Google", text: "Then pick your Google account. An email and a password work too.", tip: "", alt: "Soniox’s Create your account box, with Continue with Google" },
            Step { title: "Add money: press Add funds", text: "Soniox’s console opens on its Dashboard. Add funds with a card. Listening costs about 12 cents an hour, so $10 is about 80 hours.", tip: "Limits, in the list on the left, sets the most it may spend in a month.", alt: "Soniox’s Dashboard, with Add funds" },
            Step { title: "Open API keys, then press Create API key", text: "API keys is in the list on the left, under your project.", tip: "", alt: "Soniox’s API keys page, with Create API key" },
            Step { title: "Name the key, create it and copy it", text: "Type a name, like Church laptop, and press Create API key. Copy the key it shows and keep it somewhere safe.", tip: "", alt: "Soniox’s Create API key box: a name, then Create API key" },
            Step { title: "Paste the key in this app", text: "Settings → Speech recognition → Soniox. Paste the key and press Save key, then press Listen.", tip: "", alt: "" },
        ],
        set_title: "Speech recognition",
        set_save: "Save key",
        set_then: "Then press Listen at the top of the app.",
        choices: [
            ("On this PC", "Free · offline · most PCs of the last 8 years"),
            // (was: "This PC’s model where it runs, otherwise Google")
            ("Automatic", "This PC’s model, the default"),
            ("Soniox", "Paid, about $0.12 an hour · Arabic and English"),
        ],
    },
};

pub static AR: Text = Text {
    what_title: "ماذا يفعل البرنامج",
    what_sub: "يستمع إلى الخدمة ويعرض ما يناسبها على الشاشة.",
    items: [
        Item { icon: "book", text: "يعرض الآية تلقائيًا عندما يقرؤها أحد، سواء ذكر الشاهد أم لا.", ex: &[("يوحنا ٣: ١٦", Chip::Ar), (GENESIS, Chip::Naskh)], seg: false },
        Item { icon: "music", text: "قل «ترنيمة» ثم اسمها، وسيعثر عليها البرنامج.", ex: &[("ترنيمة ياللي مت بدالي", Chip::Ar)], seg: false },
        Item { icon: "quote", text: "قل سطرًا من ترنيمة، وسيعثر عليها أيضًا.", ex: &[("يا إلهي أنا قلبي يُسجد لِيك", Chip::Ar)], seg: false },
        Item { icon: "mic", text: "يستمع إلى العربية، ويمكنه فهم العربية والإنجليزية معًا، حتى في الجملة نفسها. اختر ذلك من زر الميكروفون في الأعلى.", ex: &[], seg: true },
    ],
    like: "مثل",
    lang_word: "اللغة",
    seg: ["العربية + الإنجليزية", "العربية", "الإنجليزية"],
    seg_note: "يبدأ بالعربية.",
    read: "خذ دقيقة لقراءة هذا.",
    next: "التالي",
    nano_have: "<b>يستمع هذا الكمبيوتر بنفسه</b>، مجانًا ودون إنترنت، بنموذج سامح للكلام بالذكاء الاصطناعي، المدرَّب على العظات وقراءات الكتاب المقدس والترانيم في الكنائس، بالعربية والإنجليزية.",
    search_title: "البحث من الشريط العلوي",
    search_sub: "بحث واحد في كلمات الترانيم والكتاب المقدس ويوتيوب، ويعمل أثناء استماع البرنامج.",
    search_steps: ["انقر على شريط البحث، أو اضغط <b>/</b>. اكتب ترنيمة أو آية أو جزءًا من كلماتها.", "<b>اعرض الكلمات</b> يعرض كلمات الترنيمة على الشاشة، شريحةً تلو الأخرى.", "<b>شغّل</b> يعرض فيديو من يوتيوب بالكلمات والموسيقى."],
    images_title: "الصور",
    images_sub: "اعرض صورة على الشاشة: إعلانًا أو ملصقًا أو أي صورة.",
    images_steps: ["افتح <b>الصور</b> من الشريط الأيسر.", "اسحب الصور وأفلتها، أو الصق صورة، أو اضغط <b>رفع</b>، أو امسح رمز QR لتضيفها من الموبايل. تبقى محفوظة على هذا الكمبيوتر.", "اضغط على صورة لتظهر على الشاشة. <b>جزء منها</b> يعرض جزءًا فقط، و<b>قص</b> يحفظه."],
    pic: Pic {
        projector: "جهاز العرض",
        results_for: "نتائج",
        counts: "ترنيمتان · آية · يوتيوب",
        lyrics: "كلمات الترانيم",
        bible: "الكتاب المقدس",
        youtube: "يوتيوب",
        searched_as: "بُحث عنها بـ«الرب راعي كلمه ولحن»",
        show_words: "اعرض الكلمات",
        show: "اعرض",
        play: "شغّل",
        open: "افتح",
        more: "المزيد على يوتيوب",
        more_sub: "كل النتائج، في صفحة الفيديوهات",
        live: "مباشر",
        bible2: "الكتاب المقدس",
        lyrics2: "الكلمات",
        videos: "الفيديوهات",
        images: "الصور",
        plan: "الترتيب",
        upload: "رفع",
        drop: "اسحب الصور وأفلتها هنا، أو اختر ملفات",
        whole: "الصورة كاملة",
        part: "جزء منها",
        on_screen: "على الشاشة",
        crop: "قص",
        show_on: "اعرض على الشاشة",
        screen: "الشاشة",
        translate_into: "الترجمة إلى",
    },
    remote_title: "ريموت الموبايل والترجمة المباشرة",
    remote_sub: "تحكّم في الشاشة من موبايلك. ويمكن لأي شخص في الكنيسة المتابعة على موبايله، بلغته.",
    cards: [
        Card { icon: "phone", title: "الريموت", tag: "برقم سري", text: "للمسؤول عن الشاشة: الآيات والترانيم والشريحة التالية والفيديوهات والرسائل." },
        Card { icon: "translate", title: "صفحة المتابعة", tag: "دون رقم سري", text: "لأي شخص في الكنيسة: ما على الشاشة وما يُقال، مترجمًا أثناء قوله. ولا تغيّر شيئًا." },
    ],
    langs_title: "ترجمة مباشرة إلى ٢١ لغة",
    langs_more: "و١٢ لغة أخرى",
    langs_note: "يختار كل موبايل لغته من «الترجمة إلى».",
    how: "الإعدادات ← ريموت الموبايل (فعّل «من أي شبكة») أو الإعدادات ← صفحة المتابعة، ثم امسح الرمز بالموبايل.",
    help_title: "المساعدة والأفكار",
    help_sub: "هل هناك ما لا يعمل، أو لديك فكرة؟ أخبر المبرمج من الإعدادات.",
    one: "افتح الإعدادات، في أعلى اليمين",
    two: "اضغط «راسل المبرمج»",
    projector: "جهاز العرض",
    section: "أفكار ومشكلات",
    section_note: "هل هناك ما لا يعمل، أو لديك فكرة مفيدة؟",
    write: "راسل المبرمج",
    caption: "تُفتح الإعدادات في نافذة مستقلة، ويستمر الاستماع.",
    soniox: "<b>يفهم Soniox العربية والإنجليزية معًا</b>، ويحتاج إلى الإنترنت، ويكلّف نحو ١٢ سنتًا في الساعة.",
    soniox_btn: "تحتاج إلى مساعدة في إعداد Soniox؟ اضغط هنا",
    start: "لنبدأ",
    close: "إغلاق",
    guide: Guide {
        kicker: "إعداد Soniox",
        count: "الخطوة {n} من ٦",
        back_tour: "ارجع إلى الشرح",
        stuck: "تحتاج إلى مساعدة أكثر؟",
        write: "راسل المبرمج",
        site: "افتح soniox.com",
        back: "السابق",
        next: "التالي",
        done: "تم",
        labels: ["الموقع", "التسجيل", "شحن الرصيد", "مفاتيح API", "نسخ المفتاح", "لصق المفتاح"],
        steps: [
            Step { title: "افتح soniox.com واضغط Build with API", text: "تجده في أعلى يمين صفحة Soniox، ويفتح صفحة التسجيل.", tip: "", alt: "صفحة Soniox، وزر Build with API في أعلى اليمين" },
            Step { title: "سجّل: اضغط Continue with Google", text: "ثم اختر حسابك في Google. ويمكنك أيضًا التسجيل ببريد إلكتروني وكلمة مرور.", tip: "", alt: "مربع إنشاء الحساب في Soniox، وزر Continue with Google" },
            Step { title: "اشحن الرصيد: اضغط Add funds", text: "تُفتح لوحة Soniox على صفحة Dashboard. اشحن الرصيد ببطاقة. يكلّف الاستماع نحو ١٢ سنتًا في الساعة، أي إن ١٠ دولارات تكفي نحو ٨٠ ساعة.", tip: "يحدد خيار Limits في القائمة اليسرى أقصى مبلغ يُصرف في الشهر.", alt: "صفحة Dashboard في Soniox، وزر Add funds" },
            Step { title: "افتح API keys ثم اضغط Create API key", text: "تجد API keys في القائمة اليسرى، تحت مشروعك.", tip: "", alt: "صفحة API keys في Soniox، وزر Create API key" },
            Step { title: "سمِّ المفتاح وأنشئه وانسخه", text: "اكتب اسمًا مثل Church laptop واضغط Create API key. انسخ المفتاح الذي يظهر واحفظه في مكان آمن.", tip: "", alt: "مربع Create API key في Soniox: اسم، ثم Create API key" },
            Step { title: "الصق المفتاح في البرنامج", text: "الإعدادات ← التعرف على الكلام ← Soniox. الصق المفتاح واضغط «احفظ المفتاح»، ثم اضغط «ابدأ الاستماع».", tip: "", alt: "" },
        ],
        set_title: "التعرف على الكلام",
        set_save: "احفظ المفتاح",
        set_then: "ثم اضغط «ابدأ الاستماع» في أعلى البرنامج.",
        choices: [
            ("على هذا الكمبيوتر", "مجاني · دون إنترنت · أغلب أجهزة السنوات الثماني الأخيرة"),
            ("تلقائي", "نموذج هذا الكمبيوتر، وهو الاختيار الافتراضي"),
            ("Soniox", "مدفوع، نحو ١٢ سنتًا في الساعة · العربية والإنجليزية"),
        ],
    },
};
