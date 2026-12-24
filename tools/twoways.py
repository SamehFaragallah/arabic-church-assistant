# The real program's windows drawn by the graphics card and by the processor, compared: squares of 16 points whose mean
# differs by more than 14 of 255.
#   python tools/twoways.py <build folder> [scaling ...]          what tools/scalings.sh took
#   python tools/twoways.py --folders <one> <the other> [<sheet>]  every picture of the same name in two folders; <sheet>: a
#                                                                  picture of the worst places side by side
import sys, os
import numpy as np
from PIL import Image
bad = 0; worst = []
def compare(name, a, b):
    global bad
    if not (os.path.exists(a) and os.path.exists(b)): print(name, "missing"); return
    pa, pb = (Image.open(p).convert("RGB") for p in (a, b))
    a, b = (np.asarray(p).astype(int) for p in (pa, pb))
    if a.shape != b.shape: print(name, "sizes", a.shape, b.shape); bad += 1; return
    h, w = a.shape[0] // 16 * 16, a.shape[1] // 16 * 16
    d = np.abs((a - b)[:h, :w].reshape(h // 16, 16, w // 16, 16, 3).mean((1, 3))).max(2)
    ys, xs = np.where(d > 14); bad += len(ys)
    print(f"{name:26} squares {d.size:5}  differ {len(ys):3}  most {d.max():.0f}", [(int(x) * 16, int(y) * 16, int(d[y, x])) for y, x in list(zip(ys, xs))[:5]])
    if len(ys):
        y, x = ys[0] * 16, xs[0] * 16; box = (max(0, x - 120), max(0, y - 60), min(w, x + 280), min(h, y + 120))
        worst.append((pa.crop(box), pb.crop(box)))
if sys.argv[1] == "--folders":
    one, two = sys.argv[2:4]
    for n in sorted(os.listdir(one)):
        if n.endswith(".png"): compare(n[:-4], os.path.join(one, n), os.path.join(two, n))
    if len(sys.argv) > 4 and worst:
        worst = worst[:12]; sheet = Image.new("RGB", (820, sum(p[0].height + 8 for p in worst)), "magenta"); y = 0
        for p, q in worst: sheet.paste(p, (0, y)); sheet.paste(q, (410, y)); y += p.height + 8
        sheet.save(sys.argv[4])
else:
    B = sys.argv[1]
    for k in sys.argv[2:] or "1 1.25 1.5 1.75 2 2.25 2.5 3".split():
        for n in ("1-console", "2-display", "3-settings", "4-banner"):
            compare(f"{float(k)*100:.0f} % {n}", *(f"{B}/scale-{k}-{w}-en/shots/{n}.png" for w in ("card", "processor")))
print("squares that differ:", bad)
