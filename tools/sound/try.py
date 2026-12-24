# The page web/sound.html tried from end to end with the stand-in for YouTube, its presses a person's own:
#   python tools/sound/try.py <debugging port of the view> <the app's port> <the stand-in's port> <the stand-in's folder> <the app's data folder> <pictures' folder> [which…]
import json, os, subprocess, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cdp import Page
dbg, app, st, media, data, out = int(sys.argv[1]), sys.argv[2], sys.argv[3], *sys.argv[4:7]; which = sys.argv[7:]
p = Page(dbg); os.makedirs(out, exist_ok=True); bad = 0
def ok(what, yes, said=""):
    global bad; bad += not yes; print(("pass  " if yes else "FAIL  ") + what + (f"  ({said})" if said != "" else ""), flush=True)
def sounds(): return json.load(urllib.request.urlopen(f"http://127.0.0.1:{app}/api/sounds"))["sounds"]
def go(v):
    p.ask("Page.navigate", url=f"http://localhost:{app}/sound.html?v={v}&player=http://localhost:{st}/iframe_api.js"); time.sleep(0.5)
    p.until("document.readyState === 'complete'")
def val(x): return p.js(f"document.querySelector('{x}').value")
def sec(s): return sum(float(x) * 60 ** i for i, x in enumerate(reversed(s.split(":"))))
def set_time(box, s): p.click(box); p.key("a", "KeyA"); p.js(f"document.querySelector('{box}').select()"); p.type(s); p.key("Enter", vk=13); time.sleep(0.1)
def set_name(s): p.click("#name"); p.js("document.querySelector('#name').select()"); p.type(s)
def keep(button, wait=60):
    n = len(sounds()); t = time.time(); p.click(button)
    p.until("document.querySelector('#said').textContent !== ''", wait)
    return p.text("#said"), time.time() - t, sounds()[n:]
def exact(s, at, most=48):
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "compare.py"), media, os.path.join(data, "sounds", s["file"]), str(at)], capture_output=True, text=True).stdout
    offs = [int(l.split(":")[1].split()[0]) for l in r.splitlines() if "off" in l]; like = [float(l.split(",")[1].split()[0]) for l in r.splitlines() if "off" in l]
    return all(abs(o) <= most for o in offs) and min(like) > 0.9, f"{offs} frames off, {min(like)} alike, {r.splitlines()[-1].strip()}"
def want(n): return not which or n in which

if want("part"):
    go("webm1"); p.until("document.querySelector('#name').value !== ''")
    ok("the name is the video's, its length known", "Test hymn" in val("#name") and p.text("#long") == "5:00.0", p.text("#long"))
    ok("nothing plays by itself", p.text("#now") == "0:00.0")
    p.click("#video", 0.4, 0.4); time.sleep(1.5); a = sec(p.text("#now")); p.click("#video", 0.6, 0.6); time.sleep(0.5); b = sec(p.text("#now")); time.sleep(0.6); ok("a press on the picture plays, another one stops there", a > 0.4 and b >= a and sec(p.text("#now")) == b, f"{a} {b}")
    set_time("#a", "2:34.5"); set_time("#b", "2:41.2")
    ok("times typed", (val("#a"), val("#b"), p.text("#size")) == ("2:34.5", "2:41.2", "0:06.7"), f"{val('#a')} {val('#b')} {p.text('#size')}")
    set_name("جزء من الترنيمة"); s, t, new = keep("#keep")
    ok("a part never played is kept", s == "Kept in Sounds." and len(new) == 1 and abs(new[0]["length"] - 6.7) < 0.001, f"{t:.1f} s; {s}")
    ok("... with its name", new and new[0]["name"] == "جزء من الترنيمة"); ok("... exactly", *exact(new[0], 154.5)); p.shot(f"{out}/part.png")
    # another part of the same video, its ends dragged
    p.click("#line", 0.5, 0.5); time.sleep(0.6); p.click("#aHere"); x, y = p.at("#line", 0.6, 0.5); p.drag("#holdB", (x, y)); time.sleep(0.3)
    a, b = sec(val("#a")), sec(val("#b")); ok("the ends dragged", abs(a - 150) < 1.5 and abs(b - 180) < 3, f"{a} {b}")
    p.click("#bLess"); p.click("#bLess"); b2 = sec(val("#b")); ok("nudged to whole tenths", abs(b - 0.2 - b2) < 0.11, f"{b2}")
    s, t, new = keep("#keep"); a = float(p.js("0") or 0)
    ok("a second part of it", s == "Kept in Sounds." and len(new) == 1, f"{t:.1f} s, {new[0]['length'] if new else ''} s")
if want("all"):
    go("webm2"); p.until("document.querySelector('#name').value !== ''"); set_name("All of it"); p.click("#keepAll"); time.sleep(0.4); p.shot(f"{out}/all-coming.png"); t = time.time()
    p.until("document.querySelector('#said').textContent !== ''", 120); s = p.text("#said"); new = [x for x in sounds() if x["name"] == "All of it"]
    ok("all of a five-minute video", s == "Kept in Sounds." and new and abs(new[0]["length"] - 300) < 0.3, f"{time.time() - t + 0.4:.1f} s; {new[0]['length'] if new else s}")
    if new: ok("... exactly", *exact(new[0], 0))
if want("round"):
    go("round1"); p.until("document.querySelector('#name').value !== ''"); set_name("One second too many"); p.click("#keepAll"); t = time.time(); p.until("document.querySelector('#said').textContent !== ''", 60)
    s = p.text("#said"); new = [x for x in sounds() if x["name"] == "One second too many"]; ok("its length said one second too long (YouTube)", s == "Kept in Sounds." and new and abs(new[0]["length"] - 300) < 0.3, f"{time.time() - t:.1f} s; {new[0]['length'] if new else s}")
    set_name("Its end"); set_time("#a", "4:55"); s, t, new = keep("#keep"); ok("... and its last five seconds", s == "Kept in Sounds." and new and abs(new[0]["length"] - 5) < 0.3, f"{t:.1f} s; {new[0]['length'] if new else s}")
if want("aac"):
    go("aac1"); p.until("document.querySelector('#name').value !== ''"); set_name("AAC"); set_time("#a", "4:01"); set_time("#b", "4:03.3"); s, t, new = keep("#keep")
    ok("AAC in MP4, as Safari's player has it", s == "Kept in Sounds." and new and new[0]["file"].endswith(".m4a"), f"{t:.1f} s; {new[0]['file'] if new else s}")
    if new: ok("... exactly", *exact(new[0], 241))
if want("slow"):
    go("slow1"); p.until("document.querySelector('#name').value !== ''"); set_name("Slow line"); set_time("#a", "1:40"); set_time("#b", "2:00"); s, t, new = keep("#keep", 90)
    ok("over a slow line (60 KB/s)", s == "Kept in Sounds." and new and abs(new[0]["length"] - 20) < 0.01, f"{t:.1f} s; {s}")
    if new: ok("... exactly", *exact(new[0], 100))
if want("ad"):
    go("ad1"); p.until("document.querySelector('#name').value !== ''"); set_name("After the advertisement"); p.click("#play"); time.sleep(2)
    ok("an advertisement is not taken for the video", p.js("document.querySelector('#keepAll').disabled") and p.text("#long") == "5:00.0", p.text("#long"))
    p.until("!document.querySelector('#keepAll').disabled", 15); set_time("#a", "0:02"); set_time("#b", "0:05"); s, t, new = keep("#keep")
    ok("... and the video's own sound is kept", s == "Kept in Sounds." and new, s)
    if new: ok("... exactly", *exact(new[0], 2))
if want("record"):
    go("plain1"); p.until("document.querySelector('#name').value !== ''"); set_name("Recorded"); set_time("#a", "0:20"); set_time("#b", "0:24"); p.click("#keep"); time.sleep(6.5); p.shot(f"{out}/recording.png")
    p.until("document.querySelector('#said').textContent !== ''", 40); new = [x for x in sounds() if x["name"] == "Recorded"]
    ok("no pieces come: recorded as it plays", p.text("#said") == "Kept in Sounds." and new and abs(new[0]["length"] - 4) < 0.1, p.text("#said"))
    if new: ok("... to within a fifth of a second", *exact(new[0], 20, 9600))
if want("refused"):
    go("signin1"); p.until("!document.querySelector('#over').hidden", 10); p.shot(f"{out}/sign-in.png")
    ok("a sign-in asked for", "sign in" in p.text("#overSays") and p.text("#overDo") == "Sign in to YouTube", p.text("#overSays"))
    go("gone1"); p.until("!document.querySelector('#over').hidden", 10); p.shot(f"{out}/gone.png"); ok("a video that is not there", p.text("#overSays") == "This video is unavailable" and p.js("document.querySelector('#overDo').hidden"), p.text("#overSays"))
if want("late"):
    for how in ("#keep", "#keepAll", "#play"):
        go("late1"); p.until("document.querySelector('#name').value !== '' && !document.querySelector('#keepAll').disabled"); set_time("#a", "0:05"); set_time("#b", "0:08.5"); n = len(sounds()); t = time.time(); p.click(how)
        p.until("document.querySelector('#overSays').textContent.includes('sign in')", 8); time.sleep(0.5)
        ok(f"a sign-in asked for only when the video is to begin ({how})", p.text("#overDo") == "Sign in to YouTube" and not p.js("document.querySelector('#over').hidden") and p.js("document.querySelector('#keep').disabled") and p.text("#said") == "" and len(sounds()) == n, f"{time.time() - t - 0.5:.1f} s")
if want("cancel"):
    go("slow2"); p.until("document.querySelector('#name').value !== ''"); n = len(sounds()); p.click("#keepAll"); time.sleep(1.5); p.click("#overDo"); time.sleep(0.8)
    ok("cancelled: nothing kept, the page as before", len(sounds()) == n and p.js("document.querySelector('#over').hidden") and not p.js("document.querySelector('#keepAll').disabled"))
print(f"{bad} failed" if bad else "all pass"); sys.exit(bool(bad))
