"""docs/look/scaling-*.png"""
from states import *
from small import small
SC = [1, 1.156, 1.25, 1.5, 1.627, 1.75, 2, 2.25, 2.5, 3]
def save(name, im): small(im).save(f"docs/look/{name}.png", optimize=True); print(name, im.size, os.path.getsize(f"docs/look/{name}.png") // 1024, "KB")
def label(im, at, text): ImageDraw.Draw(im).text(at, text, fill=(255, 230, 150))
# 1. the same places at every scale, by the graphics card and by the processor, all as large as at 300 %
rows = {}
for by in ("", "processor"):
    os.environ["BY"] = by; n = begin("en", 1536, 790)
    for k in SC:
        n.do("/do", what="menu", a="display"); n.wait(350); parts = []
        for x, y, w, h in ((200, 4, 330, 40), (6, 60, 56, 50), (1160, 384, 230, 66)):
            n.do("/snap", name="s1-new", scale=k, crop=",".join(str(int(v * k)) for v in (x, y, w, h)))
            parts.append(Image.open(f"{PICS}/s1-new.png").convert("RGB").resize((int(w * 1.5), int(h * 1.5)), Image.NEAREST if k < 1.5 else Image.LANCZOS))
        n.do("/do", what="close"); rows[(by, k)] = parts
im = Image.new("RGB", (2 * 960, len(SC) * 104 + 20), (40, 42, 47)); label(im, (100, 4), "drawn by the graphics card"); label(im, (1060, 4), "drawn by the processor")
for j, by in enumerate(("", "processor")):
    for i, k in enumerate(SC):
        x, y = j * 960 + 74, 20 + i * 104; label(im, (x - 68, y + 40), f"{k * 100:g} %")
        for p in rows[(by, k)]: im.paste(p, (x, y + (100 - p.height) // 2)); x += p.width + 8
save("scaling-1-every-scale", im)
os.environ["BY"] = ""
# 2. the Live tab in each window, as the program draws it there
WIN = [(1366, 700, 1), (1536, 790, 1.25), (1280, 650, 1.5), (1097, 565, 1.75), (1093, 555, 1.25), (960, 500, 2), (1920, 1010, 1), (2560, 1370, 1.5), (3840, 2080, 1)]
for lang in ("en", "ar"):
    n = begin(lang, 1536, 790); im = Image.new("RGB", (3 * 660, 3 * 376), (40, 42, 47))
    for i, (w, h, s) in enumerate(WIN):
        k = max(0.6, min(1, w / 1180, h / 600)); n.do("/size", w=round(w / k, 2), h=round(h / k, 2)); n.wait(400); n.do("/snap", name="s2-new", scale=round(s * k, 5))
        a = Image.open(f"{PICS}/s2-new.png").convert("RGB"); a = a.resize((652, round(a.height * 652 / a.width)), Image.LANCZOS)
        x, y = i % 3 * 660 + 4, i // 3 * 376 + 18; im.paste(a, (x, y)); label(im, (x, y - 14), f"{w} x {h} at {s * 100:g} %" + (f", drawn at {k:.2f}" if k < 1 else ""))
    save(f"scaling-2-windows-{lang}", im)
# 3. the smallest one, 1080p at 200 %: menus, questions, banners, cards
for lang in ("en", "ar"):
    w, h, s = 960, 500, 2; k = w / 1180; n = begin(lang, 1536, 790); n.do("/size", w=1180, h=round(h / k, 2)); n.wait(300); n.move(5, 560); got = []
    for st in states(n, ["menu-auto", "menu-display", "screen-links", "lyrics", "videos-lists", "images", "search", "quit", "banners", "cards"]):
        if st in ("live", "video"): continue
        n.do("/snap", name="s3-new", scale=round(s * k, 5)); got.append((st, Image.open(f"{PICS}/s3-new.png").convert("RGB").resize((980, 510), Image.LANCZOS)))
    im = Image.new("RGB", (2 * 988, (len(got) + 1) // 2 * 530), (40, 42, 47))
    for i, (st, a) in enumerate(got): im.paste(a, (i % 2 * 988 + 4, i // 2 * 530 + 16)); label(im, (i % 2 * 988 + 6, i // 2 * 530 + 2), st)
    save(f"scaling-3-smallest-window-{lang}", im)
