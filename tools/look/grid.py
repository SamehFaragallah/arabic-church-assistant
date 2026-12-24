"""several pairs one under another: python tools/look/grid.py out x,y,w,h zoom name [name …]"""
import sys; sys.path.insert(0, "tools/look")
from old import *
out, crop, z = sys.argv[1], [int(v) for v in sys.argv[2].split(",")], float(sys.argv[3])
ims = [Image.open(pair(nm, crop, z)) for nm in sys.argv[4:]]
im = Image.new("RGB", (max(i.width for i in ims), sum(i.height for i in ims) + 10 * (len(ims) - 1))); y = 0
for i in ims: im.paste(i, (0, y)); y += i.height + 10
im.save(f"{PICS}/{out}.png"); print(im.size)
