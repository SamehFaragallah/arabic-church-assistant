"""The new console's way to its server, with made-up answers for what needs the internet (YouTube's search).
   python tools/look/proxy.py 5364 5362"""
import sys, json, http.client, urllib.parse
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
PORT, UP = int(sys.argv[1]), int(sys.argv[2])
YT = [("yt1", "ترنيمة اشتياق قلبي - كلمات", "Taraoke.j", "4:12", True), ("yt2", "اشتياق قلبي | كلمه ولحن | فريق التسبيح", "فريق التسبيح", "5:03", True),
      ("yt3", "ترنيمة يا من تسمع الصلاة إليك يأتي كل بشر - كلمات وموسيقى طبقة 2 للرجال", "Taraoke.j", "3:47", True), ("yt4", "ترنيمة اشتياق - كاروكي", "ترانيم زمان", "4:40", True),
      ("yt5", "اشتياق قلبي - حفل الكنيسة", "قناة الحفلات", "6:30", False), ("yt6", "اشتياق قلبي live", "Better Life", "7:11", False)]
def youtube(): return {"videos": [{"id": a, "title": b, "channel": c, "duration": d, "lyrics": e} for a, b, c, d, e in YT], "corrected": None}
class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"
    def log_message(self, *a): pass
    def go(self):
        if self.path.startswith("/api/youtube/search"):
            b = json.dumps(youtube(), ensure_ascii=False).encode()
            self.send_response(200); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b); return
        n = int(self.headers.get("Content-Length") or 0); body = self.rfile.read(n) if n else None
        c = http.client.HTTPConnection("127.0.0.1", UP, timeout=None)
        hs = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection")}
        c.request(self.command, self.path, body, hs); r = c.getresponse()
        self.send_response(r.status)
        for k, v in r.getheaders():
            if k.lower() not in ("transfer-encoding", "connection"): self.send_header(k, v)
        self.end_headers()
        try:
            while True:
                b = r.read1(65536)
                if not b: break
                self.wfile.write(b); self.wfile.flush()
        except (ConnectionError, OSError): pass
        c.close()
    do_GET = do_POST = do_PUT = do_DELETE = go
if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
