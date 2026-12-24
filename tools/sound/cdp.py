# The page in the program's sound window driven as a person's mouse and keys do it (its web view is started with
# WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>): real presses at the places things are, pictures.
import base64, itertools, json, time, urllib.request
import websocket
class Page:
    def __init__(self, port, find="/sound.html", wait=20):
        end = time.time() + wait
        while True:
            try:
                l = [t for t in json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=2)) if t["type"] == "page" and find in t["url"]]
                if l: break
            except OSError: pass
            if time.time() > end: raise SystemExit("the page did not come")
            time.sleep(0.2)
        self.url = l[0]["url"]; self.ws = websocket.create_connection(l[0]["webSocketDebuggerUrl"], suppress_origin=True, timeout=30); self.n = itertools.count(1)
    def ask(self, m, **p):
        i = next(self.n); self.ws.send(json.dumps({"id": i, "method": m, "params": p}))
        while True:
            r = json.loads(self.ws.recv())
            if r.get("id") == i:
                if "error" in r: raise RuntimeError(r["error"])
                return r["result"]
    def js(self, x):
        r = self.ask("Runtime.evaluate", expression=x, returnByValue=True, awaitPromise=True)
        if "exceptionDetails" in r: raise RuntimeError(r["exceptionDetails"])
        return r["result"].get("value")
    def at(self, sel, fx=0.5, fy=0.5):
        r = self.js(f"(() => {{ const r = document.querySelector({json.dumps(sel)}).getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; }})()")
        return r[0] + r[2] * fx, r[1] + r[3] * fy
    def mouse(self, kind, x, y): self.ask("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="left" if kind != "mouseMoved" else "none", buttons=0 if kind == "mouseReleased" else 1, clickCount=1)
    def click(self, sel, fx=0.5, fy=0.5):
        x, y = self.at(sel, fx, fy)
        self.ask("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y); self.mouse("mousePressed", x, y); self.mouse("mouseReleased", x, y)
    def drag(self, sel, to, steps=8):
        x, y = self.at(sel); self.mouse("mousePressed", x, y)
        for k in range(1, steps + 1): self.ask("Input.dispatchMouseEvent", type="mouseMoved", x=x + (to[0] - x) * k / steps, y=y + (to[1] - y) * k / steps, button="left", buttons=1); time.sleep(0.02)
        self.mouse("mouseReleased", *to)
    def type(self, s): self.ask("Input.insertText", text=s)
    def key(self, k, code=None, vk=0):
        for t in ("keyDown", "keyUp"): self.ask("Input.dispatchKeyEvent", type=t, key=k, code=code or k, windowsVirtualKeyCode=vk, **({"text": "\r"} if k == "Enter" and t == "keyDown" else {}))
    def shot(self, f): open(f, "wb").write(base64.b64decode(self.ask("Page.captureScreenshot", format="png")["data"]))
    def until(self, x, s=30):
        end = time.time() + s
        while not self.js(x):
            if time.time() > end: raise SystemExit(f"not in {s} s: {x}")
            time.sleep(0.05)
    def text(self, sel): return self.js(f"document.querySelector({json.dumps(sel)}).textContent")
