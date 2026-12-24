from scene import *
lang = sys.argv[1] if len(sys.argv) > 1 else "en"; only = set(sys.argv[2].split(",")) if len(sys.argv) > 2 else None; sc = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
W0, H0 = (int(v) for v in sys.argv[4].split("x")) if len(sys.argv) > 4 else (W, H)
TAG = lang + (f"-{W0}" if W0 != W else "") + (f"-{int(sc * 100)}" if sc != 1 else "")
o, n = fresh(lang, sc, W0, H0)
def want(*k): return only is None or bool(only & set(k))
def shot(name): rest(o, n); take(o, n, f"{name}-{TAG}", sc); print("took", name)
def fill(sel, text, enter=False, wait=500):
    b = o.box(sel); o.page.fill(sel, text)
    n.click(b[0] + 40 if lang == "en" else b[0] + b[2] - 60, b[1] + b[3] / 2); n.key("a", mods="ctrl"); n.do("/key", k="delete")
    n.type(text)
    if enter: o.page.press(sel, "Enter"); n.key("enter")
    o.wait(wait); n.wait(wait)
def at(sel, i=0):
    return o.js("a => { const r = document.querySelectorAll(a[0])[a[1]].getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }", [sel, i])
def nth(sel, i=0, wait=450, **q):
    x, y = at(sel, i); o.page.mouse.click(x, y); n.click(x, y, **q); o.wait(wait); n.wait(wait)
if want("find"):
    fill("#searchInput", "الراعي الصالح", True); shot("find")
    fill("#searchInput", "good shepherd", True); shot("find-latin")
    o.click("#clearCards"); b = o.box("#clearCards"); n.click(b[0] + 20, b[1] + 14); o.js("document.querySelector('#searchResults').hidden = true"); n.wait(200)
if want("bible"):
    view(o, n, "bible"); shot("bible-books")
    fill("#pickerFilter", "يوحنا ٣: ١٦"); shot("bible-typed")
    fill("#pickerFilter", "")
    nth(".pick-book", 18); shot("bible-chapters")          # Psalms
    nth(".picker-nums button", 22); nth(".pick-verse", 1); shot("bible-verses")
    o.click(".picker-crumbs button"); b = at(".picker-crumbs button", 0); n.click(130, 125); o.wait(300); n.wait(300)
    fill("#pickerFilter", "يوحنا ٣: ١٦", True, 900); shot("bible-found")
if want("lyrics"):
    view(o, n, "lyrics", 900); shot("lyrics-empty")
    fill("#lySearch", "الرب راعي", wait=900); nth(".ly-row", 1, 700); nth(".ly-slide", 1, 900); shot("lyrics")
    fill("#lySearch", "هعدي بحر الاحزان", wait=1200); shot("lyrics-words")
if want("videos"):
    view(o, n, "hymns", 700); shot("videos-empty")
    fill("#ytInput", "اشتياق قلبي", True, 900); shot("videos-yt")
    nth("#hymnScope button", 1, 900); fill("#ytInput", "", wait=700); shot("videos-lists")
    nth("#hymnListsBtn", 0, 700); shot("videos-open"); nth("#hymnListsBtn", 0, 300)
    nth("#hymnScope button", 2, 500); fill("#ytInput", "يسوع", True, 900); shot("videos-db")
if want("images"):
    view(o, n, "images", 1200); shot("images-empty")
    nth(".img-tile .pick", 2, 900); shot("images-whole")
    nth("#imgPart", 0, 900); shot("images-part")
if want("plan"):
    view(o, n, "plan", 600); shot("plan-empty")
    for p in (OLD, NEW):
        api("/api/plan", {"items": [
            {"kind": "verse", "book": 43, "chapter": 3, "verse": 16, "verseEnd": None, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16"},
            {"kind": "verse", "book": 19, "chapter": 23, "verse": 1, "verseEnd": 3, "label": "مزمور ٢٣: ١-٣", "labelEn": "Psalm 23:1-3"},
            {"kind": "video", "id": "PvYf2Hv6JWk", "title": "ترنيمة الرب لي راعي"},
            {"kind": "verse", "book": 45, "chapter": 8, "verse": 28, "verseEnd": 30, "label": "رومية ٨: ٢٨-٣٠", "labelEn": "Romans 8:28-30"}]}, p, "POST")
    o.wait(600); n.wait(600)
    x, y = at(".plan-row .btn-primary", 1); o.page.mouse.click(x, y); n.click(x, y); o.wait(900); n.wait(900); shot("plan")
if want("history"):
    view(o, n, "history", 1500); shot("history")
    nth(".hist-all summary", 0, 500); shot("history-all")
if want("search"):
    view(o, n, "live", 400)
    fill("#gsInput", "الرب راعي", wait=1800); o.move(5, 700); n.move(5, 700); n.wait(200); take(o, n, f"search-{TAG}", sc)
    o.page.keyboard.press("Escape"); n.key("esc"); o.wait(300); n.wait(300)
    fill("#gsInput", "John 3:16", wait=1200); o.move(5, 700); n.move(5, 700); n.wait(200); take(o, n, f"search-ref-{TAG}", sc)
    o.page.keyboard.press("Escape"); n.key("esc"); o.wait(300); n.wait(300); fill("#gsInput", ""); rest(o, n)
if want("quit"):
    o.js("window.__ask({})"); n.do("/ask"); o.wait(300); n.wait(300); take(o, n, f"quit-{TAG}", sc); o.page.keyboard.press("Escape"); n.key("esc")
    o.js("window.__ask({listening: true})"); n.do("/ask", listening=1); o.wait(300); n.wait(300); take(o, n, f"quit-listening-{TAG}", sc); o.page.keyboard.press("Escape"); n.key("esc"); n.wait(200)
print(o.log[-3:]); o.close()
