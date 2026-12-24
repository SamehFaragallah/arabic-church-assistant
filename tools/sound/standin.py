# A stand-in for YouTube on this computer (23 Dec 2026: the home connection is asked to sign in, so the real one cannot be
# played here): the player's API (/iframe_api.js), its frame (/embed.html) and a video's sound and picture in pieces, as
# YouTube sends them. The window that takes a sound out of a video is tried with it (tools/sound/README.md).
#   python tools/sound/standin.py <port> <folder> [seconds of the video, 300]     (the video is made by ffmpeg, once)
# In the address of the page: a video's id says how it behaves: anything (Opus in WebM, as in Chrome), "aac…" (AAC in MP4,
# as in Safari), "slow…" (a slow line), "worker…"/"plain…" (no pieces come to our script: recorded as it plays),
# "signin…" (refused: "Sign in to confirm you're not a bot"), "late…" (the same, but only when the video is to begin),
# "gone…" (refused: removed), "ad…" (an advertisement first), "round…" (its length said in whole seconds, one too many, as
# YouTube does).
import http.server, json, os, struct, subprocess, sys, time, urllib.parse, wave
PORT, D, LONG = int(sys.argv[1]), os.path.abspath(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 300
HERE = os.path.dirname(os.path.abspath(__file__))
R = 48000

def make():
    os.makedirs(D, exist_ok=True)
    if os.path.exists(f"{D}/index.json") and json.load(open(f"{D}/index.json"))["long"] == LONG: return
    import numpy as np
    t = np.arange(LONG * R) / R; k = np.floor(t).astype(int); x = t - k
    # each second its own pair of tones, gliding, so that any moment can be told from every other
    f, g = 350 + 41.0 * ((k * 7919) % 83), 900 + 57.0 * ((k * 104729) % 61)
    s = np.stack([0.45 * np.sin(2 * np.pi * (f * x + 60 * x * x)), 0.4 * np.sin(2 * np.pi * (g * x - 45 * x * x))], 1)
    w = wave.open(f"{D}/sound.wav", "wb"); w.setnchannels(2); w.setsampwidth(2); w.setframerate(R); w.writeframes((s * 32767).astype("<i2").tobytes()); w.close()
    ff = lambda *a: subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *a], check=True)
    pic = ["-f", "lavfi", "-i", f"testsrc=size=256x144:rate=10:duration={LONG}"]
    ff("-i", f"{D}/sound.wav", "-c:a", "libopus", "-b:a", "128k", "-f", "webm", "-dash", "1", "-cluster_time_limit", "10000", f"{D}/a.webm")
    ff(*pic, "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-b:v", "90k", "-g", "50", "-keyint_min", "50", "-f", "webm", "-dash", "1", f"{D}/v.webm")
    ff("-i", f"{D}/sound.wav", "-c:a", "aac", "-b:a", "128k", "-f", "mp4", "-movflags", "+delay_moov+default_base_moof", "-frag_duration", "10000000", f"{D}/a.mp4")
    ff(*pic, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-b:v", "90k", "-g", "50", "-keyint_min", "50", "-sc_threshold", "0", "-f", "mp4", "-movflags", "+frag_keyframe+empty_moov+default_base_moof", f"{D}/v.mp4")
    ff(*pic, "-i", f"{D}/sound.wav", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-b:v", "90k", "-c:a", "libopus", "-b:a", "128k", f"{D}/whole.webm")
    ff("-f", "lavfi", "-i", "color=c=0x803020:size=256x144:rate=10:duration=6", "-f", "lavfi", "-i", "sine=frequency=3000:duration=6", "-c:v", "libvpx-vp9", "-b:v", "50k", "-c:a", "libopus", "-t", "6", f"{D}/ad.webm")
    idx = {"long": LONG}
    for n in ("a", "v"):
        idx[n + ".webm"], idx[n + ".mp4"] = webm(f"{D}/{n}.webm"), mp4(f"{D}/{n}.mp4")
    json.dump(idx, open(f"{D}/index.json", "w"))
# where each piece begins (s) and lies in the file: { head: bytes, pieces: [[t, from, to], …] }
def webm(p):
    b = open(p, "rb").read(); at = [i for i in range(len(b) - 4) if b[i:i+4] == b"\x1f\x43\xb6\x75"]; out = []
    def num(i):
        n = 1
        while not b[i] & (0x80 >> (n - 1)): n += 1
        return int.from_bytes(b[i:i+n], "big") & ((1 << 7 * n) - 1), i + n
    for i in at:
        size, j = num(i + 4); assert b[j] == 0xE7; s, k = num(j + 1); out.append([int.from_bytes(b[k:k+s], "big") / 1000, i, j + size])
    return {"head": at[0], "pieces": out}
def mp4(p):
    b = open(p, "rb").read(); at, out, head, scale, t = 0, [], 0, 1, 0
    while at < len(b):
        n, = struct.unpack(">I", b[at:at+4]); name = b[at+4:at+8]
        if name == b"moov": head = at + n; i = b.find(b"mdhd", at); scale = struct.unpack(">I", b[i+16:i+20])[0]
        if name == b"moof": i = b.find(b"tfdt", at); t = int.from_bytes(b[i+8:i+16], "big") / scale if b[i+4] == 1 else int.from_bytes(b[i+8:i+12], "big") / scale; start = at
        if name == b"mdat": out.append([t, start, at + n])
        at += n
    return {"head": head, "pieces": out}

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self):
        u = urllib.parse.urlparse(self.path); q = dict(urllib.parse.parse_qsl(u.query))
        kinds = {".js": "text/javascript", ".html": "text/html; charset=utf-8", ".json": "application/json", ".webm": "video/webm", ".mp4": "video/mp4"}
        f = {"/iframe_api.js": f"{HERE}/player.js", "/embed.html": f"{HERE}/embed.html"}.get(u.path) or f"{D}/{os.path.basename(u.path)}"
        if not os.path.isfile(f): self.send_response(404); self.send_header("Content-Length", "0"); self.end_headers(); return
        b = open(f, "rb").read(); code = 200; more = []
        if "from" in q: b = b[int(q["from"]):int(q["to"])]
        elif self.headers.get("Range"):
            x, y = self.headers["Range"][6:].split("-"); x = int(x or 0); y = int(y) if y else len(b) - 1; more = [("Content-Range", f"bytes {x}-{y}/{len(b)}")]; b = b[x:y+1]; code = 206
        self.send_response(code); self.send_header("Content-Type", kinds.get(os.path.splitext(f)[1], "application/octet-stream")); self.send_header("Content-Length", str(len(b)))
        self.send_header("Accept-Ranges", "bytes"); self.send_header("Cache-Control", "no-store"); [self.send_header(*h) for h in more]; self.end_headers()
        speed = float(q.get("speed", 0))   # KB/s
        try:
            for i in range(0, len(b), 16384):
                self.wfile.write(b[i:i+16384])
                if speed: time.sleep(16 / speed)
        except OSError: pass
make()
print(f"the stand-in is at http://localhost:{PORT}", flush=True)
http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
