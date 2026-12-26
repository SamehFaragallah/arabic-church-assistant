//! XML as the parts of a presentation have it, read into one flat list of elements that owns its text (so it can be kept:
//! a master is read once for all its slides). Names are asked for without what stands before the colon, which a file may
//! choose as it likes; nothing here fails on a broken file, it only ends sooner.
use std::borrow::Cow;

pub struct Xml {
    /// the file's own text, and after it what had to be written another way (&amp; as &)
    text: String,
    nodes: Vec<Node>,
    attrs: Vec<(Span, Span)>,
}
type Span = (u32, u32);
struct Node {
    /// (empty: a piece of text)
    name: Span,
    /// a piece of text: where; an element: its attributes in `attrs`
    has: Span,
    child: u32,
    next: u32,
}
const NONE: u32 = u32::MAX;

/// An element.
#[derive(Clone, Copy)]
pub struct El<'a> {
    x: &'a Xml,
    i: u32,
}

/// `&amp;` and its like; none when there is nothing to write another way.
fn unescape(s: &str) -> Option<String> {
    let mut at = s.find('&')?;
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    loop {
        out.push_str(&s[from..at]);
        let end = s[at..].char_indices().take(12).find(|c| c.1 == ';').map(|c| at + c.0);
        let c = end.and_then(|e| match &s[at + 1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => {
                let n = n.strip_prefix('#')?;
                let v = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16),
                    None => n.parse(),
                };
                char::from_u32(v.ok()?)
            }
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                from = e + 1;
            }
            _ => {
                out.push('&');
                from = at + 1;
            }
        }
        match s[from..].find('&') {
            Some(n) => at = from + n,
            None => break,
        }
    }
    out.push_str(&s[from..]);
    Some(out)
}

impl Xml {
    pub fn read(text: String) -> Option<Xml> {
        if text.len() >= (u32::MAX / 4) as usize {
            return None;
        }
        let b = text.as_bytes();
        let mut nodes: Vec<Node> = Vec::with_capacity(text.len() / 60 + 4);
        let mut attrs: Vec<(Span, Span)> = Vec::with_capacity(text.len() / 40 + 4);
        // (what is written another way goes after the file's own text)
        let mut more = String::new();
        // the open elements, each with its last child
        let mut open: Vec<(u32, u32)> = Vec::new();
        let start = |more: &String| (text.len() + more.len()) as u32;
        let add = |nodes: &mut Vec<Node>, open: &mut Vec<(u32, u32)>, n: Node| -> u32 {
            let i = nodes.len() as u32;
            if let Some((p, last)) = open.last_mut() {
                match *last {
                    NONE => nodes[*p as usize].child = i,
                    l => nodes[l as usize].next = i,
                }
                *last = i;
            }
            nodes.push(n);
            i
        };
        let find = |from: usize, c: u8| b.get(from..).and_then(|s| s.iter().position(|&x| x == c)).map(|p| p + from);
        let mut i = 0;
        while i < b.len() {
            if b[i] != b'<' {
                let e = find(i, b'<').unwrap_or(b.len());
                // (the spaces between elements are nobody's words: only kept where an element has nothing else, `text` sees to that)
                if !open.is_empty() {
                    let has = match unescape(&text[i..e]) {
                        Some(t) => {
                            let s = start(&more);
                            more.push_str(&t);
                            (s, s + t.len() as u32)
                        }
                        None => (i as u32, e as u32),
                    };
                    add(&mut nodes, &mut open, Node { name: (0, 0), has, child: NONE, next: NONE });
                }
                i = e;
                continue;
            }
            match b.get(i + 1) {
                Some(b'/') => {
                    open.pop();
                    i = find(i, b'>').map_or(b.len(), |e| e + 1);
                }
                Some(b'?') => i = text[i..].find("?>").map_or(b.len(), |e| i + e + 2),
                Some(b'!') if text[i..].starts_with("<!--") => i = text[i..].find("-->").map_or(b.len(), |e| i + e + 3),
                Some(b'!') if text[i..].starts_with("<![CDATA[") => {
                    let e = text[i..].find("]]>").map_or(b.len(), |e| i + e);
                    if !open.is_empty() {
                        add(&mut nodes, &mut open, Node { name: (0, 0), has: ((i + 9).min(e) as u32, e as u32), child: NONE, next: NONE });
                    }
                    i = (e + 3).min(b.len());
                }
                Some(b'!') => i = find(i, b'>').map_or(b.len(), |e| e + 1),
                Some(_) => {
                    let ends = |c: u8| matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>' | b'=');
                    let mut j = i + 1;
                    while j < b.len() && !ends(b[j]) {
                        j += 1;
                    }
                    let name = (i as u32 + 1, j as u32);
                    let first = attrs.len() as u32;
                    let mut closed = false;
                    loop {
                        while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n') {
                            j += 1;
                        }
                        match b.get(j) {
                            None => break,
                            Some(b'>') => {
                                j += 1;
                                break;
                            }
                            Some(b'/') => {
                                closed = true;
                                j += 1;
                            }
                            Some(_) => {
                                let n = j;
                                while j < b.len() && !ends(b[j]) {
                                    j += 1;
                                }
                                let name = (n as u32, j as u32);
                                while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'=') {
                                    j += 1;
                                }
                                let Some(&q) = b.get(j).filter(|&&q| q == b'"' || q == b'\'') else {
                                    // (no value: not XML)
                                    if j == n {
                                        j += 1;
                                    }
                                    continue;
                                };
                                let e = find(j + 1, q).unwrap_or(b.len());
                                let v = match unescape(&text[(j + 1).min(e)..e]) {
                                    Some(t) => {
                                        let s = start(&more);
                                        more.push_str(&t);
                                        (s, s + t.len() as u32)
                                    }
                                    None => ((j + 1).min(e) as u32, e as u32),
                                };
                                attrs.push((name, v));
                                j = (e + 1).min(b.len());
                            }
                        }
                    }
                    let n = add(&mut nodes, &mut open, Node { name, has: (first, attrs.len() as u32), child: NONE, next: NONE });
                    if !closed {
                        // (deeper than any presentation goes)
                        if open.len() > 400 {
                            return None;
                        }
                        open.push((n, NONE));
                    }
                    i = j;
                }
                None => break,
            }
        }
        if nodes.is_empty() {
            return None;
        }
        let mut text = text;
        text.push_str(&more);
        text.shrink_to_fit();
        nodes.shrink_to_fit();
        attrs.shrink_to_fit();
        Some(Xml { text, nodes, attrs })
    }

    pub fn root(&self) -> El<'_> {
        El { x: self, i: 0 }
    }
    /// An element kept by its number (`El::id`).
    pub fn at(&self, id: u32) -> El<'_> {
        El { x: self, i: id.min(self.nodes.len() as u32 - 1) }
    }
    fn str(&self, s: Span) -> &str {
        &self.text[s.0 as usize..s.1 as usize]
    }
}

fn local(s: &str) -> &str {
    s.rsplit_once(':').map_or(s, |p| p.1)
}

impl<'a> El<'a> {
    fn node(&self) -> &'a Node {
        &self.x.nodes[self.i as usize]
    }
    pub fn id(&self) -> u32 {
        self.i
    }
    /// Its name without what stands before the colon.
    pub fn name(&self) -> &'a str {
        local(self.x.str(self.node().name))
    }
    pub fn is(&self, name: &str) -> bool {
        self.name() == name
    }
    fn list(&self) -> &'a [(Span, Span)] {
        let h = self.node().has;
        &self.x.attrs[h.0 as usize..h.1 as usize]
    }
    /// An attribute by its name as it is written (`sz`, `draw:name`).
    pub fn attr(&self, name: &str) -> Option<&'a str> {
        self.list().iter().find(|(n, _)| self.x.str(*n) == name).map(|(_, v)| self.x.str(*v))
    }
    /// An attribute that has something before the colon (`r:id`, `r:embed`), by its name after it.
    pub fn rel(&self, name: &str) -> Option<&'a str> {
        self.list().iter().find(|(n, _)| self.x.str(*n).split_once(':').is_some_and(|p| p.1 == name && p.0 != "xmlns")).map(|(_, v)| self.x.str(*v))
    }
    pub fn num(&self, name: &str) -> Option<f32> {
        self.attr(name)?.trim().parse::<f32>().ok().filter(|v| v.is_finite())
    }
    /// "1", "true", "on"
    pub fn yes(&self, name: &str) -> Option<bool> {
        self.attr(name).map(|v| matches!(v, "1" | "true" | "on" | "t"))
    }

    /// The elements in it.
    pub fn all(&self) -> impl Iterator<Item = El<'a>> + use<'a> {
        let x = self.x;
        let mut i = self.node().child;
        std::iter::from_fn(move || {
            while i != NONE {
                let n = &x.nodes[i as usize];
                let e = El { x, i };
                i = n.next;
                if n.name.0 != n.name.1 {
                    return Some(e);
                }
            }
            None
        })
    }
    /// Those of a name.
    pub fn every(&self, name: &'static str) -> impl Iterator<Item = El<'a>> + use<'a> {
        self.all().filter(move |e| e.is(name))
    }
    pub fn child(&self, name: &str) -> Option<El<'a>> {
        self.all().find(|e| e.is(name))
    }
    /// The element at the end of a way down through these names.
    pub fn at(&self, way: &[&str]) -> Option<El<'a>> {
        way.iter().try_fold(*self, |e, n| e.child(n))
    }
    /// The first element of a name anywhere in it.
    pub fn deep(&self, name: &str) -> Option<El<'a>> {
        self.all().find_map(|e| if e.is(name) { Some(e) } else { e.deep(name) })
    }
    /// The words straight in it.
    pub fn text(&self) -> Cow<'a, str> {
        let mut out: Cow<'a, str> = Cow::Borrowed("");
        self.pieces(|p| {
            if let Piece::Text(t) = p {
                if out.is_empty() { out = Cow::Borrowed(t) } else { out.to_mut().push_str(t) }
            }
        });
        out
    }
    /// Words and elements, in their order (OpenDocument's text mixes them).
    pub fn pieces(&self, mut f: impl FnMut(Piece<'a>)) {
        let x = self.x;
        let mut i = self.node().child;
        while i != NONE {
            let n = &x.nodes[i as usize];
            f(if n.name.0 == n.name.1 { Piece::Text(x.str(n.has)) } else { Piece::El(El { x, i }) });
            i = n.next;
        }
    }
}
pub enum Piece<'a> {
    Text(&'a str),
    El(El<'a>),
}
