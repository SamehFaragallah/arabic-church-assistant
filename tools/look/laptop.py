"""every tab and menu at the laptop's window: 1536 x 800 at 125 %: python tools/look/laptop.py en|ar"""
from scene import *
lang = sys.argv[1]
for p in (OLD, NEW): api("/api/settings", {"uiLang": lang}, p, "POST")
o, n = fresh(lang, 1.25, 1536, 800)
T = f"lap-{lang}"
names = []
def shot(k, r=True):
    if r: n.move(5, 640); n.wait(150)
    n.shot(f"{T}-{k}", scale=1.25); names.append(k)
def nth(sel, i=0, wait=500):
    x, y = o.js("a => { const r = document.querySelectorAll(a[0])[a[1]].getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }", [sel, i]); o.page.mouse.click(x, y); n.click(x, y); o.wait(wait); n.wait(wait)
def fill(sel, text, enter=False, wait=900):
    b = o.box(sel); o.page.fill(sel, text); n.click(b[0] + 40 if lang == "en" else b[0] + b[2] - 60, b[1] + b[3] / 2); n.key("a", mods="ctrl"); n.do("/key", k="delete"); n.type(text)
    if enter: o.page.press(sel, "Enter"); n.key("enter")
    o.wait(wait); n.wait(wait)
say(o, n, SENT); o.wait(1500); n.wait(6500); shot("live")
for b, k in (("#inputBtn", "menu-input"), ("#autoBtn", "menu-auto"), ("#displayBtn", "menu-display")):
    click(o, n, b, 500); shot(k); click(o, n, b, 200)
view(o, n, "bible"); shot("bible-books"); nth(".pick-book", 18); shot("bible-chapters"); nth(".picker-nums button", 22); shot("bible-verses")
view(o, n, "lyrics", 900); fill("#lySearch", "الرب راعي"); nth(".ly-row", 1, 700); nth(".ly-slide", 1, 900); shot("lyrics")
view(o, n, "hymns", 700); fill("#ytInput", "اشتياق قلبي", True); shot("videos-youtube"); nth("#hymnScope button", 1, 800); nth("#hymnListsBtn", 0, 700); shot("videos-lists"); nth("#hymnListsBtn", 0, 300)
view(o, n, "images", 1300); nth(".img-tile .pick", 2, 900); nth("#imgPart", 0, 800); shot("images")
for p in (OLD, NEW):
    api("/api/plan", {"items": [{"kind": "verse", "book": 43, "chapter": 3, "verse": 16, "verseEnd": None, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16"}, {"kind": "video", "id": "PvYf2Hv6JWk", "title": "ترنيمة الرب لي راعي"}]}, p, "POST")
view(o, n, "plan", 600); shot("plan"); view(o, n, "history", 1500); shot("history")
view(o, n, "live", 400); fill("#gsInput", "الرب راعي", wait=1800); shot("search"); n.key("esc"); o.page.keyboard.press("Escape"); n.wait(200)
n.do("/ask"); n.wait(300); shot("quit"); n.key("esc")
n.event("video-status", {}); print(names); o.close()
ims = [Image.open(f"{PICS}/{T}-{k}-new.png").convert("RGB").resize((960, 500), Image.LANCZOS) for k in names]
im = Image.new("RGB", (2 * 970, (len(ims) + 1) // 2 * 510), (60, 60, 60))
for k, i in enumerate(ims): im.paste(i, (k % 2 * 970, k // 2 * 510))
im.save(f"{PICS}/{T}.png"); print(im.size)
