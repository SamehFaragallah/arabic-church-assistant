"""Makes the desktop font files (assets/fonts/*.ttf) from the web fonts the app has always shipped (data/fonts of the
Electron app: Google Fonts' WOFF2 files, one per family, weight and group of characters). A native program needs whole
TTF files. For each family and weight the biggest group (the Arabic letters for an Arabic font, with all its rules for
joining letters and placing tashkeel left exactly as they are) gets the other groups' characters added to it: their
outlines and widths only. (fontTools' own merger damaged Amiri's rules for placing tashkeel.)

  python tools/make_fonts.py "<folder of the Electron app>"

Needs fontTools and brotli (pip install fonttools brotli). Run once; the TTF files are kept in the project."""
import copy
import os
import re
import sys

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

SRC = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\sameh\Downloads\Arabic Church Tool 3"
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "assets", "fonts")
FACE = re.compile(r"@font-face\s*{(.*?)}", re.S)


def faces(css):
    for m in FACE.finditer(css):
        b = m.group(1)
        fam = re.search(r"font-family:\s*'([^']+)'", b).group(1)
        w = re.search(r"font-weight:\s*(\d+)", b).group(1)
        st = re.search(r"font-style:\s*(\w+)", b).group(1)
        f = re.search(r"url\(/fonts/files/([^)]+)\)", b).group(1)
        yield fam, w, st, f


def load(path, weight):
    t = TTFont(path)
    t.flavor = None
    if "fvar" in t:                                    # a variable font: fixed at this weight
        at = {}
        for a in t["fvar"].axes:
            at[a.axisTag] = min(max(float(weight), a.minValue), a.maxValue) if a.axisTag == "wght" else a.defaultValue
        t = instancer.instantiateVariableFont(t, at, inplace=False)
    return t


def add_glyphs(base, other):
    """The characters `other` has and `base` lacks: their outlines and widths go into `base`."""
    if "glyf" not in base or "glyf" not in other:
        return 0
    have = base.getBestCmap()
    order = base.getGlyphOrder()
    names = set(order)
    renamed = {}
    glyf_o = other["glyf"]

    def take(gn):
        if gn in renamed:
            return renamed[gn]
        new = gn
        while new in names:
            new += ".x"
        g = copy.deepcopy(glyf_o[gn])
        g.expand(glyf_o)
        renamed[gn] = new
        names.add(new)
        order.append(new)
        if g.isComposite():
            for c in g.components:
                c.glyphName = take(c.glyphName)
        base["glyf"].glyphs[new] = g
        base["hmtx"].metrics[new] = other["hmtx"].metrics[gn]
        return new

    n = 0
    for cp, gn in sorted(other.getBestCmap().items()):
        if cp in have:
            continue
        new = take(gn)
        for t in base["cmap"].tables:
            if t.isUnicode() and (cp <= 0xFFFF or t.format in (12, 13)):
                t.cmap[cp] = new
        n += 1
    base.setGlyphOrder(order)
    base["glyf"].glyphOrder = order
    return n


def rename(t, family, weight, italic):
    sub = ("Bold" if int(weight) >= 700 else "Regular") + (" Italic" if italic else "")
    if sub == "Regular Italic":
        sub = "Italic"
    full = f"{family} {weight}{' Italic' if italic else ''}"
    ps = full.replace(" ", "")
    name = t["name"]
    name.names = [n for n in name.names if n.nameID not in (1, 2, 4, 6, 16, 17, 21, 22)]
    for nid, val in ((1, family), (2, sub), (4, full), (6, ps)):
        name.setName(val, nid, 3, 1, 0x409)
        name.setName(val, nid, 1, 0, 0)
    os2 = t["OS/2"]
    os2.usWeightClass = int(weight)
    bold = int(weight) >= 700
    os2.fsSelection = (os2.fsSelection & ~0x61) | (0x20 if bold else 0) | (0x01 if italic else 0) | (0 if bold or italic else 0x40)
    t["head"].macStyle = (1 if bold else 0) | (2 if italic else 0)


def main():
    os.makedirs(OUT, exist_ok=True)
    groups = {}
    for css in sorted(os.listdir(os.path.join(SRC, "data", "fonts"))):
        if css.endswith(".css"):
            for fam, w, st, f in faces(open(os.path.join(SRC, "data", "fonts", css), encoding="utf-8").read()):
                if f not in groups.setdefault((fam, w, st), []):
                    groups[(fam, w, st)].append(f)
    for (fam, w, st), files in sorted(groups.items()):
        if fam == "Amiri":          # left out of the native app (21 Dec 2026: its tashkeel came out misplaced; the user: remove it)
            continue
        parts = [load(os.path.join(SRC, "data", "fonts", "files", f), w) for f in files]
        # the base: the group with Arabic letters if there is one, else the one with the basic Latin letters
        def rank(t):
            c = t.getBestCmap()
            return (0x0628 in c, 0x61 in c, len(c))
        parts.sort(key=rank, reverse=True)
        base, added = parts[0], 0
        for other in parts[1:]:
            added += add_glyphs(base, other)
        rename(base, fam, w, st == "italic")
        name = f"{fam.replace(' ', '')}-{w}{'-Italic' if st == 'italic' else ''}.ttf"
        dst = os.path.join(OUT, name)
        base.save(dst)
        t = TTFont(dst)
        print(f"{name:34s} {os.path.getsize(dst) / 1024:6.0f} KB  {len(t.getBestCmap()):5d} characters ({added} added from {len(files) - 1} other groups)")


if __name__ == "__main__":
    main()
