"""The same answers for the old page (in a browser) and the new screen (in a test): pages, fonts and everything not
named below come from the program's own server with no windows (5380); the answers the look depends on (settings,
microphones, playlists, the tunnel...) come from a scene. 127.0.0.1 only.
  python lookserver.py [port 5381] [program 5380]
  POST /_scene {...}  sets the scene; GET /_scene gives it"""
import json, re, sys, time, threading, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 5381
UP = int(sys.argv[2]) if len(sys.argv) > 2 else 5380

BASE = {
    "settings": {
        "listenLang": "auto", "inputKind": "mic", "micName": "", "speakerName": "", "micBefore": "", "speakerBefore": "",
        "pause": 0.5, "sensitivity": 0.5, "autoGain": True, "speechProvider": "auto", "localModel": "nano", "nanoAsked": True,
        "macModelAsked": False, "nanoSlow": 0, "speechHints": True, "speechPhrases": True, "speechBoost": 1.5,
        "autoShow": True, "autoShowQuotes": False, "quoteLive": True, "navFollow": True, "readAlong": True, "readEnd": True,
        "readLead": 1, "songFollow": False, "songEarly": 1, "remoteTunnel": False, "catchQuotes": True, "cardOnly": [],
        "recordService": True, "recordKeepWeeks": 8, "sendReports": True, "autoUpdate": True,
        "font": "naskh", "tashkeel": True, "layout": "full", "background": "dark", "showEnglish": True, "textSize": 1,
        "lineSpacing": 1, "transition": "rise", "transitionMs": 450, "showReference": True, "displayId": "", "consoleDisplayId": "",
        "displayAutoOpen": True, "englishVersion": "apibible", "apiBibleId": "63097d2a0a2f7db3-01", "apiBibleAbbr": "NKJV",
        "englishForEnglish": True, "videoDetect": True, "videoAutoPlay": True, "videoPlayOnce": True, "playlists": [],
        "uiLang": "en", "welcomeSeen": True, "settingsVersion": 5,
        "esvKeySet": False, "apiBibleKeySet": True, "esvKeyHint": "", "apiBibleKeyHint": "", "esvKeyBuiltIn": False,
        "apiBibleKeyBuiltIn": True, "sonioxKeySet": False, "sonioxKeyHint": ""},
    "status": {"version": "4.0.0", "desktop": False, "bibles": {"ar": "full", "en": True}, "english": {"kjv": True, "bsb": True, "web": True, "asv": True},
               "addresses": ["http://192.168.1.20:5050"], "secureAddresses": ["https://192.168.1.20:5051"]},
    "speech": {"state": "listening", "message": "", "where": "On this PC", "inputState": {"kind": "mic", "name": "Microphone (USB Audio)"}, "speed": 0.05,
               "devices": {"mics": [{"name": "Microphone (USB Audio)", "default": True}, {"name": "Line In (Realtek Audio)"}],
                           "speakers": [{"name": "Speakers (Realtek Audio)", "default": True}, {"name": "HDMI (Projector)"}], "loopback": True, "os": "win32"},
               "log": ["09:58:01 Sameh's AI Speech Model loaded (graphics card)", "09:58:02 listening: Microphone (USB Audio)"],
               "hardware": {"checked": True, "chrome": False, "localReady": True, "auto": "local", "platform": "win32", "nano": {"fits": True, "why": ""}},
               "usage": {"hours": {"Soniox": 1.25}, "cost": 0.15}},
    "model": {"state": "idle", "ready": True, "which": "nano", "nano": {"fits": True, "auto": True, "slow": 0}, "provider": "auto", "mac": False},
    "update": {"state": "current", "current": "4.0.0"},
    "tunnel": {"state": "off"},
    "pin": {"pin": "4821"},
    "list": {"items": [
        {"v": "kjv", "abbr": "KJV", "name": "King James Version", "where": "pc"},
        {"v": "bsb", "abbr": "BSB", "name": "Berean Standard Bible", "where": "pc"},
        {"v": "web", "abbr": "WEB", "name": "World English Bible", "where": "pc", "ready": False},
        {"v": "asv", "abbr": "ASV", "name": "American Standard Version", "where": "pc"},
        {"v": "esv", "abbr": "ESV", "name": "English Standard Version", "where": "esv"},
        {"v": "apibible", "id": "63097d2a0a2f7db3-01", "abbr": "NKJV", "name": "New King James Version", "where": "apibible"},
        {"v": "apibible", "id": "78a9f6124f344018-01", "abbr": "NIV", "name": "New International Version", "where": "apibible"},
        {"v": "apibible", "id": "d6e14a625393b4da-01", "abbr": "NLT", "name": "New Living Translation", "where": "apibible"}],
        "apiBibleKey": True, "esvKey": False, "apiBibleCheckedAt": 1766300000000, "apiBibleError": ""},
    "videos": {"playlists": [
        {"id": "PL1", "title": "ترانيم الكنيسة", "videos": [1, 2, 3, 4], "fetchedAt": 1766300000000},
        {"id": "PL2", "title": "Worship songs", "videos": [1, 2], "partial": True, "error": "YouTube did not answer"}]},
    "level": {"db": -20, "speech": 1},
    "answers": {}, "events": [],
}
SCENE = json.loads(json.dumps(BASE))
LOCK = threading.Lock()


def merge(a, b):
    for k, v in b.items():
        if isinstance(v, dict) and isinstance(a.get(k), dict) and k not in ("answers",):
            merge(a[k], v)
        else:
            a[k] = v


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def send(self, code, body, ctype="application/json; charset=utf-8", extra=()):
        if not isinstance(body, bytes):
            body = json.dumps(body, ensure_ascii=False).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        for k, v in extra:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def scene_answer(self, method, path):
        s = SCENE
        a = s["answers"].get(f"{method} {path}")
        if a is not None:
            return a[0], a[1]
        if method == "GET":
            if path == "/api/settings": return 200, s["settings"]
            if path == "/api/status": return 200, s["status"]
            if path == "/api/speech": return 200, s["speech"]
            if path == "/api/model": return 200, s["model"]
            if path == "/api/update": return 200, s["update"]
            if path == "/api/tunnel": return 200, s["tunnel"]
            if path == "/api/remote/pin": return 200, s["pin"]
            if path.startswith("/api/english/list"):
                l = json.loads(json.dumps(s["list"]))
                l["esvKey"] = bool(s["settings"].get("esvKeySet")); l["apiBibleKey"] = bool(s["settings"].get("apiBibleKeySet"))
                return 200, l
        elif path.startswith("/api/"):
            if path == "/api/settings":
                s["settings"].update(self.body or {})
                return 200, {"ok": True}
            if path == "/api/tunnel":
                s["tunnel"] = {"state": "on", "url": "https://abc-def.trycloudflare.com/r/123"} if (self.body or {}).get("action") != "stop" else {"state": "off"}
                return 200, s["tunnel"]
            if path == "/api/english/test":
                return 200, {"ok": True, "version": "NKJV", "text": "For God so loved the world that He gave His only begotten Son, that whoever believes in Him should not perish but have everlasting life."}
            if path == "/api/update/check": return 200, s["update"]
            return 200, {"ok": True}
        return None

    def handle_any(self, method):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        try:
            self.body = json.loads(raw) if raw else None
        except ValueError:
            self.body = None
        path = self.path
        if path == "/_scene":
            global SCENE
            if method == "POST":
                with LOCK:
                    SCENE = json.loads(json.dumps(BASE))
                    merge(SCENE, self.body or {})
            return self.send(200, SCENE)
        if path == "/api/events":
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Connection", "close")
            self.end_headers()
            try:
                evs = [("settings", SCENE["settings"]), ("videos", SCENE["videos"]), ("speech", SCENE["speech"])] + [tuple(e) for e in SCENE["events"]]
                for n_, d in evs:
                    self.wfile.write(f"event: {n_}\ndata: {json.dumps(d, ensure_ascii=False)}\n\n".encode())
                self.wfile.flush()
                while True:
                    self.wfile.write(f"event: level\ndata: {json.dumps(SCENE['level'])}\n\n".encode())
                    self.wfile.flush()
                    time.sleep(0.15)
            except OSError:
                pass
            self.close_connection = True
            return
        a = self.scene_answer(method, path)
        if a is not None:
            return self.send(a[0], a[1])
        rq = urllib.request.Request(f"http://127.0.0.1:{UP}{path}", data=raw if method == "POST" else None, method=method)
        for k in ("Content-Type", "x-aca-app", "Range"):
            if self.headers.get(k):
                rq.add_header(k, self.headers[k])
        try:
            with urllib.request.urlopen(rq, timeout=20) as r:
                body, ct = r.read(), r.headers.get("Content-Type") or "application/octet-stream"
                # (as crates/server's send_page: a page is marked Arabic when the app's language is Arabic)
                if "text/html" in ct and SCENE["settings"].get("uiLang") == "ar" and not path.startswith(("/display", "/viewer", "/remote")):
                    body = re.sub(rb"<html[^>]*>", b'<html lang="ar" data-ui="ar">', body, count=1)
                return self.send(r.status, body, ct)
        except urllib.error.HTTPError as e:
            return self.send(e.code, e.read(), e.headers.get("Content-Type") or "text/plain")
        except OSError as e:
            return self.send(502, {"error": str(e)})

    def do_GET(self):
        self.handle_any("GET")

    def do_POST(self):
        self.handle_any("POST")


ThreadingHTTPServer.daemon_threads = True
print("look server on", PORT, flush=True)
ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
