from scene import *
lang = sys.argv[1] if len(sys.argv) > 1 else "en"; sc = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
W0, H0 = (int(v) for v in sys.argv[3].split("x")) if len(sys.argv) > 3 else (W, H)
TAG = lang + (f"-{W0}" if W0 != W else "") + (f"-{int(sc * 100)}" if sc != 1 else "")
o, n = fresh(lang, sc, W0, H0)
def menu(sel, name):
    click(o, n, sel, 500); o.move(5, 700); n.move(5, 700); n.wait(100)
    take(o, n, f"{name}-{TAG}", sc)
    click(o, n, sel, 200)
menu("#inputBtn", "menu-input"); menu("#autoBtn", "menu-auto"); menu("#displayBtn", "menu-display")
# Hold on: its button, the gold banner, the pill
click(o, n, "label.hold", 700); rest(o, n); take(o, n, f"hold-{TAG}", sc)
click(o, n, "label.hold", 500)
o.close()
