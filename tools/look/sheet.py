"""pairs in lines on one picture: python tools/look/sheet.py out name@x,y,w,h[@zoom] …"""
import sys; sys.path.insert(0, "tools/look")
from old import *
def sheet(items, out="z", w=2040):
    ims = [Image.open(pair(nm, crop, z)).copy() for nm, crop, z in items]
    rows, row, x = [], [], 0
    for i in ims:
        if row and x + i.width > w: rows.append(row); row = []; x = 0
        row.append(i); x += i.width + 14
    rows.append(row)
    im = Image.new("RGB", (max(sum(i.width + 14 for i in r) for r in rows), sum(max(i.height for i in r) + 12 for r in rows)), (60, 60, 60)); y = 0
    for r in rows:
        x = 0
        for i in r: im.paste(i, (x, y)); x += i.width + 14
        y += max(i.height for i in r) + 12
    im.save(PICS + f"/{out}.png"); print(im.size)
if __name__ == "__main__":
    items = []
    for a in sys.argv[2:]:
        p = a.split("@"); items.append((p[0], [int(v) for v in p[1].split(",")], float(p[2]) if len(p) > 2 else 1))
    sheet(items, sys.argv[1])
