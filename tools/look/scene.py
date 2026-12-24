"""Both consoles through the same service, each on its own server (old: 5360, new: 5362), and their pictures.
   python tools/look/scene.py <scene> [en|ar] [scale]"""
import sys; sys.path.insert(0, "tools/look")
from old import *
OLD, NEW = 5360, 5362
SENT = ["As Jesus said in John 14:6, I am the way, the truth and the life",
        "ربنا عايزنا نرتاح فيه مهما كانت الظروف صعبة",
        "زي ما المسيح قال تعالوا إلي يا جميع المتعبين والثقيلي الأحمال وأنا أريحكم",
        "خلونا نرنم مع بعض ترنيمة الرب راعي وهو كفايتي",
        "وبعد كده نقرا من إنجيل يوحنا الأصحاح التالت والعدد ستاشر"]

def both(path, body=None, method="POST"):
    for p in (OLD, NEW):
        try: api(path, body, p, method)
        except Exception as e: print(path, p, e)

def start_new(w=W, h=H, extra=()):
    """the drawing program afresh (no window)"""
    import subprocess
    try: New().do("/quit")
    except Exception: pass
    time.sleep(0.5)
    log = open("target/look/look.log", "w")
    subprocess.Popen([os.path.abspath("target/rel/fast/examples/look.exe"), "--server", "http://127.0.0.1:5370", "--ctl", "5361", "--shots", "target/look/pics",
        "--images", os.path.abspath("target/look/data2/images"), "--size", f"{w}x{h}", *extra, *(["--processor"] if os.environ.get("BY") == "processor" else [])], stdout=log, stderr=log, creationflags=0x08000000)
    for _ in range(60):
        try: New().wait(100); return
        except Exception: time.sleep(0.2)
    print("the drawing program did not start"); print(open("target/look/look.log").read()[-600:])

def fresh(lang="en", scale=1.0, w=W, h=H, **settings):
    """both consoles at their start, nothing on the screen"""
    for p in (OLD, NEW):
        api("/api/clear", {}, p, "POST"); api("/api/plan", {"items": []}, p, "POST"); api("/api/hold", {"on": False}, p, "POST"); api("/api/listening", {"on": False}, p, "POST")
        api("/api/settings", dict({"uiLang": lang, "autoShow": True, "autoShowQuotes": False, "catchQuotes": True, "songFollow": False, "videoAutoPlay": True, "listenLang": "ar"}, **settings), p, "POST")
    start_new(w, h)
    n = New(); o = Old(OLD, w, h, scale).open(); n.wait(300)
    for _ in range(60):
        st = n.probe()
        if st["ready"] and "preparing" not in st["status"] and st["tabs"].get("lyrics", {}) is not None: break
        n.wait(300)
    n.wait(700)
    return o, n

def say(o, n, sentences, ms=700):
    for s in sentences:
        o.page.fill("#simInput", s); o.page.press("#simInput", "Enter"); o.wait(ms)
        b = o.box("#simInput"); n.click(b[0] + 60, b[1] + b[3] / 2); n.type(s); n.key("enter"); n.wait(ms)

def rest(o, n, x=5, y=600):
    """the mouse out of the way, nothing typed in"""
    o.move(x, y); o.js("document.activeElement && document.activeElement.blur()")
    n.click(x, y); n.wait(250); o.wait(150)

def take(o, n, name, scale=1.0, crop=None, zoom=1, how=pair):
    o.shot(name); n.shot(name, scale=scale)
    if crop: crop = [int(c * scale) for c in crop]
    return how(name, crop, zoom)

def click(o, n, sel, wait=400):
    b = o.box(sel); o.click(sel); n.click(b[0] + b[2] / 2, b[1] + b[3] / 2); o.wait(wait); n.wait(wait)

def view(o, n, v, wait=500): click(o, n, f'.rail-item[data-view="{v}"]', wait)
