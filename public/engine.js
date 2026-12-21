/*
 * VerseEngine — Arabic Bible reference detection.
 * Works in the browser (window.VerseEngine) and in Node (require('./engine.js')).
 *
 * Pieces:
 *   normalize()/tokenize()  – Arabic text cleanup (tashkeel, hamza forms, digits, prefixes)
 *   parseNumber()           – Arabic number words (cardinal, ordinal, Egyptian colloquial) -> int
 *   findRefs()              – book + chapter + verse patterns, in both orders
 *   Bible                   – verse lookup
 *   QuoteIndex              – finds verses the speaker quotes without naming them
 *   Detector                – streaming wrapper: final/interim text in, de-duplicated candidates out
 */
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.VerseEngine = api;
})(typeof self !== 'undefined' ? self : this, function () {
  'use strict';

  // ------------------------------------------------------------------
  // Normalization
  // ------------------------------------------------------------------
  const DIACRITICS = /[ؐ-ًؚ-ٰٟۖ-ۭـ]/g;
  const BIDI = /[​-‏‪-‮⁦-⁩﻿]/g;

  function normalize(s) {
    if (!s) return '';
    s = String(s).replace(BIDI, '');
    if (/[ﭐ-﷿ﹰ-﻾]/.test(s)) s = s.normalize('NFKC');   // Arabic presentation forms (ﻻ, ﷲ …)
    s = s.replace(DIACRITICS, '');
    s = s.replace(/[إأآٱ]/g, 'ا').replace(/ى/g, 'ي').replace(/ة/g, 'ه')
         .replace(/ؤ/g, 'و').replace(/ئ/g, 'ي')
         .replace(/[یۍېێ]/g, 'ي').replace(/[کڪ]/g, 'ك').replace(/[ہەۀۃ]/g, 'ه');   // Persian/Urdu letter forms used in some titles
    s = s.replace(/[٠-٩]/g, d => String(d.charCodeAt(0) - 0x0660))
         .replace(/[۰-۹]/g, d => String(d.charCodeAt(0) - 0x06F0));
    s = s.toLowerCase();
    s = s.replace(/(\d)\s*[-–—]\s*(\d)/g, '$1 الي $2');   // 16-18  -> 16 الي 18
    s = s.replace(/(\d)\s*[:：.٫]\s*(\d)/g, '$1 $2');       // 3:16   -> 3 16
    s = s.replace(/(\d)([^\d\s])/g, '$1 $2').replace(/([^\d\s])(\d)/g, '$1 $2');
    s = s.replace(/[^ء-يa-z0-9\s]/g, ' ');
    return s.replace(/\s+/g, ' ').trim();
  }

  function cleanVerse(s) {
    return String(s || '').replace(BIDI, '').replace(/\s+/g, ' ').trim();
  }

  // Remove harakat (tashkeel) but keep the letters and hamza forms; alef wasla -> alef.
  const HARAKAT = /[\u0610-\u061A\u064B-\u065F\u0670\u06D6-\u06DC\u06DF-\u06E8\u06EA-\u06ED]/g;
  function stripTashkeel(s) {
    return String(s || '').replace(HARAKAT, '').replace(/\u0671/g, 'ا');
  }

  // Known defects in some copies of the Van Dyke text.
  const VERSE_PATCHES = {
    '64:1:1': 'اَلشَّيْخُ، إِلَى غَايُسَ ٱلْحَبِيبِ ٱلَّذِي أَنَا أُحِبُّهُ بِٱلْحَقِّ.',
  };

  function toArabicDigits(n) {
    return String(n).replace(/\d/g, d => '٠١٢٣٤٥٦٧٨٩'[d]);
  }

  // ------------------------------------------------------------------
  // Numbers
  // ------------------------------------------------------------------
  const UNITS = {
    'واحد': 1, 'واحده': 1, 'احد': 1, 'احدي': 1, 'حادي': 1, 'حاديه': 1, 'اول': 1, 'اولي': 1,
    'اثنين': 2, 'اثنان': 2, 'اتنين': 2, 'اثنتين': 2, 'اثنتان': 2, 'اثنا': 2, 'اثني': 2, 'اثنتا': 2, 'اثنتي': 2,
    'ثاني': 2, 'ثانيه': 2, 'تاني': 2, 'تانيه': 2,
    'ثلاثه': 3, 'ثلاث': 3, 'تلاته': 3, 'تلات': 3, 'ثالث': 3, 'ثالثه': 3, 'تالت': 3, 'تالته': 3,
    'اربعه': 4, 'اربع': 4, 'رابع': 4, 'رابعه': 4,
    'خمسه': 5, 'خمس': 5, 'خامس': 5, 'خامسه': 5,
    'سته': 6, 'ست': 6, 'سادس': 6, 'سادسه': 6,
    'سبعه': 7, 'سبع': 7, 'سابع': 7, 'سابعه': 7,
    'ثمانيه': 8, 'ثماني': 8, 'ثمان': 8, 'تمانيه': 8, 'تمنيه': 8, 'تمان': 8, 'ثامن': 8, 'ثامنه': 8, 'تامن': 8, 'تامنه': 8,
    'تسعه': 9, 'تسع': 9, 'تاسع': 9, 'تاسعه': 9,
  };
  const TEN_WORDS = { 'عشره': 10, 'عشر': 10, 'عاشر': 10, 'عاشره': 10 };
  const TEENS = {
    'حداشر': 11, 'احداشر': 11, 'حدشر': 11, 'اتناشر': 12, 'اطناشر': 12, 'تناشر': 12, 'طناشر': 12, 'اتنشر': 12,
    'تلتاشر': 13, 'تلطاشر': 13, 'تلاتاشر': 13, 'تلاتطاشر': 13, 'تلتشر': 13,
    'اربعتاشر': 14, 'اربعطاشر': 14, 'اربعتشر': 14, 'خمستاشر': 15, 'خمسطاشر': 15, 'خمستشر': 15,
    'ستاشر': 16, 'سطاشر': 16, 'استاشر': 16, 'اسطاشر': 16, 'ستشر': 16,
    'سبعتاشر': 17, 'سبعطاشر': 17, 'سبعتشر': 17, 'تمنتاشر': 18, 'تمنطاشر': 18, 'تمانتاشر': 18, 'تمنتشر': 18,
    'تسعتاشر': 19, 'تسعطاشر': 19, 'تسعتشر': 19,
  };
  const TENS = {
    'عشرين': 20, 'عشرون': 20, 'ثلاثين': 30, 'ثلاثون': 30, 'تلاتين': 30,
    'اربعين': 40, 'اربعون': 40, 'خمسين': 50, 'خمسون': 50, 'ستين': 60, 'ستون': 60,
    'سبعين': 70, 'سبعون': 70, 'ثمانين': 80, 'ثمانون': 80, 'تمانين': 80, 'تسعين': 90, 'تسعون': 90,
  };
  const HUNDRED = new Set(['ميه', 'مايه']);

  function lex1(c) {
    if (c in UNITS) return { k: 'u', v: UNITS[c] };
    if (c in TEN_WORDS) return { k: 't10', v: 10 };
    if (c in TEENS) return { k: 'teen', v: TEENS[c] };
    if (c in TENS) return { k: 'tens', v: TENS[c] };
    if (HUNDRED.has(c)) return { k: 'h', v: 100 };
    return null;
  }
  function lex(tok) {
    if (tok == null) return null;
    if (/^\d+$/.test(tok)) return { k: 'd', v: parseInt(tok, 10) };
    const cands = tok.startsWith('ال') ? [tok, tok.slice(2)] : [tok];
    for (const c of cands) { const r = lex1(c); if (r) return r; }
    // speech engines add a sound at the end of a number now and then: "الخامسي", "ستاشره", "تلاتين"+"ا"
    for (const c of cands) {
      if (c.length >= 4 && /[يها]$/.test(c)) { const r = lex1(c.slice(0, -1)); if (r && r.k !== 'h' && !(r.k === 'u' && c.endsWith('ا'))) return r; }
    }
    return null;
  }

  function parseBelow100(t, i) {
    const a = lex(t[i]);
    if (!a || a.k === 'h' || a.k === 'd') return null;
    if (a.k !== 'u') return { value: a.v, end: i + 1 };
    const nx = t[i + 1] ? t[i + 1].replace(/^ال/, '') : '';
    if (nx === 'عشر' || nx === 'عشره') return { value: 10 + a.v, end: i + 2 };
    if (t[i + 1] === 'و' && t[i + 2]) {
      const b = lex(t[i + 2]);
      if (b && b.k === 'tens') return { value: a.v + b.v, end: i + 3 };
    }
    return { value: a.v, end: i + 1 };
  }

  // English: "sixteen", "twenty eight", "one hundred (and) nineteen", "third"
  const EN_UNITS = { one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9,
    first: 1, second: 2, third: 3, fourth: 4, fifth: 5, sixth: 6, seventh: 7, eighth: 8, ninth: 9 };
  const EN_TEENS = { ten: 10, eleven: 11, twelve: 12, thirteen: 13, fourteen: 14, fifteen: 15, sixteen: 16, seventeen: 17,
    eighteen: 18, nineteen: 19, tenth: 10, eleventh: 11, twelfth: 12, thirteenth: 13, fourteenth: 14, fifteenth: 15,
    sixteenth: 16, seventeenth: 17, eighteenth: 18, nineteenth: 19 };
  const EN_TENS = { twenty: 20, thirty: 30, forty: 40, fifty: 50, sixty: 60, seventy: 70, eighty: 80, ninety: 90,
    twentieth: 20, thirtieth: 30, fortieth: 40, fiftieth: 50 };
  function parseEnNumber(t, i) {
    let j = i, val = 0, any = false;
    if ((EN_UNITS[t[j]] || t[j] === 'a') && t[j + 1] === 'hundred') { val = (EN_UNITS[t[j]] || 1) * 100; j += 2; any = true; }
    else if (t[j] === 'hundred') { val = 100; j++; any = true; }
    if (any && t[j] === 'and' && (t[j + 1] in EN_UNITS || t[j + 1] in EN_TEENS || t[j + 1] in EN_TENS)) j++;
    if (t[j] in EN_TEENS) return { value: val + EN_TEENS[t[j]], end: j + 1 };
    if (t[j] in EN_TENS) {
      val += EN_TENS[t[j]]; j++;
      if (t[j] in EN_UNITS) { val += EN_UNITS[t[j]]; j++; }
      return { value: val, end: j };
    }
    if (t[j] in EN_UNITS) return { value: val + EN_UNITS[t[j]], end: j + 1 };
    return any ? { value: val, end: j } : null;
  }

  function parseNumber(t, i) {
    if (t[i] && /^[a-z]+$/.test(t[i])) return parseEnNumber(t, i);
    const a = lex(t[i]);
    if (!a) return null;
    if (a.k === 'd') return { value: a.v, end: i + 1 };
    if (a.k === 'h') {
      let val = 100, end = i + 1, j = end;
      if (t[j] === 'و') j++;
      const rest = parseBelow100(t, j);
      if (rest) { val += rest.value; end = rest.end; }
      return { value: val, end };
    }
    return parseBelow100(t, i);
  }

  // ------------------------------------------------------------------
  // Books
  // ------------------------------------------------------------------
  // [number, English name, Arabic display name, Arabic aliases, English aliases]
  const BOOK_DEFS = [
    [1, 'Genesis', 'التكوين', ['التكوين', 'تكوين'], ['genesis', 'gen']],
    [2, 'Exodus', 'الخروج', ['الخروج', 'خروج'], ['exodus', 'exod', 'exo']],
    [3, 'Leviticus', 'اللاويين', ['اللاويين', 'لاويين', 'اللاويون'], ['leviticus', 'lev']],
    [4, 'Numbers', 'العدد', ['سفر العدد'], ['numbers', 'num']],
    [5, 'Deuteronomy', 'التثنية', ['التثنية', 'تثنية'], ['deuteronomy', 'deut', 'dt']],
    [6, 'Joshua', 'يشوع', ['يشوع'], ['joshua', 'josh']],
    [7, 'Judges', 'القضاة', ['القضاة', 'قضاة'], ['judges', 'judg']],
    [8, 'Ruth', 'راعوث', ['راعوث'], ['ruth']],
    [9, '1 Samuel', 'صموئيل الأول', [], ['1 samuel', '1 sam']],
    [10, '2 Samuel', 'صموئيل الثاني', [], ['2 samuel', '2 sam']],
    [11, '1 Kings', 'الملوك الأول', [], ['1 kings', '1 kgs']],
    [12, '2 Kings', 'الملوك الثاني', [], ['2 kings', '2 kgs']],
    [13, '1 Chronicles', 'أخبار الأيام الأول', [], ['1 chronicles', '1 chron', '1 chr']],
    [14, '2 Chronicles', 'أخبار الأيام الثاني', [], ['2 chronicles', '2 chron', '2 chr']],
    [15, 'Ezra', 'عزرا', ['عزرا'], ['ezra']],
    [16, 'Nehemiah', 'نحميا', ['نحميا'], ['nehemiah', 'neh']],
    [17, 'Esther', 'أستير', ['أستير'], ['esther', 'esth']],
    [18, 'Job', 'أيوب', ['أيوب'], ['job']],
    [19, 'Psalms', 'المزامير', ['المزامير', 'مزامير', 'مزمور', 'المزمور'], ['psalms', 'psalm', 'psa', 'ps']],
    [20, 'Proverbs', 'الأمثال', ['الأمثال', 'أمثال'], ['proverbs', 'prov']],
    [21, 'Ecclesiastes', 'الجامعة', ['الجامعة', 'جامعة'], ['ecclesiastes', 'eccl', 'ecc']],
    [22, 'Song of Solomon', 'نشيد الأنشاد', ['نشيد الأنشاد'], ['song of solomon', 'song of songs', 'songs']],
    [23, 'Isaiah', 'إشعياء', ['إشعياء', 'إشعيا'], ['isaiah', 'isa']],
    [24, 'Jeremiah', 'إرميا', ['إرميا', 'إرمياء'], ['jeremiah', 'jer']],
    [25, 'Lamentations', 'مراثي إرميا', ['مراثي إرميا', 'مراثي', 'المراثي'], ['lamentations', 'lam']],
    [26, 'Ezekiel', 'حزقيال', ['حزقيال'], ['ezekiel', 'ezek']],
    [27, 'Daniel', 'دانيال', ['دانيال'], ['daniel', 'dan']],
    [28, 'Hosea', 'هوشع', ['هوشع'], ['hosea', 'hos']],
    [29, 'Joel', 'يوئيل', ['يوئيل'], ['joel']],
    [30, 'Amos', 'عاموس', ['عاموس'], ['amos']],
    [31, 'Obadiah', 'عوبديا', ['عوبديا'], ['obadiah', 'obad']],
    [32, 'Jonah', 'يونان', ['يونان'], ['jonah']],
    [33, 'Micah', 'ميخا', ['ميخا'], ['micah', 'mic']],
    [34, 'Nahum', 'ناحوم', ['ناحوم'], ['nahum', 'nah']],
    [35, 'Habakkuk', 'حبقوق', ['حبقوق'], ['habakkuk', 'hab']],
    [36, 'Zephaniah', 'صفنيا', ['صفنيا'], ['zephaniah', 'zeph']],
    [37, 'Haggai', 'حجي', ['حجي'], ['haggai', 'hag']],
    [38, 'Zechariah', 'زكريا', ['زكريا'], ['zechariah', 'zech']],
    [39, 'Malachi', 'ملاخي', ['ملاخي'], ['malachi', 'mal']],
    [40, 'Matthew', 'متى', ['متى'], ['matthew', 'matt', 'mt']],
    [41, 'Mark', 'مرقس', ['مرقس', 'مرقص'], ['mark', 'mk']],
    [42, 'Luke', 'لوقا', ['لوقا'], ['luke', 'lk']],
    [43, 'John', 'يوحنا', [], ['john', 'jn', 'jean']],          // ("Jean 3:15": Soniox's spelling of "John")
    [44, 'Acts', 'أعمال الرسل', ['أعمال الرسل', 'سفر الأعمال', 'الأعمال', 'أعمال'], ['acts']],
    [45, 'Romans', 'رومية', ['رومية', 'رومة'], ['romans', 'rom']],
    [46, '1 Corinthians', 'كورنثوس الأولى', [], ['1 corinthians', '1 cor']],
    [47, '2 Corinthians', 'كورنثوس الثانية', [], ['2 corinthians', '2 cor']],
    [48, 'Galatians', 'غلاطية', ['غلاطية'], ['galatians', 'gal']],
    [49, 'Ephesians', 'أفسس', ['أفسس'], ['ephesians', 'eph']],
    [50, 'Philippians', 'فيلبي', ['فيلبي', 'فيليبي', 'فلبي', 'فليبي', 'فليب', 'فيليب'], ['philippians', 'phil']],   // («فليب ٤»: as it is often heard)
    [51, 'Colossians', 'كولوسي', ['كولوسي'], ['colossians', 'col']],
    [52, '1 Thessalonians', 'تسالونيكي الأولى', [], ['1 thessalonians', '1 thess']],
    [53, '2 Thessalonians', 'تسالونيكي الثانية', [], ['2 thessalonians', '2 thess']],
    [54, '1 Timothy', 'تيموثاوس الأولى', [], ['1 timothy', '1 tim']],
    [55, '2 Timothy', 'تيموثاوس الثانية', [], ['2 timothy', '2 tim']],
    [56, 'Titus', 'تيطس', ['تيطس'], ['titus']],
    [57, 'Philemon', 'فليمون', ['فليمون'], ['philemon', 'phlm']],
    [58, 'Hebrews', 'العبرانيين', ['العبرانيين', 'عبرانيين'], ['hebrews', 'heb']],
    [59, 'James', 'يعقوب', ['يعقوب'], ['james', 'jas']],
    [60, '1 Peter', 'بطرس الأولى', [], ['1 peter', '1 pet']],
    [61, '2 Peter', 'بطرس الثانية', [], ['2 peter', '2 pet']],
    [62, '1 John', 'يوحنا الأولى', [], ['1 john', '1 jn']],
    [63, '2 John', 'يوحنا الثانية', [], ['2 john', '2 jn']],
    [64, '3 John', 'يوحنا الثالثة', [], ['3 john', '3 jn']],
    [65, 'Jude', 'يهوذا', ['يهوذا'], ['jude']],
    [66, 'Revelation', 'الرؤيا', ['الرؤيا', 'رؤيا', 'سفر الرؤيا', 'رؤيا يوحنا', 'الرؤية', 'سفر الرؤية'], ['revelation', 'revelations', 'rev']],
  ];

  // Books that share a base name and need "first/second/third" to tell apart.
  const NUMBERED = [
    { base: ['صموئيل'], map: { 1: 9, 2: 10 } },
    { base: ['الملوك', 'ملوك'], map: { 1: 11, 2: 12 } },
    { base: ['أخبار الأيام', 'أخبار أيام'], map: { 1: 13, 2: 14 } },
    { base: ['كورنثوس', 'كورنتوس', 'كورونثوس'], map: { 1: 46, 2: 47 } },
    { base: ['تسالونيكي'], map: { 1: 52, 2: 53 } },
    { base: ['تيموثاوس', 'تيموثاوث', 'تيموثيئوس'], map: { 1: 54, 2: 55 } },
    { base: ['بطرس'], map: { 1: 60, 2: 61 } },
    { base: ['يوحنا'], map: { 1: 62, 2: 63, 3: 64 }, fallback: 43 },
  ];

  const SINGLE_CHAPTER = new Set([31, 57, 63, 64, 65]);

  const ORDINAL_WORDS = {
    'اول': 1, 'الاول': 1, 'اولي': 1, 'الاولي': 1,
    'ثاني': 2, 'الثاني': 2, 'ثانيه': 2, 'الثانيه': 2, 'تاني': 2, 'التاني': 2, 'تانيه': 2, 'التانيه': 2,
    'ثالث': 3, 'الثالث': 3, 'ثالثه': 3, 'الثالثه': 3, 'تالت': 3, 'التالت': 3, 'تالته': 3, 'التالته': 3,
  };

  const CH_KW = new Set(['اصحاح', 'الاصحاح', 'اصحاحات', 'الاصحاحات', 'صحاح', 'الصحاح', 'فصل', 'الفصل', 'chapter', 'chapters', 'ch']);
  const V_KW = new Set(['عدد', 'العدد', 'اعداد', 'الاعداد', 'ايه', 'الايه', 'ايات', 'الايات', 'العددين', 'عددين', 'الايتين', 'verse', 'verses', 'v', 'vv']);
  // Words that come just before a book name ("سفر إرميا", "رسالة رومية", "إنجيل يوحنا"): with one of them, a
  // slightly misheard book name still counts.
  const BOOK_CUES = new Set(['سفر', 'رساله', 'انجيل', 'مزمور', 'المزمور', 'نبوه', 'نبوات', 'رسالته', 'بسفر', 'برساله', 'وسفر', 'ورساله']);
  const RANGE_KW = new Set(['الي', 'لحد', 'حتي', 'لغايه', 'ل', 'لعند', 'to', 'through', 'thru']);
  const FILLER = new Set(['من', 'في', 'رقم', 'و', 'ف', 'ب', 'علي', 'عند', 'ال', 'and', 'of']);
  // "لآخر الأصحاح" / "لحد نهاية الأصحاح": range to the last verse of the chapter
  const END_WORDS = new Set(['اخر', 'الاخر', 'نهايه', 'النهايه', 'end']);
  const END = -1;
  const BEFORE_FILLER = new Set(['رساله', 'الرساله', 'بولس', 'الرسول', 'الي', 'اهل', 'سفر', 'ل', 'في', 'من', 'و', 'انجيل', 'رسالته',
    'of', 'the', 'in', 'book', 'gospel']);
  // "we'll read Genesis": a book named for reading. Its chapter and verse may come a few words later, after words
  // like «هشوف» («هنقرأ صموئيل الأول، هشوف. من أصحاح 1، عدد 15»), and then they are that book's, not the screen's.
  // (A book name with no such word before it is often a person, «يعقوب قال لأبوه، عدد 19», so it does not count.)
  const READ_CUES = new Set(['هنقرا', 'نقرا', 'بنقرا', 'هقرا', 'اقرا', 'اقروا', 'هنفتح', 'نفتح', 'افتح', 'افتحوا', 'فاتحين',
    'read', 'reading', 'turn', 'open']);
  // English book names that are also everyday words ("my job 2 years ago") need chapter AND verse
  const EN_RISKY = new Set([18, 41, 44, 4]);   // Job, Mark, Acts, Numbers

  // Build alias index: first token -> [{toks, book|numbered}]
  const aliasIndex = new Map();
  const bookFirstWords = new Set();
  function addAlias(str, target) {
    const toks = normalize(str).split(' ').filter(Boolean);
    if (!toks.length) return;
    if (!aliasIndex.has(toks[0])) aliasIndex.set(toks[0], []);
    aliasIndex.get(toks[0]).push({ toks, target });
    bookFirstWords.add(toks[0]);
  }
  for (const [num, , , ar, en] of BOOK_DEFS) {
    for (const a of ar) addAlias(a, { book: num });
    for (const a of en) addAlias(a, { book: num });
  }
  for (const g of NUMBERED) for (const b of g.base) addAlias(b, { numbered: g });
  for (const list of aliasIndex.values()) list.sort((a, b) => b.toks.length - a.toks.length);

  const BOOKS = BOOK_DEFS.map(([num, en, ar]) => ({ num, en, ar }));

  // ------------------------------------------------------------------
  // Tokenizing (with Arabic prefix splitting: و ل ب ف لل)
  // ------------------------------------------------------------------
  function isKnown(w) {
    return !!lex(w) || CH_KW.has(w) || V_KW.has(w) || RANGE_KW.has(w) || END_WORDS.has(w) || bookFirstWords.has(w) || (w in ORDINAL_WORDS);
  }
  function splitLBF(w) {
    if (w.length > 3 && w.startsWith('لل') && isKnown('ال' + w.slice(2))) return ['ل', 'ال' + w.slice(2)];
    for (const p of ['ل', 'ب', 'ف']) {
      if (w.length > 2 && w[0] === p && isKnown(w.slice(1))) return [p, w.slice(1)];
    }
    return null;
  }
  function splitPrefix(w) {
    if (isKnown(w)) return [w];
    if (w.length > 4 && w.startsWith('ال') && bookFirstWords.has(w.slice(2))) return [w.slice(2)];
    if (w.length > 2 && w[0] === 'و') {
      const r = w.slice(1);
      if (isKnown(r)) return ['و', r];
      const r2 = splitLBF(r);
      if (r2) return ['و', ...r2];
    }
    return splitLBF(w) || [w];
  }
  const EN_ORD = { first: '1', second: '2', third: '3', i: '1', ii: '2', iii: '3' };
  const EN_NUMBERED = new Set(['samuel', 'kings', 'chronicles', 'corinthians', 'thessalonians', 'timothy', 'peter', 'john']);
  // «إيه» / «ايه» is Egyptian for "what"; a verse is written «آية» («الآية», «اية», «آيه»). Once the spelling is evened
  // out both are «ايه», and "شكله ايه؟ … واحد" would be "verse one": so "what" is taken out first.
  const WHAT = /(^|[^ء-ي])[وفب]?[إأا]يه(?![ء-ي])/g;
  function tokenize(text) {
    const out = [];
    text = String(text || '').replace(DIACRITICS, '').replace(WHAT, '$1 ');
    for (const w of normalize(text).split(' ')) if (w) out.push(...splitPrefix(w));
    for (let i = 0; i < out.length; i++) {
      if (/^\d+$/.test(out[i]) && /^(st|nd|rd|th)$/.test(out[i + 1] || '')) out.splice(i + 1, 1);   // 1st -> 1
      if (EN_ORD[out[i]] && EN_NUMBERED.has(out[i + 1])) out[i] = EN_ORD[out[i]];                      // first john -> 1 john
    }
    // a number heard in two pieces after «عدد» or «اصحاح» (the 4 Dec evening service through Google: «اعمال الرسل الاصح
    // سبعه عدد الت سعه», Acts 7:9): together again, when neither piece is a word of a reference and the two are a number
    for (let i = 1; i + 1 < out.length; i++) {
      if ((V_KW.has(out[i - 1]) || CH_KW.has(out[i - 1])) && !isKnown(out[i]) && !isKnown(out[i + 1]) && lex(out[i] + out[i + 1])) out.splice(i, 2, out[i] + out[i + 1]);
    }
    return out;
  }

  // ------------------------------------------------------------------
  // Reference parsing
  // ------------------------------------------------------------------
  function skip(t, j, set, max) {
    let n = 0;
    while (j < t.length && set.has(t[j]) && n < max) { j++; n++; }
    return j;
  }

  function ordinalValue(tok) {
    if (tok in ORDINAL_WORDS) return ORDINAL_WORDS[tok];
    if (tok === '1' || tok === '2' || tok === '3') return parseInt(tok, 10);
    return null;
  }

  // Try to match a book name starting at i. minIdx = first index not yet consumed.
  function matchBookAt(t, i, minIdx) {
    const list = aliasIndex.get(t[i]);
    if (!list) return null;
    for (const al of list) {
      let ok = true;
      for (let k = 0; k < al.toks.length; k++) if (t[i + k] !== al.toks[k]) { ok = false; break; }
      if (!ok) continue;
      const end = i + al.toks.length;
      if (al.target.book) {
        // English numbered aliases already include the digit ("1 john").
        return { book: al.target.book, start: i, end };
      }
      const g = al.target.numbered;
      // ordinal right after: "كورنثوس الاولى", "صموئيل الاول"
      const after = t[end] in ORDINAL_WORDS ? ORDINAL_WORDS[t[end]] : null;
      if (after && g.map[after]) return { book: g.map[after], start: i, end: end + 1 };
      // ordinal before: "الرسالة الاولى الى اهل كورنثوس", "١ كورنثوس", "اول صموئيل"
      // (not across the word «إنجيل»: "… عدد ٣. إنجيل يوحنا" is the Gospel, not 3 John)
      let j = i - 1, steps = 0, gospel = false;
      while (j >= minIdx && steps < 5 && BEFORE_FILLER.has(t[j])) { if (t[j] === 'انجيل' || t[j] === 'gospel') gospel = true; j--; steps++; }
      if (j >= minIdx && !gospel) {
        const ov = ordinalValue(t[j]);
        const prev = t[j - 1];
        if (ov && g.map[ov] && !(prev && (CH_KW.has(prev) || V_KW.has(prev)))) {
          return { book: g.map[ov], start: j, end };
        }
      }
      if (g.fallback) return { book: g.fallback, start: i, end };
      return null;
    }
    return null;
  }

  // A book name the speech engine spelled a little wrong: "يوحن", "كورينثوس", "ارميه", "يومية" (رومية).
  // How much is believed depends on what is around it, so everyday words don't turn into references:
  //   a book word before it ("سفر", "رسالة", "إنجيل")        -> a loose match is enough, then a chapter number
  //   no book word, one letter out in a name of 5+ letters    -> the chapter word after it ("حبقوك الاصحاح 3"),
  //                                                              or chapter and verse at once ("لحبقوك 3 17")
  //   no book word, the same consonants only ("نحوم")         -> chapter and verse at once, and that verse must exist
  // («شوية» is one letter from «الرؤية»: a 4-letter name, so it is not believed without a book word.)
  let fuzzyBooks = null;
  // «مزمور» as the speech model on this PC often writes it; believed only with the psalm's number straight after.
  // «جون» is "John" said the English way: with chapter and verse straight after ("جون 3:14") it is the Gospel for
  // certain (the third value); with a chapter alone it is a guess like the others.
  // «في فيلبي ٤ عدد ١» has been written «في ليبيا 4 عدد واحد»: with chapter and verse straight after, it is the letter.
  // «فليمون ١: ٥» has been written «في لمون 1:5» (18 Nov 2026): the same way, only with chapter and verse straight after.
  const HEARD_AS = [['مضمون', 19], ['جون', 43, true], ['ليبيا', 50, true], ['لمون', 57, true]];
  function buildFuzzyBooks() {
    fuzzyBooks = [];
    for (const [num, , disp, ar] of BOOK_DEFS) {
      const seen = new Set();
      for (const a of ar.concat([disp])) {
        const toks = normalize(a).split(' ').filter(Boolean);
        if (!toks.length || seen.has(toks.join(' '))) continue;
        seen.add(toks.join(' '));
        if (NUMBERED.some(g => g.map[1] === num || g.map[2] === num || g.map[3] === num)) continue;   // via NUMBERED below
        fuzzyBooks.push({ toks, target: { book: num } });
      }
    }
    for (const g of NUMBERED) for (const b of g.base) fuzzyBooks.push({ toks: normalize(b).split(' '), target: { numbered: g } });
    for (const [w, num, plain] of HEARD_AS) fuzzyBooks.push({ toks: [w], target: { book: num }, heard: true, plain: !!plain });
  }
  const unAl = w => w.replace(/^(?:و|ف|ب|ل)?(?:ال|لل)(?=...)/, '');
  // "لحبقوق", "بيوحنا", "والرؤيا": the name without a joined-on و / ف / ب / ل and «ال»
  const bareName = w => w.replace(/^[وفبل]?(?:ال|لل)?(?=....)/, '');
  function editDist(a, b) {
    const d = [];
    for (let i = 0; i <= a.length; i++) d.push([i]);
    for (let j = 1; j <= b.length; j++) d[0][j] = j;
    for (let i = 1; i <= a.length; i++) for (let j = 1; j <= b.length; j++) d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    return d[a.length][b.length];
  }
  function fuzzyTokEq(a, b) {
    if (a === b) return true;
    const x = unAl(a), y = unAl(b);
    if (x === y && x.length >= 3) return true;
    if (y.length >= 4 && lev1(x, y)) return true;
    const sx = skel(x), sy = skel(y);
    return sy.length >= 3 && (sx === sy || (sy.length >= 4 && lev1(sx, sy)));
  }
  const NOT_BOOK = new Set(['من', 'في', 'علي', 'الي', 'عن', 'مع', 'ده', 'دي', 'هو', 'هي', 'انا', 'احنا', 'انت', 'كان', 'يا', 'اللي', 'الله', 'الرب', 'يسوع', 'المسيح']);
  function fuzzyBookAt(t, i, minIdx) {
    const w = t[i];
    if (!w || w.length < 3 || !/^[ء-ي]+$/.test(w) || NOT_BOOK.has(w) || lex(w) || CH_KW.has(w) || V_KW.has(w) ||
        RANGE_KW.has(w) || FILLER.has(w) || BOOK_CUES.has(w) || END_WORDS.has(w) || (w in ORDINAL_WORDS)) return null;
    if (!fuzzyBooks) buildFuzzyBooks();
    let p = i - 1;
    while (p >= minIdx && (FILLER.has(t[p]) || t[p] === 'ال')) p--;
    const cue = p >= minIdx ? [t[p], unAl(t[p]), 'ال' + unAl(t[p])].find(x => BOOK_CUES.has(x)) : null;
    const cued = !!cue;
    // the word before says what kind of book it is: a misheard name must fit it
    const kind = !cue ? null : /انجيل/.test(cue) ? 'gospel' : /رسال/.test(cue) ? 'epistle' : /مزمور/.test(cue) ? 'psalm' : /سفر|نبو/.test(cue) ? 'book' : null;
    const fits = b => !kind || (kind === 'gospel' ? b >= 40 && b <= 43 : kind === 'epistle' ? b >= 45 && b <= 65
      : kind === 'psalm' ? b === 19 : !(b >= 40 && b <= 43) && !(b >= 45 && b <= 65));
    let best = null;
    for (const fb of fuzzyBooks) {
      const n = fb.toks.length;
      const g0 = fb.target.numbered;
      const books = fb.target.book ? [fb.target.book] : Object.values(g0.map).concat(g0.fallback ? [g0.fallback] : []);
      if (!books.some(fits)) continue;
      let ok = true, sure = !fb.heard, same = true;      // sure: the letters fit; same: the consonants are the same
      for (let k = 0; k < n; k++) {
        const a0 = t[i + k], b = fb.toks[k];
        if (!a0) { ok = false; break; }
        const a1 = bareName(a0);
        if (fb.heard) { if (a0 !== b && a1 !== b) ok = false; continue; }
        const a = fuzzyTokEq(a0, b) ? a0 : fuzzyTokEq(a1, b) ? a1 : null;
        if (!a) { ok = false; break; }
        const x = unAl(a), y = unAl(b);
        const sk = skel(y).length >= 3 && skel(a1) === skel(y);
        if (!sk && a !== b) same = false;
        if (cued || a === b) continue;
        if ((y.length >= 4 && x === y) || (y.length >= 5 && lev1(x, y))) continue;
        if (n === 1 && sk && Math.abs(a1.length - y.length) <= 1) { sure = false; continue; }
        ok = false; break;
      }
      if (!ok) continue;
      // several names fit: the longest; then the one with the same consonants ("يوحان" is يوحنا, not يونان); then a
      // numbered book (it reads the «الأولى» after it); then the nearest spelling ("نحوم": ناحوم, not نحميا)
      const numbered = !!fb.target.numbered;
      const dist = editDist(bareName(unAl(t[i])), unAl(fb.toks[0]));
      const rank = [n, same ? 1 : 0, numbered ? 1 : 0, -dist];
      let better = !best;
      for (let k = 0; best && k < rank.length; k++) { if (rank[k] !== best.rank[k]) { better = rank[k] > best.rank[k]; break; } }
      if (better) best = { fb, n, rank, sure };
    }
    if (!best) {
      // "الصومين الأول إصحاح ٣": sounds like one of the numbered books, then its number and the chapter word.
      // A guess: it makes a card to check, never goes on screen by itself.
      const ord = t[i + 1] in ORDINAL_WORDS ? ORDINAL_WORDS[t[i + 1]] : null;
      if (cued || !ord || !isChapterWord(t[i + 2]) || !parseNumber(t, skip(t, i + 3, FILLER, 1))) return null;
      const s = skel(bareName(w));
      for (const g of NUMBERED) {
        if (!g.map[ord]) continue;
        for (const b of g.base) {
          const bt = normalize(b).split(' ');
          const sb = bt.length === 1 ? skel(bt[0]) : '';
          if (sb.length >= 3 && s[0] === sb[0] && (s === sb || lev1(s, sb))) return { book: g.map[ord], start: i, end: i + 2, cued: false, fuzzy: true, sure: true, probable: true };
        }
      }
      return null;
    }
    const end = i + best.n;
    const tg = best.fb.target;
    const res = (book, start, e, c) => (fits(book) ? { book, start, end: e, cued: c, fuzzy: true, sure: best.sure, heard: !!best.fb.heard, plain: !!best.fb.plain } : null);
    if (tg.book) return res(tg.book, i, end, cued);
    const g = tg.numbered;
    const after = t[end] in ORDINAL_WORDS ? ORDINAL_WORDS[t[end]] : null;
    if (after && g.map[after]) return res(g.map[after], i, end + 1, cued);
    let j = i - 1, steps = 0, gospel = false;
    while (j >= minIdx && steps < 5 && BEFORE_FILLER.has(t[j])) { if (t[j] === 'انجيل' || t[j] === 'gospel') gospel = true; j--; steps++; }
    if (j >= minIdx && !gospel) { const ov = ordinalValue(t[j]); if (ov && g.map[ov]) return res(g.map[ov], j, end, true); }
    if (g.fallback) return res(g.fallback, i, end, cued);
    return null;
  }
  // "الأصحاح" as speech engines write it: "الإصحاحة", "اصحاحا", "الاصحاف", "الاسحاق"
  const CH_SKEL = 'اسحح';
  function isChapterWord(w) {
    if (!w) return false;
    if (CH_KW.has(w)) return true;
    if (w.length < 4 || !/^[ء-ي]+$/.test(w)) return false;
    const x = unAl(w);
    if (w === 'الاصح') return true;       // «الأصحاح الرابع» said fast is written «الأصح رابع» (every caller wants a number after it)
    if (x === 'اصحاح' || x === 'اصحاحات' || x === 'صفحه' || (x.length >= 4 && lev1(x, 'اصحاح'))) return true;
    const s = skel(x);
    return s.length >= 4 && (s === CH_SKEL || lev1(s, CH_SKEL));
  }
  // "العدد" as speech engines write it: "عدده", "اعدد", "العدده" (only used when a number follows)
  function isVerseWordLoose(w) {
    if (!w || V_KW.has(w)) return !!w;
    if (w.length > 7 || !/^[ء-ي]+$/.test(w)) return false;
    const x = unAl(w).replace(/^[وبل](?=..)/, '');
    return /^ا?عدد[اهو]?$/.test(x);
  }

  function parseRange(t, k) {
    if (t[k] === 'و') {
      // "عدد ١٦ و ١٧" -> 16-17 (only when the second number follows directly)
      const n = parseNumber(t, k + 1);
      return n ? { value: n.value, end: n.end, consecutiveOnly: true } : null;
    }
    if (!RANGE_KW.has(t[k])) return null;
    let j = k + 1;
    if (t[j] === 'ال') j++;
    if (END_WORDS.has(t[j])) {
      let end = j + 1;
      if (CH_KW.has(t[end])) end++;
      return { value: END, end };
    }
    if (V_KW.has(t[j])) j++;
    const n = parseNumber(t, j);
    return n ? n : null;
  }
  function rangeOk(rg, verse) {
    if (!rg) return false;
    if (rg.value === END) return true;
    if (rg.consecutiveOnly) return rg.value === verse + 1;
    return rg.value > verse;
  }

  // chapter/verse after the book name. opts.fuzzy: the book name was misheard, so the chapter word (or a book
  // word before the name, opts.cued) is required.
  // A book's name misheard by up to two letters, in the plain shape of a reference: «برانين 13 عدد 8» for «عبرانيين 13 عدد
  // 8» (12 Dec 2026, through Sameh's AI Speech Model: verse 8 of the chapter named a minute before, John 7, went up in its
  // place). Only a name of five letters or more, right before «<chapter> عدد <verse>», and only when that verse exists
  // (strict). A guess: a card to check, never on the screen by itself.
  function nearBookAt(t, i, minIdx) {
    const w = t[i];
    if (i < minIdx || !w || !/^[ء-ي]{4,}$/.test(w) || lex(w) || FILLER.has(w) || NOT_BOOK.has(w) || CH_KW.has(w) || V_KW.has(w) ||
        !/^\d{1,3}$/.test(t[i + 1] || '') || !V_KW.has(t[i + 2]) || !/^\d{1,3}$/.test(t[i + 3] || '')) return null;
    if (!fuzzyBooks) buildFuzzyBooks();
    const xs = [unAl(w), bareName(unAl(w))];        // («برانين»: its «ب» is part of the name, not «بـ»)
    let best = null;
    for (const fb of fuzzyBooks) {
      if (fb.toks.length !== 1 || fb.heard || !fb.target.book) continue;
      const y = unAl(fb.toks[0]);
      if (y.length < 5) continue;
      const d = Math.min(...xs.map(x => editDist(x, y)));
      if (d <= 2 && (!best || d < best.d)) best = { book: fb.target.book, d };
    }
    return best ? { book: best.book, start: i, end: i + 1, cued: false, fuzzy: true, sure: true, probable: true, near: true } : null;
  }
  function parseAfter(t, j, book, opts) {
    const single = SINGLE_CHAPTER.has(book);
    j = skip(t, j, FILLER, 2);
    let chapKw = false, strict = false, guess = false;
    if (isChapterWord(t[j])) {
      if (opts && opts.fuzzy && !opts.cued && !opts.sure) guess = true;   // the same consonants and the chapter word: a guess
      chapKw = true; j = skip(t, j + 1, FILLER, 1);
    } else if (opts && opts.fuzzy && !opts.cued) {
      // no book word before, no chapter word after: chapter and verse must follow at once ("لحبقوك 3 17",
      // "ليبيا 4 عدد واحد"), or, for a psalm, its number ("مزمون 46"). The caller then checks that the verse exists.
      const a = parseNumber(t, j);
      const kv = a ? skip(t, a.end, FILLER, 2) : -1;
      if (!a || !(book === 19 || parseNumber(t, a.end) || (V_KW.has(t[kv]) && parseNumber(t, skip(t, kv + 1, FILLER, 1))))) return null;
      if (opts.heard && !opts.plain && a.value === 1) return null;        // «مضمون واحد» is said every day
      strict = true;
    } else if (V_KW.has(t[j]) && single) {
      const n = parseNumber(t, skip(t, j + 1, FILLER, 1));
      if (!n) return null;
      const r = { chapter: 1, verse: n.value, verseEnd: null, end: n.end };
      takeRange(t, r);
      return r;
    } else if (V_KW.has(t[j])) {
      // «يوحنا الآية 3:16», "John verse 3:16": the verse word said loosely before chapter and verse (both numbers needed;
      // else «الآية 3» was taken as verse 3 of the chapter on the screen)
      const a = parseNumber(t, skip(t, j + 1, FILLER, 1)), b = a && parseNumber(t, a.end);
      if (!b) return null;
      const r = { chapter: a.value, verse: b.value, verseEnd: null, end: b.end };
      takeRange(t, r);
      return r;
    }
    const n1 = parseNumber(t, j);
    if (!n1) return null;
    const r = { chapter: n1.value, verse: null, verseEnd: null, end: n1.end };
    let k = n1.end;
    const k2 = skip(t, k, FILLER, 2);
    if (V_KW.has(t[k2])) {
      const n2 = parseNumber(t, skip(t, k2 + 1, FILLER, 1));
      if (n2) { r.verse = n2.value; r.end = n2.end; if (t[k2 - 1] === 'من') r.from = true; }
    } else {
      const n2 = parseNumber(t, k);   // direct: "يوحنا 3 16", "رومية ثمانية ثمانية وعشرين"
      if (n2) { r.verse = n2.value; r.end = n2.end; }
      else if (t[k] === 'من' || (t[k] === 'و' && t[k + 1] === 'من')) {
        // "يوحنا واحد من واحد لغايه 24" / "يوحنا 3 من 16 الى 18" / "من الاول لغاية 10"
        const j = t[k] === 'من' ? k + 1 : k + 2;
        const n3 = parseNumber(t, j);
        if (n3) { r.verse = n3.value; r.end = n3.end; r.from = true; }
      } else if (isVerseWordLoose(t[k2])) {
        // "العدد" misheard ("عدده", "اعدد") — believable only because a number follows straight away
        const n3 = parseNumber(t, k2 + 1);
        if (n3) { r.verse = n3.value; r.end = n3.end; }
      }
    }
    if (r.verse != null) takeRange(t, r);
    if (r.verseEnd != null) r.from = false;       // ("من ٣ إلى ١٧" is a passage with an end; "من عدد ٣" alone a reading from there)
    if (single && !chapKw && r.verse == null) { r.verse = r.chapter; r.chapter = 1; }
    if (strict) r.strict = true;
    if (guess) r.guess = true;
    return r;
  }
  // "... لعدد ٣٠": a range end. A range end smaller than the start ("من عدد ٢٨ لعدد ٣") was misheard —
  // usually a tens word heard as a unit (تلاتين -> تلاتة) — so it becomes ٣٠, and its words are used up
  // either way (they must not turn into a separate reference).
  function takeRange(t, r) {
    const rg = parseRange(t, r.end);
    if (!rg) return;
    if (rangeOk(rg, r.verse)) { r.verseEnd = rg.value; r.end = rg.end; return; }
    if (rg.consecutiveOnly || bookFirstWords.has(t[rg.end])) return;
    r.end = rg.end;
    if (rg.value > 0 && rg.value < 10 && rg.value * 10 > r.verse) r.verseEnd = rg.value * 10;
  }

  // verse/chapter BEFORE the book: "العدد ١٦ من الاصحاح الثالث من انجيل يوحنا"
  function parseBefore(t, bookStart, minIdx, book) {
    const lo = Math.max(minIdx, bookStart - 12);
    const reachesBook = (idx) => skip(t, idx, BEFORE_FILLER, 4) === bookStart;
    for (let c = bookStart - 2; c >= lo; c--) {
      if (!CH_KW.has(t[c])) continue;
      const n = parseNumber(t, t[c + 1] === 'of' ? c + 2 : c + 1);         // ("chapter 37 of Ezekiel", "the chapter of 37 Ezekiel")
      if (!n || !reachesBook(n.end)) continue;
      const r = { chapter: n.value, verse: null, verseEnd: null, start: c };
      for (let v = c - 2; v >= lo; v--) {
        if (!V_KW.has(t[v])) continue;
        const n2 = parseNumber(t, v + 1);
        if (n2 && skip(t, n2.end, FILLER, 2) === c) { r.verse = n2.value; r.start = v; }
        break;
      }
      return r;
    }
    if (SINGLE_CHAPTER.has(book)) {
      for (let v = bookStart - 2; v >= lo; v--) {
        if (!V_KW.has(t[v])) continue;
        const n = parseNumber(t, v + 1);
        if (n && reachesBook(n.end)) return { chapter: 1, verse: n.value, verseEnd: null, start: v };
      }
    }
    return null;
  }

  // Context-only references (no book named): "الاصحاح الخامس عدد ٣", "عدد ٢٨"
  function parseContextAt(t, i) {
    if (isChapterWord(t[i]) && (CH_KW.has(t[i]) || /^\d+$/.test(t[i + 1] || '') || lex(t[i + 1]))) {
      const n = parseNumber(t, i + 1);
      if (!n) return null;
      const r = { chapter: n.value, verse: null, verseEnd: null, start: i, end: n.end };
      const k = skip(t, n.end, FILLER, 2);
      if (V_KW.has(t[k])) {
        const n2 = parseNumber(t, k + 1);
        if (n2) { r.verse = n2.value; r.end = n2.end; takeRange(t, r); }   // («أصحاح 1، عدد 15 لغاية 20»)
      }
      return r.verse != null ? r : null;   // chapter alone is too vague without a book
    }
    if (V_KW.has(t[i])) {
      const n = parseNumber(t, i + 1);
      if (!n) return null;
      const r = { chapter: null, verse: n.value, verseEnd: null, start: i, end: n.end };
      const rg = parseRange(t, n.end);
      if (rangeOk(rg, r.verse)) { r.verseEnd = rg.value; r.end = rg.end; }
      else if (t[i - 1] === 'من') r.from = true;      // "هنقرأ من عدد ٣": a reading that starts there
      else if (RANGE_KW.has(t[i - 1]) && t[i - 1] !== 'ل') r.upTo = true;   // «هنقرأ لغاية عدد 18»: where the reading on the screen ends
      // «103 عدد 3» with no book named: only the Psalms have a chapter 103 (the word «مزمور» was missed)
      const before = /^\d{1,3}$/.test(t[i - 1] || '') ? +t[i - 1] : 0;
      if (before > 66 && before <= 150) { r.psalm = before; r.start = i - 1; }
      // «… 13 عدد 8» after a word that is no book's name (a name misheard): chapter 13 of the book being read, and only a
      // card to check (12 Dec 2026: «برانين 13 عدد 8», Hebrews 13:8, put up verse 8 of the chapter named before, John 7:8).
      // (A number with no word before it, «4 عدد 6» in a psalm, is left alone, as are the verse before in a reading,
      // «عدد 15 عدد 16», and the end of a range.)
      else if (before >= 1 && before <= 66 && /^[ء-ي]{3,}$/.test(t[i - 2] || '') && !V_KW.has(t[i - 2]) && !CH_KW.has(t[i - 2]) &&
               !RANGE_KW.has(t[i - 2]) && !FILLER.has(t[i - 2])) { r.chapter = before; r.start = i - 1; r.unsure = true; }
      return r;
    }
    return null;
  }

  /**
   * Find references in a token array.
   * Returns [{book|null, chapter|null, verse|null, verseEnd|null, start, end, kind:'reference'|'context'}]
   */
  function findRefs(t) {
    const refs = [];
    let consumed = 0;
    const occupied = [];
    const named = [];        // books named for reading with no chapter after them (READ_CUES)
    for (let i = 0; i < t.length; i++) {
      if (i < consumed) continue;
      let m = matchBookAt(t, i, consumed);
      if (!m) m = fuzzyBookAt(t, i, consumed);
      if (!m) m = nearBookAt(t, i, consumed);
      if (!m) {
        // a name the speech model wrote as two words, the second a scrap of one or two letters («غلط يا خمسة واحد» for
        // «غلاطية ٥: ١»: the model on an Intel laptop, 1 Dec 2026): read as one word, with the same rule as a misheard
        // name (chapter and verse straight after, and that verse must exist)
        if (!/^[ء-ي]{3,}$/.test(t[i] || '') || !/^[ء-ي]{1,2}$/.test(t[i + 1] || '')) continue;
        const j = t.slice(0, i).concat([t[i] + t[i + 1]], t.slice(i + 2));
        const m2 = fuzzyBookAt(j, i, consumed);
        const r2 = m2 && m2.end === i + 1 && !m2.cued ? parseAfter(j, m2.end, m2.book, m2) : null;
        if (!r2 || !r2.strict || r2.verse == null) continue;
        refs.push({ book: m2.book, chapter: r2.chapter, verse: r2.verse, verseEnd: r2.verseEnd, start: i, end: r2.end + 1, kind: 'reference', strict: true });
        consumed = r2.end + 1; occupied.push([i, r2.end + 1]); i = r2.end;
        continue;
      }
      let r = parseAfter(t, m.end, m.book, m.fuzzy ? m : null);
      if (r && EN_RISKY.has(m.book) && /^[a-z]/.test(t[m.start]) && r.verse == null) r = null;
      if (r && r.strict && r.verse == null && m.book !== 19) r = null;
      if (r) {
        const ref = { book: m.book, chapter: r.chapter, verse: r.verse, verseEnd: r.verseEnd, start: m.start, end: r.end, kind: 'reference' };
        if (r.from && r.verse != null) ref.from = true;                          // (a reading that starts at this verse)
        if (r.strict) ref.strict = true;                                         // (the verse must exist)
        if (m.probable || (m.heard && !(m.plain && r.verse != null)) || r.guess || (r.strict && r.verse == null)) ref.probable = true;   // (a guess: a card to check)
        refs.push(ref);
        consumed = r.end; occupied.push([m.start, r.end]); i = r.end - 1;
        continue;
      }
      const b = m.fuzzy ? null : parseBefore(t, m.start, consumed, m.book);
      if (b) {
        refs.push({ book: m.book, chapter: b.chapter, verse: b.verse, verseEnd: null, start: b.start, end: m.end, kind: 'reference' });
        consumed = m.end; occupied.push([b.start, m.end]); i = m.end - 1;
        continue;
      }
      if (!m.fuzzy && !m.probable && !(EN_RISKY.has(m.book) && /^[a-z]/.test(t[m.start])) &&
          t.slice(Math.max(0, m.start - 3), m.start).some(w => READ_CUES.has(w) || BOOK_CUES.has(w))) named.push(m);
      i = m.end - 1;
    }
    // context refs in the gaps
    const inOcc = (s, e) => occupied.some(([a, b]) => s < b && e > a);
    for (let i = 0; i < t.length; i++) {
      const r = parseContextAt(t, i);
      if (!r || inOcc(r.start, r.end)) continue;
      const ref = { book: null, chapter: r.chapter, verse: r.verse, verseEnd: r.verseEnd, start: r.start, end: r.end, kind: 'context' };
      // the book named for reading a few words before («هنقرأ تكوين. من. عدد 2 لغاية 3»): that book, not the screen's
      const nb = r.psalm ? null : named.filter(m => m.end <= r.start && r.start - m.end <= 4 && !inOcc(m.end, r.start)).pop();
      if (nb) Object.assign(ref, { book: nb.book, kind: 'reference', named: true });
      if (r.from) ref.from = true;
      if (r.upTo && !nb) ref.upTo = true;
      if (r.unsure && !nb) ref.probable = true;
      // (a guess: a card to check, unless the Psalms are what is being read: see Detector._accept)
      if (r.psalm) Object.assign(ref, { book: 19, chapter: r.psalm, kind: 'reference', strict: true, psalmGuess: true, from: false });
      refs.push(ref);
      occupied.push([r.start, r.end]);
      i = r.end - 1;
    }
    refs.sort((a, b) => a.start - b.start);
    return refs;
  }

  // ------------------------------------------------------------------
  // Bible
  // ------------------------------------------------------------------
  class Bible {
    // raw: [{abbrev, chapters:[[verse,...],...]}, ...] in canonical 66-book order
    constructor(raw) {
      if (!Array.isArray(raw) || raw.length < 66) throw new Error('Bible data must have 66 books');
      this.books = raw.slice(0, 66).map(b => (b.chapters || b).map(ch => ch.map(cleanVerse)));
      for (const [k, text] of Object.entries(VERSE_PATCHES)) {
        const [b, c, v] = k.split(':').map(Number);
        const ch = (this.books[b - 1] || [])[c - 1];
        if (ch && ch[v - 1] != null && normalize(ch[v - 1]).length < 3) ch[v - 1] = text;
      }
      // does this copy carry tashkeel? (sample a few verses)
      const sample = [this.verse(1, 1, 1), this.verse(43, 3, 16), this.verse(19, 23, 1)].join(' ');
      const marks = (sample.match(/[\u064B-\u0652]/g) || []).length;
      const letters = (sample.match(/[\u0621-\u064A\u0671]/g) || []).length || 1;
      this.hasTashkeel = marks / letters > 0.2;
    }
    chapterCount(b) { return (this.books[b - 1] || []).length; }
    verseCount(b, c) { return ((this.books[b - 1] || [])[c - 1] || []).length; }
    verse(b, c, v) { const ch = (this.books[b - 1] || [])[c - 1]; return ch && ch[v - 1] != null ? ch[v - 1] : null; }
    valid(b, c, v) { return c >= 1 && c <= this.chapterCount(b) && (v == null || (v >= 1 && v <= this.verseCount(b, c))); }
    next(b, c, v) {
      if (v < this.verseCount(b, c)) return { book: b, chapter: c, verse: v + 1 };
      if (c < this.chapterCount(b)) return { book: b, chapter: c + 1, verse: 1 };
      if (b < 66) return { book: b + 1, chapter: 1, verse: 1 };
      return null;
    }
    prev(b, c, v) {
      if (v > 1) return { book: b, chapter: c, verse: v - 1 };
      if (c > 1) return { book: b, chapter: c - 1, verse: this.verseCount(b, c - 1) };
      if (b > 1) { const pc = this.chapterCount(b - 1); return { book: b - 1, chapter: pc, verse: this.verseCount(b - 1, pc) }; }
      return null;
    }
  }

  function refLabel(ref, opts) {
    opts = opts || {};
    const book = BOOKS[ref.book - 1];
    if (opts.lang === 'en') {
      let s = `${book.en} ${ref.chapter}`;
      if (ref.verse != null) s += `:${ref.verse}${ref.verseEnd ? '-' + ref.verseEnd : ''}`;
      return s;
    }
    const d = opts.westernDigits ? String : toArabicDigits;
    const name = ref.book === 19 && ref.verse != null ? 'مزمور' : book.ar;
    let s = `${name} ${d(ref.chapter)}`;
    if (ref.verse != null) s += `: ${d(ref.verse)}${ref.verseEnd ? '-' + d(ref.verseEnd) : ''}`;
    return s;
  }

  // ------------------------------------------------------------------
  // Quote matching (word trigrams) — Arabic and English
  // ------------------------------------------------------------------
  const STOP_LIMIT = 60;  // 3-word sequences found in more verses than this are ignored (too common)
  // "و" / "ف" before "ال" come and go when people quote ("والرب راعي…" for «الرب راعي…»), so they don't count
  function qtokens(text) { return normalize(text).split(' ').filter(w => w && !/^\d+$/.test(w)).map(w => w.replace(/^[وف](?=ال..)/, '')); }
  // Spoken (Egyptian) forms of written words, for the search boxes and hymn names (8 Dec 2026: «ترنيمة محلى الإخوة
  // متجمعين» found no song, the title being «ما أحلى الإخوة»): «محلى», «محلاها», «ماحلى» … are «ما أحلى», «ما أحلاها» …
  // (normalized words in, normalized words out)
  function spoken(words) {
    const out = [];
    for (const w of words) {
      const m = /^م(?:ا)?حل(ي|ا|اه|اها|اك|اكي|اكم|اهم)$/.exec(w);
      if (m) out.push('ما', 'احل' + m[1]); else out.push(w);
    }
    return out;
  }

  // English: old wording -> modern, plus light word-ending normalization, so that
  // "believeth" / "believes" / "believe" and "hath" / "has" count as the same word.
  const EN_OLD = { thee: 'you', thou: 'you', ye: 'you', thy: 'your', thine: 'your', hath: 'has', hast: 'have', doth: 'does',
    dost: 'do', art: 'are', shalt: 'shall', wilt: 'will', unto: 'to', saith: 'says', spake: 'spoke', yea: 'yes', nay: 'no',
    whosoever: 'whoever', whatsoever: 'whatever', brethren: 'brothers', yahweh: 'the lord', jehovah: 'the lord' };
  function enStem(w) {
    if (w.length > 5 && w.endsWith('ies')) return w.slice(0, -3) + 'y';
    if (w.length > 5 && (w.endsWith('eth') || w.endsWith('est') || w.endsWith('ing'))) w = w.slice(0, -3);
    else if (w.length > 4 && (w.endsWith('ed') || w.endsWith('es'))) w = w.slice(0, -2);
    else if (w.length > 3 && w.endsWith('s') && !w.endsWith('ss')) w = w.slice(0, -1);
    if (w.length > 3 && w.endsWith('e')) w = w.slice(0, -1);
    return w;
  }
  function enTokens(text) {
    const out = [], ws = String(text || '').toLowerCase().replace(/['’`]/g, '').replace(/[^a-z0-9]+/g, ' ').split(' ');
    for (let i = 0; i < ws.length; i++) {
      const w = ws[i];
      if (!w || /^\d+$/.test(w)) continue;
      const m = EN_OLD[w];
      if (m) { for (const x of m.split(' ')) out.push(enStem(x)); } else out.push(enStem(w));
    }
    return out;
  }
  // Is this sentence (mostly) English?
  function isEnglish(text) {
    const s = String(text || '');
    const latin = (s.match(/[A-Za-z]/g) || []).length;
    const arabic = (s.match(/[؀-ۿ]/g) || []).length;
    return latin >= 8 && latin > arabic * 2;
  }
  function strHash(str, seed) {
    let h = seed >>> 0;
    for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 16777619) >>> 0; }
    return h | 0;
  }

  // A compact index: each 3-word sequence is a number; the postings (which verses contain it)
  // are packed into typed arrays. Several translations can be added: they are joined by
  // book:chapter:verse, so a quote in any of their wordings finds the verse.
  class QuoteIndex {
    constructor(opts) {
      this.tokenize = (opts && opts.tokenize) || qtokens;
      this.vocab = new Map();
      this.building = new Map();   // key -> verse ids (while building)
      this.idOf = new Map();
      this.ids = [];
      this.sets = [];
      this.fp1 = []; this.fp2 = [];
      this.keys = null;
      this.ready = false;
    }
    get size() { return this.keys ? this.keys.length : this.building.size; }
    _wid(w, create) {
      let i = this.vocab.get(w);
      if (i === undefined && create) { i = this.vocab.size; this.vocab.set(w, i); }
      return i;
    }
    static key(a, b, c) { return (a * 131072 + b) * 131072 + c; }
    // Add one translation, in chunks so pages stay responsive. Returns a Promise.
    addBible(bible, chunk) {
      chunk = chunk || 3000;
      const list = [];
      bible.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((txt, vi) => list.push([bi + 1, ci + 1, vi + 1, txt]))));
      let pos = 0;
      return new Promise(resolve => {
        const step = () => {
          const end = Math.min(list.length, pos + chunk);
          for (; pos < end; pos++) this.add(list[pos]);
          if (pos < list.length) setTimeout(step, 0); else resolve(this);
        };
        step();
      });
    }
    // bibles: a Bible, or an array of Bibles (translations of the same text)
    build(bibles, chunk) {
      return [].concat(bibles).filter(Boolean)
        .reduce((p, b) => p.then(() => this.addBible(b, chunk)), Promise.resolve())
        .then(() => { this.finalize(); this.ready = true; return this; });
    }
    add(b, c, v, txt) {
      if (Array.isArray(b)) [b, c, v, txt] = b;
      const k = b + ':' + c + ':' + v;
      let id = this.idOf.get(k);
      if (id === undefined) {
        id = this.ids.length;
        this.idOf.set(k, id);
        this.ids.push([b, c, v]);
        this.sets.push(new Set());
      }
      const w = this.tokenize(txt);
      if (this.fp1[id] === undefined) { const j = w.join(' '); this.fp1[id] = strHash(j, 2166136261); this.fp2[id] = strHash(j, 5381); }
      const seen = this.sets[id];
      for (let i = 0; i + 2 < w.length; i++) {
        const key = QuoteIndex.key(this._wid(w[i], true), this._wid(w[i + 1], true), this._wid(w[i + 2], true));
        if (seen.has(key)) continue;
        seen.add(key);
        let arr = this.building.get(key);
        if (!arr) { arr = []; this.building.set(key, arr); }
        if (arr.length <= STOP_LIMIT) arr.push(id);
      }
      this.keys = null;
    }
    // Pack everything into sorted typed arrays (binary search at query time).
    finalize() {
      if (this.keys) return;
      const keys = Float64Array.from(this.building.keys()).sort();
      const offsets = new Int32Array(keys.length + 1);
      let total = 0;
      for (let i = 0; i < keys.length; i++) { offsets[i] = total; total += this.building.get(keys[i]).length; }
      offsets[keys.length] = total;
      const data = new Int32Array(total);
      for (let i = 0; i < keys.length; i++) data.set(this.building.get(keys[i]), offsets[i]);
      this.counts = Uint16Array.from(this.sets.map(x => Math.min(65535, x.size)));
      this.f1 = Int32Array.from(this.fp1); this.f2 = Int32Array.from(this.fp2);
      this.keys = keys; this.offsets = offsets; this.data = data;
      this.building = new Map(); this.sets = []; this.fp1 = []; this.fp2 = [];
    }
    _find(key) {
      const k = this.keys;
      let lo = 0, hi = k.length - 1;
      while (lo <= hi) {
        const mid = (lo + hi) >> 1;
        if (k[mid] < key) lo = mid + 1; else if (k[mid] > key) hi = mid - 1; else return mid;
      }
      return -1;
    }
    sameText(a, b) { return this.f1[a] === this.f1[b] && this.f2[a] === this.f2[b]; }
    // words: tokenized words of what was just said. Returns the best verse or null.
    // Each matching 3-word sequence counts more when it is rare in the Bible, so a short,
    // slightly misheard quote of a distinctive verse still matches, while refrains that
    // appear in dozens of verses ("لأن إلى الأبد رحمته") don't trigger a guess.
    query(words) {
      if (!this.ready || words.length < 3) return null;
      this.finalize();
      const tally = new Map();   // id -> {hits, weight}
      const seen = new Set();
      for (let i = 0; i + 2 < words.length; i++) {
        const a = this._wid(words[i]), b = this._wid(words[i + 1]), c = this._wid(words[i + 2]);
        if (a === undefined || b === undefined || c === undefined) continue;
        const key = QuoteIndex.key(a, b, c);
        if (seen.has(key)) continue;
        seen.add(key);
        const idx = this._find(key);
        if (idx < 0) continue;
        const s = this.offsets[idx], e = this.offsets[idx + 1];
        if (e - s > STOP_LIMIT) continue;
        const w = 1 / Math.sqrt(e - s);
        for (let j = s; j < e; j++) {
          const id = this.data[j];
          const t = tally.get(id);
          if (t) { t.hits++; t.weight += w; } else tally.set(id, { hits: 1, weight: w });
        }
      }
      let best = null, bestScore = 0;
      const scored = [];
      for (const [id, t] of tally) {
        const total = this.counts[id] || 1;
        const cov = t.hits / total;
        const ok = (t.hits >= 4 && t.weight >= 1.6) ||
                   (t.hits >= 3 && t.weight >= 2.2) ||                 // 3 rare sequences
                   (t.hits >= 3 && cov >= 0.5 && t.weight >= 1.2) ||   // most of a short verse
                   (t.hits >= 2 && total <= 3 && cov >= 0.66 && t.weight >= 1.4);
        if (!ok) continue;
        const score = t.weight + 0.5 * cov;
        scored.push([id, score]);
        if (score > bestScore) { best = id; bestScore = score; }
      }
      if (best == null) return null;
      // Ambiguous: several different verses fit equally well (common refrains, parallel passages)
      let ties = 0;
      for (const [id, sc] of scored) {
        if (id === best || bestScore - sc > 0.25) continue;
        if (this.sameText(id, best)) continue;   // identical wording elsewhere is fine
        ties++;
      }
      if (ties >= 2) return null;
      const [b, c, v] = this.ids[best];
      const t = tally.get(best);
      // other verses with exactly the same wording (e.g. Psalm 118:1 and 136:1)
      const alsoIn = [];
      for (const [id] of scored) {
        if (id !== best && this.sameText(id, best) && alsoIn.length < 4) {
          const [b2, c2, v2] = this.ids[id];
          alsoIn.push({ book: b2, chapter: c2, verse: v2 });
        }
      }
      alsoIn.sort((x, y) => x.book - y.book || x.chapter - y.chapter || x.verse - y.verse);
      return { book: b, chapter: c, verse: v, hits: t.hits, weight: t.weight, coverage: t.hits / (this.counts[best] || 1), ties, alsoIn };
    }
  }

  // ------------------------------------------------------------------
  // Forgiving quote matching: finds the verse even when the speech engine got several words wrong
  // ("أنه هكذا أحبب له العالم حسب بدء ابنه الوحيد" -> John 3:16). Rare words that the spoken words and a
  // verse share pick the candidates; then the words are lined up in order, allowing small spelling slips.
  // ------------------------------------------------------------------
  const softCache = new Map();
  function soft(w) {
    let k = softCache.get(w);
    if (k !== undefined) return k;
    k = w.replace(/^[وف](?=ال..)/, '').replace(/^(ال|لل)(?=..)/, '');
    if (/^[ء-ي]{2,}$/.test(k)) {
      k = k.replace(/[ثص]/g, 'س').replace(/[ذظ]/g, 'ز').replace(/ض/g, 'د').replace(/ط/g, 'ت').replace(/ق/g, 'ك').replace(/ء/g, '');
      if (k.length > 3) k = k.replace(/[اهي]$/, '');
      if (k) k = k[0] + k.slice(1).replace(/[اوي]/g, '');
    }
    if (softCache.size > 60000) softCache.clear();
    softCache.set(w, k);
    return k;
  }
  const softEq = (a, b) => a === b || (a.length >= 4 && b.length >= 4 && lev1(a, b)) ||
    (a.length === 3 && b.length === 3 && a[0] === b[0] && lev1(a, b));
  // Finding a quote (FuzzyQuoteIndex) also takes a word with «و» in front where the other has none, its rest the same
  // and three letters or more: Google writes «وكلمه» for «والكلمة» (29 Nov on the church laptop, John 1:1 then had only
  // two words in a row). Not for following a reading: with it the screen ran a verse ahead of a reader who says "Next
  // verse" (18 Nov, Psalm 3, replayed).
  const quoteEq = (a, b) => softEq(a, b) || (a.length >= 4 && a[0] === 'و' && a.slice(1) === b) || (b.length >= 4 && b[0] === 'و' && b.slice(1) === a);
  // Lines up spoken words w with verse words v (both soft), each match worth the word's rarity (eq: softEq unless said).
  // o.joins: also the words the Bible writes as one and speech as two or three, and the other way round («ها أنا ذا» for
  // «هأنذا», Isaiah 43:19, and "Forgot so love the world" for "For God so loved…", both not found on 2 Dec; the KJV's
  // "any thing", "for ever"): two or three spoken words with one verse word, one spoken word with two. o.wj[i]: the spoken
  // words i, i+1 (and i+2) made soft as one word ([two, three]); without it the soft words are put together.
  // Returns {score, n (verse words matched), w0, w1 (span in the spoken words), v0, v1 (span in the verse), fresh, block,
  // blockW}.
  // o.swaps: also two words next to each other said the other way round, «صارت دموعي لي خبزا» for «صارت لي دموعي خبزا»
  // (Psalm 42:3, 5 Dec at church: three in a row only, no card), when one of the two is not a common word. The two words
  // as written, not only near it: «بالصلاة والتضرعات» was taken for «والتضرعات بالصوم» (Daniel 9:3, 4 Dec replayed).
  const DI = [0, 0, 1, 2, 3, 1, 2], DJ = [0, 0, 1, 1, 1, 2, 2];     // kinds of match 2..6: spoken words used, verse words used
  function alignWords(w, v, weight, newFrom, eq, o) {
    eq = eq || softEq;
    const kinds = (o && o.joins ? [2, 3, 4, 5] : [2]).concat(o && o.swaps ? [6] : []), wj = o && o.wj, little = o && o.little;
    const real = x => (little && little.has(x) ? 0 : 1);     // (blockC: the stretch's words that are not little words)
    const W = w.length, V = v.length, N = (W + 1) * (V + 1);
    const dp = new Float64Array(N), cnt = new Int16Array(N), mv = new Uint8Array(N), hits = new Uint8Array(N);
    const at = (i, j) => i * (V + 1) + j;
    const joined = (i, n) => (wj ? wj[i] && wj[i][n - 2] : n === 2 ? w[i] + w[i + 1] : w[i] + w[i + 1] + w[i + 2]);
    // does a match of kind k end with spoken word i-1 and verse word j-1? (2: one for one; 3, 4: two or three spoken
    // words for one verse word; 5: one spoken word for two verse words)
    const hit = (i, j, k) => k === 2 ? eq(w[i - 1], v[j - 1])
      : k === 5 ? j >= 2 && w[i - 1].length >= 3 && eq(w[i - 1], v[j - 2] + v[j - 1])
      : k === 6 ? i >= 2 && j >= 2 && w[i - 2] === v[j - 1] && w[i - 1] === v[j - 2] && v[j - 2] !== v[j - 1] &&
        Math.max(weight(v[j - 2]), weight(v[j - 1])) >= 3
      : i >= k - 1 && v[j - 1].length >= 3 && !!joined(i - k + 1, k - 1) && eq(joined(i - k + 1, k - 1), v[j - 1]);
    for (let i = 1; i <= W; i++) {
      for (let j = 1; j <= V; j++) {
        let best = dp[at(i - 1, j)], c = cnt[at(i - 1, j)], m = 0, hs = 0;
        if (dp[at(i, j - 1)] > best) { best = dp[at(i, j - 1)]; c = cnt[at(i, j - 1)]; m = 1; }
        for (const k of kinds) {
          if (!hit(i, j, k)) continue;
          hs |= 1 << k;
          const pi = i - DI[k], pj = j - DJ[k], x = dp[at(pi, pj)] + weight(v[j - 1]) + (k >= 5 ? weight(v[j - 2]) : 0);
          if (x > best) { best = x; c = cnt[at(pi, pj)] + DJ[k]; m = k; }
        }
        dp[at(i, j)] = best; cnt[at(i, j)] = c; mv[at(i, j)] = m; hits[at(i, j)] = hs;
      }
    }
    let i = W, j = V, w0 = W, w1 = -1, v0 = V, v1 = -1, fresh = 0;   // walk back to find where the matched words are
    while (i > 0 && j > 0) {
      const m = mv[at(i, j)];
      if (m === 0) { i--; continue; }
      if (m === 1) { j--; continue; }
      const si = i - DI[m], sj = j - DJ[m];
      w0 = si; v0 = sj;
      if (w1 < 0) { w1 = i - 1; v1 = j - 1; }
      if (i - 1 >= (newFrom || 0)) fresh += DJ[m];
      i = si; j = sj;
    }
    // block: the longest stretch of the verse said in its order — each matched word at most one word on from the one
    // before, in what was said and in the verse («الله العالم حتى … ابنه الوحيد» is five) — and what its words weigh. A
    // quote is said in one stretch; words that only happen to be in a verse are scattered over it. Looked for among all
    // the words that match, not only those the lining-up above kept: words a line has twice («حس دوي مطر يغمرنا. حس دوي
    // مطر في وسطنا») were lined up across its two halves, three in a row, when four had been sung in their order (2 Dec).
    let block = 0, blockW = 0, blockC = 0;
    const C = new Int16Array(N), CW = new Float64Array(N), CC = new Int16Array(N);
    for (let i = 1; i <= W; i++) {
      for (let j = 1; j <= V; j++) {
        const hs = hits[at(i, j)];
        if (!hs) continue;
        let bc = 0, bw = 0, bcc = 0;
        for (const k of kinds) {
          if (!(hs & (1 << k))) continue;
          const si = i - DI[k], sj = j - DJ[k];               // (where it starts, as a count of words before it)
          let pc = 0, pw = 0, pcc = 0;
          for (let a = si; a >= Math.max(1, si - 1); a--) {          // (the one before ends right before it, or one word before)
            for (let b = sj; b >= Math.max(1, sj - 1); b--) {
              const c2 = C[at(a, b)];
              if (c2 > pc || (c2 === pc && CW[at(a, b)] > pw)) { pc = c2; pw = CW[at(a, b)]; pcc = CC[at(a, b)]; }
            }
          }
          const c = pc + DJ[k], cw = pw + weight(v[j - 1]) + (k >= 5 ? weight(v[j - 2]) : 0), cc = pcc + real(v[j - 1]) + (k >= 5 ? real(v[j - 2]) : 0);
          if (c > bc || (c === bc && cw > bw)) { bc = c; bw = cw; bcc = cc; }
        }
        C[at(i, j)] = bc; CW[at(i, j)] = bw; CC[at(i, j)] = bcc;
        if (bc > block || (bc === block && bw > blockW)) { block = bc; blockW = bw; blockC = bcc; }
      }
    }
    return { score: dp[at(W, V)], n: cnt[at(W, V)], w0, w1, v0, v1, fresh, block, blockW, blockC };
  }
  // English little words (as enTokens has them): they are in talk and in verses alike, and say nothing of which verse
  const EN_LITTLE = new Set(('a an the and or but if by of to in on at for from with as so that this these those it its he his him she her they them ' +
    'their we us our you your i me my mine is are was were be been am will shall may might can could would should do does did not no nor all any ' +
    'some which who whom whose what when where there then than unto upon into out up also even let have has had').split(' ').map(x => enTokens(x)[0]).filter(Boolean));

  class FuzzyQuoteIndex {
    // opts.tokenize: enTokens for English (the words are their own soft form there); qtokens (Arabic) unless said
    constructor(opts) {
      this.ids = []; this.toks = []; this.post = new Map(); this.ready = false; this.N = 0; this.tokenize = (opts && opts.tokenize) || qtokens;
      // English has fewer rare words in a short quote ("for", "so", "the" tell no verse apart): a verse is looked at with
      // less in common. ("Forgot so love the world" shares only "love" and "world" with John 3:16, 8.9; plain talk stayed clear.)
      if (this.tokenize === enTokens) { this.minCand = 8; this.little = EN_LITTLE; }
    }
    get size() { return this.ids.length; }
    build(bible, chunk) {
      // The Arabic Bible: a quote heard with words differently has to have a stretch said in the verse's order that
      // weighs 14 or more, or be most of the verse. (5 Dec evening at church: 27 of 65 quote cards were sermon talk that
      // shared a few common words with a verse, «من أجل هذا», «هذه المرأة», «اتنين وعشرين»; all but 3 weighed less than
      // 14 in a row. The real quotes that weighed less: a paraphrase of 1 Corinthians 15:53 and «الرجل السالك بكماله …
      // طوبى لبنيه», 4 of a 6-word verse, which coverage keeps. On 4 Dec it took 14 more such cards and one paraphrase.)
      if (this.tokenize === qtokens) this.minBlockW = 14;
      const list = [];
      bible.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((txt, vi) => list.push([bi + 1, ci + 1, vi + 1, txt]))));
      return this.buildFrom(list, chunk);
    }
    // any texts, as [a, b, c, text] (the slides of the songs: song, slide, 0); query() gives them back as book, chapter, verse
    buildFrom(list, chunk) {
      chunk = chunk || 3000;
      let pos = 0;
      return new Promise(resolve => {
        const step = () => {
          const end = Math.min(list.length, pos + chunk);
          for (; pos < end; pos++) {
            const [b, c, v, txt] = list[pos];
            const toks = this.tokenize(txt).map(soft).filter(Boolean);
            const id = this.ids.length;
            this.ids.push([b, c, v]); this.toks.push(toks);
            for (const t of new Set(toks)) { let a = this.post.get(t); if (!a) { a = []; this.post.set(t, a); } a.push(id); }
          }
          if (pos < list.length) setTimeout(step, 0);
          else {
            this.N = this.ids.length;
            for (const [k, a] of this.post) this.post.set(k, Int32Array.from(a));
            this.ready = true;
            resolve(this);
          }
        };
        step();
      });
    }
    idf(t) { const p = this.post.get(t); return p ? Math.log(this.N / p.length) : Math.log(this.N); }
    // A forgiving search for the search boxes (8 Dec 2026, the user: «more lenient searching: «ص» and «س», «ك» and «ق», «ز»
    // and «ذ», «ط» and «ت»… word inversion or words in different order», and «يا ابانا حمدن ليك حبتا في» that found nothing
    // for the slide «يا ابانا حمدا ليك اقبل حبنا فى يسوع»). The words typed, made soft (those letters as one, the hamzas, ة ه,
    // ى ي, the vowels inside a word), each against every word of the index, a letter or two different by its length, the
    // last one also as the start of a word (still being typed). An item needs most of them, in any order. It ranks by how
    // many it has, then how many follow each other as typed, then how closely they are spelt. Spoken forms count as
    // written ones («محلى» for «ما أحلى»).
    // o: { limit, need (words an item must have), needRatio (0.6: of the words, past allUpTo), allUpTo (2: every word up to
    //      that many), typing (false: the last word is not half typed) }
    // -> [{ id: [a, b, c], at, matched, of, sim (0 to 1), order (0 to 1) }] best first
    search(text, o) {
      o = o || {};
      if (!this.ready) return [];
      const q = spoken(this.tokenize(text || '')).map(soft).filter(t => t.length >= 2);
      if (!q.length) return [];
      if (!this.vocab) this.vocab = [...this.post.keys()];
      const n = q.length, found = new Map();
      // (each word's items kept for the next searches: typing adds a letter at a time, and the songs' sentences heard
      //  together, SongLines.searched, move on by a sentence)
      const kept = this.sims || (this.sims = new Map());
      q.forEach((t, ti) => {
        const last = ti === n - 1 && o.typing !== false, max = t.length >= 7 ? 2 : t.length >= 3 ? 1 : 0, key = last ? t + '…' : t;
        let best = kept.get(key);
        if (!best) {
          best = new Map();
          for (const w of this.vocab) {
            let sim = 0;
            if (w === t) sim = 1;
            else if (max && Math.abs(w.length - t.length) <= max) { const d = levMax(t, w, max); if (d > 0) sim = 1 - d / Math.max(t.length, w.length); }
            if (!sim && last && t.length >= 3 && w.length > t.length && w.startsWith(t)) sim = 0.8;
            if (sim < 0.6) continue;
            for (const id of this.post.get(w)) if (!(best.get(id) >= sim)) best.set(id, sim);
          }
          kept.set(key, best);
          if (kept.size > 24) kept.delete(kept.keys().next().value);
        }
        for (const [id, sim] of best) {
          let f = found.get(id);
          if (!f) { f = { m: 0, s: 0, each: new Float32Array(n) }; found.set(id, f); }
          f.m++; f.s += sim; f.each[ti] = sim;
        }
      });
      const need = o.need != null ? Math.min(n, o.need) : n <= (o.allUpTo || 2) ? n : Math.ceil(n * (o.needRatio || 0.6));
      let out = [];
      for (const [at, f] of found) if (f.m >= need) out.push({ at, id: this.ids[at], matched: f.m, of: n, sim: f.s / n, each: f.each });
      out.sort((a, b) => b.matched - a.matched || b.sim - a.sim);
      out = out.slice(0, o.pool || 2000);
      for (const r of out) r.order = this._inOrder(q, r);
      out.sort((a, b) => b.matched - a.matched || (b.order + b.sim) - (a.order + a.sim) || this.toks[a.at].length - this.toks[b.at].length);
      return out.slice(0, o.limit || 50).map(r => { delete r.each; return r; });
    }
    // of the words typed, how many follow the one before them in the item as typed: right after it 1, a word or two later ½.
    // Each word may be in the item more than once (or look like several of its words: «حبتا» like «حبك» and «حبنا»): the
    // places that make the best run are taken.
    _inOrder(q, r) {
      if (q.length < 2) return 1;
      const toks = this.toks[r.at].filter(t => t.length >= 2);
      const near = (t, w) => w === t || (t.length >= 3 && levMax(t, w, t.length >= 7 ? 2 : 1) >= 0) || (t.length >= 3 && w.length > t.length && w.startsWith(t));
      let prev = null;                          // place in the item -> the best run ending there
      for (let i = 0; i < q.length; i++) {
        const cur = new Map(), carry = prev ? Math.max(...prev.values()) : 0;
        if (r.each[i]) toks.forEach((w, p) => {
          if (!near(q[i], w)) return;
          let s = carry;
          if (prev) for (const [pp, sc] of prev) { const g = p - pp, b = g === 1 ? 1 : g > 1 && g <= 3 ? 0.5 : 0; if (sc + b > s) s = sc + b; }
          cur.set(p, s);
        });
        prev = cur.size ? cur : new Map([[-9, carry]]);       // (a word not there: the run goes on without it)
      }
      return Math.max(...prev.values()) / (q.length - 1);
    }
    // words: qtokens of what was just said. Returns the best verse or null.
    // o: { minWords, minFresh, minScore } in place of the index's own (the song lines ask with less: SongLines)
    query(words, newFrom, prefer, o) {
      const minWords = (o && o.minWords) || this.minWords, minFresh = o && o.minFresh != null ? o.minFresh : this.minFresh;
      const minScore = (o && o.minScore) || this.minScore;
      if (!this.ready || words.length < minWords) return null;
      const w = words.map(soft);
      // the spoken words two and three at a time as one word, for the words the Bible joins (alignWords o.joins)
      const wj = words.map((x, i) => [i + 1 < words.length ? soft(x + words[i + 1]) : '', i + 2 < words.length ? soft(x + words[i + 1] + words[i + 2]) : '']);
      newFrom = newFrom || 0;
      // The verses looked at: the 40 that share the most with the words, and the 40 that share the most with the words just
      // said. (12 Dec at church: «أما أنا فقد أتيت لأكون لهم حياة وليكن لهم أفضل», John 10:10 with two words heard
      // differently, came after «… يدي لك حياة أبدية»: the verses with «حياة أبدية» filled the 40, and John 10:10, found at
      // once on its own, was never looked at. No card.)
      const score = new Map(), recent = new Map(), seen = new Set();
      for (let i = 0; i < w.length; i++) {
        const t = w[i];
        if (seen.has(t) || t.length < 2) continue;
        seen.add(t);
        const p = this.post.get(t);
        if (!p || p.length > 2500) continue;          // too common to tell verses apart
        const f = Math.log(this.N / p.length), now = newFrom > 0 && w.indexOf(t, newFrom) >= 0;
        for (let k = 0; k < p.length; k++) {
          score.set(p[k], (score.get(p[k]) || 0) + f);
          if (now) recent.set(p[k], (recent.get(p[k]) || 0) + f);
        }
      }
      const top = m => [...m].filter(([, sc]) => sc >= this.minCand).sort((a, b) => b[1] - a[1]).slice(0, 40);
      const cands = top(score);
      if (recent.size) { const have = new Set(cands.map(c => c[0])); for (const c of top(recent)) if (!have.has(c[0])) cands.push(c); }
      const weight = t => Math.min(6, this.idf(t));
      const found = [];
      for (const [id] of cands) {
        const v = this.toks[id];
        // (brought in as a quote, «زي ما بيقول الكتاب …», «الرب قال كده …», «لأنه مكتوب …»: the 6 words before it)
        const brought = x => this.tokenize === qtokens && words.slice(Math.max(0, x - 6), x).some(y => QUOTE_INTRO.test(y));
        let a = alignWords(w, v, weight, newFrom, quoteEq, { joins: true, wj, little: this.little });
        // two words said the other way round count only in a quote brought in as one («داود يقول … صارت دموعي لي خبزا»):
        // in a prayer, «لأنك أنت السيد يا رب» put Psalm 71:5 («لأنك أنت رجائي يا سيدي الرب») on the screen (4 Dec replayed)
        if (a.n && brought(a.w0)) {
          const b = alignWords(w, v, weight, newFrom, quoteEq, { joins: true, wj, little: this.little, swaps: true });
          if (b.score > a.score && brought(b.w0)) a = b;
        }
        // A word or two of the sentence before, far from the rest, can spread the match out so it looks scattered: then the
        // words just said are lined up on their own. (12 Dec at church: «لا لا لا لا. ده جه علشان يدي لك حياة أبدية. | أما
        // أنا فقد أتيت لأكون لهم حياة وليكن لهم أفضل», John 10:10: the first «لا» was lined up with its «لا يأتي», and nine
        // words over twenty-one were too thin. Not when more of it came before: a verse said over a few sentences is
        // looked at as a whole, «قد سمعت صلاتك … قد رأيت دموعك … ها أنا ذا أشفيك».)
        if (newFrom > 0 && a.n && a.fresh >= a.n - 2 && a.n / (a.w1 - a.w0 + 1) < this.minDense) {
          const b = alignWords(w.slice(newFrom), v, weight, 0, quoteEq, { joins: true, wj: wj.slice(newFrom), little: this.little });
          if (b.n >= Math.max(minWords, 5) && b.block >= 4) a = Object.assign(b, { w0: b.w0 + newFrom, w1: b.w1 + newFrom });   // (a quote of its own)
        }
        if (a.n < minWords || a.fresh < minFresh) continue;       // most of it must come from what was just said
        const dense = a.n / (a.w1 - a.w0 + 1);              // the spoken words that matched are close together
        const vdense = a.n / (a.v1 - a.v0 + 1);             // ... and so are the verse words they matched
        const cover = a.n / v.length;                       // how much of the verse was said
        const strong = a.score >= minScore || (cover >= 0.65 && a.score >= minScore * 0.72);
        if (dense < this.minDense || vdense < 0.5 || !strong) continue;
        // (unless it was brought in as a quote, «زي ما بيقول الكتاب …», «الرب قال كده …», «لأنه مكتوب …»: then it is
        //  looked at as before. Most of the 5 Dec quotes were brought in so; the talk that made wrong cards was not.)
        const intro = brought(a.w0);
        if (this.minBlockW && a.blockW < this.minBlockW && cover < 0.6 && !(o && o.minScore) && !(a.blockW >= 9 && intro)) continue;
        const [cb, cc] = this.ids[id];
        const bonus = prefer && prefer.book === cb ? (prefer.chapter === cc ? 1.25 : 1.1) : 1;   // the chapter being preached
        found.push({ id, score: a.score * bonus, n: a.n, cover, fresh: a.fresh, block: a.block, blockW: a.blockW, blockC: a.blockC, w0: a.w0, intro });
      }
      if (!found.length) return null;
      found.sort((x, y) => y.score - x.score);
      // (one verse in several translations, English: once, its best)
      const once = new Set();
      for (let k = 0; k < found.length; k++) { const r = this.ids[found[k].id].join(':'); if (once.has(r)) found.splice(k--, 1); else once.add(r); }
      const best = found[0];
      // the same saying in other places (the Gospels often tell one story twice or three times)
      // … and a phrase several verses share, with one ordinary word more of one of them said beside it (12 Dec at church:
      // «ويقول التلميذ الذي كان يسوع إيه؟ يحبه. وهو» put John 21:20 up, «… يحبه يتبعه، وهو …», 23.8 to 19.8; John 20:2
      // and 21:7 have the same five words in a row. The speaker was only naming John, "the disciple whom Jesus loved".
      // 2 Kings 20:5 and Isaiah 38:5 share «قد سمعت صلاتك قد رأيت دموعك», and «ارجع … أشفيك» tell them apart.)
      const alsoIn = found.slice(1).filter(r => r.score > best.score * 0.92 || (best.score - r.score < 4.5 && r.block >= best.block - 1)).slice(0, 3)
        .map(r => ({ book: this.ids[r.id][0], chapter: this.ids[r.id][1], verse: this.ids[r.id][2] }));
      const [b, c, v] = this.ids[best.id];
      return { book: b, chapter: c, verse: v, hits: best.n, fresh: best.fresh, weight: best.score, coverage: best.cover, block: best.block, blockW: best.blockW, blockC: best.blockC, w0: best.w0, intro: best.intro, fuzzy: true, alsoIn, ambiguous: alsoIn.length > 0 };
    }
  }
  FuzzyQuoteIndex.prototype.minCand = 9;
  FuzzyQuoteIndex.prototype.minWords = 4;
  FuzzyQuoteIndex.prototype.minFresh = 3;       // words of the match from what was just said (newFrom on): song lines take 1
  FuzzyQuoteIndex.prototype.minDense = 0.5;
  FuzzyQuoteIndex.prototype.minScore = 15;
  FuzzyQuoteIndex.prototype.minBlockW = 0;      // (the Arabic Bible's: 14, see build())
  // words that bring in a quote: يقول بيقول بتقول هيقول يقولك, قال قالت قالوا, مكتوب, الكتاب, الآية (not «نقول»: "let us say")
  const QUOTE_INTRO = /^(?:[وف]?(?:[به]?[يت])قول(?:[كيه]|لك|لي|له|لنا|لهم)?|[وف]?قال(?:ت|وا|[كيه]|لك|لي|له|لهم|لنا)?|مكتوب|[وف]?الكتاب|[وف]?الايه)$/;
  // How much of a verse's text was just said (used to follow the reader into the next verse).
  function verseSimilarity(words, verseText, idfOf) {
    const w = words.map(soft).filter(Boolean), v = qtokens(verseText).map(soft).filter(Boolean);
    if (!w.length || !v.length) return { n: 0, cover: 0, score: 0, startsAt: -1, endsAt: -1, dense: 0 };
    const a = alignWords(w, v, idfOf || (() => 1));
    return { n: a.n, cover: a.n / v.length, score: a.score, startsAt: a.n ? a.v0 : -1, endsAt: a.n ? a.v1 : -1, dense: a.n ? a.n / (a.w1 - a.w0 + 1) : 0, len: v.length };
  }

  // ------------------------------------------------------------------
  // Set prayers and formulas (Settings -> Set prayers; kept in data/phrases.json). Words said in every service
  // are not a quotation: «باسم الآب والابن والروح القدس» is not Matthew 28:19, and the Lord's Prayer is not Luke 11:2.
  //   ignore -> the phrase's words are left out when quotes are looked for
  //   card   -> a card for the phrase's verse, never on the screen by itself
  //   show   -> a card for the phrase's passage, on the screen like a clear quote (a church may want that for a prayer)
  // A phrase is known by its first five words (little words like «في» / "of" not counted), small spelling slips
  // allowed ("اروح القدس", "الروح القدوس"): all five, or four of them when the phrase then goes on as written.
  // ------------------------------------------------------------------
  const LORDS_PRAYER = 'أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك كما في السماء كذلك على الأرض خبزنا كفافنا أعطنا اليوم ' +
    'واغفر لنا ذنوبنا كما نغفر نحن أيضا للمذنبين إلينا ولا تدخلنا في تجربة لكن نجنا من الشرير لأن لك الملك والقوة والمجد إلى الأبد آمين';
  // (as it was built in until 3.4.3, on the screen by itself: a list saved with it unchanged gets the one above instead)
  const LORDS_PRAYER_BEFORE = 'أبانا الذي في السماوات ليتقدس اسمك ليأت ملكوتك لتكن مشيئتك';
  const DEFAULT_PHRASES = [
    { text: 'باسم الآب والابن والروح القدس الإله الواحد آمين', action: 'ignore' },
    { text: 'المجد للآب والابن والروح القدس الآن وكل أوان وإلى دهر الداهرين آمين', action: 'ignore' },
    { text: 'in the name of the Father and of the Son and of the Holy Spirit', action: 'ignore' },
    { text: 'glory be to the Father and to the Son and to the Holy Spirit', action: 'ignore' },
    // (with the words said here too, «محبة الله الآب، شركة وعطية وموهبة الروح القدس تكون …»: without them the rest of the
    // blessing was left to be looked for as a quote, 5 Dec at church, and «وموهبة الروح القدس» is Hebrews 2:4's)
    { text: 'نعمة ربنا يسوع المسيح ومحبة الله الآب وشركة وعطية وموهبة الروح القدس تكون مع جميعكم', action: 'card', ref: '2 Corinthians 13:14' },
    // the blessing's end as it is said here (5 Dec at church: «… تكون معكم وتدوم فيكم من الآن وإلى أباد الدهور وكل شعب
    // الرب قال آمين» made a card for Psalm 106:48, «… ويقول كل الشعب آمين», that only Hold kept off the screen)
    { text: 'تكون معكم وتدوم فيكم من الآن وإلى أبد الدهور وكل شعب الرب قال آمين', action: 'ignore' },
    // The Lord's Prayer: a card for its passage, never on the screen by itself (29 Nov: "don't show it on the screen
    // because this can be distracting"). All of it, so that none of its words are taken for a quote of Matthew 6 while
    // it is being prayed (on 28 Nov «كما في السماء كذلك على الأرض» put 6:10 up, after the first words that were here).
    { text: LORDS_PRAYER, action: 'card', ref: 'Matthew 6:9-13' },
    { text: 'قدوس قدوس قدوس رب الجنود مجده ملء كل الأرض', action: 'card', ref: 'Isaiah 6:3' },
  ];
  const PHRASE_STOP = new Set(['من', 'في', 'علي', 'الي', 'عن', 'مع', 'ما', 'لا', 'يا', 'و', 'ان', 'او',
    'the', 'of', 'and', 'in', 'to', 'a', 'an', 'be', 'is', 'for', 'with', 'by', 'at', 'on', 'as']);
  const one = () => 1;
  class Phrases {
    constructor(list, bible) {
      this.items = [];
      for (const p of Array.isArray(list) ? list : []) {
        if (!p || p.off || typeof p.text !== 'string') continue;
        const en = !/[\u0600-\u06FF]/.test(p.text);
        const toks = this._content(en ? enTokens(p.text) : qtokens(p.text), en).map(x => x.w);
        if (toks.length < 3) continue;
        const action = p.action === 'show' || p.action === 'card' ? p.action : 'ignore';
        let ref = null;
        if (action !== 'ignore') {
          ref = typeof p.ref === 'string' ? parseQuery(p.ref, bible) : p.ref;
          if (!ref || ref.verse == null || (bible && !bible.valid(ref.book, ref.chapter, ref.verse))) continue;
        }
        const head = toks.slice(0, 5), at = new Map();
        toks.forEach((t, k) => { if (k) at.set(t, (at.get(t) || []).concat(k)); });
        this.items.push({ en, head, tail: toks.slice(5), all: toks, at, need: Math.max(3, head.length - 1), action, ref, text: p.text });
      }
    }
    // the words that count, each with its place in the list it came from
    _content(words, en) {
      const out = [];
      words.forEach((w, i) => { if (PHRASE_STOP.has(w)) return; const k = en ? w : soft(w.replace(/^[وف](?=.{3})/, '')); if (k) out.push({ w: k, i }); });
      return out;
    }
    // words: what was just said (qtokens, or enTokens for English). on: a phrase begun a moment ago and not said to its
    // end ({ it, done: how much of its rest was said }); from: where the words just said begin in `words`.
    // -> { keep: one true/false per word, hits: the phrases found, cont: a phrase that may go on in the next words }
    scan(words, en, on, from) {
      const keep = words.map(() => true), hits = [];
      let cont = null;
      if (!this.items.some(it => it.en === en)) return { keep, hits, cont };
      const c = this._content(words, en);
      // A phrase begun a moment ago goes on in these words: the rest of it is not a quote either. (A prayer said together
      // pauses at every line, and Soniox and the model on this PC end a sentence there: «خبزنا كفافنا …» is then a
      // sentence of its own after «أبانا الذي في السماوات …», and alone it is Matthew 6:11.)
      if (on && on.it.en === en && on.done < on.it.tail.length) {
        const f = c.findIndex(x => x.i >= (from || 0)), rest = on.it.tail.slice(on.done);
        if (f >= 0) {
          const b = alignWords(c.slice(f, f + rest.length + 2).map(x => x.w), rest, one);
          if (b.n >= Math.min(2, rest.length) && b.w0 <= 1 && b.n / (b.w1 - b.w0 + 1) >= 0.6) {
            for (let k = c[f].i; k <= c[f + b.w1].i; k++) keep[k] = false;
            cont = { it: on.it, done: on.done + b.v1 + 1 };
          }
        }
      }
      for (const it of this.items) {
        if (it.en !== en) continue;
        for (let p = 0; p + it.need <= c.length; p++) {
          if (!keep[c[p].i]) continue;
          const win = c.slice(p, p + it.head.length + 2);
          const a = alignWords(win.map(x => x.w), it.head, one);
          if (a.n < it.need || a.w0 !== 0) continue;
          let last = p + a.w1, more = 0, reach = 0;
          if (it.tail.length) {                       // the rest of the phrase, as far as it was said
            const rest = c.slice(last + 1, last + 1 + it.tail.length + 2);
            const b = alignWords(rest.map(x => x.w), it.tail, one);
            if (b.n && b.w0 <= 1 && b.n / (b.w1 - b.w0 + 1) >= 0.6) { last += 1 + b.w1; more = b.n; reach = b.v1 + 1; }
          }
          // one of the five was missed: then the phrase must go on as written («نعمة ربنا يسوع المسيح» alone is not the benediction)
          if (a.n < it.head.length && it.tail.length && more < Math.min(2, it.tail.length)) continue;
          for (let k = c[p].i; k <= c[last].i; k++) keep[k] = false;
          hits.push(it);
          if (reach < it.tail.length) cont = { it, done: reach };          // (more of it may come in the next sentence)
          p = last;
        }
        // … or heard only from a later line on: five of its words in a row, as written, and then as much of the rest as
        // was said. (5 Dec at church the Lord's Prayer said together was heard from «خبزنا كفافنا» on, the congregation's
        // «أبانا الذي في السماوات …» lost in the voices: Matthew 6:11-13 made quote cards that only Hold kept down.)
        for (let p = 0; p + 5 <= c.length; p++) {
          if (!keep[c[p].i]) continue;
          for (const st of it.at.get(c[p].w) || []) {
            if (st + 5 > it.all.length) continue;
            const a = alignWords(c.slice(p, p + 7).map(x => x.w), it.all.slice(st, st + 5), one);
            if (a.n < 5 || a.w0 !== 0) continue;
            let last = p + a.w1, reach = st + 5;
            const rest = c.slice(last + 1, last + 1 + it.all.length - reach + 2);
            const b = rest.length && reach < it.all.length ? alignWords(rest.map(x => x.w), it.all.slice(reach), one) : null;
            if (b && b.n && b.w0 <= 1 && b.n / (b.w1 - b.w0 + 1) >= 0.6) { last += 1 + b.w1; reach += b.v1 + 1; }
            for (let k = c[p].i; k <= c[last].i; k++) keep[k] = false;
            hits.push(it);
            if (reach < it.all.length) cont = { it, done: Math.max(0, reach - it.head.length) };
            p = last;
            break;
          }
        }
      }
      return { keep, hits, cont };
    }
  }

  // ------------------------------------------------------------------
  // Detector: streaming + dedup + context
  // ------------------------------------------------------------------
  const SEEN = {};      // _quote: the verse these words belong to was found or shown a moment ago
  class Detector {
    constructor(bible, opts) {
      this.bible = bible;
      this.opts = Object.assign({ dedupMs: 90000, contextMs: 240000, tailTokens: 10, quoteWindow: 22, partMs: 15000, phraseMs: 20000, quotes: true,
        shortRunMs: 0, shortRunWords: 8 }, opts || {});   // (shortRunMs: Detector.tuning, for the speech model in use)
      this.recent = new Map();  // what was found or shown lately: key -> time
      this.guessed = new Map(); // the same for guesses (cards to check)
      this.context = null;      // {book, chapter, time}
      this.guess = null;        // the same, from a book name that was only guessed: used when there is no other context
      this.tail = [];
      this.quoteWords = [];
      this.enQuoteWords = [];
      this.part = { ar: null, en: null };   // the words that found a verse a moment ago: the next sentence may be the rest of it
      this.shortRun = { ar: null, en: null };   // short sentences just said that found nothing: { n: their words, time } (_look)
      this.quoteIndex = null;      // Arabic
      this.enQuoteIndex = null;    // English (one or more translations)
      this.seq = 0;
      this.setPhrases(this.opts.phrases || DEFAULT_PHRASES);
    }
    // What depends on the speech model in use (its name, as the app shows it). Short sentences joined up for quotes (see
    // _look): only for Sameh's AI Speech Model, which ends a sentence at every half-second pause. Measured on 18 of the
    // HopeChurch laptop's recordings, 1-13 Dec 2026 (rules replayed on what each one heard): with it, that model's
    // missed verses 11 -> 9 (Psalm 105:18, Proverbs 31:25) for 5 more wrong cards, none of them on the screen; Soniox
    // missed nothing fewer (4 -> 4) and got 5 more wrong cards too, so not for Soniox. Not tried with Google.
    static tuning(model) {
      return { shortRunMs: /sameh's ai speech model|church model/i.test(model || '') ? 6000 : 0 };
    }
    setPhrases(list) { this.phrases = new Phrases(list, this.bible); }
    setQuoteIndex(qi) { this.quoteIndex = qi; }
    setFuzzyQuoteIndex(fi) { this.fuzzyIndex = fi; }
    setEnglishQuoteIndex(qi) { this.enQuoteIndex = qi; }
    setEnglishFuzzyIndex(fi) { this.enFuzzyIndex = fi; }
    // The operator put something on screen: later "عدد ٥" means that chapter.
    // quote: the verse is on the screen because it was quoted, not announced or read (see _accept: a later «عدد ٥» far from it
    // may mean the chapter being preached, this.preached)
    setContext(book, chapter, now, verse, quote) {
      this.context = { book, chapter, verse: verse == null ? null : verse, time: now || Date.now(), quote: !!quote };
      if (!quote) this.preached = this.context;
      this.guess = null;
    }
    reset() { this.recent.clear(); this.guessed.clear(); this.context = null; this.preached = null; this.guess = null; this.tail = []; this.quoteWords = []; this.enQuoteWords = []; this.part = { ar: null, en: null }; this.shortRun = { ar: null, en: null }; this.phraseOn = null; }

    _key(r) { return `${r.book}:${r.chapter}:${r.verse || 0}${r.verseEnd ? '-' + r.verseEnd : ''}`; }

    // "حبقوق 317": the speech engine wrote chapter and verse as one number
    _splitJoined(r) {
      const s = String(r.chapter), ok = [];
      if (r.verse != null || !/^\d{3,4}$/.test(s)) return null;
      for (let k = 1; k < s.length; k++) {
        const c = +s.slice(0, k), v = +s.slice(k);
        if (s[k] !== '0' && this.bible.valid(r.book, c, v)) ok.push([c, v]);
      }
      if (!ok.length) return null;
      return Object.assign({}, r, { chapter: ok[0][0], verse: ok[0][1], probable: r.probable || ok.length > 1 });   // two ways to read it: a guess
    }

    _accept(r, source, now, again) {
      // «103 عدد 3», taken for a psalm by its number alone: for certain only while the Psalms are being read
      if (r.psalmGuess && !(this.context && now - this.context.time <= this.opts.contextMs && this.context.book === 19)) r = Object.assign({}, r, { probable: true });
      // resolve context refs
      if (r.book == null) {
        const fresh = x => x && now - x.time <= this.opts.contextMs;
        let ctx = fresh(this.context) ? this.context : fresh(this.guess) ? this.guess : null;
        // A verse up because it was quoted, then «عدد واحد» far from it: the chapter being preached, announced or read in the
        // last ten minutes. (4 Dec evening service through Google: Genesis 49 read, the prayer «اجعل أقوال فمي…» put Psalm
        // 19:14 up, then «في تكوين 49 عدد واحد» was heard as «عدد واحد»: Psalm 19:1 went up.) Near it («عدد ١٣» after 19:14),
        // the chapter quoted.
        const p = this.preached;
        if (ctx && ctx === this.context && ctx.quote && p && now - p.time <= 600000 && (p.book !== ctx.book || p.chapter !== ctx.chapter) &&
            r.chapter == null && ctx.verse != null && r.verse != null && Math.abs(r.verse - ctx.verse) > 3) ctx = p;
        if (!ctx) return null;
        // «هنقرأ لغاية عدد 18» with John 3:16 on the screen: 3:16 to 18 (not 3:18 alone)
        if (r.upTo && ctx === this.context && ctx.verse != null && r.chapter == null && r.verse > ctx.verse)
          r = Object.assign({}, r, { verseEnd: r.verse, verse: ctx.verse });
        r = Object.assign({}, r, { book: ctx.book, chapter: r.chapter != null ? r.chapter : ctx.chapter });
        if (ctx === this.guess) r.probable = true;     // the chapter itself was a guess, so this is one too
        if (r.chapter == null) return null;
      } else if (r.chapter == null) {
        // a book named for reading, then a verse with no chapter («تكوين … من عدد 2 لغاية 3»): the chapter on the screen
        // if it is that book, the only chapter of a one-chapter book, else chapter 1 as a card to check
        const ctx = this.context && now - this.context.time <= this.opts.contextMs && this.context.book === r.book ? this.context : null;
        r = Object.assign({}, r, ctx ? { chapter: ctx.chapter } : SINGLE_CHAPTER.has(r.book) ? { chapter: 1 } : { chapter: 1, probable: true });
      } else if (!this.bible.valid(r.book, r.chapter, null)) {
        r = this._splitJoined(r);
        if (!r) return null;
      }
      if (!this.bible.valid(r.book, r.chapter, null)) return null;
      if (r.verse != null && !this.bible.valid(r.book, r.chapter, r.verse)) {
        if (r.strict) return null;                                   // a misheard book name with a verse that isn't there: not a reference
        r = Object.assign({}, r, { verse: null, verseEnd: null });   // misheard verse: keep chapter
      }
      if (r.verseEnd === -1 && r.verse != null) r = Object.assign({}, r, { verseEnd: this.bible.verseCount(r.book, r.chapter) });
      // "مزمور واحد من واحد لعشرة" (the psalm has six verses): to the end of the chapter
      if (r.verseEnd != null && r.verse != null && r.verseEnd > this.bible.verseCount(r.book, r.chapter)) r = Object.assign({}, r, { verseEnd: this.bible.verseCount(r.book, r.chapter) });
      if (r.verseEnd != null && (r.verseEnd <= r.verse || !this.bible.valid(r.book, r.chapter, r.verseEnd))) r = Object.assign({}, r, { verseEnd: null });
      const key = this._key(r);
      // found a moment ago: nothing new. (A guess is kept apart: it must not stop the verse being found for certain,
      // by its words or its reference, a moment later.)
      // (A reference that is said again is meant: "can you bring that back up? Matthew 28:19". Only the same words
      //  heard twice within a few seconds, as a preview and then as the finished sentence, are one mention.)
      // (again: a quote of a verse found a moment ago, passed on all the same: see _quote)
      const said = (source === 'reference' || source === 'context') && r.verse != null && !r.probable;
      const seen = m => { const last = m.get(key); return last && now - last < (said && m === this.recent ? 8000 : this.opts.dedupMs); };
      if (!again && (seen(this.recent) || (r.probable && seen(this.guessed)))) return null;
      // a chapter-only hit right after the same chapter+verse was found adds nothing
      if (r.verse == null) {
        for (const m of r.probable ? [this.recent, this.guessed] : [this.recent])
          for (const [k, tm] of m) if (k.startsWith(`${r.book}:${r.chapter}:`) && now - tm < this.opts.dedupMs) return null;
      }
      (r.probable ? this.guessed : this.recent).set(key, now);
      // a guess must not decide what a later «عدد ٥» means while a chapter that was heard clearly is being preached
      if (r.probable) this.guess = { book: r.book, chapter: r.chapter, time: now };
      else { this.context = { book: r.book, chapter: r.chapter, time: now }; if (source !== 'quote') this.preached = this.context; this.guess = null; }
      const c = {
        id: ++this.seq, key, source,
        book: r.book, chapter: r.chapter, verse: r.verse, verseEnd: r.verseEnd || null,
        label: refLabel(r), labelEn: refLabel(r, { lang: 'en' }),
        text: r.verse != null ? this.bible.verse(r.book, r.chapter, r.verse) : null,
        time: now,
      };
      if (r.probable) c.probable = true;
      if (r.from && c.verse != null && !c.verseEnd) c.from = true;
      return c;
    }

    processFinal(text, now) {
      now = now || Date.now();
      this.interimRefs = [];
      this.quotedSeen = false;     // (the words were a verse found or shown a moment ago: no card, but they were scripture)
      const english = isEnglish(text);
      const lang = english ? 'en' : 'ar';
      const toks = tokenize(text);
      const all = this.tail.concat(toks);
      const offset = this.tail.length;
      const out = [];
      for (const r of findRefs(all)) {
        if (r.end <= offset) continue;
        const c = this._accept(r, r.kind, now);
        if (c) { c.lang = lang; out.push(c); }
      }
      this.tail = all.slice(-this.opts.tailTokens);
      const index = english ? this.enQuoteIndex : this.quoteIndex;
      if (!this.opts.quotes || !index || !index.ready) return out;
      const L = this._look(text, english, now);
      if (L.cont) this.phraseOn = { it: L.cont.it, done: L.cont.done, lang, time: now };   // (it may go on in the next sentence)
      for (const it of L.hits) { const c = it.ref && this._phrase(it, now, lang); if (c) out.push(c); }
      if (L.used) this.part[lang] = null;
      let words = L.words;
      const c = L.q ? this._take(L.q, now, L.grown) : null;
      if (c && L.carried) { if (c !== SEEN) { c.lang = lang; c.joined = true; out.push(c); } }     // (found in short pieces: see _look)
      else if (c) { if (c !== SEEN) { c.lang = lang; out.push(c); } else this.quotedSeen = true; this.part[lang] = { words, q: L.q, added: L.added, time: now }; words = []; }
      else if (L.near) this.part[lang] = { words, q: L.near, added: L.added, time: now, near: true };
      // (a short sentence that found nothing: its words count as new for the one said straight after it; see _look)
      const run = this.shortRun[lang];
      this.shortRun[lang] = !(this.opts.shortRunMs > 0) || c || L.hits.length || L.added > 4 ? null
        : { n: (run && now - run.time <= this.opts.shortRunMs ? run.n : 0) + L.added, time: now };
      if (english) this.enQuoteWords = words; else this.quoteWords = words;
      return out;
    }

    // The words to look for a quote in (the last few said and this text, without the set prayers and formulas among
    // them) and the verse found in them. Changes nothing: processFinal acts on what it returns, quoteLive only looks.
    _look(text, english, now) {
      const lang = english ? 'en' : 'ar';
      const fresh = english ? enTokens(text) : qtokens(text);
      let words = (english ? this.enQuoteWords : this.quoteWords).concat(fresh), added = fresh.length;
      const on = this.phraseOn && this.phraseOn.lang === lang && now - this.phraseOn.time <= this.opts.phraseMs ? this.phraseOn : null;
      const { keep, hits, cont } = this.phrases.scan(words, english, on, words.length - fresh.length);
      if (hits.length || cont) {
        added = keep.slice(words.length - fresh.length).filter(Boolean).length;
        words = words.filter((w, k) => keep[k]);
      }
      words = words.slice(-this.opts.quoteWindow);
      const newFrom = Math.max(0, words.length - added);
      // A quote said in short pieces, a pause after every two or three words: Sameh's AI Speech Model ends a sentence at
      // each half-second pause («اذوا بالقيد اتاذى …» «ازاء نفسي» «في الحديد» «دخلت نفسه», Psalm 105:18, 4 Dec 2026), and
      // each piece alone brings too few new words for a card. So the short sentences said just before this one (four
      // words or fewer each, each within 6 s of the next: a long sentence arrives only when it ends), which found nothing,
      // count as new words too (up to 8). Only for that model (Detector.tuning).
      const run = this.shortRun && this.shortRun[lang];
      const carry = run && this.opts.shortRunMs > 0 && now - run.time <= this.opts.shortRunMs ? Math.min(run.n, this.opts.shortRunWords) : 0;
      const findFrom = Math.max(0, newFrom - carry);
      // A verse said in pieces («لأنه هكذا أحب الله العالم» … «حتى بذل ابنه الوحيد»): the first piece found the verse, which
      // uses its words up, and the next piece alone is too short to find it. So the piece before is looked at together
      // with this sentence first: more of the same verse than before is the verse being said in full (grown).
      let q = null, grown = false;
      // (a single word can finish a quote that was half heard: «… وتضحك على الزمان» then «الآتي», Proverbs 31:25, 5 Dec
      //  2026, through Sameh's AI Speech Model; it must still be more of that same verse)
      const part = this.part[lang], used = !!(part && (added >= 2 || (added === 1 && part.near)));
      if (used && now - part.time <= this.opts.partMs) {
        const joined = part.words.concat(words.slice(newFrom)).slice(-this.opts.quoteWindow);
        const j = this._find(joined, Math.max(0, joined.length - added - part.added), english, now);
        if (j && j.book === part.q.book && j.chapter === part.q.chapter && j.verse === part.q.verse && (!!j.fuzzy !== !!part.q.fuzzy || j.hits > part.q.hits)) {
          q = j; grown = true; words = joined; added = Math.min(joined.length, added + part.added);
        }
      }
      let carried = false;
      if (!q) {
        q = this._find(words, newFrom, english, now);
        // Found only with the short sentences before it counted as new: a card to check, never on the screen by itself,
        // and its words are not used up, so the next piece can still find the whole verse (and put it up as before):
        // «قد سمعت صلاتك» «قد رأيت دموعك» fits Isaiah 38:5 as well as 2 Kings 20:5, until «ها أنا ذا أشفيك». Not while other
        // verses are listed with the same words.
        if (!q && carry) { const c2 = this._find(words, findFrom, english, now); if (c2 && !(c2.alsoIn && c2.alsoIn.length)) { q = c2; carried = true; } }
      }
      // No verse, but three words or more of one in their order (a quote half heard, or said in two breaths: 2 Dec, «لأني
      // أنا ذا صانع أمر جديدًا.» … «الآن …», Isaiah 43:19): kept like a piece that found a verse, for the next sentence to
      // make up (it must then be the same verse, with more of its words, enough by the usual rules).
      // (also when the piece before was not made up by this sentence: this may be the first piece of another verse)
      const near = !q ? this._near(words, findFrom, english, now) : null;
      return { q, grown, words, added, hits, used, cont, near, carried };
    }
    // Words still being said: the verse they quote, if any -> { q, grown, lang }. Nothing is changed (the sentence is
    // looked at afresh when it is finished); take() makes the card when the screen rules want it now.
    quoteLive(text, now) {
      const english = isEnglish(text), index = english ? this.enQuoteIndex : this.quoteIndex;
      if (!this.opts.quotes || !index || !index.ready) return null;
      const L = this._look(text, english, now || Date.now());
      return L.q && !L.carried ? { q: L.q, grown: L.grown, lang: english ? 'en' : 'ar' } : null;   // (one found in short pieces: its card when the sentence ends)
    }
    take(found, now) {
      const key = `${found.q.book}:${found.q.chapter}:${found.q.verse}`, before = { key, recent: this.recent.get(key), guess: this.guess };
      const c = this._take(found.q, now || Date.now(), found.grown);
      if (!c || c === SEEN) return null;
      c.lang = found.lang;
      c.undo = before;
      return c;
    }
    // … and given back: the screen rules did not want it yet, so it is as if it had not been looked at
    untake(c) {
      const u = c && c.undo;
      if (!u) return;
      if (u.recent === undefined) this.recent.delete(u.key); else this.recent.set(u.key, u.recent);
      this.guess = u.guess;
    }

    // a set prayer was said: the card for its verse or passage
    _phrase(it, now, lang) {
      const context = this.context, guess = this.guess;
      const c = this._accept({ book: it.ref.book, chapter: it.ref.chapter, verse: it.ref.verse, verseEnd: it.ref.verseEnd }, 'phrase', now);
      if (!c) return null;
      if (it.action === 'card') { c.cardOnly = true; this.context = context; this.guess = guess; }
      c.lang = lang; c.phrase = it.text;
      return c;
    }

    // The verse these words are from: word for word, or (Arabic) with a few words heard differently. Changes nothing.
    _find(words, newFrom, english, now) {
      const index = english ? this.enQuoteIndex : this.quoteIndex;
      const fi = english ? this.enFuzzyIndex : this.fuzzyIndex, fuzzy = fi && fi.ready ? fi : null;
      const prefer = this.context && now - this.context.time < this.opts.contextMs ? this.context : null;
      let q = index.query(words, newFrom, prefer) || (fuzzy && fuzzy.query(words, newFrom, prefer)) || null;
      // A few words in a row are a verse's, word for word: more of that same verse may have been said with a word or
      // two different («الرب راعي فلا يعوزني شيئا»: «شيء»). That fuller match is kept beside the first one (match.more).
      if (q && !q.fuzzy && q.hits < 4 && fuzzy) {
        const f = fuzzy.query(words, newFrom, prefer);
        if (f && f.book === q.book && f.chapter === q.chapter && f.verse === q.verse && f.hits >= 5) q.more = { hits: f.hits, coverage: f.coverage, fresh: f.fresh, block: f.block, blockW: f.blockW, intro: f.intro, one: !(f.alsoIn && f.alsoIn.length) };
      }
      // A short verse said whole, word for word, here or across a pause («بكى يسوع», «صلوا بلا انقطاع», «طوبى للحزانى
      // لأنهم يتعزون»): two to four words are too few for the rules above, which count runs of three (29 Nov: "it does
      // not work for the short ones"). whole: it may go up by itself (Director._clear), when no other verse has the words.
      if (!english) {
        const s = this._shortVerse(words, newFrom);
        if (s && q && q.book === s.book && q.chapter === s.chapter && q.verse === s.verse) { q.whole = true; if (!q.alsoIn || !q.alsoIn.length) q.alsoIn = s.alsoIn; }
        else if (s && !q) q = s;
      }
      return q;
    }
    // Three words or more of one verse in their order, most of them just said, not enough for a card -> that verse, or null
    _near(words, newFrom, english, now) {
      const fi = english ? this.enFuzzyIndex : this.fuzzyIndex;
      if (!fi || !fi.ready) return null;
      const prefer = this.context && now - this.context.time < this.opts.contextMs ? this.context : null;
      const q = fi.query(words, newFrom, prefer, { minWords: 3, minFresh: 2, minScore: 9 });
      return q && q.block >= 3 ? q : null;
    }
    // The short verse (two to four words) that these words end with, or have just said all of -> a match, or null
    _shortVerse(words, newFrom) {
      if (!this._short) {
        this._short = new Map();
        this.bible.books.forEach((chs, bi) => chs.forEach((vs, ci) => vs.forEach((t, vi) => {
          const w = qtokens(t);
          if (w.length < 2 || w.length > 4) return;
          const k = w.map(soft).join(' ');
          if (!this._short.has(k)) this._short.set(k, []);
          this._short.get(k).push({ book: bi + 1, chapter: ci + 1, verse: vi + 1 });
        })));
      }
      const w = words.map(soft);
      for (let n = 4; n >= 2; n--) {
        for (let i = w.length - n; i >= 0 && i + n > newFrom; i--) {
          const refs = this._short.get(w.slice(i, i + n).join(' '));
          if (!refs || refs.length > 6) continue;           // («وكلم الرب موسى قائلا», forty times: no verse in particular)
          const r = refs[0];
          return { book: r.book, chapter: r.chapter, verse: r.verse, hits: n, weight: n, coverage: 1, fresh: Math.min(n, i + n - newFrom), block: n,
            blockW: n, whole: true, alsoIn: refs.slice(1, 4), ambiguous: refs.length > 1 };
        }
      }
      return null;
    }
    // … and its card. (grown: the rest of a verse whose first words were found a moment ago.)
    _take(q, now, grown) {
      const ctx = this.context;
      const last = this.recent.get(`${q.book}:${q.chapter}:${q.verse}`);
      // found or shown a moment ago: no new card, and its words are used up. The screen rules ask to be told all the
      // same (opts.again): the verse may have left the screen since, and saying it again then brings it back.
      const again = !!(last && now - last < this.opts.dedupMs);
      if (again && !this.opts.again) return SEEN;
      const c = this._accept({ book: q.book, chapter: q.chapter, verse: q.verse }, 'quote', now, again);
      if (!c) return again ? SEEN : null;
      if (again) c.again = true;
      if (again && grown) c.grown = true;
      c.match = { hits: q.hits, coverage: q.coverage, fuzzy: !!q.fuzzy, fresh: q.fresh, weight: q.weight, block: q.block, blockW: q.blockW, blockC: q.blockC, whole: !!q.whole, intro: !!q.intro };
      if (q.more) c.match.more = q.more;
      this.context = ctx;                      // quoted words do not decide what a later «عدد ٩» means: the last reference, or the verse on screen, does
      c.alsoIn = (q.alsoIn || []).map(r => Object.assign({}, r, { label: refLabel(r), labelEn: refLabel(r, { lang: 'en' }) }));
      return c;
    }

    // Interim text changes as the recognizer refines it, so only accept complete
    // book+chapter+verse references that are not at the very end of the text.
    processInterim(text, now) {
      now = now || Date.now();
      const all = this.tail.concat(tokenize(text));
      const offset = this.tail.length;
      const out = [];
      const lang = isEnglish(text) ? 'en' : 'ar';
      // The last word of a preview is often a guess at a word cut in half («يوحنا ثلاثة ستة عام» on the way to
      // «ستة عشر»): a reference counts once two previews in a row have it.
      const before = this.interimRefs || [], now_ = [];
      for (const r of findRefs(all)) {
        if (r.end <= offset || r.end >= all.length || r.kind !== 'reference' || r.verse == null) continue;
        const k = `${r.book}:${r.chapter}:${r.verse}:${r.verseEnd || 0}`;
        now_.push(k);
        if (!before.includes(k)) continue;
        const c = this._accept(r, 'reference', now);
        if (c) { c.lang = lang; out.push(c); }
      }
      this.interimRefs = now_;
      return out;
    }
  }

  // Spoken navigation: "العدد اللي بعده" / "الآية التالية" -> 'next', "العدد اللي قبله" -> 'prev'.
  // Needs a verse word (عدد / آية) so ordinary "اللي بعده" in a sentence doesn't trigger it.
  const NAV_VERSE = '[وفب]?(?:لل|ل)?(?:العدد|عدد|الايه|الاعداد|اعداد|الايات)';
  const NAV_REL = '(?:\\s+(?:اللي|الي|الذي|التي|اللى|لي|الل))?';
  const NAV_NEXT = new RegExp(`(?:^|\\s)${NAV_VERSE}${NAV_REL}\\s+(?:بعده|بعدها|بعديه|بعديها|بعد كده|بعد كدا|بعد ده|التالي|التاليه|الجاي|الجايه|اللي جاي)(?=\\s|$)|\\b(next|following) verse\\b|\\bverse after (that|this)\\b`);
  const NAV_PREV = new RegExp(`(?:^|\\s)${NAV_VERSE}${NAV_REL}\\s+(?:قبله|قبلها|قبليه|قبليها|قبل كده|قبل كدا|السابق|السابقه|فات|اللي فات|الي فات)(?=\\s|$)|\\b(previous|preceding) verse\\b|\\bverse before (that|this)\\b`);
  // "اللي بعده" / "اللي قبله" on their own. Everyday speech uses them too ("اليوم اللي بعده" = the
  // next day, "واللي بعده جه" = the one after him came), so they only count when they end the
  // sentence or come before a reading word ("اللي بعده بيقول"), and not after an ordinary noun.
  const NAV_BARE_REL = new Set(['اللي', 'الي', 'واللي', 'والي', 'فاللي', 'فالي', 'للي', 'وللي']);
  const NAV_BARE_NEXT = new Set(['بعده', 'بعدها', 'بعديه', 'بعديها']);
  const NAV_BARE_PREV = new Set(['قبله', 'قبلها', 'قبليه', 'قبليها']);
  const NAV_READ_NOUNS = new Set(['العدد', 'الايه', 'الاعداد', 'الايات', 'الكلام', 'الجزء', 'المقطع', 'السطر', 'الشاهد']);
  const NAV_READ_AFTER = new Set(['بيقول', 'يقول', 'بتقول', 'تقول', 'بيكمل', 'كمان', 'برضه', 'برضو', 'بقي', 'ايضا', 'يا', 'علي', 'نقراه', 'نقراها']);
  const NAV_NARRATIVE = new Set(['جه', 'جاء', 'جا', 'جت', 'جات', 'قال', 'قالت', 'كان', 'كانت', 'عمل', 'عملت', 'راح', 'راحت', 'مات', 'ماتت',
    'ملك', 'حكم', 'دخل', 'خرج', 'طلع', 'نزل', 'اتكلم', 'اتولد', 'اتولدت', 'جاب', 'شاف', 'عاش', 'بقي_']);
  // "لما اقول اللي بعده بيجي اللي بعده": someone is describing what the screen does, not asking for it
  const NAV_COMES = new Set(['بيجي', 'بييجي', 'ييجي', 'يجي', 'هييجي', 'هيجي', 'بيجيب', 'يجيب', 'هيجيب', 'بيظهر', 'يظهر', 'هيظهر', 'بيطلع', 'يطلع', 'هيطلع']);
  // "مش في اللي بعديها": it is not in the one after it
  const NAV_NOT = new Set(['مش', 'ومش', 'مو', 'ليس', 'وليس']);
  function detectBareNav(text) {
    const w = normalize(text).split(' ').filter(Boolean);
    let res = null;
    for (let i = 0; i + 1 < w.length; i++) {
      if (!NAV_BARE_REL.has(w[i])) continue;
      const dir = NAV_BARE_NEXT.has(w[i + 1]) ? 'next' : NAV_BARE_PREV.has(w[i + 1]) ? 'prev' : null;
      if (!dir) continue;
      const before = (w[i - 1] || '').replace(/^[وفب](?=ال)/, ''), after = w[i + 2];
      if (before.startsWith('ال') && !NAV_READ_NOUNS.has(before)) continue;              // "(و)اليوم اللي بعده"
      if (NAV_COMES.has(w[i - 1])) continue;                                             // "بيجي اللي بعده"
      if (NAV_NOT.has(w[i - 1]) || NAV_NOT.has(w[i - 2])) continue;                      // "مش (في) اللي بعده"
      if (after && NAV_NARRATIVE.has(after)) continue;                                   // "واللي بعده جه"
      if (after && !NAV_READ_AFTER.has(after)) continue;                                 // must end the sentence or go on reading
      res = { dir, at: i };
    }
    return res;
  }
  // -> { dir: 'next' | 'prev', bare: true when only "اللي بعده" / "اللي قبله" was said } or null
  function detectNavDetail(text) {
    const n = normalize(text);
    const mn = n.search(NAV_NEXT), mp = n.search(NAV_PREV);
    if (mn >= 0 || mp >= 0) {
      const dir = mp < 0 ? 'next' : mn < 0 ? 'prev' : (mn > mp ? 'next' : 'prev');   // whichever was said last
      return { dir, bare: false };
    }
    // the one word, and nothing else: "Next." / «التالي» ("Next verse." after an Arabic verse is often written «التالي»)
    if (/^(?:التالي|التاليه|next|next one)$/.test(n)) return { dir: 'next', bare: true };
    if (/^(?:السابق|السابقه|previous|previous one)$/.test(n)) return { dir: 'prev', bare: true };
    // what Google writes for "next verse" when it mishears it, as all that was said: "next word", "Nexus 1", «اكس بوكس», «نكسبر»
    if (/^(?:the )?next (?:verses|words?|first|birth|purse|worse|nurse)$|^nexus(?: (?:1|one|1 st|first))?$/.test(n)
      || /^(?:ال)?اكس بوكس$|^نكست(?: ?(?:فيرس|فرس|فيرز|بيرس))?$|^نكس ?(?:بر|فيرس|فرس|فيرز|بيرس)$|^نيكست(?: ?فيرس)?$/.test(n)) return { dir: 'next', bare: true };
    const b = detectBareNav(text);
    // «واللي بعدها؟» as a question is asked of the people listening (what comes next in a list, who reads on), not of
    // the screen; a reading that goes on is followed anyway
    if (b && /(?:[وفب]?ال{1,2}[يى]|و?لل[يى])\s+(?:بعد|قبل)(?:ه|ها|يه|يها)\s*[؟?]/.test(text)) return null;
    return b ? { dir: b.dir, bare: true } : null;
  }
  function detectNav(text) {
    const d = detectNavDetail(text);
    return d ? d.dir : null;
  }

  // ------------------------------------------------------------------
  // Video titles (YouTube playlists): notice when the speaker says a title
  // ------------------------------------------------------------------
  // Words that describe a video rather than name it; trimmed from the ends of title phrases.
  const VIDEO_GENERIC = new Set(['موسيقي', 'الموسيقي', 'ترنيمه', 'الترنيمه', 'ترانيم', 'توزيع', 'عزف', 'بيانو', 'كاريوكي',
    'لحن', 'كلمات', 'الكلمات', 'بالكلمات', 'كلمه', 'فيديو', 'الفيديو', 'كليب', 'اغنيه', 'اغاني', 'حصري', 'حصريا', 'جديد', 'جديده', 'كامله',
    'مع', 'اطفال', 'للاطفال', 'قصيده', 'هادئه', 'هاديه', 'مترجمه', 'مترجم', 'بالعربي',
    'official', 'video', 'audio', 'music', 'lyrics', 'lyric', 'instrumental', 'karaoke', 'piano', 'cover', 'hd', '4k',
    'live', 'full', 'version', 'new', 'hymn', 'song', 'worship', 'ctv', 'sat7', 'wmv', 'mp4', 'mp3', 'avi', 'mov', 'flv']);
  const isGeneric = w => VIDEO_GENERIC.has(w) || (w.length > 3 && /^[وب]/.test(w) && VIDEO_GENERIC.has(w.slice(1)));
  // Words that announce a song/video ("هنرنم ترنيمة …", "نشوف فيديو …"): needed before short titles.
  const VIDEO_CUES = new Set(['ترنيمه', 'الترنيمه', 'ترنيمة', 'نرنم', 'هنرنم', 'رنموا', 'نرنملك', 'نسبح', 'هنسبح', 'فيديو', 'الفيديو',
    'نشوف', 'هنشوف', 'نسمع', 'هنسمع', 'اغنيه', 'موسيقي', 'تشغيل', 'شغل', 'شغلوا', 'شغلي', 'نشغل', 'ترنيمتنا', 'ترانيم', 'لحن',
    'sing', 'song', 'hymn', 'play', 'video']);
  const stripAl = w => w.replace(/^و(?=..)/, '').replace(/^(ال|لل)(?=..)/, '');
  // Speech engines spell sung titles loosely: "تفوك" / "التفوق" for «تفك», "زبيحة" for «ذبيحة», "نفس" for
  // «نفسي». The skeleton keeps the consonants (no long vowels, no final vowel) and merges letters that
  // sound alike in Egyptian Arabic (ق/ك, ذ/ظ/ز, ث/ص/س, ط/ت, ض/د).
  const skelCache = new Map();
  function skel(w) {
    let k = skelCache.get(w);
    if (k !== undefined) return k;
    k = stripAl(w);
    if (/^[ء-ي]{2,}$/.test(k)) {
      if (k.length > 3) k = k.replace(/[اهي]$/, '');
      k = (k[0] + k.slice(1).replace(/[اوي]/g, ''))
        .replace(/ق/g, 'ك').replace(/[ذظ]/g, 'ز').replace(/[ثص]/g, 'س').replace(/ط/g, 'ت').replace(/ض/g, 'د');
    }
    if (skelCache.size > 20000) skelCache.clear();
    skelCache.set(w, k);
    return k;
  }
  // "ياسيدي" / "يا سيدي", "يامفتاح" / "يا مفتاح": titles and speech engines write the vocative both ways
  const NOT_YA = new Set(['ياسمين', 'ياسر', 'يارا', 'ياكل', 'ياخد', 'يافا', 'ياقوت', 'يابس', 'يانصيب']);
  const splitYa = toks => toks.flatMap(w => (/^يا[ء-ي]{2,}$/.test(w) && !NOT_YA.has(w) ? ['يا', w.slice(2)] : [w]));
  function lev1(a, b) {          // true when edit distance <= 1
    if (Math.abs(a.length - b.length) > 1) return false;
    let i = 0, j = 0, edits = 0;
    while (i < a.length && j < b.length) {
      if (a[i] === b[j]) { i++; j++; continue; }
      if (++edits > 1) return false;
      if (a.length > b.length) i++; else if (b.length > a.length) j++; else { i++; j++; }
    }
    return edits + (a.length - i) + (b.length - j) <= 1;
  }
  // the edits between a and b (two letters swapped count as one), or -1 when more than max (the search boxes: «هعدي» for
  // «هاعدي»; moved here from the console's song search on 8 Dec 2026)
  function levMax(a, b, max) {
    if (Math.abs(a.length - b.length) > max) return -1;
    let pp = null, prev = Array.from({ length: b.length + 1 }, (_, j) => j);
    for (let i = 1; i <= a.length; i++) {
      const cur = [i];
      let low = i;
      for (let j = 1; j <= b.length; j++) {
        cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
        if (pp && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) cur[j] = Math.min(cur[j], pp[j - 2] + 1);
        if (cur[j] < low) low = cur[j];
      }
      if (low > max) return -1;
      pp = prev; prev = cur;
    }
    return prev[b.length] <= max ? prev[b.length] : -1;
  }
  function tokEq(a, b) {
    if (a === b) return true;
    const x = stripAl(a), y = stripAl(b);
    if (x === y && x.length >= 2) return true;
    return Math.min(x.length, y.length) >= 4 && lev1(x, y);    // عايز / عايزه
  }
  // How well a spoken word matches a title word: 1 = same word, 0.8 = same skeleton ("تفوك" / «تفك»),
  // 0.6 = skeletons one letter apart ("اقدم" / «باقدم»), 0 = different.
  function tokSim(a, b) {
    if (tokEq(a, b)) return 1;
    // «رب» / «ربي», «قلب» / «قلبي»: the "my" at the end comes and goes when a title is said, and when it is heard
    if ((a === b + 'ي' || b === a + 'ي') && Math.min(a.length, b.length) >= 2) return 0.8;
    // «لهم» for «الهم»: the article's alef swallowed, as Soniox wrote it (26 Nov)
    if ((b === 'ا' + a || a === 'ا' + b) && /^ال/.test(a.length > b.length ? a : b) && Math.min(a.length, b.length) >= 3) return 0.8;
    const x = skel(a), y = skel(b);
    if (x.length < 3 || y.length < 3) return 0;
    if (x === y) return 0.8;
    return lev1(x, y) ? 0.6 : 0;
  }
  // Lines up a title phrase p with spoken words w (in order, gaps allowed), scoring each word with
  // tokSim. Two title words the speech engine wrote as one ("لايكون" for «لا يكون») or one title word
  // it split in two still count. Returns [score, number of spoken words used].
  // How many letters must change for a to become the beginning of b (b may go on after it).
  function prefixDist(a, b) {
    let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
    for (let i = 1; i <= a.length; i++) {
      const cur = [i];
      for (let j = 1; j <= b.length; j++) cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      prev = cur;
    }
    return Math.min(...prev);
  }
  function align(p, w) {
    const n = p.length, L = w.length;
    const GAP = 0.25;              // each extra spoken word inside the title costs a little
    const dp = [];
    for (let i = 0; i <= n; i++) dp.push(new Float64Array(L + 1));
    for (let i = 1; i <= n; i++) {
      for (let j = 1; j <= L; j++) {
        let v = Math.max(dp[i - 1][j], dp[i][j - 1] - (i < n ? GAP : 0), dp[i - 1][j - 1] + tokSim(p[i - 1], w[j - 1]));
        if (i >= 2) { const x = tokSim(p[i - 2] + p[i - 1], w[j - 1]); if (x) v = Math.max(v, dp[i - 2][j - 1] + 2 * x); }
        if (j >= 2) { const x = tokSim(p[i - 1], w[j - 2] + w[j - 1]); if (x) v = Math.max(v, dp[i - 1][j - 2] + x); }
        dp[i][j] = v;
      }
    }
    const best = dp[n][L];
    let used = L;
    while (used > 0 && dp[n][used - 1] >= best - 1e-9) used--;
    return [best, used];
  }
  // a cue word, also when misheard ("ترنيمي" for «ترنيمة»)
  const CUE_SKELS = new Set(['ترنيمه', 'نرنم', 'هنرنم', 'رنموا', 'نرنملك', 'هنرنملك', 'ترنيمتنا', 'ترانيم', 'ترنيمت', 'ترنيمات'].map(skel));
  const CUE_LONG = [...CUE_SKELS].filter(k => k.length >= 4);
  const isCue = w => VIDEO_CUES.has(w) || VIDEO_CUES.has(stripAl(w)) || CUE_SKELS.has(skel(w)) ||
    (w.length >= 5 && /^[ء-ي]+$/.test(w) && skel(w).includes('رنم') && CUE_LONG.some(k => lev1(skel(w), k)));

  // ---- Was the hymn announced? -------------------------------------------------------------------------------------
  // A hymn starts by itself only when the speaker says that we are about to sing, hear or play it: «خلونا نرنم مع بعض
  // ترنيمة …», «تعالوا نسبح ونقول …», «نكمل تسبيح ونقول …», «نسمع ترنيمة …», «شغلوا …», "let's sing …" (how worship
  // leaders say it in the recorded services). A first line said in a prayer, a title on its own, or a hymn quoted in a
  // sermon («فيه ترنيمة جميلة بتقول …») makes a card, and Play is one click.
  // (17 Nov 2026: «يا راويني يا يسوع بحنانك», said to try it out, started the video. "So anyone who stands up and says
  //  that sets it off?")
  // we sing / we praise / (to the operator) play
  const WE_SING = new Set(['نرنم', 'هنرنم', 'حنرنم', 'بنرنم', 'نرتل', 'هنرتل', 'حنرتل', 'نسبح', 'هنسبح', 'حنسبح', 'بنسبح', 'نغني', 'هنغني', 'حنغني',
    'نشغل', 'هنشغل', 'شغل', 'شغلوا', 'شغلي']);
  const WE_SING_SKELS = new Set(['نرنم', 'هنرنم', 'حنرنم'].map(skel));
  // "we" and "let us" beside a word for a hymn («نسمع ترنيمة», «تعالوا … الترنيمة دي», "let's … song")
  const WE_OTHER = new Set(['نسمع', 'هنسمع', 'حنسمع', 'نشوف', 'هنشوف', 'حنشوف', 'نقول', 'هنقول', 'بنقول', 'نكمل', 'هنكمل', 'نختم', 'هنختم', 'نبدا', 'هنبدا', 'نبتدي',
    'نقف', 'نرجع', 'تعالوا', 'تعالو', 'تعالي', 'تعال', 'خلونا', 'خلينا', 'يلا', 'يالا', 'ياللا', 'هيا', 'let', 'lets', 'we', 'well', 'will', 'gonna', 'together', 'everybody', 'everyone', 'please']);
  // a hymn, a song, a video ("sing" and "play" too: in English they need the "let's" as much as the noun does)
  const SING_NOUN = new Set(['ترنيمه', 'ترنيمتنا', 'ترانيم', 'تسبيح', 'تسبيحنا', 'تسبيحتنا', 'تسبحه', 'تسبيحه', 'فيديو', 'اغنيه', 'song', 'hymn', 'video', 'chorus', 'sing', 'play']);
  // words that stand between the announcement and the title («الترنيمة اللي بتقول …», «نرنم مع بعض …», «نرنم للرب ونقول …»)
  const CONNECT = new Set(['اللي', 'الي', 'التي', 'الذي', 'بتقول', 'تقول', 'بيقول', 'يقول', 'نقول', 'بنقول', 'هنقول', 'احنا', 'مع', 'بعض', 'بعضنا', 'كده', 'كدا', 'دي', 'ده', 'ديه', 'هذه', 'هذا',
    'كلنا', 'سوا', 'معا', 'بعنوان', 'اسمها', 'اسمه', 'للرب', 'رب', 'ربنا', 'يا', 'جماعه', 'في', 'و', 'كمان', 'دلوقتي', 'الان', 'النهارده', 'بقي', 'تاني',
    'called', 'titled', 'the', 'this', 'that', 'together', 'now', 'of', 'a', 'an', 'our', 'next', 'with', 'me', 'us', 'to', 's', 'all']);
  // … of those, the ones that never begin a title: skipped when looking for where the title starts («يا» and «رب»
  // begin a hundred titles, so they are not skipped there)
  const AFTER_CUE = new Set(['اللي', 'الي', 'التي', 'الذي', 'بتقول', 'تقول', 'بيقول', 'يقول', 'نقول', 'بنقول', 'هنقول', 'احنا', 'مع', 'بعض', 'بعضنا', 'كده', 'كدا', 'دي', 'ده', 'ديه', 'هذه', 'هذا',
    'كلنا', 'سوا', 'معا', 'بعنوان', 'اسمها', 'اسمه', 'للرب', 'و', 'كمان', 'دلوقتي', 'الان', 'النهارده', 'بقي', 'تاني',
    'called', 'titled', 'the', 'this', 'that', 'together', 'now', 'a', 'an', 'our', 'next', 'with', 'me', 'us', 'to', 's']);
  const isAfterCue = w => AFTER_CUE.has(w) || AFTER_CUE.has(w.replace(/^و(?=..)/, ''));
  // said to God, not to the congregation: «نسبح اسمك», «نرنم لك»
  const TO_GOD = new Set(['اسمك', 'لاسمك', 'لك', 'ليك', 'لشخصك', 'شخصك', 'بيك', 'فيك']);
  const bare = w => w.replace(/^[وف](?=...)/, '');
  const isWeSing = w => { const k = bare(w); return WE_SING.has(k) || (k.length >= 4 && /^[ء-ي]+$/.test(k) && !/^(ال|لل)/.test(k) && WE_SING_SKELS.has(skel(k))); };
  const HYMN_SKEL = skel('ترنيمه');
  const isHymnNoun = w => {
    const k = stripAl(w), k2 = k.replace(/^[بفل](?=...)/, '');
    // («ترنيمت على ضرب الأوتار»: the ة said as ت before the name that follows it, and written so)
    const k3 = /^[ء-ي]{4,}ت$/.test(k2) ? k2.slice(0, -1) + 'ه' : '';
    return SING_NOUN.has(k) || SING_NOUN.has(k2) || (!!k3 && SING_NOUN.has(k3)) ||
      (/^[ء-ي]{5,}$/.test(k) && (skel(k) === HYMN_SKEL || skel(k2) === HYMN_SKEL));       // ("ترنيمي" for «ترنيمة»)
  };
  // «ترنيمة» as the speech engines heard it in a family's test on 26 Nov: Soniox wrote «تقريباً» every time (nine times),
  // the local model «ترميمت» and «الترميم». They are words of their own too, so a hymn's name has to follow them as it is
  // written for them to count.
  const HYMN_MISHEARD = new Set(['تقريبا', 'التقريب', 'ترميم', 'الترميم', 'ترميمه', 'الترميمه', 'ترميمت']);
  const isMisheardHymn = w => HYMN_MISHEARD.has(w) || HYMN_MISHEARD.has(w.replace(/^و(?=...)/, ''));
  const isConnect = w => CONNECT.has(w) || CONNECT.has(stripAl(w));
  // «مرنم ترنيمة», «النم ترنيمي»: «نرنم» misheard, believed only right beside the word for a hymn
  const nearWeSing = w => { const k = bare(w); return k.length >= 3 && k.length <= 6 && /^[ء-ي]+$/.test(k) && [...WE_SING_SKELS].some(x => lev1(skel(k), x)); };
  // What announces the title that starts at words[s]? 'invite': we are about to sing or hear it. 'cue': a word for a
  // hymn or for singing is there, but not that. null: nothing. Looks back over the connecting words and up to two others.
  function herald(words, s) {
    let others = 0;
    for (let i = s - 1, n = 0; i >= 0 && n < 10; i--, n++) {
      const w = words[i];
      if (isWeSing(w)) return TO_GOD.has(words[i + 1]) ? 'cue' : 'invite';
      if (isHymnNoun(w)) {
        // "we" somewhere in the words before it («وخلينا نيجي كلنا كده بانكسار قدام الرب ونرنم مع بعض الترنيمة …»: the
        // «ونرنم» is often misheard, the «خلينا» ten words back is not), or «مع بعض» right before it
        if (!/^ترانيم$/.test(stripAl(w)) && words[i - 2] === 'مع' && /^بعض(نا)?$/.test(words[i - 1] || '')) return 'invite';
        for (let j = i - 1, m = 0; j >= 0 && m < 11; j--, m++) {
          const x = words[j];
          if ((isWeSing(x) && !TO_GOD.has(words[j + 1])) || WE_OTHER.has(bare(x)) || WE_OTHER.has(x) || (m < 2 && nearWeSing(x))) return 'invite';
        }
        return 'cue';
      }
      if (isCue(w)) return 'cue';
      if (!isConnect(w) && ++others > 2) return null;
    }
    return null;
  }
  // A hymn is named or announced in these words («ترنيمة …», «نرنم …»): words of a verse in them are the hymn's name
  // («ترنيمة باركي يا نفسي الرب» is not Psalm 104:35 said, 26 Nov), so they do not go up as the verse while being said.
  const saysHymn = text => splitYa(normalize(text).split(' ').filter(Boolean)).some(w => isHymnNoun(w) || isWeSing(w));
  // A hymn asked for («ترنيمة …», «هنرنم …») in this sentence, or at the end of the one before (prev): the words after it as
  // they are, for the songs' titles (SongLines.named). SongIndex.process passes over a word for a hymn after the
  // announcement, and so missed a name that begins with one (5 Dec: «هنرنم ترنيمة.» then «تسبيح للرب هيعلى.», for «تسبيح
  // للرب يعلا»). -> { kind, heard, words, … } as SongIndex.process gives, with no videos; or null
  function hymnAsked(prev, text) {
    const pw = splitYa(normalize(prev || '').split(' ').filter(Boolean)).slice(-3);
    const words = pw.concat(splitYa(normalize(text || '').split(' ').filter(Boolean))), from = pw.length;
    for (let c = words.length - 1; c >= 0; c--) {
      const k = stripAl(words[c]).replace(/^[بفل](?=...)/, '');
      if (!(skel(k) === HYMN_SKEL || k === 'ترنيمتنا' || isWeSing(words[c]))) continue;     // (not «تسبيح»: it may be the name)
      let q0 = c + 1;
      while (q0 < words.length && (/^(ا{2,}|ا+م+|ام+|ه+م+)$/.test(words[q0]) || skel(stripAl(words[q0])) === HYMN_SKEL)) q0++;
      const q = words.slice(q0, q0 + 10);
      if (q0 < from || q.length < 2) return null;          // (its name all in the sentence before, or not said yet)
      return { kind: herald(words, q0) === 'invite' ? 'invite' : 'cue', heard: q.slice(0, 5).join(' '), words: q, matches: [], close: false,
        named: true, titled: true, strong: true, repeat: false };
    }
    return null;
  }
  // … or the title comes first: «أجمل من كل الناس. آمين، تعالوا نقف ونرنم الترنيمة دي»
  function heraldAfter(words, e) {
    let we = false;
    for (let i = e, n = 0; i < words.length && n < 8; i++, n++) {
      const w = words[i];
      if (isWeSing(w) || WE_OTHER.has(bare(w))) we = true;
      if (we && isHymnNoun(w) && /^(دي|ديه|ده|هذه)$/.test(words[i + 1] || '')) return 'invite';
    }
    return null;
  }

  // "(Official Video)" / "(موسيقي)" in brackets says nothing about the song; other words in brackets are its other name
  const BRACKET_JUNK = /^(official|video|audio|lyrics?|hd|4k|live|cover|instrumental|karaoke|music|موسيقي|موسيقى|كلمات|كلمات ولحن|كلمة ولحن|كلمه ولحن|بالكلمات|مترجمة|مترجمه|مترجم|حصري|حصريا|فيديو|كاريوكي)( .*)?$/i;
  function splitTitle(title) {
    let t = String(title || '')
      .replace(/\.(wmv|mp4|mp3|avi|mov|flv|mkv|webm)\b/gi, ' ')      // file names used as titles
      .replace(/[«»“”„"]/g, ' ')                                      // ترنيمة "سوف أدخل أبوابك": the quotes hold the song's name, keep it
      .replace(/#[^\s#]+/g, ' ')
      .replace(/[\u{1F000}-\u{1FFFF}\u2600-\u27BF\uFE0F]/gu, ' ');    // emoji
    const extra = [];
    t = t.replace(/[([{【]([^)\]}】]*)[)\]}】]/g, (m, inner) => {
      const x = inner.trim();
      if (x && !BRACKET_JUNK.test(x)) extra.push(x);
      return ' | ';
    });
    // " - ", "- " and "-" between Arabic words ("سلامك فاق العقول- موسيقى وكلمات"), "_", "|", "/", "+", "..", and a Latin
    // l standing for a bar between Arabic words ("موسيقى ترنيمة إسألونى عن يسوع l طبقة 1 l توزيع بولس باسيلى")
    return t.split(/\s+[-–—:_]\s*|\s*[-–—_]\s+|(?<=[\u0600-\u06FF])[-–—_](?=[\u0600-\u06FF])|\s*\.\.+\s*|[|｜•·/\+]+|(?<=[\u0600-\u06FF0-9])\s+[lI]\s+(?=[\u0600-\u06FF0-9])/)
      .concat(extra)
      // Arabic and English run together ("أقـوياء aqwiya2", "homghalabouh هم غلبوه"): two names
      .flatMap(x => (x || '').split(/(?<=[\u0600-\u06FF])\s+(?=[A-Za-z])|(?<=[A-Za-z0-9])\s+(?=[\u0600-\u06FF])/))
      .map(x => x.trim()).filter(Boolean);
  }

  // words every prayer is full of; a title made only of them can't be told apart from praying
  const TITLE_COMMON = new Set(['يا', 'رب', 'يارب', 'ربي', 'ربنا', 'الرب', 'انت', 'انا', 'احنا', 'في', 'من', 'علي', 'الي', 'لك', 'ليك', 'ليا', 'معايا',
    'يسوع', 'ايسوع', 'المسيح', 'الله', 'ابويا', 'سيدي', 'كل', 'مع', 'و', 'هو', 'هي', 'ده', 'دي', 'اللي', 'ما', 'لا']);

  class VideoMatcher {
    // videos: [{id, title, playlist}]
    constructor(videos, opts) {
      this.opts = Object.assign({ dedupMs: 5 * 60 * 1000, tailTokens: 24 }, opts || {});
      this.videos = videos || [];
      this.tail = [];
      this.recent = new Map();
      // boilerplate: title parts / words shared by many titles in the list ("توزيع بولس باسيلى")
      const partCount = new Map(), laterCount = new Map(), wordCount = new Map();
      const parts = this.videos.map(v => splitTitle(v.title).map(p => normalize(p)).filter(Boolean));
      for (const ps of parts) {
        for (const p of new Set(ps)) partCount.set(p, (partCount.get(p) || 0) + 1);
        for (const p of new Set(ps.slice(1))) laterCount.set(p, (laterCount.get(p) || 0) + 1);
        for (const w of new Set(ps.join(' ').split(' '))) wordCount.set(w, (wordCount.get(w) || 0) + 1);
      }
      const n = this.videos.length;
      // ... and singer / team / album names that follow the song's name in 3 or more titles
      // ("ترنيمة … - الحياة الأفضل"): saying them can't tell which video is meant
      const boiler = new Set([...partCount].filter(([p, c]) => (n >= 3 && c >= Math.max(3, n * 0.25)) || (laterCount.get(p) || 0) >= 3).map(([p]) => p));
      const HYMN = skel('ترنيمه');   // also misspelled in titles: "ترنمية"
      const commonWord = w => isGeneric(w) || skel(w) === HYMN || (n >= 4 && (wordCount.get(w) || 0) >= n * 0.6);
      this.entries = this.videos.map((v, i) => {
        const phrases = [];
        const seen = new Set();
        for (const part of parts[i]) {
          if (boiler.has(part) || /^طبقه(\s|\d|$)/.test(part)) continue;     // («طبقة 1»: the key it is played in, not a name)
          const toks = part.split(' ').filter(Boolean);
          while (toks.length && commonWord(toks[0])) toks.shift();
          while (toks.length && commonWord(toks[toks.length - 1])) toks.pop();
          const key = toks.join(' ');
          if (!toks.length || seen.has(key)) continue;
          const letters = key.replace(/ /g, '').length;
          if (letters < 4) continue;
          seen.add(key);
          const p = splitYa(toks);
          p.text = key;                 // as written in the title, for the "Heard: …" note
          // the words that make this title itself: «يا رب يا واحة» is «واحة», not «يا رب»
          p.content = p.filter(w => !TITLE_COMMON.has(stripAl(w)) && !TITLE_COMMON.has(w));
          phrases.push(p);
        }
        return { video: v, phrases };
      });
    }
    // Strong phrases match on their own; short or common ones need a cue word just before them.
    // ("ربنا موجود", "يا رب ارحم" are everyday phrases; "انا عايز اشكرك" is clearly a title)
    static needsCue(p) {
      return p.length <= 2 || p.join('').length < 10;
    }
    match(words, from) {
      const out = [];
      const pairs = words.map((w, i) => w + (words[i + 1] || ''));
      for (const e of this.entries) {
        let best = null;
        for (const p of e.phrases) {
          const n = p.length, p01 = n >= 2 ? p[0] + p[1] : null;
          for (let s = 0; s < words.length; s++) {
            const w0 = words[s];
            if (!(tokSim(w0, p[0]) || (p01 && tokSim(w0, p01)) || (s + 1 < words.length && tokSim(pairs[s], p[0])) ||
                  (n >= 4 && tokSim(w0, p[1])))) continue;
            const how = herald(words, s);
            const cued = !!how;
            if (!cued && VideoMatcher.needsCue(p)) continue;
            const [m, used] = align(p, words.slice(s, s + n + 2));
            const win = words.slice(s, s + Math.max(used, 1));
            if (p.content && p.content.length && !p.content.every(cw => win.some(w => tokSim(w, cw) >= 0.8 ||
              (cw.length >= 3 && w.length > cw.length && (w.endsWith(cw) || w.startsWith(cw)))))) continue;   // «لايكون» = «لا يكون»
            // announced titles may be misheard a little; unannounced ones must be said (almost) exactly
            const need = n >= 4 ? Math.ceil(n * 0.75) : n * (cued ? 0.75 : 0.9);
            if (m < need - 1e-9) continue;
            const end = s + used;
            if (end <= from) continue;                        // already handled earlier
            const q = Math.min(1, m / n);
            const score = q + n * 0.08 + (cued ? 0.1 : 0);
            // "sure" = safe to play by itself: we were invited to sing or hear it, and its title was heard clearly
            const invited = how === 'invite' || heraldAfter(words, end) === 'invite';
            if (!best || score > best.score) best = { score, phrase: p.text || p.join(' '), start: s, end, cued, invited, sure: invited && q >= 0.85 };
          }
        }
        if (best) out.push(Object.assign({ video: e.video }, best));
      }
      return out.sort((a, b) => b.score - a.score);
    }
    // Feed finished sentences; returns the videos mentioned. A video already mentioned in the last few
    // minutes comes back with repeat: true (highlight its card again, don't add or play it again).
    process(text, now) {
      now = now || Date.now();
      const toks = splitYa(normalize(text).split(' ').filter(Boolean));
      const words = this.tail.concat(toks);
      const found = this.match(words, this.tail.length);
      this.tail = words.slice(-this.opts.tailTokens);
      // several videos matched the same words: keep only the best one
      const kept = found.length > 1 ? found.filter((f, i) => i === 0 || f.score >= found[0].score - 0.001 && f.phrase !== found[0].phrase) : found;
      for (const f of kept) {
        const last = this.recent.get(f.video.id);
        f.repeat = !!(last && now - last < this.opts.dedupMs);
        this.recent.set(f.video.id, now);
      }
      return kept;
    }
    reset() { this.tail = []; this.recent.clear(); }
    phrasesFor(id) { const e = this.entries.find(x => x.video.id === id); return e ? e.phrases.map(p => p.text || p.join(' ')) : []; }
  }

  // ------------------------------------------------------------------
  // The video database: the titles of whole playlists and channels (thousands of hymns, data\songs.json). Too many to
  // listen for all the time, and nothing in it plays by itself. It is asked
  //   - when a hymn is announced or named («نرنم مع بعض ترنيمة …», «الترنيمة اللي بتقول …») and the service's own
  //     playlists do not have it: every song whose title begins with what was said, for a card to pick from;
  //   - when the operator types in the Videos tab's search box.
  // ------------------------------------------------------------------
  class SongIndex {
    // videos: [{ id, title, source }]
    constructor(videos) {
      this.videos = videos || [];
      this.entries = new VideoMatcher(this.videos).entries;       // each title's own words, without what many titles share
      this.norm = this.videos.map(v => normalize(v.title));
      this.own = this.entries.map(e => [...new Set(e.phrases.flatMap(p => [...p]))]);     // (the words of each song's own name)
      this.tail = []; this.base = 0; this.done = new Set(); this.recent = new Map();
    }
    get size() { return this.videos.length; }
    // A hymn asked for by a name heard a little differently, and nothing begins like it: the titles nearest to it
    // (nearestTitle), best first. -> [{ video, score, said }]
    nearTitles(q, limit) {
      const w = splitYa(q).map(x => normalize(x)).filter(Boolean).slice(0, 10);
      if (!this.nearList) {               // (built the first time it is needed)
        this.nearList = [];
        this.entries.forEach((e, k) => { for (const p of e.phrases) { const t = [...p].filter(Boolean); if (t.length >= 3) this.nearList.push([k, t]); } });
      }
      const by = new Map();
      for (const [k, t] of this.nearList) {
        const n = nearestTitle(w, [[k, t]]);
        if (n && (!by.has(k) || n.score > by.get(k))) by.set(k, n.score);
      }
      return [...by].sort((a, b) => b[1] - a[1]).slice(0, limit || 8).map(([k, score]) => ({ video: this.entries[k].video, score, said: w.join(' '), whole: false }));
    }
    // The songs whose title begins with the words q (what was said after the announcement; the first one or two may be
    // other words). Best first: the same hymn in other keys and versions, and hymns that begin alike, all come.
    // close: one of the title's first three or more words may have been heard as another word («مستحق كل المادة» for
    // «مستحق كل المجد»), when the first word is right. Asked for when nothing begins exactly like the words.
    lookup(q, limit, close) {
      q = splitYa(q).slice(0, 10);
      const found = new Map();
      for (let off = 0; off <= (close ? 0 : 2) && off + 2 <= q.length; off++) {
        const w = q.slice(off, off + 8);
        for (const e of this.entries) {
          let best = 0, said = '', whole = false;
          for (const p of e.phrases) {
            const K = Math.min(p.length, w.length, 6);
            if (K < 2) continue;
            // the title starts where the words start (two words written as one, or one as two, still count)
            if (!(tokSim(w[0], p[0]) || tokSim(w[0], p[0] + p[1]) || tokSim(w[0] + w[1], p[0]))) continue;
            const [m, used] = align(p.slice(0, K), w.slice(0, K + 1));
            if (close ? !(K >= 3 && m >= K - 1 - 1e-9 && tokSim(w[0], p[0]) === 1) : m < K * 0.75 - 1e-9) continue;
            // … and holds a word that is the song's own («يا رب» begins a hundred titles)
            const win = w.slice(0, Math.max(used, 1));
            const own = (p.content || p).filter(cw => p.indexOf(cw) < K);
            if (!own.some(cw => win.some(x => tokSim(x, cw) >= 0.8 || (cw.length >= 3 && x.length > cw.length && (x.endsWith(cw) || x.startsWith(cw)))))) continue;
            const score = m + (K === p.length ? 0.5 : 0) + 0.3 * m / K - 0.02 * (p.length - K) - 0.4 * off;
            if (score > best) { best = score; said = win.join(' '); whole = K === p.length && m >= K - 0.25; }
          }
          const had = found.get(e.video.id);
          if (best && (!had || best > had.score)) found.set(e.video.id, { video: e.video, score: best, said, whole });
        }
      }
      const out = [...found.values()].sort((a, b) => b.score - a.score);
      const top = out.length ? out[0].score : 0;
      // (a shorter title that was said whole is the same hymn under a shorter name: «مالي سواك» beside «مالي سواك يا سيدي»)
      return out.filter(x => x.whole || x.score >= Math.max(top - 1.3, top * 0.6)).slice(0, limit || 12);
    }
    // Titles that sound like the words when the words are run together: a word said once or twice where the title has it
    // three times, two words heard as one or one as two, the end of a word cut off («قدوس قدوس هات صوت الملائ» and «قدوس،
    // ها صوت الملائكة» for «قدوس قدوس قدوس هاصوت الملائكة»). The first word must be the title's; then most of the letters,
    // in order, a word said again and again counted once. Best first.
    near(q, limit, min) {
      const once = ws => ws.filter((w, i) => i === 0 || w !== ws[i - 1]);
      const said = once(q.slice(0, 8)).join('');
      if (said.length < 10) return [];
      const out = [];
      for (const e of this.entries) {
        let best = 0;
        for (const p of e.phrases) {
          if (!p.length || tokSim(q[0], p[0]) !== 1) continue;
          const sim = 1 - prefixDist(said, once(p).join('').slice(0, said.length + 8)) / said.length;
          if (sim > best) best = sim;
        }
        if (best >= (min || 0.7)) out.push({ video: e.video, score: 5 * best, said: q.slice(0, 5).join(' '), whole: false });
      }
      return out.sort((a, b) => b.score - a.score).slice(0, limit || 6);
    }
    // The words typed in the search box: every one of them must be in the title, as typed, or as a word of the song's
    // own name that sounds the same («الفخار» / «الفخاري», «اتكالي» / «إتكالى»). Titles that begin with them first.
    search(text, limit) {
      const q = normalize(text).split(' ').filter(Boolean);
      if (!q.length) return [];
      const out = [];
      for (let i = 0; i < this.videos.length; i++) {
        const t = this.norm[i];
        let score = 0;
        for (const w of q) {
          const at = t.indexOf(w);
          if (at >= 0) { score += 2 - Math.min(1, at / 80); continue; }
          if (w.length >= 3 && this.own[i].some(x => tokSim(x, w) >= 0.8)) { score += 1; continue; }
          score = 0; break;
        }
        if (score > 0) out.push({ video: this.videos[i], score });
      }
      return out.sort((a, b) => b.score - a.score).slice(0, limit || 60).map(x => x.video);
    }
    // Feed finished sentences. When a hymn is announced or named in this one, gives
    //   { kind: 'invite' | 'cue', heard: the words after the announcement, matches: [{ video, score, said }], repeat,
    //     close: nothing begins exactly like that, these are the nearest (a word of the title was heard differently),
    //     named: it was called a hymn («ترنيمة …») and we were invited to sing it, and words of its own followed,
    //     titled: the word for a hymn came right before them («ترنيمة باركي يا نفسي الرب»): they are its name }
    // (matches may be empty: nothing in the database begins like that; when it was "named", a search elsewhere is
    //  worth offering). Otherwise null.
    process(text, now) {
      now = now || Date.now();
      const toks = splitYa(normalize(text).split(' ').filter(Boolean));
      const words = this.tail.concat(toks), from = this.tail.length;
      let res = null;
      // the last word that announces a hymn: in this sentence, or at the very end of the one before («… ونرنم الترنيمة دي»)
      for (let c = words.length - 1; c >= Math.max(0, from - 4) && !res; c--) {
        const weak = !(isWeSing(words[c]) || isHymnNoun(words[c]));          // («ترنيمة» misheard, perhaps)
        if (weak && !isMisheardHymn(words[c])) continue;
        if (this.done.has(this.base + c)) break;
        let q0 = c + 1;
        while (q0 < words.length && (isAfterCue(words[q0]) || isWeSing(words[q0]) || isHymnNoun(words[q0]) || isMisheardHymn(words[q0]) || WE_OTHER.has(bare(words[q0])) ||
               /^(ا{2,}|ا+م+|ام+|ه+م+)$/.test(words[q0]))) {          // («ترنيمة آآ تكفيني نعمتك»: the «آآ» said while thinking)
          // «مع» before anything but «بعض» / «كل»: who leads it, not what it is (28 Nov: «وهنرنم ترنيمة مع حبيبي أسامة»
          // was looked for as a hymn called «حبيبي أسامة»)
          if ((words[q0] === 'مع' || words[q0] === 'ومع') && !/^(بعض|بعضنا|بعضينا|كل|كلنا|الكل)$/.test(words[q0 + 1] || '')) { q0 = -1; break; }
          q0++;
        }
        if (q0 < 0) continue;
        const q = words.slice(q0, q0 + 10);
        if (q.length < 2 || q0 + 2 <= from) continue;          // its title is not here yet, or it was all in the sentence before
        // «طبقة …» is the key a hymn is played in, not its name (29 Nov: «ترنيمة.» then «طبقة واحدة، طبقة اتنين ولا إيه دي؟»
        // brought up «إسألوني عن يسوع l طبقة 1»). The videos in every key stay in the lists, with their whole titles.
        if (/^طبقه/.test(q[0])) continue;
        if (q.slice(0, 3).some(x => isHymnNoun(x) || isWeSing(x))) continue;      // («نسبح مع بعض في الترنيمة دي»: no title there)
        let matches = this.lookup(q), close = false;
        if (weak && !matches.length) continue;
        this.done.add(this.base + c);
        // «ترنيمة» right before the words: they are a hymn's name, so a title they come near is worth showing (not after
        // «فيه ترنيمة بتقول …», where a hymn's line may be quoted)
        const titled = !weak && isHymnNoun(words[q0 - 1]);
        const near = weak ? [] : this.near(q, 6, titled ? 0.62 : 0.7);   // (the titles that sound like the words run together: always offered)
        if (!matches.length) { matches = this.lookup(q, 6, true); close = matches.length + near.length > 0; }
        const ids = new Set();
        matches = matches.concat(near).filter(m => !ids.has(m.video.id) && ids.add(m.video.id)).sort((a, b) => b.score - a.score).slice(0, 12);
        const kind = herald(words, q0) === 'invite' ? 'invite' : 'cue';
        const heard = (matches.length && !close ? matches[0].said : q.slice(0, 5).join(' '));
        const k = stripAl(words[c]).replace(/^[بفل](?=...)/, '');
        const own = q.slice(0, 5).filter(x => x.length >= 3 && !TITLE_COMMON.has(x) && !TITLE_COMMON.has(stripAl(x)) && !isConnect(x) && !WE_OTHER.has(bare(x))).length;
        const named = kind === 'invite' && own >= 2 && (skel(k) === HYMN_SKEL || ['ترنيمه', 'ترنيمتنا', 'اغنيه', 'فيديو', 'song', 'hymn', 'video'].includes(k));
        const key = matches.length ? matches[0].video.id : heard;
        const last = this.recent.get(key);
        this.recent.set(key, now);
        // strong: announced, or called «ترنيمة» right before its name (not «تسبيح», which is also Tasbe7na, said by name)
        const strong = kind === 'invite' || (titled && (skel(k) === HYMN_SKEL || ['ترنيمه', 'ترنيمتنا', 'اغنيه', 'song', 'hymn'].includes(k)));
        res = { kind, heard, matches, close, named, titled, strong, repeat: !!(last && now - last < 5 * 60 * 1000), words: q };   // (words: all that followed)
      }
      const keep = 24, drop = Math.max(0, words.length - keep);
      this.tail = words.slice(drop);
      this.base += drop;
      if (this.done.size > 200) this.done = new Set([...this.done].filter(x => x >= this.base));
      return res;
    }
    reset() { this.tail = []; this.base = 0; this.done.clear(); this.recent.clear(); }
  }

  // ------------------------------------------------------------------
  // The words of a song heard (Tasbe7na's songs: an index of every slide, as [song, slide, 0, words], that the console
  // builds). A line is often sung or said in pieces, with pauses between them («تكفيني نعمتك.» «لأن قوتك.» «بتكمن في
  // ضعفي.», 29 Nov), and a whole line may be four words («حبيبي سباني بحبه سباني»): so the sentences of the last 20
  // seconds are looked at together with each new one. A song is found by four of a slide's words or more said in their
  // order that are not everyday words (blockW: what they weigh, from how few slides have them), or, in one sentence,
  // five of them with four in order (the rule before 3.4.7). Seven services and tests replayed: the songs sung or named
  // in them are found; talk is not («أنا عارف إنك …», four everyday words, is not «عايز أشوف النور»).
  // A hymn announced («يلا نرنم ترنيمة …») by its title or a line of it, misheard a little («حبيبي سباني بحبك سباني» for
  // «… بحبه …»): named() finds the song with less (the title, or three words of a line in order).
  // ------------------------------------------------------------------
  // A title heard a little differently: each word the same, near (one letter off: «الهايش», «الهايج»; the same sounds:
  // «وصف», «وسط»), or cut short («وص»). Three words or more, three quarters of it right, and at least a third of its words
  // exactly (four letters or more of them). -> { id, score } of the best, or null
  function nearWord(a, b) {
    if (!a || !b) return 0;
    if (a === b) return 1;
    const sa = soft(a), sb = soft(b);
    if (sa && sb && quoteEq(sa, sb)) return 0.9;
    if (a.length >= 4 && b.length >= 4 && lev1(a, b)) return 0.8;
    const [s, l] = sa.length <= sb.length ? [sa, sb] : [sb, sa];
    return s.length >= 2 && l.startsWith(s) && l.length - s.length <= 2 ? 0.6 : 0;
  }
  function nearestTitle(words, titles) {
    const w = (words || []).filter(Boolean);
    let best = null;
    for (const [id, t] of titles) {
      if (t.length < 3 || t.length > w.length + 1) continue;
      let sum = 0, exact = 0, letters = 0;
      for (let i = 0; i < t.length; i++) { const s = nearWord(w[i] || '', t[i]); sum += s; if (s >= 0.9) { exact++; letters += t[i].length; } }
      const score = sum / t.length;
      if (score >= 0.75 && exact >= Math.ceil(t.length / 3) && letters >= 4 && (!best || score > best.score)) best = { id, score };
    }
    return best;
  }

  class SongLines {
    // index: the FuzzyQuoteIndex of the slides; titles: each song's title, by its number in the index
    constructor(index, titles, opts) {
      this.index = index;
      this.opts = Object.assign({ windowMs: 20000, windowWords: 16, followMs: 8000, followScore: 7 }, opts || {});
      this.win = [];
      this.titles = new Map();          // a title's first word (soft) -> [song, its words (soft)]
      this.nearTitles = [];               // titles of three words or more, for a title heard a little differently
      (titles || []).forEach((t, si) => {
        const w = qtokens(t || '');
        if (w.length >= 3) this.nearTitles.push([si, w]);
        // (two words or more, and not only words every prayer is full of: «يا رب» names a hundred songs)
        if (w.length < 2 || w.join('').length < 6 || w.every(x => TITLE_COMMON.has(x) || TITLE_COMMON.has(stripAl(x)))) return;
        const s = w.map(soft), k = s[0];
        if (!this.titles.has(k)) this.titles.set(k, []);
        this.titles.get(k).push([si, s]);
      });
    }
    // A finished sentence. used: its words were a verse's (a verse card came from them): no song from them, and the
    // sentences before are let go too. -> { song, slide, hits, block, blockW, window: found with the sentences before }
    heard(text, now, used) {
      if (this.pt) this.pt.n = 0;
      if (used) { this.win = []; return null; }
      const cur = qtokens(text || '');
      if (!cur.length) return null;
      this.win = this.win.filter(x => now - x.t <= this.opts.windowMs);
      const words = this.win.flatMap(x => x.words).concat(cur).slice(-this.opts.windowWords);
      this.win.push({ t: now, words: cur });
      const a = cur.length >= 4 ? this.index.query(cur, 0, null, { minWords: 4, minFresh: 3 }) : null;
      if (a && SongLines._strong(a)) return SongLines._hit(a, false);
      if (words.length <= cur.length) return null;
      const w = this.index.query(words, words.length - cur.length, null, { minWords: 3, minFresh: 1 });
      return w && w.block >= 4 && w.blockW >= 15 ? SongLines._hit(w, true) : null;
    }
    // Words still being said (the console asks only with the band playing and no song up): a card as soon as a line is
    // plain, before its sentence ends. Asked as much of them as of a finished sentence (with the sentences before it),
    // looked at every half second at most, and the same song found twice in a row. (6 Dec, 20 YouTube songs: the card
    // came a median 13 s after the first words through Google, 9 s this way; through Soniox, 12 s and 6 s.)
    partial(text, now) {
      const p = this.pt || (this.pt = { at: -1e15, n: 0, prev: null });
      const cur = qtokens(text || '').slice(0, -1);            // (the last word may be half said)
      if (cur.length < 3 || now - p.at < 500 || (cur.length === p.n && now - p.at < 2000)) return null;
      p.at = now; p.n = cur.length;
      let hit = null;
      const q = this.index.query(cur.slice(-12), 0, null, { minWords: 4, minFresh: 3 });
      if (q && SongLines._strong(q)) hit = SongLines._hit(q, false);
      else {
        const words = this.win.filter(x => now - x.t <= this.opts.windowMs).flatMap(x => x.words).concat(cur).slice(-this.opts.windowWords);
        const w = words.length > cur.length ? this.index.query(words, Math.max(0, words.length - cur.length), null, { minWords: 3, minFresh: 1 }) : null;
        if (w && w.block >= 4 && w.blockW >= 15) hit = SongLines._hit(w, true);
      }
      if (!hit) return null;
      const again = p.prev && p.prev.song === hit.song;
      p.prev = hit;
      return again ? hit : null;
    }
    // A finished sentence while the band plays and no song is up (the console asks then): each song it is like (its best
    // slide, by the rare words they share, in their order), added to what the sentences of the last minute said of that
    // song (fading: half gone in 30 s). A card when one song has three sentences or more for it and is well ahead of the
    // next. For hearing that gets few words of a line right, but of the same song again and again: on 6 Dec Google heard
    // «يا يسوع يا غالي» as «يا غالي», «حققي لي امالي», «يا غالي على قلبي العالي», and the card came 98 s after the first
    // words; this way 25 s (the 20 YouTube songs: the slowest card through Google 34 s, not 98; no wrong card more).
    evidence(text, now) {
      const o = this.opts, tau = o.evTau || 45, th = o.evTh || 20, ratio = o.evRatio || 1.3, min = o.evMin || 3;
      const E = this.ev || (this.ev = { t: null, songs: new Map() }), ix = this.index;
      if (E.t != null) { const k = Math.exp(-(now - E.t) / 1000 / tau); for (const [s, e] of E.songs) { e.v *= k; if (e.v < 0.5) E.songs.delete(s); } }
      E.t = now;
      const words = qtokens(text || '');
      if (words.length < 2 || !ix.ready) return null;
      const w = words.map(soft);
      const wj = words.map((x, i) => [i + 1 < words.length ? soft(x + words[i + 1]) : '', i + 2 < words.length ? soft(x + words[i + 1] + words[i + 2]) : '']);
      const score = new Map(), seen = new Set();
      for (const t of w) {
        if (seen.has(t) || t.length < 2) continue;
        seen.add(t);
        const p = ix.post.get(t);
        if (!p || p.length > 2500) continue;
        const f = Math.log(ix.N / p.length);
        for (let k = 0; k < p.length; k++) score.set(p[k], (score.get(p[k]) || 0) + f);
      }
      const weight = t => Math.min(6, ix.idf(t)), best = new Map();
      for (const [id] of [...score].sort((a, b) => b[1] - a[1]).slice(0, 60)) {
        const a = alignWords(w, ix.toks[id], weight, 0, quoteEq, { joins: true, wj });
        if (a.n < 2 || a.block < (o.evBlock || 2) || a.n / (a.w1 - a.w0 + 1) < 0.5) continue;
        const [song, slide] = ix.ids[id], b = best.get(song);
        if (!b || a.score > b.score) best.set(song, { score: a.score, slide });
      }
      for (const [song, b] of best) {
        const e = E.songs.get(song) || { v: 0, n: 0, slide: b.slide };
        e.v += b.score; e.n++; e.slide = b.slide;
        E.songs.set(song, e);
      }
      let s1 = null, e1 = null, e2 = 0;
      for (const [s, e] of E.songs) { if (!e1 || e.v > e1.v) { if (e1) e2 = Math.max(e2, e1.v); s1 = s; e1 = e; } else e2 = Math.max(e2, e.v); }
      return e1 && e1.v >= th && e1.n >= min && e1.v >= ratio * e2 ? { song: s1, slide: e1.slide, evidence: +e1.v.toFixed(1), window: true } : null;
    }
    // A finished sentence that is a song's title, word for word (a title is mostly its first line: «يغفر ذنبي»; 6 Dec,
    // through Google, little more of that song was heard for three minutes). The console asks only while the band plays.
    title(text) {
      const w = qtokens(text || '').map(soft);
      if (w.length < 2) return null;
      for (const [si, t] of this.titles.get(w[0]) || []) if (t.length === w.length && t.every((x, i) => x === w[i])) return { song: si, slide: 0, title: true };
      return null;
    }
    // A finished sentence while the band plays, when the rest found no song: the sentences of the last 15 seconds put
    // together and looked for as the search boxes do (FuzzyQuoteIndex.search: letters heard differently, words in another
    // order). The user, 10 Dec 2026: «if there is music playing, it should string together the short sentences to find
    // the song being sung». A card when one slide has 7 in 10 of the words or more, mostly in their order and spelt
    // closely, and no other song's slide comes near. Two sentences or more: one alone, a verse said a little differently
    // («توبه للرجل الذي لا يثق في مشوره الاشرار») looks like a song's line. (8 days of logs, 900 sentences: every song the
    // rest found, this found too, and two more, «هو اللي بيدعي الغير موجود» and «أقوياء في المسيح» sung over and over;
    // no wrong song.) now: the time heard() was given for the sentence. -> { song, slide, window, searched } or null
    searched(now) {
      const w = this.win.filter(x => now - x.t <= (this.opts.searchMs || 15000));
      const words = w.flatMap(x => x.words).slice(-14);
      if (w.length < 2 || w[w.length - 1].t !== now || words.length < 5 || !this.index.search) return null;
      const r = this.index.search(words.join(' '), { limit: 12, typing: false, allUpTo: 4, needRatio: 0.7 }), top = r[0];
      const good = x => x.of >= 4 && x.matched / x.of >= 0.7 && x.order >= 0.7 && x.sim >= 0.8;
      if (!top || !good(top) || r.some(x => x.id[0] !== top.id[0] && x.matched >= top.matched - 1 && good(x))) return null;
      return { song: top.id[0], slide: top.id[1], window: true, searched: true };
    }
    static _strong(a) { return (a.hits >= 5 && a.block >= 4 && a.blockW >= 12) || (a.block >= 4 && a.blockW >= 15); }
    static _hit(q, window) { return { song: q.book, slide: q.chapter, hits: q.hits, block: q.block, blockW: q.blockW, window }; }
    // A finished sentence, while the words of song si are on the screen: the slides of that song it is from, best first
    // ([{ src, score, n, block, move }]; none: not a line of it). Looked for before any other song: a line of the song being
    // sung is not another song's (4 Dec: «اسمي مكتوب هناك», sung with «سوف ينتهي العذاب» up, was taken for a line of
    // «أنا المؤمن أنا المفدي», whose card then went up). Each slide is lined up with the sentence itself, the line being
    // sung now (the 20 s before it may be the slide before: the screen jumped to a chorus while a verse went on); a
    // sentence of a word or two goes with those of the moment before it. Two words of a slide in their order are enough
    // here, rare enough together (score: the words' rarity among all the songs' slides, as for the cards): one song's
    // slides are looked at, not 11,000 songs'.
    follow(text, now, si) {
      const cur = qtokens(text || '');
      this.fwin = (this.fwin || []).filter(x => x.si === si && now - x.t <= this.opts.followMs);
      if (cur.length) this.fwin.push({ t: now, si, words: cur });
      if (!cur.length) return [];
      let words = cur, from = 0;
      if (cur.length < 3) { words = this.fwin.flatMap(x => x.words).slice(-8); from = words.length - cur.length; }
      if (!this.bySong) {
        this.bySong = new Map();
        this.index.ids.forEach(([b], id) => { let a = this.bySong.get(b); if (!a) this.bySong.set(b, a = []); a.push(id); });
      }
      const w = words.map(soft);
      const wj = words.map((x, i) => [i + 1 < words.length ? soft(x + words[i + 1]) : '', i + 2 < words.length ? soft(x + words[i + 1] + words[i + 2]) : '']);
      const weight = t => Math.min(6, this.index.idf(t));
      const out = [];
      for (const id of this.bySong.get(si) || []) {
        const a = alignWords(w, this.index.toks[id], weight, from, quoteEq, { joins: true, wj });
        if (a.n < 2 || a.fresh < 1 || a.block < 2 || a.score < this.opts.followScore) continue;
        if (a.n / (a.w1 - a.w0 + 1) < 0.5) continue;        // (the words matched are close together in what was sung)
        // move: enough to take the screen there — three words of the slide in their order, half of what was sung or
        // more. (Two words in order are in one sentence of talk in fifty, for a song left up; three, with half the
        // sentence, in one in 1,400, the 3–4 Dec sessions held against 305 songs; of the lines sung, 39 of 48.)
        out.push({ src: this.index.ids[id][1], score: a.score, n: a.n, block: a.block, move: a.block >= 3 && a.n / words.length >= 0.5 });
      }
      return out.sort((x, y) => y.score - x.score);
    }
    // the words of a song's first slide (soft)
    _opening(si) {
      if (!this.firstIds) { this.firstIds = new Map(); this.index.ids.forEach(([b, c], id) => { if (c === 0) this.firstIds.set(b, id); }); }
      const id = this.firstIds.get(si);
      return id == null ? [] : this.index.toks[id];
    }
    // A hymn announced or named: the words that follow («ترنيمة …»). The song whose title they begin with (the longest; a
    // word of a long title may be heard differently), or one with a line they begin with: three words of it or more in
    // order when it was announced or called «ترنيمة» (strong), four as for a line sung otherwise («موقع تسبيح. طب أجيب لك
    // حاجة…» is talk). -> { song, slide, how: 'title' | 'line' } or null
    named(words, strong) {
      let w = spoken((words || []).map(x => normalize(x)).filter(Boolean));       // («محلى الإخوة» is «ما أحلى الإخوة»)
      while (w.length && /^(ا+|ا+م+|ام+|اه+|اها|ه+م+|يعني)$/.test(w[0])) w = w.slice(1);     // («آآ تكفيني نعمتك»)
      w = w.slice(0, 10);
      const s = w.map(soft);
      if (s.length < 2) return null;
      let best = null;
      for (const [si, t] of this.titles.get(s[0]) || []) {
        if (t.length > s.length) continue;
        let m = 0;
        for (let i = 0; i < t.length; i++) if (quoteEq(s[i], t[i])) m++;
        if (m < t.length - (t.length >= 4 ? 1 : 0)) continue;
        // two more words of the name said after the title, neither of them how its first line goes on: another song that
        // begins alike («أنا أكتر واحد» is not «أنا أكتر واحد محتاج لك», «قدوس قدوس» not «قدوس قدوس قدوس ها صوت
        // الملائكة»). (Not words of what is said next: «… وبعدها نصلي».)
        const after = [];
        for (const x of w.slice(t.length, t.length + 2)) { if (/^و/.test(x) || isConnect(x) || isAfterCue(x)) break; after.push(soft(x)); }
        if (after.length === 2) { const next = this._opening(si).slice(t.length, t.length + 3); if (!after.some(x => next.some(y => quoteEq(x, y)))) continue; }
        if (!best || m > best.m) best = { song: si, m };
      }
      if (best) return { song: best.song, slide: 0, how: 'title' };
      const q = this.index.query(w, 0, null, { minWords: 3, minFresh: 1 });
      if (q && q.w0 === 0 && (strong ? q.block >= 3 && q.blockW >= 13 : q.block >= 4 && q.blockW >= 15)) return { song: q.book, slide: q.chapter, how: 'line' };
      // … or a long stretch of a line a word or a few on, its first words heard differently (12 Dec at church: «آخر ترنيمة
      // دي، تعالوا نقف. | كلماتك يا سيدنا اتجسدت وجيت لينا نورك نور أراضينا» — «ليك المجد يا فادينا» sung, its first line
      // heard as «كلماتك يا سيدنا», then the next two word for word. The card looked YouTube up for what was heard; the user:
      // «it looked up what she said instead of getting the actual name from the database».)
      if (strong && q && q.w0 > 0 && q.w0 <= 4 && q.block >= 4 && q.blockW >= 18) return { song: q.book, slide: q.chapter, how: 'line' };
      // asked for as a hymn, and its title heard a little differently (2 Dec: «ترنيمة وص البحر الهايش» for «وسط البحر
      // الهايج», nothing found): the title most of whose words are what was said
      if (strong) { const n = nearestTitle(w, this.nearTitles); if (n) return { song: n.id, slide: 0, how: 'title', near: true }; }
      // … or its words run together, or split, another way, a letter or two heard differently (5 Dec: «يا محبوب ما تخافش»
      // for «يا محبوب ماتخاف شي», «تسبيح للرب هيعلى» for «تسبيح للرب يعلا»; the Lyrics search found them, the card did not)
      if (strong) { const j = this._joined(w); if (j != null) return { song: j, slide: 0, how: 'title', near: true }; }
      // … or a line from inside the song, every word of it in its order, in one song only (8 Dec 2026: «ترنيمة يا أبانا حمدًا
      // ليك», the 4th line of «أضاءت علينا», found nothing: its common words weighed too little for the line match above)
      if (strong && w.length >= 3 && w.join('').length >= 10 && this.index.search) {
        const r = this.index.search(w.join(' '), { need: w.length, limit: 12, typing: false }), top = r[0];
        const whole = x => x && x.matched === x.of && x.order >= 0.99 && x.sim >= 0.85;
        if (whole(top) && !r.some(x => x.id[0] !== top.id[0] && whole(x))) return { song: top.id[0], slide: top.id[1], how: 'line', near: true };
      }
      return null;
    }
    // The title whose letters are what was said, run together: its first word the same, then at most one letter in six
    // heard differently (the words said after the title not counted). -> its song, or null
    _joined(w) {
      if (w.length < 2) return null;
      const s0 = soft(w[0]), said = w.map(soft).join('');
      let best = null;
      for (const [k, list] of this.titles) {
        if (!quoteEq(k, s0)) continue;
        for (const [si, t] of list) {
          const tj = t.join('');
          if (tj.length < 8 || said.length < tj.length - 2) continue;
          const d = prefixDist(tj, said.slice(0, tj.length + 2));
          const sim = 1 - d / tj.length;
          if (sim >= 0.83 && (!best || sim > best.sim || (sim === best.sim && tj.length > best.len))) best = { si, sim, len: tj.length };
        }
      }
      return best ? best.si : null;
    }
    reset() { this.win = []; }
  }

  // A song's words on the screen, moved on in time with the singing (Automatic → Follow the song). The user (6 Dec 2026):
  // the slides must follow «perfect, without any missed or slow switches», for Soniox and for Chrome.
  // Tested on 20 songs from YouTube (each 4-5 minutes, the words really sung and when, from Soniox's file API), played to
  // the app through Soniox and through Chrome: a change of slide is on time when the next slide is up after the slide
  // before has been sung to its end and by the time its own first words are sung. The clock before this one put 39 of
  // the 190 changes up on time with Soniox (late by 2 s in the middle); this one 101 (0.2 s early in the middle).
  //  - Every word heard is lined up with the song's words (each slide's lines in the order sung, «×N» written out): an
  //    online Viterbi over (slide, word), words not heard skipped (as many as the time since the word before says),
  //    words heard wrong absorbed, a line sung once more than written allowed, and from a slide's last words to the first
  //    words of the same slide (sung again), the next, the one before (two slides sung as a pair) or, at a cost, any other.
  //  - When the slide up will end is foreseen from its words heard so far and how the song goes: the same slide sung
  //    before, else a slide with lines as long (a verse to the same tune: the singers hold the same notes), else the
  //    song's own pace (line to line, word to word). The next slide goes up as its first words are due.
  //  - Which slide comes next is learnt from the song as it is sung: each slide twice («1 1 2 2»), two slides twice
  //    («1 2 1 2 3 4 3 4»), a chorus not written out again («2 1 3 1 4 1»), or straight on. Not sure enough (under
  //    pTh): it waits for the first words, and a slide likely next goes up on its first word heard.
  //  - Not one word of the slide up heard (moved on by time): the one after it by time too, once, while music is heard.
  // A word of a song's line or of the singing, as the clock compares them: without «و» in front (Google often drops it,
  // or the singer does: «انت وعدت» for «وإنت وعدت», 4 Dec)
  const clockTok = w => soft(w.length > 2 && w[0] === 'و' ? w.slice(1) : w);
  function clockLev(a, b) {
    const n = b.length; let prev = new Array(n + 1), cur = new Array(n + 1);
    for (let j = 0; j <= n; j++) prev[j] = j;
    for (let i = 1; i <= a.length; i++) { cur[0] = i; for (let j = 1; j <= n; j++) cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1)); [prev, cur] = [cur, prev]; }
    return prev[n];
  }
  // how well a word heard fits a word of the song: 2 the same, less for a letter or two off, -1 another word
  function clockSim(a, b) {
    if (a === b) return 2;
    const la = a.length, lb = b.length;
    if (la >= 4 && lb >= 4 && Math.abs(la - lb) <= 1 && clockLev(a, b) <= 1) return 1.2;
    if (la >= 6 && lb >= 6 && Math.abs(la - lb) <= 2 && clockLev(a, b) <= 2) return 0.8;
    if (la === 3 && lb === 3 && a[0] === b[0] && clockLev(a, b) <= 1) return 0.8;
    return -1;
  }
  const CLOCK_NEG = -1e9;
  class SongClock {
    constructor(opts) {
      this.opts = Object.assign({
        early: 1,          // the slider: 1, the next slide up as its first words are due; each 1 more, a second sooner
        lat: 0.95,         // s from a word's end to when it first shows whole among the words still being said
        wt: 0.5,           // s a word takes, until the song shows its own pace
        ins: -0.6,         // a word heard that is not the next of the song (wrong, or said twice)
        mis: -1,           // a word heard where another was due
        R: 4,              // the first words of a slide the singing can come into it at
        Rend: 5,           // the last words it can leave it from
        D: 16,             // the most words one word heard can be after the one heard before
        gam: 0.3,          // cost of each word more or fewer than the time between two words heard says
        skip: 0.08,        // cost of each word not heard
        tNext: -0.3, tSame: -0.6, tPair: -1.2, tJump: -3, tRep: -1.5,   // from a slide's end to the next / itself / the one before / another; a line again
        pTh: 0.45,         // how sure of the slide after this one it must be to put it up by time
        margin: 2.5,       // how much better the newest words must fit another slide to move to it
        marginPlan: 1,     // the same, for a slide likely next (one word of it heard is enough)
        minHits: 2,        // words of it heard (fitting) at least, for any other slide
        ahead: 0.25,       // s after a slide with nothing heard of it is due to end that the next goes up
        lead: 0,           // s before the next slide's first word is due that it goes up (with early 1)
        dwell: 1.5,        // s a slide stays up at least
        musicHold: 4,      // s without music after which the slides stop moving by themselves
        heardHold: 8,      // s a word heard keeps them moving (singing with no band)
        maxQuiet: 1,       // slides moved by time alone, no word of them heard, before it waits (Soniox: 0, tuning())
        readAhead: 0,      // once the singer is heard on the last word (0) / last 2 words (1) of the slide up, the next
                           // slide goes up as that word ends, not when the next one's first word is due (asked 6 Dec:
                           // "we need to see the next slide so we know what we will sing next"); null: off
        raTh: 0.5,         // how sure of the next slide it must be for that
        raLead: 0.3,       // s before the slide up's end is due that it then goes
        raTime: 0.7,       // the last line counts once this share of the time to it (at the song's pace) has gone by since the slide began
        wordsLed: false,   // no move by time alone while the singer is heard (6 Dec: "do not put much trust in beat or
                           // music alone, but in words")
        silentFor: 4,      // s without a word heard before time alone may move it
        wlLine: false,     // with wordsLed: the singer heard on the slide's last line, the next goes up as its last
        wlWords: 2,        // ... this many words are due (6 Dec: "close to when the last 2 words are being said")
        wlLead: 0,         // s sooner than that
        wlKnown: false,    // only when that line was sung before
        gapEst: 0.7,       // s between a slide's last word and the next slide's first (typical)
        pairPrior: 0.2,    // two slides sung as a pair, again, before the song shows it
        donePrior: 0.75,   // back on the first of a pair: the second again
        str: 1.5,          // how many times the song must show a way of going on to outweigh the guess
        shapeTol: 1,       // words more or fewer a line may have to be taken as sung to the same tune
        maxHist: 1500,     // words kept to line up again (about 10 minutes of singing)
        patStr: 1,         // (song patterns) how many performances the overall rate counts as, against a slide's own
        patStr2: 3,        // (song patterns) how many times this singing must show otherwise to outweigh the song's pattern
        onceLead: 0.6,     // (song patterns) s before a once-sung slide's end is due that the next goes up (about its last word's start)
        onceAll: false,    // (song patterns) the same for any slide on its first time that is likely not sung again
        onceTh: 0.5,       // ... how sure of the next slide it must be for that
        patOverall: false, // (song patterns) a song with no pattern: the rates over all songs (false: the guesses above, which
                           // know whether the song has «×N» marks: better on 31 held-back new songs, 11 Dec)
      }, opts || {});
      this.reset();
    }
    // Each song's own way of being sung (since 3.4.26; tried in the AI model test copy on 11 Dec 2026, the user: "specific
    // songs have most slides sung twice, so don't skip to the next until then ... a per song pattern"): for every slide
    // (by its words), how many times in a row it was sung each time it came, and over all songs, how often a slide is sung
    // again after its 1st / 2nd / 3rd time. Learnt from 372 YouTube performances of 223 songs (the song database's table
    // aca_slide_passes, which lyrics_import.py passes on in lyrics.json), and from this church's own singing (each slide the
    // operator moves on from: data\slide-passes.json; the user, 12 Dec: "implement learning for each song to know for the
    // slide how many times it is used"). Set by the console (app.js songPatterns). Only how many times a slide is sung: the
    // order stays the written one (the user, 11 Dec: no guessing the next slide from history), and a different slide heard
    // sung still goes up. On 60 held-back song videos, with the words as sung: 349 -> 357 of 490 moves on time, wrong moves
    // 90 -> 87.
    // { songs: { id: { slides: { key: [passes, …] } } }, overall: { marked|unmarked: { again1, again2, again3, n } } }
    static patterns = null;
    // the slides' keys as the patterns name them (a slide's lines, normalized, joined by /)
    static slideKey(lines) { return lines.map(l => normalize(String(l).replace(/ ×\d+\s*$/, ''))).join('/'); }
    // how many times in a row slide k was sung (the clock's own count: the pass of its latest visit), how many of its words
    // were heard on those passes, and its words: for learning the song's pattern (app.js learnSlide) -> { k, passes, words,
    // len }; null when it was not heard since 'since' (seconds: when it went up, less a little for a late operator)
    passesOf(k, since = -Infinity) {
      if (!this.grp || !this.keys || !this.E[k]) return null;
      const visits = (this._analyse() || {}).visits || [], g = this.grp[k];
      for (let i = visits.length - 1; i >= 0; i--) {
        if (visits[i].g !== g) continue;
        const an = visits[i].anchors || [];
        if (!an.length || an[an.length - 1].t < since) return null;
        let words = 0;
        for (let j = i; j >= 0 && visits[j].g === g; j--) words += (visits[j].anchors || []).filter(x => !x.tent).length;
        return { k, passes: visits[i].pass, words, len: this.E[k].length };
      }
      return null;
    }
    // The order a slide's lines are sung in: «×N» at the end of a line sings the lines since the mark before it (or the
    // start of the slide) N times; a slide with none, once. -> [line number, …]
    static order(lines) {
      const out = [];
      let from = 0;
      lines.forEach((l, j) => {
        const m = / ×(\d+)\s*$/.exec(l);
        if (!m && j < lines.length - 1) return;
        const n = m ? Math.max(1, Math.min(4, parseInt(m[1], 10))) : 1;
        for (let r = 0; r < n; r++) for (let k = from; k <= j; k++) out.push(k);
        from = j + 1;
      });
      return out;
    }
    // How the words of the speech service in use come (its model's name): s from a word's end to when it first shows
    // whole (6 Dec, the 20 songs: Soniox 0.95 in the middle, Chrome 0.6)
    // (maxQuiet 0 with Soniox, 6 Dec: in the 20 test songs 6 fewer wrong moves and one more on time; with Chrome it
    // cut 22 of 82 wrong moves but left 8 more slides never shown, as its words are missed more often)
    // (words lead with the last line, Soniox only, 6 Dec, the user: "turn this one on"): while the singer is heard no
    // slide moves by its time alone; heard on the slide's last line, and that line sung before, the next goes up as its
    // last 2 words are due. In the 20 test songs: on time 142 -> 145, wrong moves 40 -> 33. Not tried with Chrome or the
    // offline model, so off for them.
    // (AI model test copies, 11 Dec 2026: the same for the church models, on the 60 held-back song videos as each one
    // hears them: the round-three model 230 -> 273 of 490 changes on time, wrong moves 278 -> 153; the adapter 228 -> 265,
    // 273 -> 147. Measured with words as a graphics card gives them, about 0.9 s after they are sung. Since 3.4.30 the
    // model on the computer is Sameh's AI Speech Model, trained the same way further: the same rules.)
    static tuning(model) {
      const m = model || '', on = /soniox|church model|sameh's ai speech model/i.test(m);
      return Object.assign(/google/i.test(m) ? { lat: 0.6, maxQuiet: 1 } : { lat: 0.95, maxQuiet: 0 }, { wordsLed: on, wlLine: on, wlKnown: on });
    }
    reset() {
      this.id = null; this.slides = []; this.i = -1; this.E = []; this.NS = 0; this.cur = null; this.hist = [];
      this.sent = []; this.sentId = 0; this.lastT = null; this.musicAt = -1e9; this.heardAt = -1e9;
      this.movedAt = -1e9; this.movedBy = null; this.from = -1; this.quiet = 0; this.screenStart = null; this.cache = null;
      this._wt = null; this.plan = null; this.cand = null; this.candX = null; this.meta = null;
      this.predFrom = null; this.predEnd = null;   // the visit whose end moved the slide on by time; when it was due
    }
    stop() { this.reset(); }
    _load(id, slides) {
      this.reset(); this.id = id; this.slides = slides;
      const order = SongClock.order, bare = l => String(l).replace(/ ×\d+\s*$/, '');
      this.E = slides.map(sl => order(sl.lines).flatMap(j => qtokens(bare(sl.lines[j])).map(clockTok)).filter(Boolean));
      this.keys = slides.map(sl => sl.lines.map(l => normalize(bare(l))).join('/'));
      this.marked = slides.map(sl => sl.lines.some(l => / ×\d+\s*$/.test(l)));
      // (the slide's last line sung twice in it, by «×N»)
      this.lastKnown = slides.map(sl => { const od = order(sl.lines); return od.length > 1 && od.indexOf(od[od.length - 1]) < od.length - 1; });
      this.partOf = slides.map(sl => (sl.part != null ? sl.part : 0));   // (its verse or chorus, in the order sung)
      // (song patterns) for each slide: how likely it is sung again after its 1st, 2nd, 3rd time (its performances, drawn
      // a little toward the rate over all songs), and the number of times in a row it is most often sung; null: no pattern
      const P = SongClock.patterns, pat = P && P.songs && P.songs[id];
      this.again = slides.map((_, k) => {
        const ov = P && P.overall && P.overall[this.marked[k] ? 'marked' : 'unmarked'];
        const pr = [1, 2, 3].map(n => (ov && ov['again' + n] != null ? ov['again' + n] : null));
        const L = pat && pat.slides && pat.slides[this.keys[k]];
        if (!L || !L.length) return pr[0] != null && this.opts.patOverall ? { overall: true, p: pr } : null;
        const a = this.opts.patStr;
        return { overall: false, p: [1, 2, 3].map(n => { const at = L.filter(x => x >= n).length, more = L.filter(x => x > n).length, q = pr[n - 1] != null ? pr[n - 1] : 0.3; return at + a > 0 ? (more + a * q) / (at + a) : q; }) };
      });
      this.usual = slides.map((_, k) => {
        const L = pat && pat.slides && pat.slides[this.keys[k]];
        if (!L || !L.length) return null;
        const c = new Map(); L.forEach(x => c.set(x, (c.get(x) || 0) + 1));
        return [...c].sort((x, y) => y[1] - x[1] || x[0] - y[0])[0][0];
      });
      // each word's line: r (the line in the order sung), i (its place in the line), n (the line's words)
      this.lineOf = slides.map(sl => { const out = []; order(sl.lines).forEach((j, r) => { const n = qtokens(bare(sl.lines[j])).map(clockTok).filter(Boolean).length; for (let i = 0; i < n; i++) out.push({ r, i, n }); }); return out; });
      // each slide's lines (in the order sung): how many words, where each starts
      this.shape = this.lineOf.map(lo => { const c = []; for (const x of lo) c[x.r] = x.n; return c; });
      this.lineStart = this.lineOf.map(lo => { const st = []; lo.forEach((x, p) => { if (x.i === 0) st[x.r] = p; }); return st; });
      this.off = []; let n = 0;
      for (const e of this.E) { this.off.push(n); n += e.length; }
      this.PRE = n; this.NS = n + 1;
      this.slideOf = new Int32Array(n); this.posOf = new Int32Array(n);
      this.E.forEach((e, k) => e.forEach((_, p) => { this.slideOf[this.off[k] + p] = k; this.posOf[this.off[k] + p] = p; }));
      const byKey = new Map(); this.grp = this.keys.map(k => { if (!byKey.has(k)) byKey.set(k, byKey.size); return byKey.get(k); });
      this.G = byKey.size;
      // a word counts for more the fewer slides have it (a short word, little)
      const df = new Map(); const seen = new Set();
      this.E.forEach((e, k) => { if (seen.has(this.grp[k])) return; seen.add(this.grp[k]); new Set(e).forEach(w => df.set(w, (df.get(w) || 0) + 1)); });
      this.wOf = new Map(); const L = Math.log(this.G + 1);
      for (const [w, d] of df) this.wOf.set(w, (w.length <= 2 ? 0.5 : 1) * Math.max(0.3, Math.min(1, Math.log((this.G + 1) / (d + 0.5)) / L + 0.15)));
      this.uniq = [...df.keys()];
      this.nextOf = this.E.map((_, k) => { for (let j = k + 1; j < this.E.length; j++) if (this.E[j].length) return j; return -1; });
      this.prevOf = this.E.map((_, k) => { for (let j = k - 1; j >= 0; j--) if (this.E[j].length) return j; return -1; });
      this.cur = new Float64Array(this.NS).fill(CLOCK_NEG); this.cur[this.PRE] = 0;
    }
    // a song went up (slides: [{ lines, chorus }], in the order sung), at slide i; now in seconds
    start(id, slides, i, now) {
      if (this.id !== id || this.slides.length !== slides.length) this._load(id, slides);
      this.startSlide = i;
      this.moved(i, now, 'start');
    }
    // ---- the words heard, lined up with the song
    _trans(j, k) {
      const o = this.opts;
      // (a slide with the same words as the next, or as itself, elsewhere in the song: the same, a little less likely)
      if (k === this.nextOf[j]) return o.tNext;
      if (this.nextOf[j] >= 0 && this.keys[k] === this.keys[this.nextOf[j]]) return o.tNext - 0.6;
      if (k === j) return o.tSame;
      if (this.keys[k] === this.keys[j]) return o.tSame - 0.6;
      if (k === this.prevOf[j]) return o.tPair;
      return o.tJump;
    }
    _adv(d, m) { const ex = Math.max(1, m), tol = 0.6 + 0.35 * ex; return -this.opts.skip * (d - 1) - this.opts.gam * Math.max(0, Math.abs(d - ex) - tol); }
    _cross(skipped, m) { const d = skipped + 1, ex = Math.max(1, m), tol = 0.6 + 0.35 * ex; return -this.opts.skip * skipped - this.opts.gam * Math.max(0, d - ex - tol); }
    _step(w, t, tentative, pos) {
      const o = this.opts, { NS, PRE, E, off } = this, cur = this.cur;
      const nx = new Float64Array(NS).fill(CLOCK_NEG), bk = new Int32Array(NS).fill(-1);
      const dt = this.lastT == null ? 0 : Math.max(0, t - this.lastT), m = dt / this.wt();
      const em = new Map();
      for (const u of this.uniq) {
        let s = clockSim(w, u);
        if (s < 0 && tentative && w.length >= 3 && u.length > w.length && u.startsWith(w)) s = 0.8;   // (half a word, still being said)
        em.set(u, s > 0 ? s * this.wOf.get(u) : o.mis);
      }
      const put = (s, v, from) => { if (v > nx[s]) { nx[s] = v; bk[s] = from; } };
      put(PRE, cur[PRE] - 0.3, PRE);
      const N = E.length, R = o.R, Re = o.Rend;
      for (let k = 0; k < N; k++) {
        const e = E[k], L = e.length;
        for (let p = 0; p < L; p++) {
          const s = off[k] + p, ev = em.get(e[p]);
          if (cur[s] > CLOCK_NEG / 2) put(s, cur[s] + o.ins, s);
          for (let d = 1; d <= o.D && d <= p; d++) { const f = s - d; if (cur[f] > CLOCK_NEG / 2) put(s, cur[f] + ev + this._adv(d, m), f); }
          // a line (or two) of the slide sung once more than written: from near the end of this line or of the next two
          // back to its start
          const lo = this.lineOf[k], x = lo[p];
          if (x.i === 0) {
            for (let q = p; q < L && lo[q].r <= x.r + 2; q++) {
              if (lo[q].i < lo[q].n - 2 || cur[off[k] + q] <= CLOCK_NEG / 2) continue;
              put(s, cur[off[k] + q] + ev + o.tRep, off[k] + q);
            }
          }
          if (p < R) {
            if (cur[PRE] > CLOCK_NEG / 2) put(s, cur[PRE] + ev + (k === this.startSlide ? 0 : o.tJump / 2) - o.skip * p, PRE);
            for (let j = 0; j < N; j++) {
              const Lj = E[j].length; if (!Lj) continue;
              const tr = this._trans(j, k);
              for (let q = Math.max(0, Lj - Re); q < Lj; q++) {
                const f = off[j] + q; if (cur[f] <= CLOCK_NEG / 2) continue;
                put(s, cur[f] + ev + tr + this._cross(Lj - 1 - q + p, m), f);
              }
            }
          }
        }
      }
      let mx = CLOCK_NEG; for (let s = 0; s < NS; s++) if (nx[s] > mx) mx = nx[s];
      for (let s = 0; s < NS; s++) if (nx[s] > CLOCK_NEG / 2) nx[s] -= mx;
      this.hist.push({ w, t, tentative, pos, sentId: this.sentId, prevCur: cur, prevLastT: this.lastT, bk });
      if (this.hist.length > o.maxHist) this.hist.splice(0, this.hist.length - o.maxHist);
      this.cur = nx; this.lastT = t; this.heardAt = Math.max(this.heardAt, t); this.cache = null;
    }
    // back to the state before the sentence's word at position pos
    _rollback(pos) {
      while (this.hist.length) {
        const h = this.hist[this.hist.length - 1];
        if (h.sentId !== this.sentId || h.pos < pos) break;
        this.hist.pop(); this.cur = h.prevCur; this.lastT = h.prevLastT; this.cache = null;
      }
    }
    // the sentence being heard, now: its words new or changed since the last time are lined up (their time: when each
    // first showed as it is now, less the delay)
    _update(text, now, final) {
      if (this.id == null) return;
      const old = this.sent, W = this._join(old, qtokens(text || '').map(clockTok).filter(Boolean)), neu = this._times(old, W, now);
      let c = 0; while (c < old.length && c < neu.length && old[c].s === neu[c].s) c++;
      // (a word lined up as the newest, maybe half a word, is lined up again)
      const top = this.hist[this.hist.length - 1];
      const tent = top && top.sentId === this.sentId && top.tentative ? top.pos : Infinity;
      const from = Math.min(c, tent);
      this._rollback(from);
      // (the words lined up so far in this sentence may be fewer than 'from' when the text shrank)
      const last = this.hist[this.hist.length - 1], done = last && last.sentId === this.sentId ? last.pos + 1 : 0;
      for (let j = Math.min(from, done); j < neu.length; j++) this._step(neu[j].s, neu[j].t - this.opts.lat, !final && j === neu.length - 1, j);
      this.sent = neu;
    }
    // the words of the sentence so far: the words before kept when the text now leaves them out (Chrome shows a sentence
    // in pieces: after a piece it takes as said, only the next piece's words, and its finished sentence has them all
    // again; 6 Dec, the 20 songs: the earlier piece was taken back each time, and came again at the end, all at once)
    _join(old, W) {
      const n = old.length, m = W.length;
      if (n < 2 || !m) return W;
      const L = Array.from({ length: n + 1 }, () => new Int16Array(m + 1));
      for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) L[i][j] = old[i].s === W[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
      let i = 0, j = 0;
      while (i < n && j < m && old[i].s !== W[j]) { if (L[i + 1][j] >= L[i][j + 1]) i++; else j++; }
      // (no word in common: the next piece; its first word may be the last before, still being said then)
      if (i >= n || j >= m) { let k = n; if (old[n - 1].s.length < W[0].length && W[0].startsWith(old[n - 1].s)) k--; return old.slice(0, k).map(x => x.s).concat(W); }
      return j === 0 && i >= 2 ? old.slice(0, i).map(x => x.s).concat(W) : W;
    }
    // when each word of the sentence now (W) first showed: a word it had before keeps its time, though words before it
    // changed (Chrome's finished sentence is often its words while being said with a word or two more, fewer or other:
    // all the words after the change were taken as new, at once, and the slides' times learnt from them came out 0);
    // a word new among them, between its neighbours' times; new at the end, now
    _times(old, W, now) {
      const n = old.length, m = W.length;
      const L = Array.from({ length: n + 1 }, () => new Int16Array(m + 1));
      for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) L[i][j] = old[i].s === W[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
      const t = new Array(m).fill(null);
      for (let i = 0, j = 0; i < n && j < m;) {
        if (old[i].s === W[j]) { t[j] = old[i].t; i++; j++; } else if (L[i + 1][j] >= L[i][j + 1]) i++; else j++;
      }
      let last = m; while (last > 0 && t[last - 1] == null) last--;
      // (new at the end: several at once were sung at the song's pace, the last just now; Chrome's finished sentence
      // sometimes brings words of 20 s it never showed while they were sung)
      const pace = this.wt(), tPrev = last > 0 ? t[last - 1] : this.lastT != null ? this.lastT + this.opts.lat : -1e9;
      for (let j = last; j < m; j++) t[j] = Math.min(now, Math.max(tPrev + 0.05 * (j - last + 1), now - (m - 1 - j) * pace));
      for (let j = 0; j < last; j++) {
        if (t[j] != null) continue;
        let a = j - 1; while (a >= 0 && t[a] == null) a--;
        let b = j + 1; while (b < m && t[b] == null) b++;
        const ta = a >= 0 ? t[a] : t[b], tb = t[b];
        t[j] = ta + (tb - ta) * (j - a) / (b - a);
      }
      for (let j = 1; j < m; j++) if (t[j] < t[j - 1]) t[j] = t[j - 1];
      return W.map((s, j) => ({ s, t: t[j] }));
    }
    // the words of the sentence being said (all of it so far), now in seconds -> { to, why } or null
    words(text, now) { this._update(text, now, false); return this._decide(now); }
    // the sentence is over (its words as they ended, when it ended; without them, as last heard)
    ended(text, now) {
      if (now != null) this._update(text, now, true);
      else {
        const h = this.hist[this.hist.length - 1];
        if (h && h.tentative && h.sentId === this.sentId) { this._rollback(h.pos); this._step(h.w, h.t, false, h.pos); }
      }
      this.sentId++; this.sent = [];
    }
    music(m, now) { if (m && m.music >= 0.5) this.musicAt = now; }
    // ---- what the words say: the path, the slides sung so far, the song's pace
    wt() { return this._wt || this.opts.wt; }
    _analyse() {
      if (this.cache) return this.cache;
      const H = this.hist, n = H.length, o = this.opts;
      let b = this.PRE, bv = CLOCK_NEG; for (let s = 0; s < this.NS; s++) if (this.cur[s] > bv) { bv = this.cur[s]; b = s; }
      const gBest = new Float64Array(this.G).fill(CLOCK_NEG);
      for (let s = 0; s < this.PRE; s++) { const g = this.grp[this.slideOf[s]]; if (this.cur[s] > gBest[g]) gBest[g] = this.cur[s]; }
      const path = new Int32Array(n); let s = b;
      for (let x = n - 1; x >= 0; x--) { path[x] = s; s = H[x].bk[s]; if (s < 0) s = this.PRE; }
      // the visits: a slide's words from (near) its start on, until another slide or the same from its start again
      const visits = []; let v = null, lastP = -1;
      for (let x = 0; x < n; x++) {
        const st = path[x]; if (st === this.PRE) continue;
        const k = this.slideOf[st], p = this.posOf[st];
        const fit = clockSim(H[x].w, this.E[k][p]) > 0 || (H[x].tentative && H[x].w.length >= 3 && this.E[k][p].startsWith(H[x].w));
        const newVisit = !v || v.k !== k || (p < o.R && lastP >= this.E[k].length - o.Rend && p < lastP);
        if (newVisit) { v = { k, g: this.grp[k], x0: x, anchors: [], pass: 1 }; const pv = visits[visits.length - 1]; if (pv && pv.g === v.g) v.pass = pv.pass + 1; visits.push(v); }
        lastP = p;
        if (fit) v.anchors.push({ p, t: H[x].t, tent: H[x].tentative });
      }
      // the song's timing, from the words heard on each visit: seconds from a word to the next in a line, from a line's
      // start to the next line's, a line's last word held
      const med = (a, d) => { if (a.length < 3) return d; const c = a.slice(-30).sort((x, y) => x - y); return c[c.length >> 1]; };
      const wIn = [], lam = [], hold = [], pace = [];
      for (const vv of visits) {
        const lo = this.lineOf[vv.k], an = vv.anchors;
        for (let a = 1; a < an.length; a++) {
          const A = an[a - 1], B = an[a], la = lo[A.p], lb = lo[B.p], dp = B.p - A.p, dtt = B.t - A.t;
          if (la.r === lb.r && dp >= 1 && dp <= 2 && dtt > 0.1 && dtt / dp < 2.5 && lb.i < lb.n - 1) wIn.push(dtt / dp);
          if (la.r === lb.r && dp === 1 && lb.i === lb.n - 1 && dtt > 0.1 && dtt < 5) hold.push(dtt);
          if (lb.r === la.r + 1 && lb.i === 0 && la.i === 0 && dtt > 1 && dtt < 12) lam.push(dtt);
        }
        // (the pace for lining words up, across lines too: a slow hymn's words are not taken as skipped)
        const wh = an.filter(x => !x.tent);
        for (let a = 1; a < wh.length; a++) { const dp = wh[a].p - wh[a - 1].p, dtt = wh[a].t - wh[a - 1].t; if (dp >= 1 && dp <= 3 && dtt / dp > 0.15 && dtt / dp < 4) pace.push(dtt / dp); }
      }
      this.tm = { wIn: med(wIn, 0.84), lam: med(lam, 3.96) };
      if (pace.length >= 4) this._wt = Math.max(0.3, Math.min(2.5, med(pace, 0.5)));
      // (when each visit began, worked back from its first word heard; the time from a slide's last word to the next's start)
      const gaps = [];
      for (let u = 0; u < visits.length; u++) {
        const vv = visits[u], an = vv.anchors.filter(x => !x.tent), f = an[0] || vv.anchors[0], pv = visits[u - 1];
        vv.start = f ? f.t - (f.p + 1) * this.tm.wIn : null;
        if (!pv || vv.start == null) continue;
        pv.nextStart = vv.start;
        const la = pv.anchors.filter(x => !x.tent).pop();
        if (la && la.p === this.E[pv.k].length - 1 && f && f.p <= 2) gaps.push(vv.start - la.t);
      }
      this.tm.gap = Math.max(0, Math.min(2, med(gaps, 0.9)));
      this.tm.hold = med(hold, this.tm.wIn + 0.3) - this.tm.wIn;
      this.cache = { b, bv, gBest, path, visits, head: visits[visits.length - 1] || null };
      return this.cache;
    }
    // how likely each slide is to come after visit v (the last of 'visits', the slides sung so far): -> [{ k, p, why }],
    // likeliest first. The ways a song goes on, each learnt from the song itself (from a guess before it shows):
    //  same: the slide once more (its words have no «×N»: «1 1 2 2»; less after a second time)
    //  done: back on the first of two slides sung as a pair, the second again («1 2 1 [2]»)
    //  pair: the slide before once more («1 2 [1] 2 3 4 [3] 4»)
    //  ret:  back to the slide the singing went back to before (a chorus not written out again: «2 1 3 1 4 1»)
    //  fwd:  on: the next slide, or after going back, the first not sung yet
    _nextProbs(visits, v) {
      const real = visits.filter(x => x === v || x.anchors.length >= 2);
      const k = v.k, marked = this.marked[k], anyMarked = this.marked.some(Boolean);
      const ctx = a => {   // what each way would give after real[a]
        const x = real[a], pv = real[a - 1], ppv = real[a - 2], pppv = real[a - 3];
        const c = { same: x.g };
        // (two slides of one verse or chorus)
        if (pv && x.pass === 1 && pv.k === this.prevOf[x.k] && this.partOf[pv.k] === this.partOf[x.k] && !(ppv && pppv && ppv.g === x.g && pppv.k === pv.k)) c.pair = pv.g;
        // the slide gone back to: the newest visit that went back to a slide sung before (not the slide before it)
        let R = null;
        for (let b = a; b >= 1; b--) { const y = real[b], z = real[b - 1]; if (y.g !== z.g && y.k < z.k && y.k !== this.prevOf[z.k] && real.slice(0, b - 1).some(w => w.g === y.g)) { R = y; break; } }
        if (R && R.g !== x.g) c.ret = R.g;
        // (by the slides' places: a chorus written out again after each verse is the next slide, sung before or not)
        let front = -1; const sung = new Set(); for (let b = 0; b <= a; b++) { front = Math.max(front, real[b].k); sung.add(real[b].k); }
        let fresh = -1; for (let j = front + 1; j < this.E.length; j++) if (this.E[j].length && !sung.has(j)) { fresh = j; break; }
        const nx = this.nextOf[x.k];
        if (pv && nx >= 0 && pv.g !== x.g && pv.g === this.grp[nx] && this.partOf[nx] === this.partOf[x.k]) c.done = this.grp[nx];
        c.fwd = nx >= 0 && !sung.has(nx) ? nx : fresh >= 0 ? fresh : nx;
        return c;
      };
      // learnt from each visit and the one after it
      const s1 = [0, 0], s2 = [0, 0], pr = [0, 0], rt = [0, 0], dn = [0, 0];
      for (let a = 0; a + 1 < real.length; a++) {
        const x = real[a], y = real[a + 1], c = ctx(a), same = y.g === x.g;
        if (!this.marked[x.k]) (x.pass === 1 ? s1 : s2)[same ? 0 : 1]++;
        if (same) continue;
        if (c.done != null) dn[y.g === c.done ? 0 : 1]++;
        if (c.pair != null) pr[y.g === c.pair ? 0 : 1]++;
        if (c.ret != null && !(c.pair != null && y.g === c.pair)) rt[y.g === c.ret ? 0 : 1]++;
      }
      const o = this.opts, post = (prior, c) => (prior * o.str + c[0]) / (o.str + c[0] + c[1]);
      let pSame = v.pass >= 2 ? post(marked ? 0.02 : 0.12, s2) : post(marked ? 0.05 : anyMarked ? 0.15 : 0.4, s1);
      if (v.pass >= 3) pSame = Math.min(pSame, 0.08);
      // (song patterns) the song's own rate for this slide, or the rate over all songs, in place of the guess; what this
      // singing has shown so far still counts (a church that sings every slide once)
      const ag = this.again && this.again[k];
      if (ag && ag.p[Math.min(3, v.pass) - 1] != null) {
        const c = v.pass >= 2 ? s2 : s1, q = ag.p[Math.min(3, v.pass) - 1], st = ag.overall ? o.str : o.patStr2;
        pSame = (q * st + c[0]) / (st + c[0] + c[1]);
      }
      const c = ctx(real.length - 1);
      let left = 1 - pSame;
      const out = [{ k, p: pSame, why: 'same' }];
      const inst = g => { const ks = []; this.grp.forEach((x, j) => { if (x === g) ks.push(j); }); const after = ks.find(j => j > k); return after != null ? after : ks[ks.length - 1]; };
      if (c.done != null) { const p = post(o.donePrior, dn) * left; out.push({ k: this.nextOf[k], p, why: 'done' }); left -= p; }
      if (c.pair != null) { const p = post(o.pairPrior * (anyMarked ? 0.6 : 1), pr) * left; out.push({ k: inst(c.pair), p, why: 'pair' }); left -= p; }
      if (c.ret != null) { const p = post(0.5, rt) * left; out.push({ k: inst(c.ret), p, why: 'ret' }); left -= p; }
      if (c.fwd != null && c.fwd >= 0) out.push({ k: c.fwd, p: left * 0.9, why: 'fwd' });
      // (two ways to the same slide: one)
      const by = new Map(); for (const x of out) { const g = this.grp[x.k], w = by.get(g); if (w) w.p += x.p; else by.set(g, Object.assign({}, x)); }
      return [...by.values()].sort((x, y) => y.p - x.p);
    }
    // the singer on the last line of visit h's slide (la: the newest word of it heard), its words sung before (twice in the
    // slide by «×N», the slide sung again, or an earlier visit of the same words), and by the song's pace most of the
    // slide gone by since it began (words skipped, the people singing alone: allowed)
    _lastLine(h, la, visits, needKnown = true, once = false) {
      const lo = this.lineOf[h.k], n = this.E[h.k].length;
      if (!n || !lo[la.p] || h.start == null) return false;
      const lastR = lo[n - 1].r;
      if (lo[la.p].r !== lastR) return false;
      // (song patterns) a slide this song sings N times in a row: its last line counts on its Nth time, not before; a slide
      // it sings once, on its first time (once: the caller puts the next up as its last word is due)
      const u = this.usual && this.usual[h.k];
      if (u != null && h.pass < u) return false;
      if (!once && needKnown && !(this.lastKnown[h.k] || h.pass >= 2 || visits.some(w => w !== h && w.g === h.g && w.x0 < h.x0 && w.anchors.length >= 2))) return false;
      let pL = n - 1; while (pL > 0 && lo[pL - 1].r === lastR) pL--;
      const T = this._timeline(h, visits);
      return la.t - h.start >= this.opts.raTime * (T(pL) - T(0));
    }
    // when the last word of visit v is due to end (and the next slide's first word: this.lastNext)
    _endOf(v, visits) {
      const L = this.E[v.k].length, an = v.anchors;
      if (!an.length) return null;
      const T = this._timeline(v, visits);
      this.lastModel = T.model;
      // (from whole words: the newest may be half a word, shown before the word ends)
      const whole = an.filter(x => !x.tent), use = whole.length ? whole : an;
      const off = use.slice(-3).map(x => x.t - T(x.p)).sort((a, b) => a - b), o = off[off.length >> 1];
      this.lastEnd = o + T(L - 1); this._tl = T;
      this.lastNext = T.next != null ? o + T.next : this.lastEnd + this.tm.gap;
      return this.lastEnd;
    }
    // the time of each word of v's slide, from its first (a function of the word's place): as an earlier visit of the
    // same slide went (its words heard, the ones between in step), else as a slide with lines as long went (a verse to
    // the same tune), else by the song's line timing
    _timeline(v, visits) {
      const L = this.E[v.k].length, lo = this.lineOf[v.k], tm = this.tm || { wIn: 0.84, lam: 3.96 };
      const hold = tm.hold != null ? tm.hold : 0.3;
      const genOf = k => { const lk = this.lineOf[k]; return p => { const x = lk[p]; if (!x) return 0; return x.r * tm.lam + x.i * tm.wIn + (x.i === x.n - 1 ? hold : 0); }; };
      const gen = genOf(v.k);
      // (as visit w went: its words heard, the ones between in step; w's own word places)
      const tmplOf = w => {
        const a = w.anchors, g = genOf(w.k);
        return p => {
          let j = 0; while (j + 1 < a.length && a[j + 1].p <= p) j++;
          const A = a[j], B = a[j + 1];
          if (p <= A.p) return A.t - a[0].t - (A.p - p) * tm.wIn;
          if (!B) return A.t - a[0].t + g(p) - g(A.p);
          return A.t - a[0].t + (B.t - A.t) * (p - A.p) / (B.p - A.p);
        };
      };
      for (let u = visits.length - 1; u >= 0; u--) {
        const w = visits[u]; if (w === v || this.keys[w.k] !== this.keys[v.k] || w.anchors.length < 3) continue;
        const a = w.anchors; if (a[a.length - 1].p < L - 3) continue;
        const f = tmplOf(w);
        f.model = 'tmpl'; if (w.nextStart != null) f.next = w.nextStart - a[0].t; return f;
      }
      const sv = this.shape[v.k];
      for (let u = visits.length - 1; u >= 0; u--) {
        const w = visits[u]; if (w === v || this.keys[w.k] === this.keys[v.k] || w.anchors.length < 4) continue;
        const sw = this.shape[w.k], Lw = this.E[w.k].length, a = w.anchors;
        if (sv.length !== sw.length || sv.some((nn, r) => Math.abs(nn - sw[r]) > this.opts.shapeTol) || a[a.length - 1].p < Lw - 2) continue;
        const fw = tmplOf(w), ls = this.lineStart[w.k];
        const f = p => { const x = lo[p]; if (!x) return 0; const nw = sw[x.r], i2 = x.i === x.n - 1 ? nw - 1 : x.n > 1 ? Math.round(x.i * (nw - 1) / (x.n - 1)) : 0; return fw(ls[x.r] + Math.min(nw - 1, i2)); };
        f.model = 'shape'; if (w.nextStart != null) f.next = w.nextStart - a[0].t; return f;
      }
      gen.model = 'gen'; return gen;
    }
    // ---- what to do now
    _decide(now) {
      if (this.id == null || this.i < 0 || !this.hist.length) return this._byTime(now);
      const A = this._analyse(), h = A.head, o = this.opts;
      if (!h) return this._byTime(now);
      const gi = this.grp[this.i];
      if (now - this.movedAt < o.dwell) return null;
      const plan = this.plan && this.plan.i === this.i ? this.plan : null;
      const move = (to, why, m) => { this.meta = m; this.plan = null; return { to, why }; };
      // the singer on another slide than the one up (not the slide just left by time, its end still being heard)
      const newest = h.anchors.length ? h.anchors[h.anchors.length - 1].t + o.lat : -1e9;
      if (h.g !== gi && !(this.predFrom != null && h.x0 === this.predFrom) && newest > this.movedAt) {
        const hits = h.anchors.length, mg = A.gBest[h.g] - A.gBest[gi];
        const info = { m: 'words', np: plan ? plan.why + ' ' + plan.p.toFixed(2) : 'none', hits, mg: +mg.toFixed(1), by: this.movedBy, ago: +(now - this.movedAt).toFixed(1), at: plan ? +(plan.at - now).toFixed(1) : null };
        const why = h.k === this.from && this.movedBy === 'clock' ? 'back' : 'sung';
        // clearly, by its words
        if (hits >= o.minHits && mg >= o.margin) return move(h.k, why, info);
        // the slide foreseen next, or one likely next, its first word heard: the words and the song agree
        if (plan && this.grp[plan.to] === h.g && hits >= 1 && mg >= o.marginPlan) return move(plan.to, 'sung', info);
        if (hits >= 1 && mg >= o.marginPlan && this.cand && this.cand.some(c => this.grp[c.k] === h.g && c.p >= 0.08)) return move(h.k, why, Object.assign(info, { m: 'cand' }));
      }
      // the singer on the slide up: when its end is due and it is clear which comes next, that goes up as its first
      // words are due (planned, so it holds while the words heard are unclear)
      if (h.g === gi && h.anchors.length) {
        if (h.x0 !== this.predFrom) this.quiet = 0;
        const end = this._endOf(h, A.visits);
        const nps = this._nextProbs(A.visits, h), np = nps[0];
        if (h.x0 !== this.candX) { this.cand = nps; this.candX = h.x0; }
        if (end != null && np && np.why !== 'same' && np.p >= o.pTh) {
          const la = h.anchors[h.anchors.length - 1], floor = la.t + 0.3 * (this.E[h.k].length - 1 - la.p);
          const near = o.readAhead != null && la.p >= this.E[h.k].length - 1 - o.readAhead && np.p >= o.raTh;
          // (6 Dec, the user: "when it hears the last line sung (for the second time ...), then go to the next slide", "only
          // move when close to the entire slide has been sung twice (make allowance for many words not being said ...)",
          // "listen to the last verse and close to when the last 2 words are being said, switch")
          // (song patterns) a slide this song sings once, with no «×N»: the next goes up as its last word is due (the
          // 6 Dec rule for a line not sung before: not before its last word begins)
          // (onceAll: any slide on its first time that is likely not sung again, its song's pattern silent about it)
          const once = !this.lastKnown[h.k] && h.pass === 1 && ((this.usual && this.usual[h.k] === 1) || (o.onceAll && np.p >= o.onceTh && !(this.usual && this.usual[h.k] != null)));
          const wl = o.wlLine && !near && np.p >= o.raTh && this._lastLine(h, la, A.visits, o.wlKnown, once);
          if (o.wordsLed && !near && !wl && now - this.heardAt < o.silentFor) this.plan = null;
          else {
            const nW = this.E[h.k].length, T2 = this._tl;
            const sh = 1 - o.early;   // (the Next slide slider moves every kind of move: 1 as here, each 1 more a second sooner)
            const at = wl ? Math.max(end - (once ? o.onceLead : T2(nW - 1) - T2(Math.max(0, nW - o.wlWords))) - o.wlLead + sh, la.t) : (near ? Math.max(end - o.raLead, floor) : Math.max(this.lastNext - o.lead, end - 0.3, floor)) + sh;
            this.plan = { i: this.i, x0: h.x0, to: np.k, at, end, why: np.why, p: np.p, m: wl ? 'last line' : near ? 'word' : this.lastModel };
          }
        } else this.plan = null;
      }
      const pl = this.plan && this.plan.i === this.i ? this.plan : null;
      // (not on words heard before the slide up went up whose end was due before then: time alone moves it, once)
      if (pl && now >= pl.at && (h.x0 === pl.x0 || h.g !== gi) && (pl.at >= this.movedAt - 0.5 || newest > this.movedAt)) {
        this.predFrom = pl.x0; this.predEnd = pl.end;
        return move(pl.to, 'music', { m: pl.m, end: pl.end, np: pl.why + ' ' + pl.p.toFixed(2) });
      }
      if (h.g !== gi || !h.anchors.length) return this._byTime(now);
      return null;
    }
    // nothing of the slide up heard yet (moved on by time): the one after it by time too, once, while music is heard
    _byTime(now) {
      const o = this.opts;
      if (this.i < 0 || this.screenStart == null || this.movedBy !== 'clock') return null;
      if (now - this.musicAt > o.musicHold && now - this.heardAt > o.heardHold) return null;
      if (this.quiet >= o.maxQuiet) return null;
      const L = (this.E[this.i] || []).length; if (!L) return null;
      const A = this._analyse(); if (!A.head) return null;
      const v = { k: this.i, g: this.grp[this.i], pass: 1, anchors: [] }, T = this._timeline(v, A.visits);
      const end = this.screenStart + T(L - 1) - T(0);
      if (now < end + o.ahead + (1 - o.early)) return null;
      const np = this._nextProbs(A.visits.concat([v]), v)[0];
      if (!np || np.why === 'same' || np.p < o.pTh) return null;
      this.quiet++;
      this.screenStart = end + o.gapEst;
      this.meta = { m: 'time', end };
      return { to: np.k, why: 'music' };
    }
    // every quarter second
    tick(now) { return this._decide(now); }
    // the slide up is now i (by: 'clock' when this moved it by time; 'sung' / 'back' by words; 'operator'; 'start')
    moved(i, now, by) {
      if (this.id == null || i === this.i) return;
      this.from = this.i; this.i = i; this.movedAt = now; this.movedBy = by;
      if (by === 'clock') { this.screenStart = (this.predEnd != null ? this.predEnd : now) + this.opts.gapEst; this.predEnd = null; }
      else { this.screenStart = null; this.quiet = 0; this.predFrom = null; }
    }
  }

  // Manual search box: "يوحنا 3 16", "John 3:16", "1 cor 13 4-7"
  function parseQuery(text, bible) {
    const refs = findRefs(tokenize(text)).filter(r => r.book != null);
    const r = refs[0];
    if (!r) return null;
    if (bible && !bible.valid(r.book, r.chapter, null)) return null;
    let verseEnd = r.verseEnd;
    if (verseEnd === -1) verseEnd = bible && r.verse != null ? bible.verseCount(r.book, r.chapter) : null;
    return { book: r.book, chapter: r.chapter, verse: r.verse, verseEnd };
  }

  // ------------------------------------------------------------------
  // Director: decides what goes on the screen by itself (auto-show, following a reading, spoken "next verse").
  // The console (public/app.js) draws the cards and sends the screen to the display; the replay test
  // (test/replay.test.js) runs these same rules over recorded transcripts.
  //   opts.settings()         -> the current settings
  //   opts.now()              -> the time in ms (the tests bring their own clock)
  //   opts.card(c, info)      a detection for the operator's list (info.partial: from words still being said)
  //   opts.show(ref, why)     put this verse (or short range) on the screen
  // Everything shown goes through show(), the operator's clicks too, so the rules know what is on the screen.
  // why: 'operator' (a click, the arrows, the plan, the phone …), or the rule that did it:
  //   auto-reference / auto-context / auto-quote / auto-phrase   a detection, shown by itself
  //   auto-quote+          a quote two or three verses on in the chapter being read: shown with the verses skipped
  //   spoken-next / spoken-prev                                  "العدد اللي بعده"
  //   read-along           the reader went on into the next verse
  //   read-on              … and the same sentence ran into the one after it: both are up
  //   end-of-verse         in a reading, the last words of the verse on screen were said: the next one goes up
  //   reading-stopped      … but the reader did not go on, so the screen went back to the verse he ended on
  //   chapter-opening      a chapter was announced, then the opening words of one of its first verses were heard
  // ------------------------------------------------------------------
  const isLongRef = r => r.verseEnd != null && r.verseEnd - r.verse + 1 > 3;   // more than 3 verses: one at a time
  const refKey = r => (r ? `${r.book}:${r.chapter}:${r.verse}-${r.verseEnd || r.verse}` : '');
  const FOLLOWING = new Set(['read-along', 'read-on', 'end-of-verse', 'chapter-opening', 'auto-quote+']);
  const BY_ITSELF = /^(auto-|spoken-|read-|end-of-verse|reading-stopped|chapter-opening)/;
  // English words too common to tell where a reader is
  const EN_COMMON = new Set(('the of and to in a an that is was he she it his her for with as be on not but they them their him i you your we ' +
    'our shall will are were by at from this which who whom have has had my me all so no nor or if then there what when do did does into upon out up').split(' ').map(enStem));
  const enEq = (a, b) => a === b || (a.length >= 5 && b.length >= 5 && lev1(a, b));
  // A sentence can hold two languages one after the other: an English pastor and, straight after him, his interpreter
  // (the speech engine does not always cut between the two, and then writes "English sentence. جملة عربية"). Each run of
  // one language is a sentence of its own. A few words of the other language inside a sentence («الـ grace بتاعة ربنا»,
  // "John 3:16" in an Arabic one) are not a run: an English run needs four words, an Arabic one three.
  function langRuns(text) {
    let runs = [];                   // { en, words, n: how many words are in the run's own script }
    for (const w of String(text || '').split(/\s+/).filter(Boolean)) {
      const ar = /[\u0600-\u06FF]/.test(w), la = /[A-Za-z]/.test(w);
      const en = ar ? false : la ? true : null;                      // null: a number or a mark, which goes with what is around it
      const last = runs[runs.length - 1];
      if (last && (en == null || last.en == null || last.en === en)) { last.words.push(w); if (en != null) { last.n++; last.en = en; } }
      else runs.push({ en, words: [w], n: en == null ? 0 : 1 });
    }
    const big = r => r.n >= (r.en ? 4 : 3);
    for (let again = true; again && runs.length > 1;) {
      again = false;
      const i = runs.findIndex(r => !big(r));
      if (i >= 0) {                                                  // a short run goes into the one before it (the first: into the next)
        const j = i > 0 ? i - 1 : 1, a = Math.min(i, j), b = Math.max(i, j);
        runs[a] = { en: runs[j].en, words: runs[a].words.concat(runs[b].words), n: runs[j].n };
        runs.splice(b, 1);
        again = true;
      }
      for (let k = runs.length - 1; k > 0; k--) {                    // neighbours in one language are one run
        if (runs[k].en !== runs[k - 1].en) continue;
        runs[k - 1] = { en: runs[k].en, words: runs[k - 1].words.concat(runs[k].words), n: runs[k - 1].n + runs[k].n };
        runs.splice(k, 1);
        again = true;
      }
    }
    return runs.map(r => r.words.join(' '));
  }
  // Lines up spoken words w with verse words v (like alignWords) and gives the matched pairs [spoken index, verse index],
  // in order. Of the equally good ways to line them up it takes the earliest in the verse: words that could belong to the
  // verse on screen or to the one after it count for the one on screen, and a phrase a verse has twice is its first.
  function alignPairs(w, v, weight, eq) {
    const W = w.length, V = v.length, dp = new Float64Array((W + 1) * (V + 1)), at = (i, j) => i * (V + 1) + j;
    for (let i = 1; i <= W; i++) {
      for (let j = 1; j <= V; j++) {
        let best = dp[at(i - 1, j)];
        if (dp[at(i, j - 1)] > best) best = dp[at(i, j - 1)];
        if (eq(w[i - 1], v[j - 1])) { const x = dp[at(i - 1, j - 1)] + weight(v[j - 1]); if (x > best) best = x; }
        dp[at(i, j)] = best;
      }
    }
    const pairs = [];
    let i = W, j = V;
    while (i > 0 && j > 0) {
      if (dp[at(i, j)] === dp[at(i - 1, j)]) i--;
      else if (dp[at(i, j)] === dp[at(i, j - 1)]) j--;
      else { pairs.push([i - 1, j - 1]); i--; j--; }
    }
    return pairs.reverse();
  }
  // What the pairs say about one verse of those lined up (its words are v[lo..hi-1]): how many of its words were said
  // (n) and what they are worth, where in the verse the first and the last of them are, how close together they were
  // said (dense) and how close together they stand in the verse (tight), and where they are in the spoken words (w0..w1).
  function seg(pairs, lo, hi, v, weight) {
    const p = pairs.filter(x => x[1] >= lo && x[1] < hi);
    if (!p.length) return { n: 0, score: 0, first: -1, last: -1, dense: 0, tight: 0, w0: -1, w1: -1, len: hi - lo };
    let score = 0;
    for (const x of p) score += weight(v[x[1]]);
    const a = p[0], b = p[p.length - 1];
    return { n: p.length, score, first: a[1] - lo, last: b[1] - lo, dense: p.length / (b[0] - a[0] + 1), tight: p.length / (b[1] - a[1] + 1), w0: a[0], w1: b[0], len: hi - lo };
  }

  class Director {
    constructor(bible, detector, opts) {
      this.bible = bible; this.detector = detector; this.opts = opts || {};
      this.now = this.opts.now || (() => Date.now());
      this.current = null;            // the verse (or short range) on the screen, or the last one that was
      this.screenType = 'clear';      // 'show' | 'video' | 'lyrics' | 'image' | 'message' | 'clear'
      this.songAt = 0;                // when a song's words on the screen last moved on, or were heard being sung
      this.hold = false;              // Hold: cards still come, but nothing changes the screen by itself
      this.lastVerseAt = -1e15;       // when a verse was last found or shown
      this.lastCard = null;           // the newest card with a verse
      this.readTail = ''; this.readTailAt = -1e15; this.readTailEn = false;
      this.shows = [];                // the last few things shown: { ref, t, why }
      this.mine = [];                 // what these rules or this console put up lately (their echo from the server is no news)
      this.lastFollowAt = -1e15;      // when the screen last moved on with the reading
      this.armed = null;              // a chapter announced without a verse: { book, chapter, t }
      this.passage = null;            // a long passage being read a verse at a time: { book, chapter, start, end }
      this.undone = null;             // the verse the operator took off with Back: { book, chapter, verse, t }
      this.eov = null;                // moved on at the end of a verse, the next one not heard yet: { prev, to, t, en }
      // The words said since the verse on screen went up: { key, t, finals: [{ text, skip, en }], open, head, paid, seq, read }
      //   finals  the finished sentences since (skip: how many of a sentence's first words came before the verse went up)
      //   open    the same for the sentence being said now
      //   head    how many of the verse's words had already been said when it went up
      //   paid    the time (ms) the words of finished sentences that came along with it took to say
      //   read    the languages the verse has been read to its end in: { ar, en }
      this.track = null;
      this.both = null;               // the reading is in two languages, a verse at a time: { t }
      this.noEov = null;              // a reading with talk between the verses: no moving on at a verse's end in { book, chapter, t }
      this.langHist = [];             // the language of the last finished sentences: { en, t } (an interpreter makes them alternate)
      this.runsDone = null;           // a sentence in two languages: how many of its runs were already taken as finished { seg, n }
      this.textSeq = 0;               // counts the texts given to final() / interim()
      this.inText = null;             // the text being worked on: { final, text, en, len }
      this.cursorText = ''; this.cursorAt = -1e15; this.cursorToks = null; this.cursorEn = false; this.cursorSeg = null;   // the sentence being said (its newest preview)
      this.vcache = new Map();
      this.gone = [];                 // the last verses that went off the screen: { ref, t }
      this.liveQ = null;              // a quote found in the words still being said: { key, seg, n: previews in a row that had it }
      this.liveDone = null;           // … and the one that was acted on: { key, seg } (once a sentence)
      if (detector && detector.opts) detector.opts.again = true;      // a verse quoted again a moment later: these rules decide (see _card)
    }
    // a verse went off the screen (words of it may still arrive: they were said while it was up)
    _left(ref, T) { this.gone.push({ ref, t: T }); if (this.gone.length > 4) this.gone.shift(); }
    _wentOff(c, T, ms) {
      return this.gone.some(g => T - g.t < ms && g.ref.book === c.book && g.ref.chapter === c.chapter && c.verse >= g.ref.verse && c.verse <= (g.ref.verseEnd || g.ref.verse));
    }
    get settings() { return (this.opts.settings && this.opts.settings()) || {}; }
    _ref(r, extra) {
      return Object.assign({ book: r.book, chapter: r.chapter, verse: r.verse, verseEnd: null, label: refLabel(r), labelEn: refLabel(r, { lang: 'en' }), time: this.now() }, extra);
    }
    // ---- words, in the form they are compared in: Arabic (soft spellings) or English (endings evened out)
    _toks(text, en) { return en ? enTokens(text) : qtokens(text).map(soft).filter(Boolean); }
    _weight(en) {
      if (en) return t => (EN_COMMON.has(t) ? 0.8 : 3.5);
      const fi = this.detector.fuzzyIndex;
      return fi && fi.ready ? t => Math.min(6, fi.idf(t)) : () => 2;
    }
    // A verse's words. Arabic has one wording; English has one per translation on this PC (opts.english()), in a fixed
    // order, so the same place in two verses' lists is the same translation. A wording that is not there is [].
    _wordings(r, en) {
      const key = `${en ? 'e' : 'a'}${r.book}:${r.chapter}:${r.verse}`;
      let out = this.vcache.get(key);
      if (out) return out;
      if (!en) { const t = this.bible.verse(r.book, r.chapter, r.verse); out = [t ? this._toks(t, false) : []]; }
      else out = ((this.opts.english && this.opts.english()) || []).map(b => { const t = b && b.verse(r.book, r.chapter, r.verse); return t ? enTokens(t) : []; });
      if (out.some(v => v.length)) { if (this.vcache.size > 300) this.vcache.clear(); this.vcache.set(key, out); }
      return out;
    }
    // the words said since the verse on screen went up, in one language -> { words, base: how many are of finished sentences }
    _since(text, en) {
      const k = this.track, words = [];
      if (!k) return { words, base: 0 };
      for (const f of k.finals) if (f.en === en) for (const w of this._toks(f.text, en).slice(f.skip)) words.push(w);
      const base = words.length;
      if (text != null && isEnglish(text) === en) for (const w of this._toks(text, en).slice(k.open)) words.push(w);
      return { words, base };
    }

    // How much of the verse on screen was said while it was up, 0 to 1 (the words since it went up, lined up with it)
    _readShare() {
      const cur = this.current;
      if (!cur || !this.track) return null;
      let best = 0;
      for (const en of [false, true]) {
        const words = this._since(this.inText ? this.inText.text : null, en).words.slice(-80);
        if (!words.length) continue;
        const weight = this._weight(en), eq = en ? enEq : softEq;
        for (const v of this._wordings({ book: cur.book, chapter: cur.chapter, verse: cur.verse }, en)) {
          if (v.length) best = Math.max(best, seg(alignPairs(words, v, weight, eq), 0, v.length, v, weight).n / v.length);
        }
      }
      return best;
    }

    _note(r, why) {
      const T = this.now();
      this.current = r; this.screenType = 'show'; this.lastVerseAt = T;
      this.detector.setContext(r.book, r.chapter, T, r.verse, /^auto-(quote|phrase)/.test(why || ''));
      // what is on the screen needs no card of its own a moment later
      for (let v = r.verse; v <= (r.verseEnd || r.verse); v++) this.detector.recent.set(`${r.book}:${r.chapter}:${v}`, T);
      this.shows.push({ ref: r, t: T, why });
      if (this.shows.length > 8) this.shows.shift();
      if (FOLLOWING.has(why)) this.lastFollowAt = T;
      if (why !== 'end-of-verse') this.eov = null;
      if (this.armed && this.armed.book === r.book && this.armed.chapter === r.chapter) this.armed = null;
      // from now on the words said belong to this verse
      const c = this._carry, x = this.inText;
      const k = { key: refKey(r), t: T, finals: [], open: 0, head: 0, paid: 0, seq: 0, read: {} };
      const left = f => Math.max(0, this._toks(f.text, f.en).length - f.skip);
      if (c) {                        // these rules moved the screen in the middle of a sentence: its words from there on are the new verse's
        k.head = c.head || 0;
        if (c.pre) { k.finals.push(c.pre); k.paid += left(c.pre) * 250; }
        if (c.final) { const f = { text: c.text, skip: c.skip, en: c.en }; k.finals.push(f); k.seq = this.textSeq; k.paid += left(f) * 250; } else k.open = c.skip;
      } else if (x) {                 // found in this very sentence: what it said so far came before
        if (x.final) k.seq = this.textSeq; else k.open = x.len;
      } else if (this.cursorText && T - this.cursorAt < 3000) k.open = this._toks(this.cursorText, isEnglish(this.cursorText)).length;   // a click while someone speaks
      this.track = k;
    }

    // Put a verse on the screen.
    show(ref, why) {
      if (!ref || ref.verse == null) return null;
      const r = { book: ref.book, chapter: ref.chapter, verse: ref.verse, verseEnd: ref.verseEnd && ref.verseEnd > ref.verse ? ref.verseEnd : null };
      const p = this.passage;
      // a long passage ("يوحنا ٤ من ٣ إلى ٣٠") goes up a verse at a time; where it ends is remembered while it is being read
      if (isLongRef(r) || ref.from) this.noEov = null;             // (a passage is announced: a reading from the start again)
      if (isLongRef(r)) { this.passage = { book: r.book, chapter: r.chapter, start: r.verse, end: r.verseEnd }; r.verseEnd = null; }
      // "هنقرأ من عدد ٣": a reading that starts there and ends where the reader stops
      else if (ref.from && !r.verseEnd) this.passage = { book: r.book, chapter: r.chapter, start: r.verse, end: this.bible.verseCount(r.book, r.chapter), open: true };
      // a short range that was announced or picked ("يوحنا ٣: ١٤-١٦") ends where it says, whatever was announced before
      else if (r.verseEnd && !FOLLOWING.has(why || 'operator')) this.passage = null;
      else if (p && !(p.book === r.book && p.chapter === r.chapter && r.verse >= p.start && r.verse <= p.end + 1)) this.passage = null;
      r.lang = ref.lang;
      why = why || 'operator';
      const u = this.undone;      // the operator just took this verse off with Back: these rules don't put it straight back
      if (u && BY_ITSELF.test(why) && this.now() - u.t < 60000 && u.book === r.book && u.chapter === r.chapter && u.verse >= r.verse && u.verse <= (r.verseEnd || r.verse)) return null;
      if (this.screenType === 'show' && this.current && refKey(this.current) !== refKey(r)) {
        const last = this.shows[this.shows.length - 1];
        if (last && last.why === 'read-along' && refKey(last.ref) === refKey(this.current)) last.read = this._readShare();   // (for _reading)
        this._left(this.current, this.now());
      }
      this._note(r, why);
      this.mine.push({ key: refKey(r), t: this.now() });
      if (this.mine.length > 6) this.mine.shift();
      if (this.opts.show) this.opts.show(r, why);
      return r;
    }
    // The screen changed, whoever changed it (this console, another one, the phone, a video ending).
    // back: the operator pressed Back, so this is the screen from before (and what it replaced is not put up again
    // by these rules for a minute).
    onScreen(type, ref, back) {
      const T = this.now(), was = this.screenType === 'show' ? this.current : null;
      this.screenType = type;
      if (type === 'lyrics') this.songAt = T;
      if (back && was) this.undone = { book: was.book, chapter: was.chapter, verse: was.verse, t: T };
      if (type !== 'show') { if (was) this._left(was, T); this.eov = null; return; }
      this.lastVerseAt = T;
      if (!ref || ref.verse == null) return;
      const key = refKey(ref);
      if (!back && (key === refKey(this.current) || this.mine.some(m => m.key === key && T - m.t < 15000))) return;   // our own, coming back
      if (was && refKey(was) !== key) this._left(was, T);
      this._note({ book: ref.book, chapter: ref.chapter, verse: ref.verse, verseEnd: ref.verseEnd || null, lang: ref.lang }, back ? 'back' : 'operator');
    }
    // A song's words are on the screen and it is still being sung: its slide moved on, or the console heard its words
    // (songHeard), in the last 90 seconds. Nothing goes up by itself over it then: a verse sung in a song is not a quote.
    // A song left up after the singing does not hold the verses back. (29 Nov: on another PC quotes stayed cards.)
    songHeard() { this.songAt = this.now(); }
    _songUp(T) { return this.screenType === 'lyrics' && T - this.songAt < 90000; }
    // A picture is up, or the viewer's QR code: nothing goes up by itself over it (13 Dec 2026, the user: «If user has an image
    // selected, don't automatically show new cards on screen because this removes the image»). Cards still come.
    _pictureUp() { return this.screenType === 'image' || this.screenType === 'link'; }
    // a card was added to the operator's list (found by the detector, or made by a search or the phone)
    noteCard(c) {
      if (c.verse != null || c.chapter != null) this.lastVerseAt = this.now();
      if (c.verse != null) this.lastCard = c;
    }

    // a finished sentence -> { found: the detector's cards, followed: the screen moved on with the reading }
    // late: it was heard a while ago (the speech model was loading meanwhile): cards for it, but nothing on the screen
    // seg: the engine's number for the sentence (its previews carry the same one)
    // o.hymn: a hymn was named in it and found (the console's song lists): its verse-like words are the hymn's name, not a
    //   quote («ترنيمة باركي يا نفسي الرب»), so they make no verse card
    final(text, late, seg, o) {
      const runs = langRuns((text || '').trim());
      const rd = this.runsDone && seg != null && this.runsDone.seg === seg ? this.runsDone : null;
      this.runsDone = null;
      if (runs.length < 2 && !rd) return this._final1(text, late, seg, o);
      // two languages in one sentence: each run in turn (not the ones already taken while it was being said)
      const out = { found: [], followed: false };
      for (let i = rd ? Math.min(rd.n, runs.length - 1) : 0; i < runs.length; i++) {
        const r = this._final1(runs[i], late, seg == null ? null : seg + (i + 1) / 64, o);
        out.found.push(...r.found);
        out.followed = out.followed || r.followed;
        out.quoted = out.quoted || !!r.quoted;
      }
      return out;
    }
    // words still being said
    interim(text, seg) {
      const runs = langRuns((text || '').trim());
      const rd = this.runsDone && seg != null && this.runsDone.seg === seg ? this.runsDone : null;
      if (!rd) this.runsDone = null;
      if (runs.length < 2 && !rd) return this._interim1(text, seg);
      if (seg == null) return this._interim1(runs[runs.length - 1], seg);     // (no sentence numbers: the last run only, until the sentence is finished)
      const n = rd ? rd.n : 0, last = Math.max(n, runs.length - 1);
      for (let i = n; i < runs.length - 1; i++) this._final1(runs[i], false, seg + (i + 1) / 64);    // the other language has begun: these runs are finished
      this.runsDone = { seg, n: last };
      this._interim1(runs[runs.length - 1], seg + (last + 1) / 64);
    }
    // Is this sentence the verse on the screen (or the one before or after it) being read? Then its words are the Bible's,
    // even when no card came of them, and they make no song card (1 Dec 2026: Psalm 23 read aloud made two, «الرب راعي»).
    _readsScreen(text) {
      const cur = this.current;
      if (!cur || this.screenType !== 'show') return false;
      const en = isEnglish(text), words = this._toks(text, en);
      if (words.length < 3) return false;
      const weight = this._weight(en), eq = en ? enEq : softEq;
      for (let v = Math.max(1, cur.verse - 1); v <= (cur.verseEnd || cur.verse) + 1; v++) {
        for (const V of this._wordings({ book: cur.book, chapter: cur.chapter, verse: v }, en)) {
          if (V.length < 3) continue;
          const m = seg(alignPairs(words, V, weight, eq), 0, V.length, V, weight);
          if (m.n >= 3 && m.n >= words.length * 0.5) return true;
        }
      }
      return false;
    }
    _final1(text, late, seg, o) {
      text = (text || '').trim();
      if (!text) return { found: [], followed: false };
      const T = this.now();
      const notHymn = c => !(o && o.hymn && c.source === 'quote');
      if (late) {
        const found = this.detector.processFinal(text, T).filter(notHymn);
        for (const c of found) this._card(c, { noAuto: true, why: 'it was heard while the speech model was loading' }, false);
        return { found, followed: false };
      }
      const en = isEnglish(text), len = this._toks(text, en).length;
      this.textSeq++;
      if (seg != null && this.cursorSeg != null && seg > this.cursorSeg) this._newSentence(text, en, seg, true);   // (the sentence before this one was never finished)
      this.cursorText = ''; this.cursorToks = null; this.cursorSeg = null;
      this._screenContext(T);
      this.inText = { final: true, text, en, len };
      this._arm(text, true);
      this._opening(text);
      this._stopped(text, true);
      const followed = this._readAlong(text, true);
      const found = this.detector.processFinal(text, T).filter(notHymn).filter(c => this._card(c, followed ? { noAuto: true, why: 'the reading was being followed' } : null, false) !== false);
      const cur = this.current;
      if (followed && cur && !cur.verseEnd && this.screenType === 'show') {
        // the same sentence was also found as a quote of the verse after it: the reader ran on, so both stay up
        const n = cur.verse + 1;
        if (found.some(c => c.source === 'quote' && !c.probable && c.book === cur.book && c.chapter === cur.chapter && c.verse === n))
          this.show({ book: cur.book, chapter: cur.chapter, verse: cur.verse, verseEnd: n, lang: cur.lang }, 'read-on');
      }
      const nav = found.some(c => c.source === 'reference') || followed ? null : detectNavDetail(text);
      if (nav) this._nav(nav.dir, en ? 'en' : 'ar', nav.bare);
      this.inText = null;
      // the sentence is finished: what it said since the verse went up is kept (for where the reader is in the verse)
      const k = this.track;
      if (k) {
        if (k.seq !== this.textSeq) { k.finals.push({ text, skip: k.open, en }); if (k.finals.length > 10) k.finals.shift(); }
        k.open = 0;
      }
      if (len >= 2) { this.langHist.push({ en, t: T }); if (this.langHist.length > 12) this.langHist.shift(); }
      return { found, followed, quoted: !!this.detector.quotedSeen || followed || this._readsScreen(text) };
    }
    // «عدد ٩» with nothing else said means the chapter on the screen, however long it has been up (the detector forgets a
    // reference after four minutes; a verse still on the screen is not forgotten).
    _screenContext(T) {
      const cur = this.screenType === 'show' ? this.current : null, c = this.detector.context;
      const last = this.shows[this.shows.length - 1];
      if (cur && !(c && T - c.time < this.detector.opts.contextMs)) this.detector.setContext(cur.book, cur.chapter, T, cur.verse, !!(last && /^auto-(quote|phrase)/.test(last.why || '')));
    }
    // Is the service in two languages, sentence by sentence (an interpreter)? The last few sentences keep changing language.
    _interp() {
      const T = this.now(), h = this.langHist.filter(x => T - x.t < 150000).slice(-8);
      let n = 0;
      for (let i = 1; i < h.length; i++) if (h[i].en !== h[i - 1].en) n++;
      return n >= 3;
    }
    // Are verses being given in two languages: read in both, or read in one and interpreted into the other?
    _both() { return !!(this.both && this.now() - this.both.t < 120000) || this._interp(); }
    // The sentence being said changed without the one before it being finished (the engine drops a sentence it takes
    // for noise): the words before are done with. seg: the engine's number for the sentence, when it gives one;
    // otherwise a preview that starts over, much shorter and with another first word, is a new sentence.
    _newSentence(text, en, seg, final) {
      const k = this.track, prev = this.cursorToks;
      if (!this.cursorText || !prev) return;
      let fresh;
      if (seg != null && this.cursorSeg != null) fresh = seg !== this.cursorSeg;
      else if (final) fresh = false;
      else { const toks = this._toks(text, en); fresh = prev.length >= 4 && toks.length <= prev.length / 2 && toks[0] !== prev[0]; }
      if (!fresh || !k) return;
      k.finals.push({ text: this.cursorText, skip: k.open, en: this.cursorEn });
      if (k.finals.length > 10) k.finals.shift();
      k.open = 0;
    }
    _interim1(text, seg) {
      if (!text) return;
      const en = isEnglish(text);
      this.textSeq++;
      this._newSentence(text, en, seg, false);
      this.cursorText = text; this.cursorAt = this.now(); this.cursorToks = this._toks(text, en); this.cursorEn = en; this.cursorSeg = seg == null ? null : seg;
      this._screenContext(this.now());
      this.inText = { final: false, text, en, len: this.cursorToks.length };
      this._arm(text, false);
      if (!this._opening(text)) {
        this._stopped(text, false);
        const followed = this._readAlong(text, false);
        for (const c of this.detector.processInterim(text, this.now())) this._card(c, null, true);
        if (!followed && !saysHymn(text)) this._quoteLive(text, seg);
      }
      this.inText = null;
    }
    // A clear quote goes up while it is still being said, not when the sentence ends (Settings → Detection: quoteLive).
    // Only a quote that would go on the screen by itself; a less clear one gets its card when the sentence is finished.
    // Words still being said can change, so the verse has to be found in two previews of the sentence, one after the other.
    _quoteLive(text, seg) {
      const s = this.settings, T = this.now(), was = this.liveQ;
      this.liveQ = null;
      if (s.quoteLive === false || !s.autoShowQuotes || this.hold || this.screenType === 'video' || this._pictureUp() || this._songUp(T)) return;
      const f = this.detector.quoteLive(text, T);
      if (!f) return;
      const q = f.q, key = `${q.book}:${q.chapter}:${q.verse}`, sg = seg == null ? null : seg;
      if (!this._clear(q, !(q.alsoIn && q.alsoIn.length), f.lang === 'en') || (s.cardOnly || []).includes(key)) return;
      const cur = this.screenType === 'show' ? this.current : null;
      if (cur && cur.book === q.book && cur.chapter === q.chapter && q.verse >= cur.verse && q.verse <= (cur.verseEnd || cur.verse)) return;   // it is up
      const d = this.liveDone;
      if (d && d.key === key && d.seg === sg) return;               // acted on in this sentence already (the operator may have taken it off)
      const n = was && was.key === key && was.seg === sg ? was.n + 1 : 1;
      this.liveQ = { key, seg: sg, n };
      if (n === 1 && this.opts.sighted) this.opts.sighted({ book: q.book, chapter: q.chapter, verse: q.verse, lang: f.lang });   // (its text can be got ready)
      if (n < 2) return;
      const c = this.detector.take(f, T);
      if (!c) return;
      c.live = true;
      // on the screen now, or nothing: when these rules do not want it yet (its words fit what is on the screen as well,
      // or it only just left the screen) it is given back, and the finished sentence decides as it always did
      if (this._card(c, { live: true }, true) === false) this.detector.untake(c);
      else this.liveDone = { key, seg: sg };
    }
    // Called about once a second by the console. The screen moved on at the end of a verse and then nothing was said:
    // the reading has stopped, so back to the verse it ended on. After 8 seconds of silence; inside a passage that was
    // announced with its end ("من ١٤ إلى ٢٠") the next verse is surely coming, so there a pause may last 20 seconds.
    tick() {
      const e = this.eov;
      if (!e || this.hold) return;
      if (this.screenType !== 'show' || !this.current || refKey(this.current) !== refKey(e.to)) { this.eov = null; return; }
      const T = this.now(), p = this.passage, cur = this.current;
      const announced = p && !p.open && p.book === cur.book && p.chapter === cur.chapter && cur.verse >= p.start && cur.verse <= p.end;
      if (T - e.t > (announced ? 20000 : 8000) && T - this.cursorAt > 3000) {
        this.eov = null;
        this.show(e.prev, 'reading-stopped');
        this.noEov = { book: e.prev.book, chapter: e.prev.chapter, t: T };
        if (this.passage && this.passage.open) this.passage = null;
      }
    }

    // a detection: give it to the operator's list, and decide whether it goes on the screen by itself
    _card(c, opts, partial) {
      const s = this.settings, T = this.now(), m = c.match;
      const cur = this.screenType === 'show' ? this.current : null;
      // the words fit the verse on the screen just as well: the reader is in it, not quoting another one
      // (the end of John 3:16 is, word for word, John 3:15)
      if (c.source === 'quote' && cur && this._fits(c, cur)) return false;
      // a reference to what is on the screen already: nothing to do
      if ((c.source === 'reference' || c.source === 'context') && cur && c.verse != null && cur.book === c.book && cur.chapter === c.chapter &&
          cur.verse === c.verse && (cur.verseEnd || cur.verse) === (c.verseEnd || c.verse)) return false;
      // Quotes go up by themselves only when clear and certain:
      //   word for word: six words or more in a row (four 3-word sequences), or five («الرب راعي فلا يعوزني شيء») when
      //     hardly another verse has those sequences and no other verse reads the same;
      //   with words heard differently: six words of the verse, or five that are nearly all of a short verse
      //     («في البدء خلق الله السماء والأرض»), nearly all of them said just now, and no other verse fits as well;
      //     or five said in one stretch in the verse's order («الله العالم حتى … ابنه الوحيد»), see _clear.
      const strong = this._clear(m, !(c.alsoIn && c.alsoIn.length), c.lang === 'en');
      const wanted = ['reference', 'context', 'next', 'prev'].includes(c.source) ? !!s.autoShow
        : c.source === 'quote' ? !!s.autoShowQuotes
        : c.source === 'phrase' ? !!(s.autoShowQuotes && !c.cardOnly) : false;
      // held: why a card that the settings would put up stays a card (said on the card and in the log); and a clear quote
      // or a reference while its switch is off says so (29 Nov: the laptop's quotes stayed cards, the switch off then)
      let held = c.verse == null || c.probable ? null
        : !wanted ? (c.source === 'quote' && strong && !(s.cardOnly || []).includes(`${c.book}:${c.chapter}:${c.verse}`) ? 'Clear quotes is off (the Automatic menu)'
          : c.source === 'reference' && !s.autoShow ? 'References is off (the Automatic menu)' : null)
        : c.source === 'quote' && (s.cardOnly || []).includes(`${c.book}:${c.chapter}:${c.verse}`) ? 'it is set to Card only'
        : c.source === 'quote' && !strong ? (c.alsoIn && c.alsoIn.length ? 'other verses have the same words' : 'not enough of its words were heard clearly')
        : c.source === 'quote' && c.joined ? 'it was heard in short pieces'
        : this.hold ? 'Hold is on'
        : this.screenType === 'video' ? 'a video is on the screen'
        : this._pictureUp() ? 'a picture is on the screen'
        : this._songUp(T) ? "a song's words are on the screen"
        : opts && opts.noAuto ? (opts.why || 'not now')
        : null;
      // (a place not heard clearly never goes up by itself: its card says so already)
      let auto = wanted && c.verse != null && !c.probable && !held;
      const here = cur && cur.book === c.book && cur.chapter === c.chapter;
      // While a reading is being followed (see _reading; the screen moved on with the reader in the last 15 seconds) a
      // quote of a verse somewhere else has to be plain to pull the screen away: six words in a row, word for word. Less
      // makes a card. (18 Nov: John 3:24 read in a wording this PC does not have, "This was before John was put in
      // prison", put Mark 1:14 up in the middle of the reading.)
      if (auto && c.source === 'quote' && cur && !here && T - this.lastFollowAt < 15000 && !(m && !m.fuzzy && m.hits >= 4) && this._reading()) { auto = false; held = 'a reading is being followed'; }
      // A set prayer whose passage is on the screen already, further on: the people are there, so the screen stays.
      // (28 Nov: the Lord's Prayer was followed to Matthew 6:11-12 by its words, then the finished sentence was known
      //  as the prayer and the screen went back to 6:9 while they were saying 6:13.)
      if (auto && c.source === 'phrase' && here && c.verseEnd && (cur.verseEnd || cur.verse) > c.verse && cur.verse <= c.verseEnd) auto = false;
      // A verse that was found or on the screen a moment ago is quoted again. Nothing new while it is still up, in the
      // chapter being read (the reader's place decides there), or within 15 seconds of its leaving the screen (those
      // are its last words arriving, or the operator took it off while it was being said). Otherwise it is being said
      // again, and a clear quote brings it back; an unclear one adds nothing to the list, which has its card already.
      // (grown: the rest of a verse whose first words only made a card. It has been said in full now, so it goes up as any
      //  clear quote does, with no second card; nothing when it is on the screen already.)
      const onIt = here && c.verse >= cur.verse && c.verse <= (cur.verseEnd || cur.verse);
      if (c.again && (!auto || (c.grown ? onIt : here) || this._wentOff(c, T, 15000))) return false;
      // in a reading, late words of a verse just read are not a new quote: a card, but the screen is not pulled back
      const late = auto && c.source === 'quote' && here && c.verse < cur.verse && cur.verse - c.verse <= 2 && T - this.lastFollowAt < 20000;
      if (opts && opts.live && (!auto || late)) return false;       // (from words still being said: on the screen, or nothing yet)
      this.noteCard(c);
      if (late) { auto = false; held = 'the reading is past it already'; }
      const end = here ? (cur.verseEnd || cur.verse) : null, last = this.shows[this.shows.length - 1];
      // a quote of another verse of the chapter on screen, in words that also begin the verse after the one on screen
      // ("So I prophesied as I was commanded" is Ezekiel 37:7, and the start of 37:10): the reader is going on, not back
      const after = here ? { book: cur.book, chapter: cur.chapter, verse: end + 1 } : null;
      if (auto && c.source === 'quote' && here && !c.verseEnd && c.verse < cur.verse && this._opens(after)) {
        const n = this._ref(after, { source: 'read', lang: cur.lang || c.lang || 'ar' });
        this.noteCard(n);
        if (this.opts.card) this.opts.card(n, { partial: !!partial, auto: true });
        this.show(n, 'read-along');
        return;
      }
      if (this.opts.card && !c.grown) this.opts.card(c, { partial: !!partial, auto, held: auto ? null : held });
      if (!auto) return;
      // The words have gone on into the verse after it already: that one goes up with it, and what was skipped stays off.
      // (28 Nov, the Lord's Prayer said together: 6:12 was known at «للمذنبين إلينا» while «ولا تدخلنا في تجربة لكن» was
      //  being said; 6:11-12 went up, and 6:13's opening was gone before the screen could follow it.)
      const nx = c.source === 'quote' && !c.verseEnd ? this.bible.next(c.book, c.chapter, c.verse) : null;
      if (nx && nx.book === c.book && nx.chapter === c.chapter && this._opens(nx)) {
        this.show({ book: c.book, chapter: c.chapter, verse: c.verse, verseEnd: nx.verse, lang: c.lang }, 'read-on');
        return;
      }
      // a quote two or three verses further on in the chapter being read: the reader got there, so what was skipped goes up too
      if (c.source === 'quote' && here && !c.verseEnd && c.verse > end + 1 && c.verse <= end + 3 && last && T - last.t < 60000)
        this.show({ book: c.book, chapter: c.chapter, verse: end + 1, verseEnd: c.verse, lang: c.lang }, 'auto-quote+');
      else this.show(c, 'auto-' + c.source);      // (a long passage goes up a verse at a time: show() sees to that)
    }
    // Is a quote clear enough to go up by itself? m: how it matched; one: no other verse fits as well; en: English. (The
    // rules are spelt out in _card.)
    _clear(m, one, en) {
      // (and some of them in a row that are not all little words: on the 4 Dec evening service replayed, «يا رب يسوع انا
      // مصدق انك انت» put John 11:27 up through Google, «يعني تعلن ايمانك» Revelation 2:13, and Soniox's hearing put
      // Deuteronomy 5:28 up: six to eight words scattered, the ones in a row worth 9 to 13; the 16 verses really quoted
      // that went up had 16 or more). Arabic needs 16 in a row: on 5 Dec at church a prayer, «أنت قادر يا رب على كل شيء.
      // نعظمك يا رب لأنك», put Revelation 11:17 up at 14.6; the quotes that went up rightly that night weighed 16.5 or more.
      const BW = en ? 14 : 16;
      const loose = x => (x.hits >= 6 || (x.hits === 5 && (x.coverage || 0) >= 0.8)) && (x.fresh || 0) >= 5 && (x.blockW == null || x.blockW >= BW);
      // or said in one stretch: five words of the verse in its order, at most a word missed or added between them, not
      // all little words, most of them just now. (29 Nov, the church laptop with Google: «لانها كذا حب الله العالم حتى
      // ابنه الوحيد» and «البادي كانت كلمه كلمه كانت عند الله» only made cards, at five words of a long verse; the
      // sermon's chance likenesses that made cards (2 Chronicles 7:8, Titus 3:14, Mark 14:18) have two or three in a row.)
      const stretch = x => (x.block || 0) >= 5 && (x.blockW || 0) >= BW && (x.fresh || 0) >= 4;
      // … or, Arabic, brought in as a quote just before («بيقول لي أنت فتيلة مدخنة …», «يقول في سفر الأمثال: تضحك على
      // الزمن الآتي», «لما أبوه قال له اذهب افتقد سلامة إخواتك»): four in a row are enough then (5 Dec at church these
      // stayed cards, "not enough of its words were heard clearly").
      const introduced = x => !!x.intro && (x.block || 0) >= 4 && (x.blockW || 0) >= BW && (x.fresh || 0) >= 4;
      // … or a long stretch most of which was said a sentence before («قد رأيت دموعك. | ها أنا ذا أشفيك», 2 Kings 20:5
      // on 5 Dec: nine in a row weighing 40, three of them just now, a card only)
      const long = x => (x.block || 0) >= 7 && (x.blockW || 0) >= 2 * BW && (x.fresh || 0) >= 3;
      // … or a short verse said whole, word for word («بكى يسوع», «صلوا بلا انقطاع»), that no other verse has
      // English, with words heard differently: only in one stretch. Its little words ("what", "to", "he", "not") are in
      // talk and in verses alike, and three translations are looked in: six of them scattered over a sentence put John 12:50
      // up for "Ezekiel speaks what he's told to speak. He's not speaking what he feels like" (the interpreted sermon,
      // replayed when English got its tolerant index). In order they still go up: "Forgot so love the world", six in a row.
      // … and at least three of the stretch's words real words, not "if", "by", "may" ("if by some means God may" put Romans
      // 11:14 up for a paraphrase of 2 Timothy 2:25; "for God so loved the world" has God, loved, world).
      return !!m && (m.fuzzy ? (en ? stretch(m) && (m.blockC == null || m.blockC >= 3) : loose(m) || stretch(m) || introduced(m) || long(m)) && one
        : m.hits >= 4 || (one && (!!m.whole || (m.hits === 3 && (m.weight || 0) >= 2.4) || !!(m.more && m.more.one && (loose(m.more) || stretch(m.more))))));
    }
    // Do the words of the sentence being worked on begin this verse?
    _opens(r) {
      const x = this.inText;
      if (!x || !r || !this.bible.valid(r.book, r.chapter, r.verse)) return false;
      const words = this._toks(x.text, x.en).slice(-30), weight = this._weight(x.en), eq = x.en ? enEq : softEq;
      for (const V of this._wordings(r, x.en)) {
        if (V.length < 4) continue;
        const m = seg(alignPairs(words, V, weight, eq), 0, V.length, V, weight);
        if (m.n >= 3 && m.first <= 1 && m.dense >= 0.6 && m.tight >= 0.6 && m.score >= 8) return true;
      }
      return false;
    }
    // Do the words of the sentence being worked on belong to what is on the screen (or to the verse the screen left a
    // moment ago, when they ended it), as much as to the quoted verse c?
    _fits(c, cur) {
      const x = this.inText;
      if (!x || (c.book === cur.book && c.chapter === cur.chapter && c.verse >= cur.verse && c.verse <= (cur.verseEnd || cur.verse))) return false;
      const e = this.eov;
      if (e && this.now() - e.t < 3000 && cur !== e.prev && this._fits(c, e.prev)) return true;
      const words = this._toks(x.text, x.en).slice(-22), weight = this._weight(x.en), eq = x.en ? enEq : softEq;
      const need = Math.max(3, ((c.match && c.match.hits) || 4) - 2);
      for (let v = cur.verse; v <= (cur.verseEnd || cur.verse); v++) {
        for (const V of this._wordings({ book: cur.book, chapter: cur.chapter, verse: v }, x.en)) {
          if (!V.length) continue;
          const m = seg(alignPairs(words, V, weight, eq), 0, V.length, V, weight);
          if (m.n >= need && m.dense >= 0.6 && m.tight >= 0.6) return true;
        }
      }
      return false;
    }

    // "العدد اللي بعده" / "next verse" / "اللي بعده": go on from the verse on screen (or the last one found)
    _nav(dir, lang, bare) {
      const s = this.settings;
      if (bare && this.now() - this.lastVerseAt > 10 * 60 * 1000) return;   // plain "اللي بعده" only while reading scripture
      // … and only with a verse on the screen. (12 Dec at church, the announcements with the giving picture up: «طبعا السبت
      // الجاي إحنا موجودين. واللي بعده برضه» — and the Saturday after — put John 14:13 up, the verse after one shown
      // eleven minutes before, over the picture.)
      if (bare && this.screenType !== 'show') return;
      const base = this.current || this.lastCard;
      if (!base) return;
      const from = dir === 'next' ? (base.verseEnd || base.verse) : base.verse;
      const t = dir === 'next' ? this.bible.next(base.book, base.chapter, from) : this.bible.prev(base.book, base.chapter, from);
      if (!t) return;
      const c = this._ref(t, { source: dir, lang: lang === 'en' || (this.current && this.current.lang === 'en') ? 'en' : 'ar' });
      const follow = s.navFollow !== false && this.screenType === 'show';
      if (follow && !this.hold) {
        this.noteCard(c);
        if (this.opts.card) this.opts.card(c, { partial: false, auto: true });
        this.show(c, 'spoken-' + dir);
      } else this._card(c, follow || s.navFollow === false ? { noAuto: true, why: 'a spoken "next verse" is not followed (Settings)' } : null, false);
    }

    // In a reading the screen moves on as each verse ends. A reading is:
    //   - a passage was announced or planned ("يوحنا ٣ من ١٤ إلى ٢٠", "هنقرأ من عدد ٣"), and the verse on screen, up for
    //     under 90 s, is inside it and is not its last; or
    //   - the last three things shown are verses of one chapter in order, the newest under 40 s ago (two verses read one
    //     after the other are often all there is: then the next one is waited for, not put up ahead); or
    //   - verses are being read in two languages, one after the other.
    _reading() {
      const T = this.now(), cur = this.current, p = this.passage, k = this.track;
      if (!cur || !k) return false;
      if (p && T - k.t < 90000 && p.book === cur.book && p.chapter === cur.chapter && cur.verse >= p.start && (cur.verseEnd || cur.verse) < p.end) return true;
      if (this.both && T - this.both.t < 120000) return true;
      const s = this.shows.slice(-3);
      // (the operator pressing the arrows twice to get to a verse is not a reading. 12 Dec at church: John 1:1, then → →
      //  to 1:3 in one second, and «كل شيء ها؟ به كان وبغيره لم يكن إيه؟», asked of the people, put 1:4 up as the end of 1:3.)
      const inOrder = (a, b) => a.ref.book === b.ref.book && a.ref.chapter === b.ref.chapter && b.ref.verse > a.ref.verse && b.ref.verse - (a.ref.verseEnd || a.ref.verse) <= 2 &&
        !(b.why === 'arrows' && b.t - a.t < 1500);
      // (nor a verse the screen went on to at its first words, of which little more was then said: a story retold in the
      //  speaker's own words. 12 Dec replayed: John 8:56 quoted, «فقالوا له أنت ما كملتش خمسين سنة» — 8:57 in his words,
      //  half of it — then «قبل أن يكون إبراهيم أنا كائن», 8:58: its end put 8:59 up, back 8 seconds later.)
      const thin = x => x.why === 'read-along' && x.read != null && x.read < 0.6;
      return s.length === 3 && T - s[2].t < 40000 && inOrder(s[0], s[1]) && inOrder(s[1], s[2]) && !thin(s[0]) && !thin(s[1]);
    }
    // Follow the reading. A verse is on the screen, and
    //   - the reader goes on into the next one (its opening words are heard): the next one goes up; or
    //   - in a reading, the last words of the verse on screen are said: the next one goes up, before he starts it.
    // Only the words said since the verse went up count: what was said before it belongs to something else.
    _readAlong(text, final) {
      const s = this.settings, cur = this.current, T = this.now(), k = this.track;
      if (s.readAlong === false || this.hold || this.screenType !== 'show' || !cur || !k) return false;
      const en = isEnglish(text);
      if (!en && !(this.detector.fuzzyIndex && this.detector.fuzzyIndex.ready)) return false;
      const lastV = cur.verseEnd || cur.verse, here = { book: cur.book, chapter: cur.chapter, verse: lastV };
      const nxt = this.bible.next(cur.book, cur.chapter, lastV);
      // The last verse of a chapter (a psalm, a book): following stops there. Readings end at a chapter's end far more
      // often than they run on, and the screen moving into the next chapter by itself looked wrong (18 Nov: James 2:26
      // went on to 3:1, Psalm 1:6 to 2:1). A reader who does go on is found by the words, like any quote, or says so.
      if (!nxt || nxt.book !== cur.book || nxt.chapter !== cur.chapter) return false;
      const weight = this._weight(en), eq = en ? enEq : softEq, min = 10;
      const V1s = this._wordings(nxt, en);
      // the words on the screen, per wording: one verse, or the verses of a short range one after the other
      let V0s = this._wordings({ book: cur.book, chapter: cur.chapter, verse: cur.verse }, en);
      for (let n = cur.verse + 1; n <= lastV; n++) { const more = this._wordings({ book: cur.book, chapter: cur.chapter, verse: n }, en); V0s = V0s.map((v, x) => (v.length && more[x] && more[x].length ? v.concat(more[x]) : [])); }
      const reading = s.readEnd !== false && this._reading();
      const sn = this._since(text, en);

      // Has what is on the screen just been read to its end? Everything said since it went up is lined up with it, in
      // order, so words that two verses share (the end of John 3:15 and of 3:16) fall where the reader is.
      // The next verse can go up a little before the end of this one (Settings -> Detection: about a second by
      // default). In words: about 2.3 a second in Arabic, 3 in English. A short verse is read nearly to its end.
      const lead = Math.max(0, Math.min(3, s.readLead == null ? 1 : +s.readLead || 0)), early = Math.round(lead * (en ? 3 : 2.3));
      const sw = sn.words.slice(-80), shift = sn.words.length - sw.length;
      let end = null;
      for (const V0 of V0s) {
        if (V0.length < 2) continue;
        const pairs = alignPairs(sw, V0, weight, eq), whole = seg(pairs, 0, V0.length, V0, weight);
        // "the end" is the word so many before the last (or any after it, when the words come several at a time)
        for (let cut = V0.length - Math.max(0, Math.min(early, V0.length - 5)); cut <= V0.length && !end; cut++) {
          const lo = Math.max(0, cut - 4), e = seg(pairs, lo, cut, V0, weight);
          // most of the four words before it, said together, and only just now (at most three words ago): the very
          // last of them, or the one before it and then something else (the last word is the one most often
          // misheard, and in a preview it is often a guess at a word cut in half)
          const after = sw.length - 1 - e.w1;
          if (!(e.n >= (cut - lo >= 4 ? 3 : 2) && e.dense >= 0.75 && after <= 3 && (e.last === e.len - 1 || (e.last === e.len - 2 && after >= 1)))) continue;
          // … in a reading of the verse: half of it or more was said since it went up, from its beginning
          if (whole.n < cut * 0.5 || whole.first > 3) continue;
          // … and not sooner than it can be read (four words a second): the speech model can finish a verse it knows
          // before the reader does
          if (T - k.t + Math.max(k.paid, Math.min(8, k.head) * 250) < cut * 250) continue;
          end = { at: shift + e.w1, left: V0.length - 1 - (lo + e.last) };      // left: words of the verse still to be said
        }
        if (end) break;
      }
      if (end) k.ended = T;

      // 1. The opening words of the next verse, said after whatever was said of the verse on screen.
      const eased = k.ended && T - k.ended < 30000;        // (he has finished the verse on screen: its neighbour is likely next)
      let go = null;
      const words = sn.words.slice(-40), cut = sn.words.length - words.length;
      // (a verse that has been up for minutes while he preached: its neighbour's opening words, often a formula like
      //  "This is what the Sovereign Lord says", are then looked for as a quote, anywhere, not taken as reading on)
      if (words.length >= 3 && (T - k.t < 180000 || eased || reading)) {
        for (let x = 0; x < V1s.length; x++) {
          const V1 = V1s[x], V0 = V0s[x] || [];
          if (!V1.length || (V1.length < 4 && !reading)) continue;
          const v = V0.concat(V1), m = seg(alignPairs(words, v, weight, eq), V0.length, v.length, v, weight);
          const ok = (m.n >= Math.min(4, V1.length) && m.dense >= 0.6 && m.tight >= 0.6 && m.first <= 2 && (m.score >= min || m.n >= Math.min(V1.length, 7))) ||
            (m.n === 3 && m.first === 0 && m.dense === 1 && m.tight === 1 && m.score >= min * 1.2) ||
            (eased && m.n >= 3 && m.first <= 1 && m.dense >= 0.75 && m.tight >= 0.75 && m.score >= min * 0.8);
          if (ok && (!go || m.score > go.score)) go = m;
        }
      }
      // … or only its first two, said straight after the last words of the verse on screen, and only just now. (12 Dec at
      // church: «… أخذ خبزًا وشكر وكسر وأعطى تلاميذه قائلًا: خذوا كلوا» went on into 1 Corinthians 11:24, «وشكر فكسر وقال
      // خذوا كلوا», and the screen followed at «خذوا كلوا», three seconds after he was in it. The user: «Sometimes speaker
      // will go to the next verse right away after reading the one brought up. Pay attention to the next words in close
      // detail and show it right away if the next words match, without waiting for the AI to get the full sentence.»)
      // English: three words, its little words being in every verse.
      if (!go && words.length >= 3) {
        const need = en ? 3 : 2;
        for (let x = 0; x < V1s.length && !go; x++) {
          const V1 = V1s[x], V0 = V0s[x] || [];
          if (V1.length < need + 1 || V0.length < 3) continue;
          const v = V0.concat(V1), pairs = alignPairs(words, v, weight, eq);
          const i = pairs.findIndex(p => p[1] === V0.length - 1);                  // the verse's last word, said …
          if (i < 0 || seg(pairs, V0.length - Math.min(4, V0.length), V0.length, v, weight).n < 3) continue;   // … with most of the words before it
          let next = true;
          for (let j = 1; j <= need && next; j++) { const p = pairs[i + j]; next = !!p && p[1] === V0.length - 1 + j && p[0] === pairs[i][0] + j; }
          if (!next || pairs[i + need][0] < words.length - 2) continue;            // the next verse's first words, right after it, just now
          const m = seg(pairs, V0.length, v.length, v, weight);
          if (m.score >= (en ? 6 : 4)) go = m;
        }
      }
      let why = 'read-along', toEnd = null, carry;
      if (go) {
        // … and the same words already began the verse after that one: both go up, so neither is skipped
        const n2 = this.bible.next(nxt.book, nxt.chapter, nxt.verse);
        if (n2 && n2.book === nxt.book && n2.chapter === nxt.chapter) {
          for (const V2 of this._wordings(n2, en)) {
            if (V2.length < 4) continue;
            const m2 = seg(alignPairs(words, V2, weight, eq), 0, V2.length, V2, weight);
            if (m2.n >= 4 && m2.score >= min && m2.dense >= 0.6 && m2.tight >= 0.6 && m2.first <= 1 && m2.w0 > go.w1) { toEnd = n2.verse; break; }
          }
        }
        // this sentence's words from where the next verse began are the first words said of the verse now going up
        carry = { skip: (k.open || 0) + Math.max(0, go.w0 + cut - sn.base), head: go.n };
      } else {
        // 2. In a reading: the verse on screen has just been read to its end.
        // In two languages (read in both, or an interpreter after each sentence) it is over when its last words
        // have been read in both. (An interpreter who gives it in his own words: then the next verse goes up at its
        // first words, like any verse that was not announced.)
        const two = this._both();
        if (end && two) k.read[en ? 'en' : 'ar'] = true;
        if (!reading || !end) return false;
        const p = this.passage;                                     // (the passage that was announced or planned ends here)
        if (p && p.book === cur.book && p.chapter === cur.chapter && lastV >= p.end) return false;
        if (two && !(k.read.en && k.read.ar)) return false;
        // a reader who stops to talk between the verses: the screen went on once and had to come back, so in this
        // chapter it now waits for him to begin each verse
        const q = this.noEov;
        if (q && q.book === cur.book && q.chapter === cur.chapter && T - q.t < 600000) return false;
        if (this.both) this.both.t = T;
        why = 'end-of-verse';
        carry = { skip: (k.open || 0) + Math.max(0, end.at - sn.base + 1), head: 0 };    // (what this sentence says after the ending is the next verse's)
      }
      const c = this._ref(nxt, { source: 'read', lang: cur.lang || 'ar', verseEnd: toEnd });
      if (toEnd) { c.label = refLabel(c); c.labelEn = refLabel(c, { lang: 'en' }); }
      this.noteCard(c);
      if (this.opts.card) this.opts.card(c, { partial: !final, auto: true });
      this._carry = Object.assign(carry, { final, text, en });
      const shown = this.show(c, why);
      this._carry = null;
      if (why === 'end-of-verse' && shown) this.eov = { prev: cur, to: shown, t: T, en, left: (end && end.left) || 0 };
      return true;
    }
    // The screen moved on at the last words of a verse. If what is said next is not that next verse, the reader has
    // stopped (or is reading the same verse again, in the other language): back to the verse he ended on.
    _stopped(text, final) {
      const e = this.eov, cur = this.current, T = this.now();
      if (!e) return;
      if (this.screenType !== 'show' || !cur || refKey(cur) !== refKey(e.to)) { this.eov = null; return; }
      const en = isEnglish(text), weight = this._weight(en), eq = en ? enEq : softEq;
      const sn = this._since(text, en), since = sn.words.slice(-40);
      let best = 0;
      for (const V of this._wordings(cur, en)) {
        if (!V.length) continue;
        const m = seg(alignPairs(since, V, weight, eq), 0, V.length, V, weight);
        if (m.n >= Math.min(3, Math.max(2, V.length - 1)) && m.dense >= 0.6) { this.eov = null; return; }   // he is reading it
        // … or reading it in a wording this PC does not have: many of its words, in order, but spread out (18 Nov:
        // 1 John 4:20 was read to its end from another translation, and the screen went back to 4:19)
        if (m.n >= 6 && m.score >= 15 && m.dense >= 0.35 && m.tight >= 0.35) { this.eov = null; return; }
        best = Math.max(best, m.n);
      }
      // the verse he ended on, begun again
      const prev = { book: e.prev.book, chapter: e.prev.chapter, verse: e.prev.verseEnd || e.prev.verse };
      const recent = sn.words.slice(-30), shift = sn.words.length - recent.length;
      let again = null;
      for (const V of this._wordings(prev, en)) {
        if (V.length < 4) continue;
        const m = seg(alignPairs(recent, V, weight, eq), 0, V.length, V, weight);
        if (m.n >= 4 && m.dense >= 0.6 && m.tight >= 0.6 && m.first <= 2 && m.score >= (en ? 8 : 10)) { again = m; break; }
      }
      if (again && en !== e.en) this.both = { t: T };     // a verse at a time in two languages: from now on a verse is over when both are read
      // … and already read to its end again (a whole sentence of it at once): the screen is where it should be
      if (again && again.last >= again.len - 2) { e.t = T; return; }
      // (The first words of an English sentence can come out as a few Arabic words before the speech model settles:
      //  words still being said count as "not the next verse" only in the language of the reading.)
      // (when the screen moved on early, the last words of the verse before are still being said: they are not "something else")
      const waited = T - e.t - (e.left || 0) * 450, after = Math.max(0, since.length - (e.left || 0));
      if (!(again || (final && waited > 8000) || (waited > 2500 && after >= 5 && best < 2 && (final || en === e.en || (after >= 8 && this._both()))))) return;
      this.eov = null;
      if (this.hold) return;
      if (again) {
        // this sentence's words from where he began it again belong to it
        const i = shift + again.w0 - sn.base;
        this._carry = { final, text, en, skip: i >= 0 ? (this.track.open || 0) + i : 0, head: 0 };
      }
      const shown = this.show(e.prev, 'reading-stopped');
      this._carry = null;
      if (!again) this.noEov = { book: e.prev.book, chapter: e.prev.chapter, t: T };
      if (!again && this.passage && this.passage.open) this.passage = null;      // (a reading "from verse 3" that has stopped)
      if (again && shown && this.both && this.track) this.track.read[e.en ? 'en' : 'ar'] = true;   // (it was read in the first language already)
    }
    // A chapter announced without a verse ("مزمور ٤٦", "سفر إشعياء الأصحاح ١٢") is remembered for a minute …
    _arm(text, final) {
      const s = this.settings;
      if (!s.autoShow || s.readAlong === false) return;
      const t = tokenize(text);
      for (const r of findRefs(t)) {
        if (r.kind === 'reference' && r.book && r.verse == null && (final || r.end < t.length - 1) && this.bible.valid(r.book, r.chapter, null))
          this.armed = { book: r.book, chapter: r.chapter, t: this.now() };
      }
    }
    // … and when the opening words of one of its first three verses are heard, that verse goes up.
    _opening(text) {
      const a = this.armed, fi = this.detector.fuzzyIndex, T = this.now();
      if (!a) return false;
      if (T - a.t > 60000) { this.armed = null; return false; }
      const cur = this.screenType === 'show' ? this.current : null;
      if (cur && cur.book === a.book && cur.chapter === a.chapter) { this.armed = null; return false; }
      if (this.hold || this.screenType === 'video' || this._pictureUp() || this._songUp(T) || (!isEnglish(text) && !(fi && fi.ready))) return false;
      // (in Arabic, or in English with the translations on this PC: "The hand of the Lord was upon me")
      const en = isEnglish(text), words = this._toks(text, en).slice(-30);
      if (words.length < 3) return false;
      const weight = this._weight(en), eq = en ? enEq : softEq;
      for (let v = 1; v <= Math.min(3, this.bible.verseCount(a.book, a.chapter)); v++) {
        const r = { book: a.book, chapter: a.chapter, verse: v };
        const ok = this._wordings(r, en).some(V => {
          if (V.length < 3) return false;
          const m = seg(alignPairs(words, V, weight, eq), 0, V.length, V, weight);
          return m.n >= 3 && m.first <= 1 && m.dense >= 0.6 && m.score >= (en ? 8 : 6);
        });
        if (!ok) continue;
        const c = this._ref(r, { source: 'read', lang: en ? 'en' : 'ar' });
        this.armed = null;
        this.noteCard(c);
        if (this.opts.card) this.opts.card(c, { partial: false, auto: true });
        this.show(c, 'chapter-opening');
        return true;
      }
      return false;
    }
  }

  return {
    normalize, tokenize, parseNumber, findRefs, parseQuery, detectNav, detectNavDetail, refLabel, toArabicDigits, qtokens, spoken, levMax,
    stripTashkeel, enTokens, isEnglish, Bible, QuoteIndex, FuzzyQuoteIndex, verseSimilarity, alignWords, soft, Detector, Director, Phrases,
    DEFAULT_PHRASES, LORDS_PRAYER_BEFORE, isLongRef, langRuns, VideoMatcher, SongIndex, SongLines, SongClock, hymnAsked, splitTitle, BOOKS, version: '3.4.29',
  };
});
