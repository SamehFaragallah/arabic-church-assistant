"""the new console alone, in each of its states by name (no places): states.py is used by sweep.py and sizes.py"""
from scene import *
PLAN = [{"kind": "verse", "book": 43, "chapter": 3, "verse": 16, "verseEnd": None, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16"},
        {"kind": "verse", "book": 19, "chapter": 23, "verse": 1, "verseEnd": 3, "label": "مزمور ٢٣: ١-٣", "labelEn": "Psalm 23:1-3"},
        {"kind": "video", "id": "PvYf2Hv6JWk", "title": "ترنيمة الرب لي راعي"}]
VERSE = {"ref": {"book": 43, "chapter": 3, "verse": 16}, "label": "يوحنا ٣: ١٦", "labelEn": "John 3:16", "why": "search"}
REFUSED = {"id": "PvYf2Hv6JWk", "state": "error", "signIn": True, "message": "YouTube asks this computer to sign in before it plays videos."}
SPOKEN = {"state": "ready", "listening": True, "device": "cpu", "where": "", "model": "Sameh's AI Speech Model", "inputState": {"name": "USB Audio", "kind": "mic"}}

def begin(lang, w, h):
    """a console at its start, with sentences, cards and a verse on the screen"""
    for p in (NEW,):
        api("/api/clear", {}, p, "POST"); api("/api/plan", {"items": PLAN}, p, "POST"); api("/api/hold", {"on": False}, p, "POST"); api("/api/listening", {"on": False}, p, "POST")
        api("/api/settings", {"uiLang": lang, "autoShow": True, "autoShowQuotes": False, "catchQuotes": True, "songFollow": False, "videoAutoPlay": True, "listenLang": "ar"}, p, "POST")
    start_new(w, h); n = New()
    for _ in range(80):
        st = n.probe()
        if st["ready"] and "preparing" not in st["status"]: break
        n.wait(300)
    n.wait(600)
    for s in SENT: n.do("/do", what="say", a=s); n.wait(500)
    n.wait(5500); n.move(5, h - 60)
    return n

def states(n, only=None):
    """each state's name, once it is there"""
    do = lambda what, a="", b="": n.do("/do", what=what, a=a, b=b)
    def go(name, *steps, wait=350, after=()):
        if only and not any(name.startswith(o) for o in only): return False
        for s in steps: do(*s)
        n.wait(wait); return True
    def end(*steps):
        for s in steps: do(*s)
        n.wait(80)
    yield "live"
    for m in ("input", "auto", "display"):
        if go(f"menu-{m}", ("menu", m), wait=500): yield f"menu-{m}"; end(("close",))
    if go("found", ("find", "الراعي الصالح"), wait=900): yield "found"; end(("found",))
    for i, k in enumerate(("message", "links", "viewer")):
        if go(f"screen-{k}", ("sect", str(i)), wait=700): yield f"screen-{k}"; end(("sect", str(i)))
    if go("bible-books", ("view", "bible"), ("home",)): yield "bible-books"
    if go("bible-chapters", ("view", "bible"), ("book", "19")): yield "bible-chapters"
    if go("bible-verses", ("view", "bible"), ("book", "19"), ("chapter", "23")): yield "bible-verses"
    if go("lyrics", ("view", "lyrics"), ("lyrics", "الرب راعي"), wait=900): yield "lyrics"
    if go("videos", ("view", "videos"), ("scope", "yt"), ("videos", "اشتياق قلبي"), wait=900): yield "videos"
    if go("videos-lists", ("view", "videos"), ("scope", "lists"), ("videos", ""), ("lists",), wait=900): yield "videos-lists"; end(("lists",))
    if go("images", ("view", "images"), ("pick", "Prayer requests.png"), wait=900): n.do("/snap", name="first-new"); n.wait(500); yield "images"
    if go("plan", ("view", "plan")): yield "plan"
    if go("history", ("view", "history"), wait=1200): yield "history"
    if go("search", ("view", "live"), ("search", "الرب راعي"), wait=1700): yield "search"; end(("search", ""), ("close",))
    if go("confirm", ("view", "videos"), ("remove-list", "PLsunday", "ترانيم الأحد")): yield "confirm"; end(("close",), ("view", "live"))
    if go("quit"): n.do("/ask"); n.wait(200); yield "quit"; end(("close",))
    if go("banners", ("view", "live")):
        api("/api/video", {"action": "play", "id": "PvYf2Hv6JWk", "title": "موسيقى ترنيمة الرب لى راعى | طبقة 1 | توزيع بولس باسيلى"}, NEW); n.wait(900)
        n.event("video-status", REFUSED); n.event("speech", dict(SPOKEN, inputState={"name": "USB Audio", "kind": "mic", "silent": True})); n.event("file", {"state": "playing", "name": "2026-12-20 Sunday service.mp3", "t": 754, "dur": 3480}); n.wait(600); yield "banners"
        n.event("file", None); n.event("speech", dict(SPOKEN, listening=False)); n.event("video-status", {"id": "PvYf2Hv6JWk", "state": "playing", "time": 83, "duration": 291, "volume": 80, "muted": False}); n.wait(400)
        yield "video"
        api("/api/video", {"action": "stop"}, NEW); n.wait(500)
    if go("song", ("view", "lyrics"), ("lyrics", "الرب راعي"), wait=700):
        do("song", "11", "-1"); do("slide", "0"); n.wait(900); do("view", "live"); n.wait(500); yield "song"
    if go("cards", ("view", "plan")):
        for s in SENT[2:]: n.event("transcript", {"text": s, "final": True, "lang": "ar"}); n.wait(900)
        n.event("model", {"state": "running", "auto": True, "label": "Sameh's AI Speech Model", "modelMB": 120, "expectMB": 284}); n.wait(1200); yield "cards"; n.event("model", {"state": "ready"}); end(("view", "live"))
