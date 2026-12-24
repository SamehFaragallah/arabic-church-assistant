//! Language runs in one sentence (`langRuns`) and the English words too common to tell where a reader is
//! (`EN_COMMON`).

use crate::util::{en_stem, is_js_space};
use std::collections::HashSet;
use std::sync::LazyLock;

/// English words too common to tell where a reader is (stemmed)
pub static EN_COMMON: LazyLock<HashSet<String>> = LazyLock::new(|| {
    ("the of and to in a an that is was he she it his her for with as be on not but they them their him i you your we \
      our shall will are were by at from this which who whom have has had my me all so no nor or if then there what when do did does into upon out up")
        .split(' ')
        .map(en_stem)
        .collect()
});
pub fn en_common() -> &'static HashSet<String> {
    &EN_COMMON
}

/// A sentence can hold two languages one after the other: an English pastor and, straight after him, his interpreter
/// (the speech engine does not always cut between the two, and then writes "English sentence. جملة عربية"). Each run of
/// one language is a sentence of its own. A few words of the other language inside a sentence («الـ grace بتاعة ربنا»,
/// "John 3:16" in an Arabic one) are not a run: an English run needs four words, an Arabic one three.
pub fn lang_runs(text: &str) -> Vec<String> {
    struct Run<'a> {
        en: Option<bool>,
        words: Vec<&'a str>,
        /// how many words are in the run's own script
        n: usize,
    }
    let mut runs: Vec<Run> = Vec::new();
    for w in text.split(is_js_space).filter(|w| !w.is_empty()) {
        let ar = w.chars().any(|c| ('\u{600}'..='\u{6FF}').contains(&c));
        let la = w.chars().any(|c| c.is_ascii_alphabetic());
        let en = if ar { Some(false) } else if la { Some(true) } else { None }; // None: a number or a mark, which goes with what is around it
        match runs.last_mut() {
            Some(last) if en.is_none() || last.en.is_none() || last.en == en => {
                last.words.push(w);
                if en.is_some() {
                    last.n += 1;
                    last.en = en;
                }
            }
            _ => runs.push(Run { en, words: vec![w], n: usize::from(en.is_some()) }),
        }
    }
    let big = |r: &Run| r.n >= if r.en == Some(true) { 4 } else { 3 };
    let mut again = true;
    while again && runs.len() > 1 {
        again = false;
        if let Some(i) = runs.iter().position(|r| !big(r)) {
            // a short run goes into the one before it (the first: into the next)
            let j = if i > 0 { i - 1 } else { 1 };
            let (a, b) = (i.min(j), i.max(j));
            let (en, n) = (runs[j].en, runs[j].n);
            let wb = runs.remove(b).words;
            runs[a].words.extend(wb);
            runs[a].en = en;
            runs[a].n = n;
            again = true;
        }
        let mut k = runs.len() - 1;
        while k > 0 {
            // neighbours in one language are one run
            if runs[k].en == runs[k - 1].en {
                let r = runs.remove(k);
                runs[k - 1].words.extend(r.words);
                runs[k - 1].n += r.n;
                runs[k - 1].en = r.en;
                again = true;
            }
            k -= 1;
        }
    }
    runs.into_iter().map(|r| r.words.join(" ")).collect()
}
