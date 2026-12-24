"""each state at each screen scale, made as small as at 100 %, against the middle one of them all: what differs is a fault
   python tools/look/sweep.py en|ar [WxH] [state …]      (BY=processor: drawn by the processor)"""
from states import *
import numpy as np
lang = sys.argv[1]; w, h = (int(v) for v in sys.argv[2].split("x")) if len(sys.argv) > 2 else (1536, 790); only = sys.argv[3:] or None
SC = [float(v) for v in os.environ.get("AT", "1,1.25,1.5,1.75,2,2.25,2.5,3").split(",")]; B = 12; LEAST = float(os.environ.get("LEAST", "7"))
by = "cpu" if os.environ.get("BY") == "processor" else "gpu"
n = begin(lang, w, h); found = []
for k in states(n, only):
    if only and not any(k.startswith(o) for o in only): continue
    n.do("/sweep", name=f"sw-{k}", scales=",".join(map(str, SC)))
    a = np.stack([np.asarray(Image.open(f"{PICS}/sw-{k}@{round(s * 100)}.png").convert("RGB")).astype(np.int16) for s in SC])
    # (both a little soft, and each block where it fits best within one px: letters stand on whole points, up to half a px off)
    soft = lambda q: (sum(np.roll(np.roll(q, dy, 0), dx, 1) for dy in (-1, 0, 1) for dx in (-1, 0, 1)) / 9.0)
    a = np.stack([soft(q.astype(np.float32)) for q in a]); mid = np.median(a, axis=0)
    H, W2 = h // B * B, w // B * B
    for i, s in enumerate(SC):
        best = None
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                d = np.abs(np.roll(np.roll(a[i], dy, 0), dx, 1) - mid).mean(2)[:H, :W2].reshape(H // B, B, W2 // B, B).mean((1, 3)); best = d if best is None else np.minimum(best, d)
        for y, x in zip(*np.where(best > LEAST)): found.append((float(best[y, x]), k, s, int(x * B), int(y * B)))
found.sort(reverse=True); print(lang, by, len(found), "blocks differ;", {s: sum(f[2] == s for f in found) for s in SC})
from collections import Counter
print("  by state", dict(Counter((f[1], f[2]) for f in found).most_common(8)))
# the worst places, each once: the middle picture beside that scale's
seen, cut = set(), []
for d, k, s, x, y in found:
    key = (k, x // 90, y // 60)
    if key in seen or len(cut) >= 42: continue
    seen.add(key); x0, y0 = max(0, min(w - 150, x - 69)), max(0, min(h - 48, y - 18))
    a = [np.asarray(Image.open(f"{PICS}/sw-{k}@{round(q * 100)}.png").convert("RGB")).astype(np.int16) for q in SC]
    m = Image.fromarray(np.median(np.stack(a), axis=0).astype(np.uint8)).crop((x0, y0, x0 + 150, y0 + 48)); c = Image.fromarray(a[SC.index(s)].astype(np.uint8)).crop((x0, y0, x0 + 150, y0 + 48))
    im = Image.new("RGB", (640, 122), (60, 60, 60)); im.paste(m.resize((312, 100), Image.LANCZOS), (0, 0)); im.paste(c.resize((312, 100), Image.LANCZOS), (320, 0)); ImageDraw.Draw(im).text((4, 104), f"{k}  {round(s * 100)} %  {x0},{y0}  {d:.0f}", fill=(255, 230, 150)); cut.append(im)
if cut:
    im = Image.new("RGB", (3 * 650, (len(cut) + 2) // 3 * 126), (20, 20, 20))
    for i, c in enumerate(cut): im.paste(c, (i % 3 * 650, i // 3 * 126))
    im.save(f"{PICS}/sweep-{lang}-{by}.png"); print(im.size)
