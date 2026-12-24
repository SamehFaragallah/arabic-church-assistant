"""where the boxes' and rows' lines lie, old and new: python tools/look/lines.py name x0 x1 [y0 y1]"""
import sys; sys.path.insert(0, "tools/look")
from old import *
import numpy as np
def rows(p, x0, x1, y0, y1):
    a = np.asarray(Image.open(p).convert("RGB")).astype(int)[y0:y1, x0:x1]
    out = []
    # a row of one colour from side to side, other than the rows above and under it
    for y in range(1, len(a) - 1):
        r = a[y]
        if (abs(r - r[len(r) // 2]).max() <= 3) and abs(r[0] - a[y - 1][0]).sum() > 8 and abs(r[0] - a[y + 1][0]).sum() > 8: out.append(y + y0)
    return out
if __name__ == "__main__":
    nm, x0, x1 = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]); y0, y1 = (int(sys.argv[4]), int(sys.argv[5])) if len(sys.argv) > 5 else (0, 821)
    a, b = rows(f"{PICS}/{nm}-old.png", x0, x1, y0, y1), rows(f"{PICS}/{nm}-new.png", x0, x1, y0, y1)
    print(nm, "old", a); print(" " * len(nm), "new", b)
