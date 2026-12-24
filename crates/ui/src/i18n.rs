//! The app's own words in Arabic (public/i18n.js, 6 Dec 2026): the pages are written in English; with Arabic chosen
//! every whole UI string is swapped for its Arabic. Only whole strings are in the table, so verses, songs and what was
//! heard are left as they are. The table and the rules are the old file's, dumped by tests/js/dump_i18n.js.
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ar,
}

static ARABIC: AtomicBool = AtomicBool::new(false);

/// The language the app speaks now.
pub fn lang() -> Lang {
    if ARABIC.load(Ordering::Relaxed) { Lang::Ar } else { Lang::En }
}
pub fn set_lang(l: Lang) {
    ARABIC.store(l == Lang::Ar, Ordering::Relaxed);
}
/// The setting's value ("ar" Arabic, anything else English).
pub fn lang_of(setting: &str) -> Lang {
    if setting == "ar" { Lang::Ar } else { Lang::En }
}
/// Lines run right to left (the layout itself stays as it is, as with the old pages).
pub fn is_rtl() -> bool {
    lang() == Lang::Ar
}

/// English <TAB> Arabic, in the old file's order (a later line for the same English wins, as with its Map).
pub const PAIRS_TSV: &str = include_str!("i18n_pairs.tsv");
/// The strings with a number or a name in them: [pattern, replacement or null where the old file ran code].
pub const RULES_JSON: &str = include_str!("i18n_rx.json");
/// Added in the rewrite (21 Dec 2026), after the old file's: new lines for those that spoke of Google listening, Chrome or
/// the speech model's download, and the console's lines the old file had no Arabic for. English <TAB> Arabic.
pub const ADDED_TSV: &str = include_str!("i18n_added.tsv");
/// … and their strings with a number or a name in them: [pattern, replacement].
pub const ADDED_RULES_JSON: &str = include_str!("i18n_added_rx.json");

struct Table {
    ar: HashMap<String, String>,
    rules: Vec<(Regex, Option<String>)>,
}

/// A JS regex (no flags, `\d` ASCII) as the regex crate reads it.
fn js_regex(src: &str) -> String {
    let (mut out, mut class, mut chars) = (String::new(), false, src.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('d') => out.push_str(if class { "0-9" } else { "[0-9]" }),
                Some(x) => {
                    out.push('\\');
                    out.push(x);
                }
                None => out.push('\\'),
            },
            '[' if !class => {
                class = true;
                out.push(c);
            }
            ']' if class => {
                class = false;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// A JS replacement ("$1") as the regex crate writes it ("${1}").
fn js_replacement(r: &str) -> String {
    let mut out = String::new();
    let mut it = r.chars().peekable();
    while let Some(c) = it.next() {
        if c == '$' && it.peek().is_some_and(|d| d.is_ascii_digit()) {
            let mut n = String::new();
            while let Some(d) = it.peek().copied().filter(|d| d.is_ascii_digit()) {
                n.push(d);
                it.next();
            }
            out.push_str(&format!("${{{n}}}"));
        } else if c == '$' {
            out.push_str("$$");
        } else {
            out.push(c);
        }
    }
    out
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut ar = HashMap::new();
        for line in PAIRS_TSV.split('\n').chain(ADDED_TSV.split('\n')) {
            if let Some(i) = line.find('\t').filter(|&i| i > 0) {
                ar.insert(line[..i].trim().to_string(), line[i + 1..].trim().to_string());
            }
        }
        let raw: Vec<(String, Option<String>)> = serde_json::from_str(RULES_JSON).unwrap_or_default();
        // (the added rules come after the old file's: `coded` counts on the old ones' places)
        let added: Vec<(String, String)> = serde_json::from_str(ADDED_RULES_JSON).unwrap_or_default();
        let rules = raw
            .into_iter()
            .chain(added.into_iter().map(|(src, rep)| (src, Some(rep))))
            .filter_map(|(src, rep)| Regex::new(&js_regex(&src)).ok().map(|r| (r, rep.map(|x| js_replacement(&x)))))
            .collect();
        Table { ar, rules }
    })
}

/// How many pairs and rules the table has (checked against the old file).
pub fn counts() -> (usize, usize) {
    (table().ar.len(), table().rules.len())
}
/// The Arabic of one whole English string in the table (no rules), if it is there.
pub fn pair(en: &str) -> Option<&'static str> {
    table().ar.get(en).map(String::as_str)
}

fn mdl(a: &str) -> String {
    if a == "Sameh's AI Speech Model" { "نموذج سامح للكلام بالذكاء الاصطناعي".into() } else { format!("نموذج {a}") }
}

/// The rules the old file ran code for, by their place in the list.
fn coded(i: usize, c: &regex::Captures, l: Lang) -> Option<String> {
    let g = |n: usize| c.get(n).map_or("", |m| m.as_str());
    let tt = |s: &str| t_in(l, s);
    let mac = |w: &str| w == "Mac";
    Some(match i {
        3 => tt(g(1)) + " (لم تُشغَّل تلقائيًا: صورة معروضة على الشاشة)",
        6 => "الكلام: ".to_string() + &tt(g(1)),
        25 => {
            let (h, song, rest) = (g(1), g(2), g(3));
            format!("سُمعت: «{h}». ليست في قوائمك.")
                + &(if song.is_empty() { String::new() } else { format!(" إنها ترنيمة «{song}».") })
                + &(if rest.is_empty() { String::new() } else { format!(" {}", tt(rest)) })
        }
        36 => {
            tt(g(1))
                + if c.get(2).is_some() { "، وظهرت على الشاشة" } else { "" }
                + if c.get(3).is_some() { "، غير مؤكد" } else { "" }
        }
        37 => format!("{}: «{}»", tt(g(1)), g(2)),
        40 => (if mac(g(1)) { "جهاز Mac هذا: " } else { "هذا الكمبيوتر: " }).to_string() + &tt(g(2)) + " ← " + &tt(g(3)),
        41 => "لا يناسبه نموذج سامح للكلام بالذكاء الاصطناعي: ".to_string() + &tt(g(1)),
        44 => mdl(g(1)) + " مجاني، ولا يحتاج إلى الإنترنت أثناء الاستماع. وإلى أن يكتمل تنزيله، يتولى Google الاستماع.",
        45 => format!("سيتولى {} الاستماع بعد إيقاف الاستماع الحالي.", mdl(g(1))),
        46 => format!("من الآن، يتولى {} الاستماع.", mdl(g(1))),
        47 => tt(g(1)) + " ويواصل Google الاستماع.",
        50 => format!(
            "(استغرقت ٣ ثوانٍ من الصوت {} ثانية)، لذا يستمع «تلقائي» عبر Google. واختيار «{}» يستخدمه رغم ذلك.",
            g(1),
            if mac(g(2)) { "على جهاز Mac هذا" } else { "على هذا الكمبيوتر" }
        ),
        51 => format!(
            "تبيّن أن {} بطيء على نموذج الكلام (استغرقت ٣ ثوانٍ من الصوت {} ثانية)، لذا يتولى Google الاستماع. الإعدادات ← التعرّف على الكلام ← «على هذا الكمبيوتر» يستخدمه رغم ذلك.",
            if mac(g(1)) { "جهاز Mac هذا" } else { "هذا الكمبيوتر" },
            g(2)
        ),
        58 => format!("صدرت النسخة {} ({}). نزّلها من GitHub.", g(1), tt(g(2))),
        60 => format!("صدرت النسخة {} ({}).", g(1), tt(g(2))),
        62 => format!("جارٍ تنزيل النسخة {}…{}", g(1), if g(2).is_empty() { String::new() } else { format!(" {}%", g(2)) }),
        70 => format!("يستمع إلى: {}، {}. انقر للتغيير.", tt(g(1)), tt(g(2))),
        71 => format!("توقف الصوت الوارد ({}). جارٍ إعادة الاتصال…", tt(g(1))),
        72 => "لم تُترجم: ".to_string() + &tt(g(1)),
        73 => "الترجمة متوقفة مؤقتًا: ".to_string() + &tt(g(1)),
        74 => {
            "طلبت خدمة Google Translate الانتظار (طلبات كثيرة).".to_string()
                + &(if g(1).is_empty() { String::new() } else { format!(" {}", tt(g(1))) })
        }
        81 => {
            format!("الشريحة {} من {}. استخدم ← → للتنقل بين الشرائح", g(1), g(2))
                + if g(3) == "." { "." } else { "، وتُتابَع الشريحة التي تُرنَّم تلقائيًا عند سماعها." }
        }
        84 => "التالي في الترتيب (N): ".to_string() + g(1),
        89 => plural_times(g(1)),
        95 => {
            if g(1) == "2" { "شاشتان، بالتوسيع".into() } else { format!("{} شاشات، بالتوسيع", g(1)) }
        }
        _ => return None,
    })
}

/// «مرتين» for 2, «n مرات» up to 10, «n مرة» above (the old rule for "n times").
pub fn plural_times(n: &str) -> String {
    if n == "2" {
        return "مرتين".into();
    }
    match n.parse::<f64>() {
        Ok(x) if x <= 10.0 => format!("{n} مرات"),
        _ => format!("{n} مرة"),
    }
}

fn core(k: &str, l: Lang) -> Option<String> {
    let tb = table();
    if let Some(v) = tb.ar.get(k) {
        return Some(v.clone());
    }
    for (i, (re, rep)) in tb.rules.iter().enumerate() {
        if let Some(c) = re.captures(k) {
            return match rep {
                Some(r) => Some(re.replace(k, r.as_str()).into_owned()),
                None => coded(i, &c, l),
            };
        }
    }
    None
}

/// The Arabic for one English string in the language `l` (the same string when there is none, or in English); the
/// spaces around it are kept.
pub fn t_in(l: Lang, s: &str) -> String {
    if l != Lang::Ar || s.is_empty() || !s.chars().any(|c| c.is_ascii_alphabetic()) {
        return here(s);
    }
    let k = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut v = core(&k, l);
    if v.is_none() && k.contains(" · ") {
        // "Speech: Arabic + English · Soniox · listening"
        let parts: Vec<&str> = k.split(" · ").collect();
        let tr: Vec<String> = parts.iter().map(|p| core(p, l).unwrap_or_else(|| p.to_string())).collect();
        if tr.iter().zip(&parts).any(|(a, b)| a != b) {
            v = Some(tr.join(" · "));
        }
    }
    let Some(v) = v else { return here(s) };
    let lead = &s[..s.len() - s.trim_start().len()];
    let trail = &s[s.trim_end().len()..];
    here(&format!("{lead}{v}{trail}"))
}

/// The English as this computer has it.
fn here(s: &str) -> String {
    if cfg!(target_os = "macos") { on_a_mac(s) } else { s.to_string() }
}
/// On a Mac "this PC" is "this Mac", and Ctrl is ⌘ (the Arabic says "this computer").
pub fn on_a_mac(s: &str) -> String {
    if !s.contains("PC") && !s.contains("Ctrl") {
        return s.to_string();
    }
    s.replace("this PC", "this Mac").replace("This PC", "This Mac").replace("Ctrl+", "⌘")
}

/// The Arabic for one English string in the app's language now.
pub fn t(s: &str) -> String {
    t_in(lang(), s)
}

/// 0-9 as Arabic-Indic digits (the display's verse numbers: toAr).
pub fn arabic_digits(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_digit() { char::from_u32(0x660 + (c as u32 - 48)).unwrap_or(c) } else { c }).collect()
}
