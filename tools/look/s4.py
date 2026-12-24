from scene import *
lang = sys.argv[1] if len(sys.argv) > 1 else "en"; only = set(sys.argv[2].split(",")) if len(sys.argv) > 2 else None; sc = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0
W0, H0 = (int(v) for v in sys.argv[4].split("x")) if len(sys.argv) > 4 else (W, H)
TAG = lang + (f"-{W0}" if W0 != W else "") + (f"-{int(sc * 100)}" if sc != 1 else "")
o, n = fresh(lang, sc, W0, H0)
def want(*k): return only is None or bool(only & set(k))
def shot(name): rest(o, n); take(o, n, f"{name}-{TAG}", sc); print("took", name)
def ev(name, data, wait=300):
    o.event(name, data); n.event(name, data); o.wait(wait); n.wait(wait)
SP = {"state": "ready", "listening": True, "device": "cpu", "where": "", "model": "Sameh's AI Speech Model", "inputState": {"name": "USB Audio", "kind": "mic"}}
if want("listening"):
    ev("speech", SP); ev("level", {"db": -22, "speech": 0.9}); ev("transcript", {"text": "نقرأ معا من انجيل يوحنا", "final": True, "ms": 640, "lang": "ar"}); ev("transcript", {"text": "لانه هكذا احب الله العالم حتى بذل", "final": False})
    for _ in range(4): ev("level", {"db": -22, "speech": 0.9}, 60)
    shot("listening")
if want("banner"):
    ev("speech", dict(SP, state="error", message="the model could not be loaded", listening=False)); shot("banner-error")
    ev("speech", dict(SP, inputState={"name": "USB Audio", "kind": "mic", "silent": True})); shot("banner-silent")
    ev("speech", dict(SP, listening=False)); 
if want("test"):
    ev("file", {"state": "playing", "name": "2026-12-20 Sunday service.mp3", "t": 754, "dur": 3480}); shot("testbar"); ev("file", None)
if want("dl"):
    ev("model", {"state": "running", "auto": True, "label": "Sameh's AI Speech Model", "modelMB": 120, "expectMB": 284}, 600); shot("dl"); ev("model", {"state": "ready"})
if want("peeks"):
    view(o, n, "plan", 500)
    for s in SENT[2:]:
        # (said to both without leaving the Plan)
        o.event("transcript", {"text": s, "final": True, "lang": "ar"}); n.event("transcript", {"text": s, "final": True, "lang": "ar"}); o.wait(900); n.wait(900)
    o.wait(1200); n.wait(1200); shot("peeks"); view(o, n, "live", 300)
if want("video"):
    for p in (OLD, NEW): api("/api/video", {"action": "play", "id": "PvYf2Hv6JWk", "title": "موسيقى ترنيمة الرب لى راعى | طبقة 1 | توزيع بولس باسيلى"}, p)
    o.wait(900); n.wait(900); ev("video-status", {"id": "PvYf2Hv6JWk", "state": "playing", "time": 83, "duration": 291, "volume": 80, "muted": False}); shot("video")
    for p in (OLD, NEW): api("/api/video", {"action": "stop"}, p)
    o.wait(600); n.wait(600)
if want("song"):
    for p in (OLD, NEW): api("/api/lyrics/show", {"id": 11477, "title": "زي الشمس ماهي باينه في السما", "slide": 0, "total": 2, "lines": ["زي الشمس ماهي باينه في السما", "زي النهر ماهو جاري"], "next": [], "all": [], "tag": "", "why": "operator"}, p)
    o.wait(900); n.wait(900); shot("song")
if want("sects"):
    for p in (OLD, NEW): api("/api/clear", {}, p)
    o.wait(500); n.wait(500)
    click(o, n, "#messageBox summary", 500); shot("message"); click(o, n, "#messageBox summary", 400)
    click(o, n, "details.sect:nth-of-type(2) summary", 700); shot("links"); click(o, n, "details.sect:nth-of-type(2) summary", 400)
    click(o, n, "#viewerBox summary", 900); shot("viewer"); click(o, n, "#viewerBox summary", 400)
print(o.log[-3:]); o.close()
