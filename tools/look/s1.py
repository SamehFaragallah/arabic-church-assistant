from scene import *
lang = sys.argv[1] if len(sys.argv) > 1 else "en"; sc = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
W0, H0 = (int(v) for v in sys.argv[3].split("x")) if len(sys.argv) > 3 else (W, H)
TAG = lang + (f"-{W0}" if W0 != W else "") + (f"-{int(sc * 100)}" if sc != 1 else "")
o, n = fresh(lang, sc, W0, H0)
rest(o, n); take(o, n, f"empty-{TAG}", sc)
say(o, n, SENT); o.wait(1500); n.wait(6500); rest(o, n)
take(o, n, f"live-{TAG}", sc)
print(o.log[-3:]); print([ (c["labelEn"],c["auto"]) for c in n.probe()["cards"]], [x["key"] for x in n.probe()["others"]])
o.close()
