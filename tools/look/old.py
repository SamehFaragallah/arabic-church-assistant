"""The old console's page in a browser with no window (Edge, headless, muted, only 127.0.0.1 reachable) and the new
console through look.exe, side by side."""
import sys, json, time, io, os, re, urllib.request, urllib.parse
from PIL import Image, ImageChops, ImageDraw
from playwright.sync_api import sync_playwright

sys.stdout.reconfigure(encoding='utf-8')
W, H = 1536, 821
PICS = "target/look/pics"
STUB = """
window.vfDesktop = {
  platform: 'win32',
  displays: async () => [{ id: 1, number: 1, label: 'Main', width: 2560, height: 1440, primary: true, console: true, display: false },
                         { id: 2, number: 2, label: 'Second', width: 1920, height: 1080, primary: false, console: false, display: true }],
  consoleTo: async () => {}, screenMode: async () => false, showScreenNumbers: async () => {}, onScreens: fn => {},
  openDisplay: async () => {}, closeDisplay: async () => {}, displayState: async () => ({ open: OPEN }), toggleDisplayFullscreen: async () => {},
  pickFile: async () => null, openExternal: async () => {}, openInBrowser: async () => {}, onAskQuit: fn => { window.__ask = fn; }, quitAnswer: () => {},
  openFolder: async () => {}, info: async () => ({}), onDisplayState: fn => { window.__ds = fn; }, showTutorial: async () => {}, onTutorial: fn => {} };
"""

ES = """
(() => { const Real = window.EventSource; window.__es = [];
  window.EventSource = function (u, o) { const e = new Real(u, o); window.__es.push(e); return e; };
  window.EventSource.prototype = Real.prototype;
  window.__fire = (name, data) => { for (const e of window.__es) e.dispatchEvent(new MessageEvent(name, { data: JSON.stringify(data) })); }; })();
"""

def thumb(vid):
    h = 0x811c9dc5
    for b in vid.encode():
        h = ((h ^ b) * 0x01000193) & 0xffffffff
    r, g, b = (h & 0x7f) + 40, ((h >> 11) & 0x7f) + 40, ((h >> 22) & 0x7f) + 60
    im = Image.new("RGB", (320, 180)); d = ImageDraw.Draw(im)
    for y in range(6):
        for x in range(8):
            d.rectangle((x * 40, y * 30, x * 40 + 39, y * 30 + 29), fill=(r, g, b) if (x + y) % 2 == 0 else (r // 2, g // 2, b // 2))
    o = io.BytesIO(); im.save(o, "PNG"); return o.getvalue()

class Old:
    def __init__(self, port=5360, w=W, h=H, scale=1.0, open_=True):
        self.base = f"http://127.0.0.1:{port}"
        self.p = sync_playwright().start()
        self.b = self.p.chromium.launch(channel="msedge", headless=True, ignore_default_args=["--hide-scrollbars"], args=[
            "--mute-audio", "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1", "--no-first-run",
            "--disable-background-networking", "--disable-component-update", "--disable-sync"])
        self.ctx = self.b.new_context(viewport={"width": w, "height": h}, device_scale_factor=scale, color_scheme="dark")
        self.ctx.add_init_script(STUB.replace("OPEN", "true" if open_ else "false") + ES)
        def route(r):
            u = r.request.url
            m = re.match(r"https://i\.ytimg\.com/vi/([^/]+)/", u)
            if m: return r.fulfill(status=200, content_type="image/png", body=thumb(m.group(1)))
            if u.startswith(self.base + "/api/youtube/search"):
                from proxy_data import youtube
                return r.fulfill(status=200, content_type="application/json", body=json.dumps(youtube(), ensure_ascii=False))
            if u.startswith((self.base, "data:", "blob:")): return r.continue_()
            return r.abort()
        self.ctx.route("**/*", route)
        self.page = self.ctx.new_page()
        self.log = []
        self.page.on("console", lambda m: self.log.append(m.text))
        self.page.on("pageerror", lambda e: self.log.append("ERR " + str(e)))

    def open(self, path="/index.html"):
        self.page.goto(self.base + path, wait_until="domcontentloaded")
        try:
            # (the Bible is in, and nothing is being prepared any more: the status line ends with the Bible's name)
            self.page.wait_for_function("(() => { const s = document.querySelector('#status'), b = document.querySelector('#listenBtn'); return s && b && !b.disabled && s.textContent.split(' · ').length <= 3; })()", timeout=40000)
        except Exception:
            print("status:", self.js("document.querySelector('#status').textContent"))
        self.page.wait_for_timeout(800)
        return self

    def shot(self, name):
        self.page.screenshot(path=f"{PICS}/{name}-old.png", animations="disabled"); return f"{PICS}/{name}-old.png"

    def js(self, code, arg=None): return self.page.evaluate(code, arg)
    def wait(self, ms): self.page.wait_for_timeout(ms)
    def click(self, sel): self.page.click(sel)
    def move(self, x, y): self.page.mouse.move(x, y)
    def box(self, sel):
        return self.js("s => { const e = document.querySelector(s); if (!e) return null; const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(v => +v.toFixed(2)); }", sel)
    def event(self, name, data): self.js("a => window.__fire(a[0], a[1])", [name, data])
    def close(self):
        self.b.close(); self.p.stop()

class New:
    def __init__(self, ctl=5361): self.c = f"http://127.0.0.1:{ctl}"
    def do(self, path, **q):
        u = self.c + path + ("?" + urllib.parse.urlencode(q) if q else "")
        return urllib.request.urlopen(u, timeout=120).read().decode()
    def click(self, x, y, **q): return self.do("/click", x=x, y=y, **q)
    def move(self, x, y): return self.do("/move", x=x, y=y)
    def type(self, t): return self.do("/type", t=t)
    def key(self, k, **q): return self.do("/key", k=k, **q)
    def wait(self, ms): return self.do("/wait", ms=ms)
    def wheel(self, x, y, d): return self.do("/wheel", x=x, y=y, d=d)
    def event(self, name, data): return self.do("/event", name=name, data=json.dumps(data, ensure_ascii=False))
    def probe(self): return json.loads(self.do("/probe"))
    def shot(self, name, **q):
        # (a picture is on its way to the graphics card on its first frame, and a new framing glides: a window draws on, this does not)
        if "images" in name or "plan" in name: self.do("/snap", name="first-new"); self.wait(450)
        self.do("/snap", name=name + "-new", **q); return f"{PICS}/{name}-new.png"

def api(path, body=None, port=5360, method=None):
    d = None if body is None and method != "POST" else json.dumps(body or {}).encode()
    r = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=d, headers={"Content-Type": "application/json", "x-aca-app": "1"})
    return json.loads(urllib.request.urlopen(r).read() or b"null")

def pair(name, crop=None, zoom=1, gap=12):
    """<name>-pair.png: the old one on the left, the new one on the right (crop: x, y, w, h)"""
    a, b = Image.open(f"{PICS}/{name}-old.png").convert("RGB"), Image.open(f"{PICS}/{name}-new.png").convert("RGB")
    if crop:
        x, y, w, h = crop; a, b = a.crop((x, y, x + w, y + h)), b.crop((x, y, x + w, y + h))
    if zoom != 1:
        a, b = [i.resize((int(i.width * zoom), int(i.height * zoom)), Image.LANCZOS) for i in (a, b)]
    im = Image.new("RGB", (a.width + b.width + gap, max(a.height, b.height)), (200, 60, 160))
    im.paste(a, (0, 0)); im.paste(b, (a.width + gap, 0)); im.save(f"{PICS}/{name}-pair.png"); return f"{PICS}/{name}-pair.png"

def stack(name, crop=None, zoom=1, gap=8):
    """<name>-pair.png: the old one above, the new one below"""
    a, b = Image.open(f"{PICS}/{name}-old.png").convert("RGB"), Image.open(f"{PICS}/{name}-new.png").convert("RGB")
    if crop:
        x, y, w, h = crop; a, b = a.crop((x, y, x + w, y + h)), b.crop((x, y, x + w, y + h))
    if zoom != 1:
        a, b = [i.resize((int(i.width * zoom), int(i.height * zoom)), Image.LANCZOS) for i in (a, b)]
    im = Image.new("RGB", (max(a.width, b.width), a.height + b.height + gap), (200, 60, 160))
    im.paste(a, (0, 0)); im.paste(b, (0, a.height + gap)); im.save(f"{PICS}/{name}-pair.png"); return f"{PICS}/{name}-pair.png"

DUMP = """(arg) => { const [sel, max] = arg; const out = [];
const walk = (e, d) => { if (d > max) return; const r = e.getBoundingClientRect(); const c = getComputedStyle(e); if (c.display === 'none' || (!r.width && !r.height)) return;
  const own = [...e.childNodes].filter(n => n.nodeType === 3 && n.nodeValue.trim()).map(n => { const g = document.createRange(); g.selectNodeContents(n); const q = g.getBoundingClientRect(); return JSON.stringify(n.nodeValue.trim().slice(0, 40)) + '@' + [q.x, q.y, q.width, q.height].map(v => +v.toFixed(1)).join(','); }).join(' ');
  out.push('  '.repeat(d) + e.tagName.toLowerCase() + (e.id ? '#' + e.id : '') + (e.className && e.className.baseVal === undefined ? '.' + String(e.className).trim().replace(/ +/g, '.') : '') + ' [' + [r.x, r.y, r.width, r.height].map(v => +v.toFixed(1)).join(', ') + '] ' + (own ? own + ' ' + c.fontSize + '/' + c.lineHeight + ' w' + c.fontWeight + ' ' + c.color : ''));
  if (e.tagName !== 'svg') for (const k of e.children) walk(k, d + 1); };
document.querySelectorAll(sel).forEach(e => walk(e, 0)); return out.join('\\n'); }"""
def dump(o, sel, depth=6): return o.js(DUMP, [sel, depth])
