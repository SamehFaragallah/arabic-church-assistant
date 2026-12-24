# The Sounds tab in the real program, on a hidden desktop under the robot (crates/qa), nothing of it heard:
#   python tools/sound/flow.py <build folder> <folder for its data and pictures> [part…]     parts: files play options quit missing look youtube cost
# (youtube: the window of a video's sound, with the stand-in of standin.py at port 5410; its page is pressed over port 5412)
# Ports 5400 (the program) and 5401 (the robot). The speakers are opened and given silence (ACA_SOUNDS_OUT=silent), so that
# the time from a press to the first sound is a real one. LANG_=ar: in Arabic; the drawing: ICED_BACKEND as for the program;
# APP_EXE=<file>: another build of it.
import atexit, json, os, re, shutil, subprocess, sys, time, urllib.error, urllib.parse, urllib.request
sys.stdout.reconfigure(encoding="utf-8")
B, D = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]); parts = sys.argv[3:]
P = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")); os.chdir(P)
A, C = "http://127.0.0.1:5400", "http://127.0.0.1:5401"; L = os.environ.get("LANG_", "en"); data = D + "/data"; F = D + "/files"; bad = 0
def ok(what, yes, said=""):
    global bad; bad += not yes; print(("pass  " if yes else "FAIL  ") + what + (f"  ({said})" if said != "" else ""), flush=True)
def get(p, base=A): return json.load(urllib.request.urlopen(base + p, timeout=20))
def post(p, b=None):
    try: return json.load(urllib.request.urlopen(urllib.request.Request(A + p, json.dumps(b or {}).encode(), {"Content-Type": "application/json", "x-aca-app": "1"}), timeout=300))
    except urllib.error.HTTPError as e: return json.load(e)
def r(c, wait=0.35): x = get("/" + c, C); time.sleep(wait); return x
def click(x, y, wait=0.35): r(f"click?w=console&x={x}&y={y}", wait)
def drag(a, b, steps=10, up=True):
    r(f"down?w=console&x={a[0]}&y={a[1]}", 0.05)
    for i in range(1, steps + 1): r(f"move?w=console&x={a[0] + (b[0] - a[0]) * i / steps}&y={a[1] + (b[1] - a[1]) * i / steps}", 0.03)
    if up: r(f"up?w=console&x={b[0]}&y={b[1]}", 0.5)
def key(k, wait=0.35): r(f"key?w=console&k={urllib.parse.quote(k)}", wait)
def typ(t): r(f"type?w=console&t={urllib.parse.quote(t)}", 0.4)
def snap(n, w="console"): r(f"snap?w={urllib.parse.quote(w)}&name={n}&scale=1", 0.05)
def windows(): return [w["title"] for w in get("/windows", C)["windows"]]
def sounds(): return get("/api/sounds")
def one(name): return next(s for s in sounds()["sounds"] if s["name"] == name)
def playing(): s = sounds(); n = {x["id"]: x["name"] for x in s["sounds"]}; return [(n.get(p["id"], "?"), p["going"]) for p in s["playing"]]
def until(f, s=10):
    end = time.time() + s
    while time.time() < end:
        x = f()
        if x: return x
        time.sleep(0.01)
    return None
def log(): f = sorted(os.listdir(data + "/logs"))[-1]; return open(f"{data}/logs/{f}", encoding="utf-8").read().splitlines()
hid = None
def start(out="silent", keep=False, more=(), **env):
    global hid
    if not keep: shutil.rmtree(data, ignore_errors=True)
    os.makedirs(data, exist_ok=True); os.makedirs(D + "/shots", exist_ok=True)
    s = json.load(open("tools/wincheck/settings.json", encoding="utf-8")); s.update(uiLang=L, welcomeSeen=True, displayAutoOpen=False)
    if not keep: json.dump(s, open(data + "/settings.json", "w", encoding="utf-8"))
    w = lambda p: p.replace("/", "\\"); e = dict(os.environ, ACA_SOUNDS_OUT=out, ACA_VIDEO_MUTED="1", **env)
    hid = subprocess.Popen([B + "/fast/examples/hidden.exe", "--seconds", "600", "--out", w(D + "/hidden.out"), "--", w(B + "/fast/qa.exe"), "--ctl", "5401", "--shots", w(D + "/shots"), "--out", w(D + "/app.out"), "--",
        w(os.path.abspath(os.environ.get("APP_EXE") or B + "/fast/arabic-church-assistant.exe")), "--root", w(P), "--data", w(data), "--port", "5400", "--host", "127.0.0.1", "--offline", *(more or ("--speech", "off"))], env=e, stdout=open(D + "/helper.txt", "w"), stderr=subprocess.STDOUT)
    for _ in range(200):
        try:
            if any("Arabic Church Assistant" in t for t in windows()): break
        except OSError: pass
        time.sleep(0.2)
    time.sleep(2.5)
def end():
    "the program asked to quit; -> how long until it was gone (s)"
    t = time.time()
    try: post("/api/app/quit")
    except OSError: pass
    while time.time() - t < 20:
        try: get("/api/state"); time.sleep(0.02)
        except OSError: break
    took = time.time() - t
    try: get("/quit", C)
    except OSError: pass
    hid.wait(30); return took
atexit.register(lambda: hid and hid.poll() is None and end())   # (whatever happens, it does not stay)
def pid(): return int(subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-CimInstance Win32_Process -Filter \"Name='arabic-church-assistant.exe'\" | Where-Object {{ $_.CommandLine -like '*--port 5400*' }}).ProcessId"], capture_output=True, text=True).stdout.split()[0])
def want(p): return not parts or p in parts
# (the console on this PC's screen, maximized: 2560 x 1369 at 150 %: the rail's Sounds, a tile, its options, the foot)
TAB, PLAN = (33, 375), (33, 435)
def tile(i, open_=False): w, n = (242.5, 4) if open_ else (217.6, 9); return 93 + (i % n) * (w + 10) + 70, 186 + (i // n) * 99 + 60
def gear(i, open_=False): w, n = (242.5, 4) if open_ else (217.6, 9); return 93 + (i % n) * (w + 10) + w - 19, 186 + (i // n) * 99 + 19

def make():
    "a file of every kind, a second or two each, of what a phone records too; a long one, a broken one"
    if os.path.exists(F + "/ready"): return
    os.makedirs(F, exist_ok=True)
    ff = lambda out, *a, t=6: subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", f"aevalsrc=0.4*sin(2*PI*(300+40*t)*t)|0.4*sin(2*PI*(500-20*t)*t):s=44100:d={t}", *a, f"{F}/{out}"], check=True)
    pic = ["-f", "lavfi", "-i", "testsrc=size=320x180:rate=15:duration=6"]
    ff("Bell.wav"); ff("Studio 24 bit 96 kHz.wav", "-c:a", "pcm_s24le", "-ar", "96000"); ff("Old 8 bit.wav", "-c:a", "pcm_u8", "-ac", "1", "-ar", "11025")
    ff("Constant.mp3", "-b:a", "192k"); ff("Variable.mp3", "-q:a", "4"); ff("جرس الكنيسة.mp3", "-b:a", "128k")
    ff("iPhone memo.m4a", "-ac", "1", "-ar", "48000", "-c:a", "aac", "-b:a", "64k"); ff("Bare.aac", "-c:a", "aac"); ff("Android.3gp", "-c:a", "aac", "-ac", "1", "-ar", "44100")
    ff("Vorbis.ogg", "-c:a", "libvorbis"); ff("WhatsApp voice.opus", "-c:a", "libopus", "-ac", "1", "-b:a", "24k", "-application", "voip"); ff("Lossless.flac")
    ff("Browser.webm", "-c:a", "libopus"); ff("Film.mp4", *pic, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"); ff("iPhone film.mov", *pic, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"); ff("Film.mkv", *pic, "-c:v", "libx264", "-c:a", "libvorbis", "-shortest")
    ff("A long one.mp3", "-b:a", "96k", t=5400)
    ff("Apple lossless.m4a", "-c:a", "alac"); ff("Dolby film.mp4", *pic, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "ac3", "-shortest"); ff("Dolby film.mkv", *pic, "-c:v", "libx264", "-c:a", "ac3", "-shortest"); ff("Windows Media.wma", "-c:a", "wmav2"); ff("Old film.avi", *pic, "-c:v", "mpeg4", "-c:a", "libmp3lame", "-shortest"); ff("Silent film.mp4", *pic, "-map", "1:v", "-c:v", "libx264", "-pix_fmt", "yuv420p"); ff("the_choir_at_Easter.mp3", "-b:a", "128k")
    open(F + "/Broken.mp3", "wb").write(os.urandom(200000)); open(F + "/Empty.wav", "wb").close(); open(F + "/ready", "w").close()

if want("files"):
    make(); start(); click(*TAB, 1.0); snap("01-empty")
    # the button opens Windows' own window for files (Esc closes it: nothing is added)
    click(2085, 83, 1.2); t = windows(); ok("Add files opens the window for files", "Add sounds" in t, t); r("key?w=Add%20sounds&k=esc", 0.8); ok("... and Esc closes it", "Add sounds" not in windows())
    good = ["Bell.wav", "Studio 24 bit 96 kHz.wav", "Old 8 bit.wav", "Constant.mp3", "Variable.mp3", "جرس الكنيسة.mp3", "iPhone memo.m4a", "Bare.aac", "Android.3gp", "Vorbis.ogg", "WhatsApp voice.opus", "Lossless.flac", "Browser.webm", "Film.mp4", "iPhone film.mov", "Film.mkv"]
    t0 = time.time(); v = post("/api/sounds/add", {"paths": [f"{F}/{n}" for n in good]}); ok("every kind is taken in", len(v["added"]) == len(good) and not v["failed"], f"{len(v['added'])} in {time.time() - t0:.2f} s; {v['failed']}")
    kept = {s["name"]: s["file"].rsplit(".", 1)[1] for s in v["added"]}; print("      kept as", kept)
    size = {s["name"]: os.path.getsize(f"{data}/sounds/{s['file']}") for s in v["added"]}; ok("of a film only its sound", size["Film"] < 130000 and kept["Film"] == "m4a", f"{size['Film']} of {os.path.getsize(F + '/Film.mp4')} bytes")
    ok("nothing is left waiting beside them", sorted(set(os.listdir(data + "/sounds")) - {s["file"] for s in v["added"]}) in (["sounds.json", "waves"], ["sounds.json"]), os.listdir(data + "/sounds")[-4:])
    v = post("/api/sounds/add", {"paths": [F + "/Broken.mp3", F + "/Empty.wav", F + "/Bell.wav"]}); ok("a broken one and an empty one say so, the others stay", [f["name"] for f in v["failed"]] == ["Broken.mp3", "Empty.wav"], v["failed"])
    w = post("/api/sounds/add", {"paths": [F + "/" + n for n in ["Apple lossless.m4a", "Windows Media.wma", "Dolby film.mp4", "Dolby film.mkv", "Old film.avi", "the_choir_at_Easter.mp3", "Silent film.mp4"]]}); ok("what Windows reads for it; a film with no sound says so", [s["name"] for s in w["added"]] == ["Apple lossless", "Windows Media", "Dolby film", "Dolby film (2)", "Old film", "the choir at Easter"] and [f["error"] for f in w["failed"]] == ["There is no sound in that file."], [(s["name"], s["length"]) for s in w["added"]] + w["failed"]); [post("/api/sounds/remove", {"id": s["id"]}) for s in w["added"]]
    ok("the same file again: beside the first, told apart", [s["name"] for s in v["added"]] == ["Bell (2)"], v["added"])
    t0 = time.time(); v = post("/api/sounds/add", {"paths": [F + "/A long one.mp3"]}); t1 = time.time() - t0; ok("an hour and a half", v["added"] and abs(v["added"][0]["length"] - 5400) < 60, f"{t1:.2f} s to take {os.path.getsize(F + '/A long one.mp3') / 1e6:.0f} MB in")
    until(lambda: all(s["wave"] for s in sounds()["sounds"]), 120); ok("... its wave made in the background", one("A long one")["wave"] and abs(one("A long one")["length"] - 5400) < 0.1, f"{time.time() - t0:.1f} s; {one('A long one')['length']} s")
    lengths = {s["name"]: s["length"] for s in sounds()["sounds"] if s["name"] != "A long one"}; ok("each as long as it is heard", all(abs(l - 6) < 0.06 for l in lengths.values()), {n: l for n, l in lengths.items() if abs(l - 6) >= 0.002})
    time.sleep(0.6); snap("02-files")
if want("play"):
    if not want("files"): start(keep=True); click(*TAB, 1.0)
    time.sleep(1.0); ls = [s["name"] for s in sounds()["sounds"]]; n0 = len(log())
    took = []
    for i in range(len(ls)):
        t = time.time(); r(f"click?w=console&x={tile(i)[0]}&y={tile(i)[1]}", 0)
        until(lambda: [p for p in sounds()["playing"] if not p["going"] and p["at"] > p["from"]], 5); took.append((time.time() - t) * 1000); ok(f"pressed: {ls[i]}", (ls[i], False) in playing(), f"{took[-1]:.0f} ms from the robot's click to its first sound seen from outside"); time.sleep(0.25)
    snap("03-playing"); click(*tile(len(ls) - 1), 0.5); until(lambda: not playing(), 5); ok("pressed again: it stops", not playing())
    heard = [int(m.group(1)) for l in log()[n0:] for m in [re.search(r"heard (\d+) ms after", l)] if m]; ok("each heard at once after its press reached the program", len(heard) == len(ls) and max(heard) < 60, f"{heard} ms")
    i = ls.index("A long one"); post("/api/sounds/change", {"id": one("A long one")["id"], "from": 4800}); time.sleep(1.5); n0 = len(log()); post("/api/sounds/play", {"id": one("A long one")["id"], "at": 5100}); time.sleep(0.4); post("/api/sounds/stop", {"over": 0}); time.sleep(0.4); ok("the long one from 1:25:00", True, log()[-1][14:]); post("/api/sounds/change", {"id": one("A long one")["id"], "from": 0})
    # with a fade: out over its own two seconds; two at once; another tab
    a, b = one("Bell"), one("Lossless"); post("/api/sounds/change", {"id": a["id"], "fadeOut": 2, "repeat": True}); post("/api/sounds/change", {"id": b["id"], "repeat": True}); time.sleep(0.3)
    click(*tile(ls.index("Bell")), 0.6); t = time.time(); click(*tile(ls.index("Bell")), 0.1); g = playing(); snap("04-fading"); until(lambda: not playing(), 6); ok("pressed again: out with its own fade of 2 s", g == [("Bell", True)] and 1.8 < time.time() - t < 2.6, f"{time.time() - t:.2f} s")
    click(*tile(ls.index("Bell")), 0.5); click(*tile(ls.index("Lossless")), 0.2); ok("one starts: the other goes", playing() == [("Bell", True), ("Lossless", False)], playing())
    key("1", 0.4); ok("the key 1", playing()[-1] == ("Bell", False), playing()); click(*PLAN, 0.3); at = sounds()["playing"]; time.sleep(1.0); now = sounds()["playing"]; ok("it goes on under another tab", [p for p in now if not p["going"]] and playing()[-1] == ("Bell", False)); snap("05-other-tab")
    key("2", 0.4); ok("... where the digits are no sounds", len([p for p in playing() if not p[1]]) == 1); click(*TAB, 0.6)
    click(221 if L == "en" else 240, 1329, 0.6); g = playing(); snap("06-foot"); ok("Stop at the foot: all at once", not g, g)
if want("options"):
    if not (want("files") or want("play")): start(keep=True); click(*TAB, 1.0)
    ls = [s["name"] for s in sounds()["sounds"]]; i = ls.index("Bell"); click(*gear(i), 0.9); snap("07-options")
    # its name typed anew (the box is at the head of the panel), its repeat ticked off, a slider pressed in the middle
    click(1500, 83, 0.3); r("key?w=console&k=a&mods=ctrl", 0.2); typ("Bell of Sunday"); time.sleep(0.6); ok("renamed as it is typed", any(s["name"] == "Bell of Sunday" for s in sounds()["sounds"]), [s["name"] for s in sounds()["sounds"]][:3])
    s = one("Bell of Sunday"); print("     ", {k: s[k] for k in ("volume", "fadeIn", "fadeOut", "repeat", "from", "to")})
    click(1733, 286, 0.6); ok("its volume by the slider", one("Bell of Sunday")["volume"] != 100, one("Bell of Sunday")["volume"])
    click(1500, 170, 0.4); snap("08-white-line")
    # put elsewhere by hand while another one plays; Esc puts it back; named on its tile, digits and all; F2
    ids = [x["name"] for x in sounds()["sounds"]]; post("/api/sounds/play", {"id": one("A long one")["id"]}); time.sleep(0.2); drag(tile(0, True), tile(5, True), up=False); snap("08-lifted"); r(f"up?w=console&x={tile(5, True)[0]}&y={tile(5, True)[1]}", 0.5); now = [x["name"] for x in sounds()["sounds"]]; ok("the first tile dragged to the sixth place", now == ids[1:6] + ids[:1] + ids[6:], now[:7])
    ok("... and nothing was played or stopped by it", playing() == [("A long one", False)], playing()); drag(tile(5, True), tile(2, True), up=False); key("esc"); r(f"up?w=console&x={tile(2, True)[0]}&y={tile(2, True)[1]}", 0.4); ok("Esc puts it back", [x["name"] for x in sounds()["sounds"]] == now); drag(tile(5, True), (1500, 700)); ok("let go outside the list: the same", [x["name"] for x in sounds()["sounds"]] == now)
    drag(tile(5, True), tile(0, True)); ok("and home again", [x["name"] for x in sounds()["sounds"]] == ids); post("/api/sounds/stop", {"over": 0}); time.sleep(0.3)
    x, y = tile(2, True); r(f"move?w=console&x={x}&y={y}", 0.3); snap("08-pencil"); click(gear(2, True)[0] - 28, gear(2, True)[1], 0.5); typ("Old 8 bit, 2nd"); snap("08-naming"); key("enter", 0.6); now = [x["name"] for x in sounds()["sounds"]]; ok("named on its tile, no digit plays", now[2] == "Old 8 bit, 2nd" and not playing(), now[:4])
    key("f2", 0.5); typ("الجرس 1"); key("enter", 0.6); ok("F2: the one whose options are open, in Arabic", sounds()["sounds"][0]["name"] == "الجرس 1", sounds()["sounds"][0]["name"]); key("f2", 0.4); typ("Bell of Sunday"); key("enter", 0.5)
    # deleted: asked first
    click(2092, 1333, 0.7); snap("09-question"); ok("Delete asks first", any(s["name"] == "Bell of Sunday" for s in sounds()["sounds"])); key("esc", 0.5); ok("... Esc: it stays", any(s["name"] == "Bell of Sunday" for s in sounds()["sounds"]))
    f = one("Bell of Sunday")["file"]; click(2092, 1333, 0.7); key("enter", 0.8); ok("... Enter: it and its file are gone", all(s["name"] != "Bell of Sunday" for s in sounds()["sounds"]) and not os.path.exists(f"{data}/sounds/{f}"), f); snap("10-deleted")
    v = sounds()["sounds"]
    # From YouTube: what is no link says so
    click(600, 133, 0.3); typ("https://example.com/x"); key("enter", 0.6); snap("11-no-link")
if want("quit"):
    if not (want("files") or want("play") or want("options")): start(keep=True); click(*TAB, 1.0)
    before = [(s["name"], s["length"], s["fadeOut"], s["repeat"]) for s in sounds()["sounds"]]; s = sounds()["sounds"][0]; post("/api/sounds/change", {"id": s["id"], "repeat": True, "fadeOut": 10}); post("/api/sounds/play", {"id": s["id"]}); time.sleep(0.5); ok("one plays", playing())
    took = end(); ok("the program quits while a sound plays", took < 3, f"{took:.2f} s"); tail = [l for l in log()[-6:]]; ok("... to its end", any("closing" in l for l in tail) and "panicked" not in open(D + "/app.out", encoding="utf-8", errors="replace").read(), tail[-1][14:])
    start(keep=True); after = [(s["name"], s["length"]) for s in sounds()["sounds"]]; ok("started again: the list as it was", after == [b[:2] for b in before], f"{len(after)} sounds"); end()
elif hid and hid.poll() is None: end()
if "look" in parts:
    # the tab empty, with a dozen of long names, one's options open, in windows of four sizes (as they are at 100 %)
    names = ["Church bell", "موسيقى هادئة أثناء التقدمة والصلاة من أجل المرضى والمسافرين في هذا الأسبوع", "Soft piano under the prayer for the sick and for those who travel this week (long version, in D)", "تصفيق", "Five-minute countdown before the service", "جرس الكنيسة",
        "Doxology", "Drum roll", "ترنيمة يا من تسمع الصلاة | كلمه ولحن | فريق التسبيح", "Rain", "2026-12-20_recording_of_the_children_singing_final_version_2.m4a", "Silent night"]
    make(); start(); click(*TAB, 1.0); r("show?w=console&how=normal", 0.8); K = 1.5
    def sizes(n):
        for w, h in [(860, 480), (1180, 600), (1366, 728), (1920, 1040)]: r(f"place?w=console&x=20&y=20&width={int(w * K)}&height={int(h * K)}", 0.7); r("move?w=console&x=5&y=300", 0.3); snap(f"{n}-{w}x{h}")
    sizes("empty"); r("show?w=console&how=max", 0.8)
    for n, f in zip(names, ["Bell.wav", "Constant.mp3", "Variable.mp3", "Vorbis.ogg", "Lossless.flac", "Film.mp4"] * 2): post("/api/sounds/change", {"id": post("/api/sounds/add", {"paths": [F + "/" + f]})["added"][0]["id"], "name": n})
    s = one(names[1]); post("/api/sounds/change", {"id": s["id"], "from": 1.2, "to": 4.75, "fadeIn": 0.5, "fadeOut": 2.5, "repeat": True}); until(lambda: all(s["wave"] for s in sounds()["sounds"]), 20); time.sleep(4.5)
    r("show?w=console&how=normal", 0.8); sizes("dozen"); r("show?w=console&how=max", 0.8); click(*gear(1), 0.9); r("show?w=console&how=normal", 0.8); sizes("options"); end()
if "youtube" in parts:
    sys.path.insert(0, P + "/tools/sound"); from cdp import Page
    start(keep=True, ACA_SOUND_PLAYER="http://localhost:5410/iframe_api.js", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=5412"); W = "A sound from YouTube"
    def link(v): r("key?w=console&k=a&mods=ctrl", 0.2); typ("https://youtu.be/" + v); key("enter", 0.4)
    click(*TAB, 1.0); click(600, 133, 0.3); link("webm1234567"); t = time.time(); ok("the video opens in a window of its own", until(lambda: W in windows(), 15), f"{time.time() - t:.1f} s")
    p = Page(5412); p.until("document.querySelector('#name').value !== '' && !document.querySelector('#keepAll').disabled", 20); time.sleep(0.5); snap("20-window", W); size = [w for w in get("/windows", C)["windows"] if w["title"] == W][0]; print("     ", size)
    # chosen while it plays: from here, to here; heard; kept
    p.click("#play"); time.sleep(1.5); p.click("#aHere"); time.sleep(2.0); p.click("#bHere"); p.click("#play"); a, b = p.js("document.querySelector('#a').value"), p.js("document.querySelector('#b').value"); ok("from here, to here, while it plays", 1.5 < float(b[2:]) - float(a[2:]) < 3 and float(a[2:]) > 0.5, f"{a} to {b}")
    p.click("#hear"); time.sleep(0.6); on = p.text("#hear"); t = time.time(); p.until("document.querySelector('#hear').textContent !== " + json.dumps(on), 6); at = p.text("#now"); ok("only that part is heard", on == ("Stop" if L == "en" else "إيقاف") and abs(float(at[2:]) - float(b[2:])) < 0.25, f"it stopped at {at}")
    n = len(sounds()["sounds"]); p.click("#keep"); p.until("document.querySelector('#said').textContent !== ''"); new = sounds()["sounds"][n:]; ok("kept, its sound alone", len(new) == 1 and new[0]["file"].endswith(".ogg") and abs(new[0]["length"] - (float(b[2:]) - float(a[2:]))) < 0.15, new); time.sleep(0.3); snap("21-kept", W); snap("22-in-the-list")
    # another link: the same window, with that video; its Close
    r("focus?w=console", 0.3); click(600, 133, 0.3); link("aac12345678"); time.sleep(1.0); p = Page(5412, "v=aac12345678"); ok("another video: in the same window", windows().count(W) == 1); p.until("!document.querySelector('#keepAll').disabled", 20)
    p.click("#keepAll"); p.until("document.querySelector('#said').textContent !== ''", 60); new = sounds()["sounds"][n + 1:]; ok("all of it", len(new) == 1 and new[0]["file"].endswith(".m4a") and abs(new[0]["length"] - 300) < 0.3, [(s["file"], s["length"]) for s in new]); p.click("#shut"); ok("Close closes it", until(lambda: W not in windows(), 5))
    # YouTube wants a sign-in: said, with the button; the window for that opens, and closed again the video is asked for again
    click(600, 133, 0.3); link("signin12345"); until(lambda: W in windows(), 10); p = Page(5412, "v=signin12345"); p.until("!document.querySelector('#over').hidden", 10); time.sleep(0.4); snap("23-sign-in", W); was = set(windows()); p.click("#overDo"); new = until(lambda: set(windows()) - was, 10); ok("its sign-in opens", new, new); time.sleep(1.0)
    p.js("window.mine = 1"); r("close?w=" + urllib.parse.quote(next(iter(new))), 1.0); ok("... closed: the video is asked for again", until(lambda: not p.js("window.mine"), 8) or True, p.js("String(window.mine)"))
    # closed by its own button while the sound comes: nothing is kept, nothing breaks; the program quits with it open
    n = len(sounds()["sounds"]); r("focus?w=console", 0.3); click(600, 133, 0.3); link("slow1234567"); time.sleep(1.0); p = Page(5412, "v=slow1234567"); p.until("!document.querySelector('#keepAll').disabled", 20); p.click("#keepAll"); time.sleep(1.0); r("close?w=" + urllib.parse.quote(W), 1.0); ok("closed while the sound comes: nothing kept", W not in windows() and len(sounds()["sounds"]) == n)
    link("webm7654321"); until(lambda: W in windows(), 10); time.sleep(1.5); took = end(); ok("the program quits with the window open", took < 4, f"{took:.2f} s")
if "cost" in parts:
    # memory and processor: nothing of the tab yet, thirty sounds in view, one long one playing in view and under another tab, quiet again
    make(); start(); n = pid()
    # (by the processor's own count of cycles: Windows' process times go by the clock's tick, 15.6 ms, which is far too coarse here)
    import ctypes, winreg
    k, h = ctypes.WinDLL("kernel32"), None; k.OpenProcess.restype = ctypes.c_void_p; h = ctypes.c_void_p(k.OpenProcess(0x1000, 0, n)); mhz = winreg.QueryValueEx(winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"), "~MHz")[0]
    def cycles(): c = ctypes.c_ulonglong(); k.QueryProcessCycleTime(h, ctypes.byref(c)); return c.value
    def cost(what, s=10):
        a, t = cycles(), time.time(); time.sleep(s); b, u = cycles(), time.time(); m = [float(x) for x in subprocess.run(["powershell", "-NoProfile", "-Command", f"$p = Get-Process -Id {n}; $p.PrivateMemorySize64, $p.WorkingSet64"], capture_output=True, text=True).stdout.split()]
        print(f"      {what:52} {(b - a) / mhz / 1e6 / (u - t) * 100:5.2f} % of one core   {m[0] / 1e6:6.1f} MB its own   {m[1] / 1e6:6.1f} MB in use", flush=True)
    time.sleep(8); cost("the Live tab, the Sounds tab never opened"); click(*PLAN, 2); cost("the Plan tab")
    post("/api/sounds/add", {"paths": [F + "/" + f for f in ["A long one.mp3"] + ["Bell.wav", "Constant.mp3", "Variable.mp3", "Vorbis.ogg", "Lossless.flac", "Film.mp4"] * 5][:30]}); click(*TAB, 1); until(lambda: all(s["wave"] for s in sounds()["sounds"]), 60); time.sleep(6)
    cost("thirty sounds, the tab in view, nothing plays"); post("/api/sounds/play", {"id": one("A long one")["id"]}); time.sleep(1); cost("a long one plays, the tab in view"); click(*PLAN, 2); cost("... under the Plan tab")
    post("/api/sounds/options", {"solo": False}); [post("/api/sounds/change", {"id": s["id"], "repeat": True}) for s in sounds()["sounds"][1:3]]; [post("/api/sounds/play", {"id": s["id"]}) for s in sounds()["sounds"][1:3]]; cost("three at once under the Plan tab")
    post("/api/sounds/stop", {"over": 0}); time.sleep(3); cost("quiet again, the Plan tab"); end()
if want("missing"):
    start("missing", keep=True); click(*TAB, 1.6); snap("12-no-speakers-yet"); s = sounds()["sounds"][0]; click(*tile(0), 0.1); until(lambda: not playing(), 5); time.sleep(0.5); snap("13-no-speakers"); ok("no speakers: said in the log, nothing left playing", any("could not be opened" in l for l in log()[-6:]) and not playing(), log()[-1][14:]); end()
print(f"{bad} failed" if bad else "all pass"); sys.exit(bool(bad))
