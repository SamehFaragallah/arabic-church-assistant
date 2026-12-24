"""a picture in 256 colours chosen so that the rare ones (a green line, a gold button) stay what they are"""
import numpy as np
from PIL import Image
def small(im, n=256, rounds=6):
    a = np.asarray(im.convert("RGB")); px = a.reshape(-1, 3).astype(np.int64)
    code = px[:, 0] << 16 | px[:, 1] << 8 | px[:, 2]
    u, inv, cnt = np.unique(code, return_inverse=True, return_counts=True)
    c = np.stack([u >> 16, u >> 8 & 255, u & 255], 1).astype(np.float32); w = np.sqrt(cnt).astype(np.float32) * (1 + (c.max(1) - c.min(1)) / 40)
    # start: the heaviest colour, then again and again the one that is worst off
    k = [int(np.argmax(w))]; d = ((c - c[k[0]]) ** 2).sum(1)
    for _ in range(n - 1):
        i = int(np.argmax(d * w)); k.append(i); d = np.minimum(d, ((c - c[i]) ** 2).sum(1))
    p = c[k].copy()
    for _ in range(rounds):
        near = np.concatenate([((c[i:i + 8192, None] - p[None]) ** 2).sum(2).argmin(1) for i in range(0, len(c), 8192)])
        for ch in range(3):
            s = np.bincount(near, c[:, ch] * w, n); t = np.bincount(near, w, n); p[:, ch] = np.where(t > 0, s / np.maximum(t, 1e-9), p[:, ch])
    p = np.round(p)
    near = np.concatenate([((c[i:i + 8192, None] - p[None]) ** 2).sum(2).argmin(1) for i in range(0, len(c), 8192)])
    o = Image.fromarray(near[inv].reshape(a.shape[:2]).astype(np.uint8), "P"); o.putpalette(p.astype(np.uint8).flatten().tolist()); return o
if __name__ == "__main__":
    import io, sys
    im = Image.open(sys.argv[1]).convert("RGB"); q = small(im); a, b = np.asarray(im).astype(int), np.asarray(q.convert("RGB")).astype(int)
    sat = a.max(2) - a.min(2) > 50; e = np.abs(a - b).max(2); o = io.BytesIO(); q.save(o, "PNG", optimize=True)
    print(len(o.getvalue()) // 1024, "KB, mean", round(e.mean(), 2), "coloured", round(e[sat].mean(), 1), "95%", np.percentile(e[sat], 95))
