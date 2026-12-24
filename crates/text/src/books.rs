//! Books: names, aliases, the numbered books, and the keyword sets of the reference rules.

use crate::normalize::normalize;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// [number, English name, Arabic display name, Arabic aliases, English aliases]
#[derive(Debug, Clone, Copy, Serialize)]
pub struct BookDef {
    pub num: u8,
    pub en: &'static str,
    pub ar: &'static str,
    #[serde(skip)]
    pub ar_aliases: &'static [&'static str],
    #[serde(skip)]
    pub en_aliases: &'static [&'static str],
}
const fn d(num: u8, en: &'static str, ar: &'static str, ar_aliases: &'static [&'static str], en_aliases: &'static [&'static str]) -> BookDef {
    BookDef { num, en, ar, ar_aliases, en_aliases }
}
/// `BOOK_DEFS` (and `BOOKS`: `{num, en, ar}` of each, serialized as such)
pub static BOOK_DEFS: [BookDef; 66] = [
    d(1, "Genesis", "التكوين", &["التكوين", "تكوين"], &["genesis", "gen"]),
    d(2, "Exodus", "الخروج", &["الخروج", "خروج"], &["exodus", "exod", "exo"]),
    d(3, "Leviticus", "اللاويين", &["اللاويين", "لاويين", "اللاويون"], &["leviticus", "lev"]),
    d(4, "Numbers", "العدد", &["سفر العدد"], &["numbers", "num"]),
    d(5, "Deuteronomy", "التثنية", &["التثنية", "تثنية"], &["deuteronomy", "deut", "dt"]),
    d(6, "Joshua", "يشوع", &["يشوع"], &["joshua", "josh"]),
    d(7, "Judges", "القضاة", &["القضاة", "قضاة"], &["judges", "judg"]),
    d(8, "Ruth", "راعوث", &["راعوث"], &["ruth"]),
    d(9, "1 Samuel", "صموئيل الأول", &[], &["1 samuel", "1 sam"]),
    d(10, "2 Samuel", "صموئيل الثاني", &[], &["2 samuel", "2 sam"]),
    d(11, "1 Kings", "الملوك الأول", &[], &["1 kings", "1 kgs"]),
    d(12, "2 Kings", "الملوك الثاني", &[], &["2 kings", "2 kgs"]),
    d(13, "1 Chronicles", "أخبار الأيام الأول", &[], &["1 chronicles", "1 chron", "1 chr"]),
    d(14, "2 Chronicles", "أخبار الأيام الثاني", &[], &["2 chronicles", "2 chron", "2 chr"]),
    d(15, "Ezra", "عزرا", &["عزرا"], &["ezra"]),
    d(16, "Nehemiah", "نحميا", &["نحميا"], &["nehemiah", "neh"]),
    d(17, "Esther", "أستير", &["أستير"], &["esther", "esth"]),
    d(18, "Job", "أيوب", &["أيوب"], &["job"]),
    d(19, "Psalms", "المزامير", &["المزامير", "مزامير", "مزمور", "المزمور"], &["psalms", "psalm", "psa", "ps"]),
    d(20, "Proverbs", "الأمثال", &["الأمثال", "أمثال"], &["proverbs", "prov"]),
    d(21, "Ecclesiastes", "الجامعة", &["الجامعة", "جامعة"], &["ecclesiastes", "eccl", "ecc"]),
    d(22, "Song of Solomon", "نشيد الأنشاد", &["نشيد الأنشاد"], &["song of solomon", "song of songs", "songs"]),
    d(23, "Isaiah", "إشعياء", &["إشعياء", "إشعيا"], &["isaiah", "isa"]),
    d(24, "Jeremiah", "إرميا", &["إرميا", "إرمياء"], &["jeremiah", "jer"]),
    d(25, "Lamentations", "مراثي إرميا", &["مراثي إرميا", "مراثي", "المراثي"], &["lamentations", "lam"]),
    d(26, "Ezekiel", "حزقيال", &["حزقيال"], &["ezekiel", "ezek"]),
    d(27, "Daniel", "دانيال", &["دانيال"], &["daniel", "dan"]),
    d(28, "Hosea", "هوشع", &["هوشع"], &["hosea", "hos"]),
    d(29, "Joel", "يوئيل", &["يوئيل"], &["joel"]),
    d(30, "Amos", "عاموس", &["عاموس"], &["amos"]),
    d(31, "Obadiah", "عوبديا", &["عوبديا"], &["obadiah", "obad"]),
    d(32, "Jonah", "يونان", &["يونان"], &["jonah"]),
    d(33, "Micah", "ميخا", &["ميخا"], &["micah", "mic"]),
    d(34, "Nahum", "ناحوم", &["ناحوم"], &["nahum", "nah"]),
    d(35, "Habakkuk", "حبقوق", &["حبقوق"], &["habakkuk", "hab"]),
    d(36, "Zephaniah", "صفنيا", &["صفنيا"], &["zephaniah", "zeph"]),
    d(37, "Haggai", "حجي", &["حجي"], &["haggai", "hag"]),
    d(38, "Zechariah", "زكريا", &["زكريا"], &["zechariah", "zech"]),
    d(39, "Malachi", "ملاخي", &["ملاخي"], &["malachi", "mal"]),
    d(40, "Matthew", "متى", &["متى"], &["matthew", "matt", "mt"]),
    d(41, "Mark", "مرقس", &["مرقس", "مرقص"], &["mark", "mk"]),
    d(42, "Luke", "لوقا", &["لوقا"], &["luke", "lk"]),
    d(43, "John", "يوحنا", &[], &["john", "jn", "jean"]), // ("Jean 3:15": Soniox's spelling of "John")
    d(44, "Acts", "أعمال الرسل", &["أعمال الرسل", "سفر الأعمال", "الأعمال", "أعمال"], &["acts"]),
    d(45, "Romans", "رومية", &["رومية", "رومة"], &["romans", "rom"]),
    d(46, "1 Corinthians", "كورنثوس الأولى", &[], &["1 corinthians", "1 cor"]),
    d(47, "2 Corinthians", "كورنثوس الثانية", &[], &["2 corinthians", "2 cor"]),
    d(48, "Galatians", "غلاطية", &["غلاطية"], &["galatians", "gal"]),
    d(49, "Ephesians", "أفسس", &["أفسس"], &["ephesians", "eph"]),
    // («فليب ٤»: as it is often heard)
    d(50, "Philippians", "فيلبي", &["فيلبي", "فيليبي", "فلبي", "فليبي", "فليب", "فيليب"], &["philippians", "phil"]),
    d(51, "Colossians", "كولوسي", &["كولوسي"], &["colossians", "col"]),
    d(52, "1 Thessalonians", "تسالونيكي الأولى", &[], &["1 thessalonians", "1 thess"]),
    d(53, "2 Thessalonians", "تسالونيكي الثانية", &[], &["2 thessalonians", "2 thess"]),
    d(54, "1 Timothy", "تيموثاوس الأولى", &[], &["1 timothy", "1 tim"]),
    d(55, "2 Timothy", "تيموثاوس الثانية", &[], &["2 timothy", "2 tim"]),
    d(56, "Titus", "تيطس", &["تيطس"], &["titus"]),
    d(57, "Philemon", "فليمون", &["فليمون"], &["philemon", "phlm"]),
    d(58, "Hebrews", "العبرانيين", &["العبرانيين", "عبرانيين"], &["hebrews", "heb"]),
    d(59, "James", "يعقوب", &["يعقوب"], &["james", "jas"]),
    d(60, "1 Peter", "بطرس الأولى", &[], &["1 peter", "1 pet"]),
    d(61, "2 Peter", "بطرس الثانية", &[], &["2 peter", "2 pet"]),
    d(62, "1 John", "يوحنا الأولى", &[], &["1 john", "1 jn"]),
    d(63, "2 John", "يوحنا الثانية", &[], &["2 john", "2 jn"]),
    d(64, "3 John", "يوحنا الثالثة", &[], &["3 john", "3 jn"]),
    d(65, "Jude", "يهوذا", &["يهوذا"], &["jude"]),
    d(66, "Revelation", "الرؤيا", &["الرؤيا", "رؤيا", "سفر الرؤيا", "رؤيا يوحنا", "الرؤية", "سفر الرؤية"], &["revelation", "revelations", "rev"]),
];

/// Books that share a base name and need "first/second/third" to tell apart.
#[derive(Debug)]
pub struct Numbered {
    pub base: &'static [&'static str],
    /// the books for first, second, third (0: none)
    pub map: [u8; 3],
    /// the book when no number is said (0: none)
    pub fallback: u8,
}
impl Numbered {
    /// `g.map[n]`
    pub fn get(&self, n: i64) -> Option<u8> {
        if (1..=3).contains(&n) { Some(self.map[(n - 1) as usize]).filter(|&b| b != 0) } else { None }
    }
    /// `Object.values(g.map).concat(g.fallback ? [g.fallback] : [])`
    pub fn books(&self) -> Vec<u8> {
        self.map.iter().copied().filter(|&b| b != 0).chain((self.fallback != 0).then_some(self.fallback)).collect()
    }
}
pub static NUMBERED: [Numbered; 8] = [
    Numbered { base: &["صموئيل"], map: [9, 10, 0], fallback: 0 },
    Numbered { base: &["الملوك", "ملوك"], map: [11, 12, 0], fallback: 0 },
    Numbered { base: &["أخبار الأيام", "أخبار أيام"], map: [13, 14, 0], fallback: 0 },
    Numbered { base: &["كورنثوس", "كورنتوس", "كورونثوس"], map: [46, 47, 0], fallback: 0 },
    Numbered { base: &["تسالونيكي"], map: [52, 53, 0], fallback: 0 },
    Numbered { base: &["تيموثاوس", "تيموثاوث", "تيموثيئوس"], map: [54, 55, 0], fallback: 0 },
    Numbered { base: &["بطرس"], map: [60, 61, 0], fallback: 0 },
    Numbered { base: &["يوحنا"], map: [62, 63, 64], fallback: 43 },
];

pub const SINGLE_CHAPTER: &[u8] = &[31, 57, 63, 64, 65];

/// `ORDINAL_WORDS`
pub fn ordinal_word(w: &str) -> Option<i64> {
    Some(match w {
        "اول" | "الاول" | "اولي" | "الاولي" => 1,
        "ثاني" | "الثاني" | "ثانيه" | "الثانيه" | "تاني" | "التاني" | "تانيه" | "التانيه" => 2,
        "ثالث" | "الثالث" | "ثالثه" | "الثالثه" | "تالت" | "التالت" | "تالته" | "التالته" => 3,
        _ => return None,
    })
}

pub const CH_KW: &[&str] = &["اصحاح", "الاصحاح", "اصحاحات", "الاصحاحات", "صحاح", "الصحاح", "فصل", "الفصل", "chapter", "chapters", "ch"];
pub const V_KW: &[&str] = &["عدد", "العدد", "اعداد", "الاعداد", "ايه", "الايه", "ايات", "الايات", "العددين", "عددين", "الايتين", "verse", "verses", "v", "vv"];
/// Words that come just before a book name ("سفر إرميا", "رسالة رومية", "إنجيل يوحنا"): with one of them, a
/// slightly misheard book name still counts.
pub const BOOK_CUES: &[&str] = &["سفر", "رساله", "انجيل", "مزمور", "المزمور", "نبوه", "نبوات", "رسالته", "بسفر", "برساله", "وسفر", "ورساله"];
pub const RANGE_KW: &[&str] = &["الي", "لحد", "حتي", "لغايه", "ل", "لعند", "to", "through", "thru"];
pub const FILLER: &[&str] = &["من", "في", "رقم", "و", "ف", "ب", "علي", "عند", "ال", "and", "of"];
/// "لآخر الأصحاح" / "لحد نهاية الأصحاح": range to the last verse of the chapter
pub const END_WORDS: &[&str] = &["اخر", "الاخر", "نهايه", "النهايه", "end"];
pub const END: i64 = -1;
pub const BEFORE_FILLER: &[&str] = &["رساله", "الرساله", "بولس", "الرسول", "الي", "اهل", "سفر", "ل", "في", "من", "و", "انجيل", "رسالته",
    "of", "the", "in", "book", "gospel"];
/// "we'll read Genesis": a book named for reading. Its chapter and verse may come a few words later, after words
/// like «هشوف» («هنقرأ صموئيل الأول، هشوف. من أصحاح 1، عدد 15»), and then they are that book's, not the screen's.
/// (A book name with no such word before it is often a person, «يعقوب قال لأبوه، عدد 19», so it does not count.)
pub const READ_CUES: &[&str] = &["هنقرا", "نقرا", "بنقرا", "هقرا", "اقرا", "اقروا", "هنفتح", "نفتح", "افتح", "افتحوا", "فاتحين",
    "read", "reading", "turn", "open"];
/// English book names that are also everyday words ("my job 2 years ago") need chapter AND verse
pub const EN_RISKY: &[u8] = &[18, 41, 44, 4]; // Job, Mark, Acts, Numbers
pub const NOT_BOOK: &[&str] = &["من", "في", "علي", "الي", "عن", "مع", "ده", "دي", "هو", "هي", "انا", "احنا", "انت", "كان", "يا", "اللي", "الله", "الرب", "يسوع", "المسيح"];

pub fn has(set: &[&str], w: &str) -> bool {
    set.contains(&w)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Book(u8),
    /// an index into NUMBERED
    Numbered(usize),
}
#[derive(Debug)]
pub struct Alias {
    pub toks: Vec<String>,
    pub target: Target,
}
/// Alias index: first token -> aliases (longest first), and the set of first tokens.
pub struct AliasIndex {
    pub by_first: HashMap<String, Vec<Alias>>,
    pub first_words: HashSet<String>,
}
pub static ALIASES: LazyLock<AliasIndex> = LazyLock::new(|| {
    let mut by_first: HashMap<String, Vec<Alias>> = HashMap::new();
    let mut add = |s: &str, target: Target| {
        let toks: Vec<String> = normalize(s).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        if let Some(first) = toks.first() {
            by_first.entry(first.clone()).or_default().push(Alias { toks, target });
        }
    };
    for b in &BOOK_DEFS {
        for a in b.ar_aliases.iter().chain(b.en_aliases) {
            add(a, Target::Book(b.num));
        }
    }
    for (gi, g) in NUMBERED.iter().enumerate() {
        for b in g.base {
            add(b, Target::Numbered(gi));
        }
    }
    for list in by_first.values_mut() {
        list.sort_by(|a, b| b.toks.len().cmp(&a.toks.len())); // (stable, as JS sort)
    }
    let first_words = by_first.keys().cloned().collect();
    AliasIndex { by_first, first_words }
});
pub fn is_book_first_word(w: &str) -> bool {
    ALIASES.first_words.contains(w)
}
