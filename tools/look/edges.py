from scene import *
for p in (OLD, NEW): api("/api/settings", {"uiLang": "en"}, p, "POST"); api("/api/clear", {}, p, "POST")
rows = []
for z in (1.0, 1.25, 1.5):
    w, h = int(1920 / z), int(1000 / z)
    o = Old(OLD, w, h, z).open(); start_new(w, h); n = New(); n.wait(3500)
    click(o, n, "#displayBtn", 600); o.move(300, 500); n.move(300, 500); n.wait(150); take(o, n, f"edge{int(z*100)}", z)
    a, b = [Image.open(f"{PICS}/edge{int(z*100)}-{s}.png").convert("RGB") for s in ("old", "new")]
    k = 4 / z
    def cut(i, x, y, cw, ch): return i.crop((int(x * z), int(y * z), int((x + cw) * z), int((y + ch) * z))).resize((int(cw * 4), int(ch * 4)), Image.NEAREST)
    d = o.box("#displayBtn"); m = o.box(".menu:not([hidden])")
    for i in (a, b):
        im = Image.new("RGB", (1960, 170), (60, 60, 60)); im.paste(cut(i, 330, 4, 150, 40), (0, 0)); im.paste(cut(i, 0, 60, 68, 40), (610, 0)); im.paste(cut(i, 0, 300, 68, 40), (890, 0)); im.paste(cut(i, m[0] + 60, m[1] + m[3] - 36, 110, 30), (1170, 0)); im.paste(cut(i, d[0], 4, 85, 40), (1620, 0)); rows.append(im)
    o.close()
im = Image.new("RGB", (1960, len(rows) * 176)); [im.paste(r, (0, k * 176)) for k, r in enumerate(rows)]; im.save(f"{PICS}/z.png"); print(im.size)
