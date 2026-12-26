//! OpenDocument presentations, made up here the way LibreOffice writes them: styles that go on from other styles, a style for
//! each depth of a list, shapes reckoned from formulas.
mod common;
use aca_decks::Deck;
use common::{file, zip};
use image::RgbaImage;

const SPACES: &str = r#"xmlns:office="o" xmlns:style="s" xmlns:text="t" xmlns:table="b" xmlns:draw="d" xmlns:fo="f" xmlns:svg="v" xmlns:xlink="x" xmlns:presentation="p" xmlns:loext="l" office:version="1.3""#;
const STYLES: &str = r##"<office:styles>
<draw:gradient draw:name="Down" draw:style="linear" draw:start-color="#0000ff" draw:end-color="#ffffff" draw:start-intensity="100%" draw:end-intensity="100%" draw:angle="0deg" draw:border="0%"/>
<style:default-style style:family="graphic"><style:graphic-properties svg:stroke-color="#3465a4" draw:fill-color="#729fcf"/><style:paragraph-properties style:writing-mode="lr-tb"/><style:text-properties style:use-window-font-color="true" fo:font-family="Arial" fo:font-size="24pt" style:font-family-complex="Arial" style:font-size-complex="24pt"/></style:default-style>
<style:style style:name="standard" style:family="graphic"><style:graphic-properties draw:stroke="solid" draw:fill="solid" draw:textarea-horizontal-align="center" draw:textarea-vertical-align="middle" fo:padding-top="0.125cm" fo:padding-bottom="0.125cm" fo:padding-left="0.25cm" fo:padding-right="0.25cm"/></style:style>
<style:style style:name="Default-background" style:family="presentation"><style:graphic-properties draw:stroke="none" draw:fill="solid" draw:fill-color="#000080"/></style:style>
<style:style style:name="Default-title" style:family="presentation"><style:graphic-properties draw:stroke="none" draw:fill="none" draw:textarea-vertical-align="middle"/><style:paragraph-properties fo:text-align="center"/><style:text-properties fo:color="#ffff00" fo:font-size="44pt"/></style:style>
<style:style style:name="Default-outline1" style:family="presentation"><style:graphic-properties draw:stroke="none" draw:fill="none"/><style:paragraph-properties fo:margin-top="0pt"/><style:text-properties fo:color="#ffffff" fo:font-size="32pt"/></style:style>
<style:style style:name="Default-outline2" style:family="presentation" style:parent-style-name="Default-outline1"><style:text-properties fo:color="#00ff00" fo:font-size="20pt"/></style:style>
</office:styles><office:automatic-styles>
<style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="960pt" fo:page-height="540pt"/></style:page-layout>
<style:style style:name="Mdp1" style:family="drawing-page"><style:drawing-page-properties draw:background-size="border" draw:fill="none"/></style:style>
<style:style style:name="Mgr1" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:stroke="none" draw:fill-color="#ff0000"/></style:style>
<style:style style:name="Mpr1" style:family="presentation" style:parent-style-name="Default-outline1"/>
</office:automatic-styles><office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1" draw:style-name="Mdp1">
<draw:rect draw:style-name="Mgr1" svg:x="0pt" svg:y="500pt" svg:width="960pt" svg:height="40pt"><text:p/></draw:rect>
<draw:frame presentation:style-name="Default-title" svg:x="0pt" svg:y="0pt" svg:width="960pt" svg:height="100pt" presentation:class="title" presentation:placeholder="true"><draw:text-box><text:p>Click here</text:p></draw:text-box></draw:frame>
<draw:frame presentation:style-name="Mpr1" svg:x="600pt" svg:y="440pt" svg:width="300pt" svg:height="50pt" presentation:class="footer"><draw:text-box><text:p><presentation:footer/></text:p></draw:text-box></draw:frame>
</style:master-page></office:master-styles>"##;
const LOOKS: &str = r##"<office:automatic-styles>
<style:style style:name="dp1" style:family="drawing-page"><style:drawing-page-properties presentation:background-visible="true" presentation:background-objects-visible="true" presentation:display-footer="true"/></style:style>
<style:style style:name="dp2" style:family="drawing-page"><style:drawing-page-properties draw:fill="gradient" draw:fill-gradient-name="Down" presentation:visibility="hidden" presentation:background-objects-visible="false"/></style:style>
<style:style style:name="pr1" style:family="presentation" style:parent-style-name="Default-title"/>
<style:style style:name="pr2" style:family="presentation" style:parent-style-name="Default-outline1"/>
<style:style style:name="gr1" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:stroke="none" draw:fill-color="#00ffff"/></style:style>
<style:style style:name="gr2" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties draw:stroke="none" draw:fill="none" draw:textarea-vertical-align="top" fo:wrap-option="wrap"/><style:paragraph-properties style:writing-mode="rl-tb"/></style:style>
<style:style style:name="T1" style:family="text"><style:text-properties fo:font-size="10pt" style:font-size-complex="60pt"/></style:style>
<style:style style:name="T2" style:family="text"><style:text-properties fo:font-size="10pt" style:font-size-complex="30pt"/></style:style>
<style:style style:name="co1" style:family="table-column"><style:table-column-properties style:column-width="100pt"/></style:style>
<style:style style:name="ro1" style:family="table-row"><style:table-row-properties style:row-height="50pt"/></style:style>
<style:style style:name="ce1" style:family="table-cell"><style:graphic-properties draw:fill="solid" draw:fill-color="#ff00ff"/><style:paragraph-properties fo:border="2pt solid #000000"/></style:style>
<style:style style:name="ce2" style:family="table-cell"><style:graphic-properties draw:fill="solid" draw:fill-color="#808000"/></style:style>
<text:list-style style:name="L1"><text:list-level-style-bullet text:level="1" text:bullet-char="●"><style:list-level-properties text:space-before="10pt" text:min-label-width="20pt"/><style:text-properties fo:font-size="45%"/></text:list-level-style-bullet><text:list-level-style-number text:level="2" style:num-format="1" style:num-suffix="."><style:list-level-properties text:space-before="40pt" text:min-label-width="30pt"/></text:list-level-style-number></text:list-style>
</office:automatic-styles>"##;
/// A round rectangle as LibreOffice writes it: half circles at its ends, however long it is.
const ROUND: &str = r#"<draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:path-stretchpoint-x="10800" draw:path-stretchpoint-y="10800" draw:text-areas="?f3 ?f4 ?f5 ?f6" draw:type="round-rectangle" draw:modifiers="10800" draw:enhanced-path="M ?f7 0 X 0 ?f8 L 0 ?f9 Y ?f7 21600 L ?f10 21600 X 21600 ?f9 L 21600 ?f8 Y ?f10 0 Z N"><draw:equation draw:name="f0" draw:formula="45"/><draw:equation draw:name="f1" draw:formula="$0 *sin(?f0 *(pi/180))"/><draw:equation draw:name="f2" draw:formula="?f1 *3163/7636"/><draw:equation draw:name="f3" draw:formula="left+?f2 "/><draw:equation draw:name="f4" draw:formula="top+?f2 "/><draw:equation draw:name="f5" draw:formula="right-?f2 "/><draw:equation draw:name="f6" draw:formula="bottom-?f2 "/><draw:equation draw:name="f7" draw:formula="left+$0 "/><draw:equation draw:name="f8" draw:formula="top+$0 "/><draw:equation draw:name="f9" draw:formula="bottom-$0 "/><draw:equation draw:name="f10" draw:formula="right-$0 "/></draw:enhanced-geometry>"#;

fn made() -> Vec<(String, String)> {
    let page = |n: u8, look: &str, x: &str| format!(r#"<draw:page draw:name="page{n}" draw:style-name="{look}" draw:master-page-name="Default" presentation:use-footer-name="ftr1">{x}<presentation:notes><draw:frame><draw:text-box><text:p>A note</text:p></draw:text-box></draw:frame></presentation:notes></draw:page>"#);
    let first = format!(
        r#"<draw:frame presentation:style-name="pr1" svg:x="0pt" svg:y="0pt" svg:width="960pt" svg:height="100pt" presentation:class="title"><draw:text-box><text:p>H<text:s text:c="2"/><text:span>H</text:span>
        </text:p></draw:text-box></draw:frame>
<draw:frame presentation:style-name="pr2" svg:x="100pt" svg:y="120pt" svg:width="400pt" svg:height="200pt" presentation:class="outline"><draw:text-box><text:list text:style-name="L1"><text:list-item><text:p>HH</text:p><text:list><text:list-item><text:p>one</text:p></text:list-item><text:list-item><text:p>two</text:p></text:list-item></text:list></text:list-item></text:list></draw:text-box></draw:frame>
<draw:custom-shape draw:style-name="gr1" svg:x="600pt" svg:y="120pt" svg:width="200pt" svg:height="50pt"><text:p/>{ROUND}</draw:custom-shape>
<draw:custom-shape draw:style-name="gr1" svg:width="100pt" svg:height="50pt" draw:transform="rotate (1.5707963267949) translate (600pt 400pt)"><text:p/><draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="rectangle" draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 0 0 Z N"/></draw:custom-shape>"#
    );
    let second = r#"<draw:frame svg:x="100pt" svg:y="100pt" svg:width="200pt" svg:height="100pt"><table:table><table:table-column table:style-name="co1" table:number-columns-repeated="2"/><table:table-row table:style-name="ro1"><table:table-cell table:style-name="ce1" table:number-columns-spanned="2"><text:p>in a table</text:p></table:table-cell><table:covered-table-cell/></table:table-row><table:table-row table:style-name="ro1"><table:table-cell table:style-name="ce2"/><table:table-cell table:style-name="ce1"/></table:table-row></table:table></draw:frame>
<draw:path draw:style-name="gr1" svg:x="500pt" svg:y="100pt" svg:width="100pt" svg:height="100pt" svg:viewBox="0 0 200 200" svg:d="M0 100a100 100 0 0 1 200 0h-200z"/>"#;
    let word = |y: u32, t: &str| format!(r#"<draw:frame draw:style-name="gr2" svg:x="100pt" svg:y="{y}pt" svg:width="700pt" svg:height="100pt"><draw:text-box><text:p><text:span text:style-name="{t}">سلام</text:span></text:p></draw:text-box></draw:frame>"#);
    let third = word(100, "T1") + &word(300, "T2");
    let show = format!(r#"<office:body><office:presentation><presentation:footer-decl presentation:name="ftr1">HHHH</presentation:footer-decl>{}{}{}</office:presentation></office:body>"#, page(1, "dp1", &first), page(2, "dp2", second), page(3, "nothing", &third));
    let part = |n: &str, x: &str| format!(r#"<?xml version="1.0" encoding="UTF-8"?><office:{n} {SPACES}>{x}</office:{n}>"#);
    vec![
        ("mimetype".into(), "application/vnd.oasis.opendocument.presentation".into()),
        ("content.xml".into(), part("document-content", &format!("{LOOKS}{show}"))),
        ("styles.xml".into(), part("document-styles", STYLES)),
        ("meta.xml".into(), "<office:document-meta><office:meta><meta:generator>LibreOffice/24.8</meta:generator></office:meta></office:document-meta>".into()),
        ("META-INF/manifest.xml".into(), "<manifest:manifest/>".into()),
    ]
}
fn bytes(parts: &[(String, String)]) -> Vec<u8> {
    zip(&parts.iter().map(|p| (p.0.as_str(), p.1.as_bytes())).collect::<Vec<_>>())
}
fn at(p: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let c = p.get_pixel(x, y).0;
    [c[0], c[1], c[2]]
}
/// The box round everything of (nearly) this colour in a part of the picture.
fn of(p: &RgbaImage, c: [u8; 3], (l, t, r, b): (u32, u32, u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let all: Vec<(u32, u32)> = (t..b).flat_map(|y| (l..r).map(move |x| (x, y))).filter(|&(x, y)| at(p, x, y).iter().zip(c).all(|(a, b)| a.abs_diff(b) < 60)).collect();
    let (x, y) = (all.iter().map(|a| a.0), all.iter().map(|a| a.1));
    Some((x.clone().min()?, y.clone().min()?, x.max()? + 1, y.max()? + 1))
}
fn near(a: u32, b: f32, by: f32) -> bool {
    (a as f32 - b).abs() <= by
}

#[test]
fn a_libreoffice_presentation() {
    let f = file("song.odp", &bytes(&made()));
    let d = Deck::open(&f.0).unwrap();
    assert_eq!(d.size(), (960.0, 540.0));
    let s = d.slides();
    assert_eq!(s.iter().map(|s| (s.title.as_str(), s.text.as_str(), s.hidden)).collect::<Vec<_>>(), [("H  H", "H  H\nHH\none\ntwo", false), ("", "in a table", true), ("", "سلام\nسلام", false)]);

    let p = d.draw(0, 960).unwrap();
    let all = (0, 0, 960, 540);
    assert_eq!((at(&p, 5, 120), at(&p, 480, 520)), ([0, 0, 128], [255, 0, 0]), "the master's background and its band, not its title");
    // the title in the middle, 44 points large (a capital is 0.716 of that); the end of its line is not a space
    let t = of(&p, [255, 255, 0], all).unwrap();
    assert!(near(t.3 - t.1, 31.5, 2.0) && near(t.0 + t.2, 960.0, 3.0) && near(t.1 + t.3, 100.0, 9.0), "{t:?}");
    // the list: its words after the room for the marks; the second depth has its own style and its own numbers
    let one = of(&p, [255, 255, 255], (131, 100, 500, 440)).unwrap();
    assert!(near(one.0, 100.0 + 7.1 + 30.0, 4.0) && near(one.3 - one.1, 23.0, 2.0), "{one:?}");
    let two = of(&p, [0, 255, 0], (170, 100, 500, 440)).unwrap();
    assert!(near(two.0, 100.0 + 7.1 + 70.0, 3.0) && of(&p, [0, 255, 0], (145, 100, 165, 440)).is_some(), "{two:?}");
    // a round rectangle's ends are half circles
    let c = [0, 255, 255];
    assert_eq!(of(&p, c, (560, 100, 900, 200)).unwrap(), (600, 120, 800, 170));
    assert_eq!([at(&p, 603, 123), at(&p, 630, 121), at(&p, 700, 145), at(&p, 797, 167)], [[0, 0, 128], c, c, [0, 0, 128]]);
    // turned a quarter about its corner, against the clock
    assert_eq!(of(&p, c, (560, 250, 900, 440)).unwrap(), (600, 300, 650, 400));
    // what the slide says stands at the foot
    assert!(of(&p, [255, 255, 255], (600, 440, 900, 490)).is_some());

    // its own background, blue at the top; nothing of the master's
    let p = d.draw(1, 960).unwrap();
    assert!(at(&p, 900, 2)[0] < 5 && at(&p, 900, 537)[0] > 250 && at(&p, 900, 270)[0].abs_diff(128) < 4 && at(&p, 900, 270)[2] > 250);
    assert_eq!([at(&p, 290, 110), at(&p, 150, 175), at(&p, 250, 175)], [[255, 0, 255], [128, 128, 0], [255, 0, 255]]);
    assert_eq!(at(&p, 100, 125), [0, 0, 0], "the table's line");
    // (a half circle, its flat side down)
    assert_eq!((at(&p, 550, 102), at(&p, 550, 148)), (c, c));
    assert_ne!(at(&p, 550, 153), c);

    // Arabic letters have their own size, and stand at the right in a box that is written from there
    let p = d.draw(2, 960).unwrap();
    let (a, b) = (of(&p, [0; 3], (100, 100, 800, 250)).unwrap(), of(&p, [0; 3], (100, 300, 800, 450)).unwrap());
    let (h, k) = ((a.3 - a.1) as f32, (b.3 - b.1) as f32);
    assert!((h / k - 2.0).abs() < 0.15 && a.2 > 780 && b.2 > 780, "{a:?} {b:?}");
    assert!(of(&p, [255, 255, 255], (600, 440, 900, 490)).is_none(), "no foot where it is not asked for");
}

#[test]
fn odp_files_that_cannot_be_opened() {
    let said = |p: &[(String, String)]| Deck::open(&file("x.odp", &bytes(p)).0).err().unwrap();
    let mut p = made();
    p[4].1 = "<manifest:file-entry><manifest:encryption-data/></manifest:file-entry>".into();
    assert_eq!(said(&p), "This presentation is protected with a password.");
    assert_eq!(said(&[("content.xml".into(), "<office:document-content><office:body><office:text/></office:body></office:document-content>".into())]), "This file is not a presentation that can be read.");
    // damaged in its words, its styles and its formulas: whatever is left of it, never a crash
    let whole = made();
    for (n, part) in [(1, &whole[1].1), (2, &whole[2].1)] {
        let mut i = 7;
        while i + 40 < part.len() {
            if part.is_char_boundary(i) && part.is_char_boundary(i + 9) {
                let mut q = whole.clone();
                q[n].1 = format!("{}{}", &part[..i], &part[i + 9..]);
                if let Ok(d) = Deck::open(&file("hurt.odp", &bytes(&q)).0) {
                    (0..d.slides().len()).for_each(|s| drop(d.draw(s, 48)));
                }
            }
            i += 61;
        }
    }
}
