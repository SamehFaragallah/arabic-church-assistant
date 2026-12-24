"""each state at a window's size and scale, as the program draws it there (the console's zoom in it), on one sheet
   python tools/look/sizes.py en|ar 960x500@2 [state …]"""
from states import *
lang = sys.argv[1]; size, sc = sys.argv[2].split("@"); w, h = (int(v) for v in size.split("x")); sc = float(sc); only = sys.argv[3:] or None
k = max(0.6, min(1, w / 1180, h / 600)); W1, H1 = w / k, h / k
def begin2():
    n = begin(lang, 1536, 790); n.do("/size", w=round(W1, 2), h=round(H1, 2)); n.wait(300); n.move(5, H1 - 60); return n
n = begin2(); names = []
for s in states(n, only):
    if only and not any(s.startswith(o) for o in only): continue
    n.do("/snap", name=f"sz-{s}-new", scale=round(sc * k, 5)); names.append(s)
cw = 940; ims = []
for s in names:
    i = Image.open(f"{PICS}/sz-{s}-new.png").convert("RGB"); i = i.resize((cw, round(i.height * cw / i.width)), Image.LANCZOS)
    im = Image.new("RGB", (cw, i.height + 16), (60, 60, 60)); im.paste(i, (0, 16)); ImageDraw.Draw(im).text((4, 2), f"{s}   {size} at {round(sc * 100)} %, drawn {k:.3f}", fill=(255, 230, 150)); ims.append(im)
rows = (len(ims) + 1) // 2; H2 = ims[0].height + 6
im = Image.new("RGB", (2 * cw + 8, rows * H2), (20, 20, 20))
for i, c in enumerate(ims): im.paste(c, (i % 2 * (cw + 8), i // 2 * H2))
im.save(f"{PICS}/sizes-{lang}-{w}.png"); print(size, "zoom", round(k, 3), "layout", round(W1), "x", round(H1), im.size, len(names))
