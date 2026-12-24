"""the mouse over things: a strip of small pairs (the old one above, the new one below)"""
from scene import *
lang = sys.argv[1] if len(sys.argv) > 1 else "en"
o, n = fresh(lang)
strips = []
def hov(sel, i=0, pad=10, wait=250):
    b = o.js("a => { const e = document.querySelectorAll(a[0])[a[1]]; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }", [sel, i])
    if not b: print("none", sel); return
    x, y = b[0] + b[2] / 2, b[1] + b[3] / 2
    o.move(x, y); n.move(x, y); o.wait(wait); n.wait(wait)
    o.page.screenshot(path=f"{PICS}/h-old.png", animations="disabled"); n.do("/snap", name="h-new")
    c = [int(max(0, b[0] - pad)), int(max(0, b[1] - pad)), int(min(W, b[0] + b[2] + pad)), int(min(H, b[1] + b[3] + pad))]
    if c[2] - c[0] > 420: c[2] = c[0] + 420
    if c[3] - c[1] > 200: c[3] = c[1] + 200
    a, d = Image.open(f"{PICS}/h-old.png").convert("RGB").crop(c), Image.open(f"{PICS}/h-new.png").convert("RGB").crop(c)
    im = Image.new("RGB", (a.width, a.height * 2 + 4), (200, 60, 160)); im.paste(a, (0, 0)); im.paste(d, (0, a.height + 4)); strips.append(im)
say(o, n, SENT); o.wait(1200); n.wait(6500)
for s, i in (("#listenBtn", 0), ("#inputBtn", 0), ("#autoBtn", 0), ("label.hold", 0), (".gs-box", 0), ("#displayBtn", 0), ("#settingsBtn", 0), ('.rail-item', 1), ('.rail-item', 0),
             (".transcript .hit", 0), (".card .x", 0), (".card .btn-primary", 0), (".card .btn-ghost", 0), (".so-main, .song-open, .so-mini", 0), (".vid-row .ic, .video-row .icon", 0), (".vid-row", 0),
             ("#prevBtn, .screen-btns button", 0), (".screen-btns .btn-danger, #clearBtn", 0), ("#messageBox summary", 0), ("#nextShow, .next-head button", 0), ("#simSend, .sim button", 0), ("#clearCards", 0)):
    hov(s, i)
def sheet(out, w=1500):
    rows, row, x = [], [], 0
    for i in strips:
        if row and x + i.width > w: rows.append(row); row = []; x = 0
        row.append(i); x += i.width + 14
    rows.append(row)
    im = Image.new("RGB", (w, sum(max(i.height for i in r) + 14 for r in rows)), (60, 60, 60)); y = 0
    for r in rows:
        x = 0
        for i in r: im.paste(i, (x, y)); x += i.width + 14
        y += max(i.height for i in r) + 14
    im = im.resize((int(im.width * 1.3), int(im.height * 1.3)), Image.LANCZOS); im.save(f"{PICS}/{out}.png"); print(im.size)
sheet("hover1")
strips.clear()
view(o, n, "bible"); hov(".pick-book", 2); hov(".rail-item", 4)
o.click(".pick-book >> nth=18"); n.click(*o.js("() => [0, 0]")) if False else None
view(o, n, "lyrics", 900); hov(".ly-row", 1); hov("#lyImportBtn, .ly-find .btn-ghost", 0)
view(o, n, "hymns", 900); hov("#hymnScope button", 1); hov(".yt-words button", 0); hov("#hymnListsBtn", 0)
b = o.box("#hymnScope button:nth-child(2)"); o.page.mouse.click(b[0] + 30, b[1] + 12); n.click(b[0] + 30, b[1] + 12); o.wait(700); n.wait(700)
hov(".tile", 1); hov(".tile .btn-strong", 0); hov(".tile .icon", 0)
view(o, n, "images", 1200); hov(".img-tile .pick", 1); hov(".img-tile .del", 1); hov(".drop", 0)
view(o, n, "history", 1400); hov(".hist-row", 1)
view(o, n, "live", 300)
for s in ("#inputBtn", "#autoBtn", "#displayBtn"):
    click(o, n, s, 400)
    hov(".menu:not([hidden]) .check", 1); hov(".menu:not([hidden]) .choose button", 0); hov(".menu:not([hidden]) .btn", 0)
    click(o, n, s, 200)
sheet("hover2"); o.close()
