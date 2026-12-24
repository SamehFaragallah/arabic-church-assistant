"""The pictures of docs/look for Settings and the welcome: the old page on the left, the new one on the right.
  python sheets.py <folder with old/ and new/ at 100 %> <the same at 150 %> <docs/look>
(old/ and new/ hold the pictures oldcam.py and the tests take: see NOTES.md, "The look beside the old page")"""
import os, sys
from PIL import Image, ImageDraw, ImageFont
B1, B15, OUT = sys.argv[1:4]
PINK, BACK = (200, 50, 160), (52, 53, 58)
FONT = ImageFont.truetype("C:/Windows/Fonts/segoeui.ttf", 15)

def one(base, side, name):
    return Image.open(os.path.join(base, side, name + ".png")).convert("RGB")

def pair(name, box=None, base=None, k=1, scale=1.0):
    """old | new of one picture, a piece of it (px of the page)"""
    ims = []
    for side in ("old", "new"):
        im = one(base or B1, side, name)
        if box:
            x, y, w, h = box
            im = im.crop((round(x * scale), round(y * scale), round((x + w) * scale), round((y + h) * scale)))
        ims.append(im.resize((im.width * k, im.height * k), Image.NEAREST) if k > 1 else im)
    c = Image.new("RGB", (ims[0].width + ims[1].width + 10, max(i.height for i in ims)), PINK)
    c.paste(ims[0], (0, 0)); c.paste(ims[1], (ims[0].width + 10, 0))
    return c

def rows(ims, gap=14):
    c = Image.new("RGB", (max(i.width for i in ims), sum(i.height for i in ims) + gap * (len(ims) - 1)), BACK)
    y = 0
    for i in ims:
        c.paste(i, (0, y)); y += i.height + gap
    return c

def beside(ims, gap=14):
    c = Image.new("RGB", (sum(i.width for i in ims) + gap * (len(ims) - 1), max(i.height for i in ims)), BACK)
    x = 0
    for i in ims:
        c.paste(i, (x, 0)); x += i.width + gap
    return c

def said(im, words):
    c = Image.new("RGB", (im.width, im.height + 24), BACK)
    ImageDraw.Draw(c).text((4, 1), words, font=FONT, fill=(225, 225, 230)); c.paste(im, (0, 24))
    return c

# (small spots of colour would be lost among so many greys: they have their places in the palette)
KEEP = [0x3fb27f, 0x2f8f65, 0x1e3a2e, 0x16271f, 0xd9b26a, 0xa88a54, 0x7a6640, 0x5fb3a1, 0xe5484d, 0x8c3236, 0xe0896b, 0x7ea6e0, 0x3e6fb8, 0xe8c98a, 0xf1d9a6, 0x8f6fa0, 0x35574a, 0x3f4d5e, 0x1a73e8]
def save(im, name):
    p = os.path.join(OUT, name + ".png")
    pal = im.quantize(256 - len(KEEP), method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).getpalette()[: 3 * (256 - len(KEEP))]
    of = Image.new("P", (1, 1)); of.putpalette(pal + [v for c in KEEP for v in (c >> 16, (c >> 8) & 255, c & 255)])
    im.quantize(palette=of, dither=Image.Dither.NONE).save(p, optimize=True)
    print(name, im.size, os.path.getsize(p) // 1024, "KB")

L = ("en", "ar")
MID = lambda h: (232, 0, 796, h)
save(rows([pair(f"{l}-1-language", (0, 0, 1028, 700)) for l in L]), "settings-1-language-and-the-rail")
for l in L:
    save(pair(f"{l}-2-engine", MID(2130)), f"settings-2-listening-{l}")
save(rows([pair(f"{l}-3-english", MID(520)) for l in L]), "settings-3-english")
for l in L:
    save(pair(f"{l}-4-detection", MID(1880)), f"settings-4-detection-{l}")
save(rows([pair(f"{l}-5-videos", MID(720)) for l in L]), "settings-5-videos")
save(beside([pair(f"{l}-6-display", MID(1320)) for l in L]), "settings-6-display")
save(rows([pair(f"{l}-7-screens", MID(680)) for l in L]), "settings-7-screens")
save(rows([pair(f"{l}-8-about", MID(540)) for l in L]), "settings-8-about")
save(beside([pair(f"{l}-9-side", (1028, 0, 396, 1520)) for l in L]), "settings-9-the-right-column")

# some of its states (150 % pictures would be too large: these too are at 100 %)
def state(name, box, words):
    return said(pair(name, box), words)
COL = lambda y, h: (232, y, 796, h)
SIDE = lambda y, h: (1028, y, 396, h)
save(rows([
    beside([state("en-b-soniox", COL(150, 560), "Soniox chosen"), state("ar-b-soniox", COL(150, 560), "…and in Arabic")]),
    beside([state("en-d-list", COL(0, 640), "The translations' list open"), state("en-h-search", COL(0, 640), "Searching for “font”")]),
    beside([state("en-e-keys", COL(0, 420), "The keys"), state("en-l-ready", COL(0, 420), "An update ready")]),
    beside([state("en-g-write", SIDE(0, 840), "Writing to the developer"), state("ar-g-write", SIDE(0, 840), "…and in Arabic"), state("en-f-tunnel", SIDE(0, 840), "From any network")]),
]), "settings-10-states")
# the outlines, the letters: pieces at 150 %, as on the screen the difference was seen on, three times as large
Z = lambda name, x, y, w, h: pair(name, (x, y, w, h), base=B15, k=3, scale=1.5)
save(rows([
    beside([Z("en-1-language", 780, 98, 196, 122), Z("en-4-detection", 540, 1190, 200, 122)]),
    beside([Z("en-2-engine", 500, 96, 260, 64), Z("en-9-side", 1034, 640, 136, 64)]),
    beside([Z("ar-5-videos", 780, 80, 196, 90), Z("en-6-display", 250, 90, 200, 90)]),
]), "settings-11-outlines-at-150-percent")

W = (380, 0, 776, 821)
def page(name, top, h):
    return pair(name, (380, top, 776, h))
save(rows([said(page("w-01-language", 250, 322), "The first start"), said(page("w-13-again-language", 240, 340), "Opened again from Settings")]), "welcome-1-language")
save(rows([page(f"{l}-w-02-what", 80, 660) for l in L]), "welcome-2-what-it-does")
save(rows([page(f"{l}-w-03-search", 60, 700) for l in L]), "welcome-3-search")
save(rows([page(f"{l}-w-04-images", 110, 600) for l in L]), "welcome-4-images")
save(rows([page(f"{l}-w-05-remote", 60, 700) for l in L]), "welcome-5-remote")
save(rows([page(f"{l}-w-06-help", 105, 612) for l in L]), "welcome-6-help")
for l in L:
    steps = [page(f"{l}-w-{7 + i:02}-soniox-{i + 1}", 70, 680) for i in range(6)]
    im = rows([beside(steps[0:2]), beside(steps[2:4]), beside(steps[4:6])])
    save(im.resize((im.width * 2 // 3, im.height * 2 // 3), Image.LANCZOS), f"welcome-7-soniox-steps-{l}")

save(rows([
    beside([Z("en-w-03-search", 545, 212, 190, 60), Z("en-w-02-what", 975, 640, 150, 60)]),
    beside([Z("en-w-02-what", 415, 550, 190, 60), Z("ar-w-07-soniox-1", 415, 630, 150, 60)]),
]), "welcome-8-outlines-at-150-percent")
