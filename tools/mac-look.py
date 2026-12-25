#!/usr/bin/env python3
"""On a Mac: the app out of dist/release's zip, opened as a person opens it but with its own scratch data, used, and looked
at (pictures in target/mac-look): does it open, hear (a sentence spoken by the Mac, through a microphone that is not there),
put the verse up, cover a second screen, play a video and come back from it, ask before it quits, and quit.
GitHub's Mac runs it (.github/workflows/mac.yml). python3 tools/mac-look.py [<zip>]
On a person's own Mac:  python3 tools/mac-look.py --here [--screen] <zip>
Nothing of theirs is changed then (their sound, what they allowed, their own copy of the app and its data), the video is a real
one from YouTube, no key is pressed, and the second screen that is not there only comes with --screen.
--here --picture: only a picture on such a screen, turned and moved (half a minute, no sound)."""
import atexit, functools, glob, http.server, json, os, platform, re, shutil, socketserver, struct, subprocess, sys, threading, time, urllib.request, zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HERE = '--here' in sys.argv
OUT, PORT = os.path.join(ROOT, 'target', 'mac-look'), 5071 if HERE else 5050
T0 = time.time()
A = 'http://127.0.0.1:%d' % PORT
ID = 'io.github.samehfaragallah.arabicchurchassistant'
bad, shots = [], 0

def run(*a, t=60, **k):
    try:
        r = subprocess.run(a, capture_output=True, text=True, timeout=t, **k)
        return r.returncode, (r.stdout + r.stderr).strip()
    except (OSError, subprocess.TimeoutExpired) as e:
        return 1, str(e)
def ok(what, yes, more=''):
    print(('ok   ' if yes else 'NOT  ') + what + (' (%s)' % more if more != '' else ''), flush=True)
    if not yes: bad.append(what)
    return yes
def call(path, body=None, t=5):
    q = urllib.request.Request(A + path, None if body is None else json.dumps(body).encode(), {'content-type': 'application/json', 'x-aca-app': '1'})
    return urllib.request.urlopen(q, timeout=t).read().decode()
def get(path):
    try: return json.loads(call(path))
    except (OSError, ValueError): return {}
def until(f, s, every=.25):
    t = time.time()
    while time.time() - t < s:
        if f(): return time.time() - t
        time.sleep(every)
    return None
def log(): return ''.join(open(f, encoding='utf-8', errors='replace').read() for f in sorted(glob.glob(DATA + '/logs/*.log')))
def shot(name):
    """each screen's picture"""
    global shots
    shots += 1
    n = len(re.findall(r'Resolution:', run('system_profiler', 'SPDisplaysDataType')[1])) or 1
    files = ['%s/%02d-%s%s.png' % (OUT, shots, name, '' if i == 0 else '-screen%d' % (i + 1)) for i in range(max(n, 2 if second else 1))]
    run('screencapture', '-x', *files)
def key(k, *mods):
    return run('osascript', '-e', 'tell application "System Events" to %s%s' % (k, ' using {%s}' % ', '.join(m + ' down' for m in mods) if mods else ''))
def pid(): return run('pgrep', '-f', re.escape(APP) + '/Contents/MacOS/')[1].split('\n')[0]
events, second = [], None
def listen():
    try:
        name = ''
        for l in urllib.request.urlopen(A + '/api/events', timeout=600):
            l = l.decode('utf-8', 'replace').rstrip()
            if l.startswith('event:'): name = l[6:].strip()
            elif l.startswith('data:'): events.append((name, l[5:].strip()))
    except OSError: pass
def verse(): return get('/api/state').get('labelEn') or ''
def start(lang='en'):
    os.makedirs(DATA, exist_ok=True)
    json.dump({'settingsVersion': 5, 'uiLang': lang, 'welcomeSeen': True, 'sendReports': False, 'autoUpdate': False, 'recordService': False, 'remoteTunnel': False,
               'showEnglish': True, 'displayAutoOpen': True, 'listenLang': 'auto',
               # (a Mac cannot hear itself, so the microphone is never asked for: a person was asked again for every build)
               **({'inputKind': 'loopback'} if HERE else {})}, open(DATA + '/settings.json', 'w'))
    t = time.time()
    # (as the Finder does, so what the Mac allows is asked of this app and not of the terminal)
    print(run('open', '-n', *([] if HERE else ['--env', 'ACA_VIDEO_PLAYER=http://localhost:8123/iframe_api.js']), '--stdout', OUT + '/said.txt', '--stderr', OUT + '/said.txt', APP, '--args', '--data', DATA, '--port', str(PORT), '--host', '127.0.0.1')[1])
    return until(lambda: get('/api/state') != {}, 60), t

# a stand-in for YouTube, which asks GitHub's computers to sign in: a player with the calls web/display.html uses, and a file
# with a moving picture that the Mac makes itself (tools/mac-moving.swift)
PLAYER = """window.YT = { PlayerState: { ENDED: 0, PLAYING: 1, PAUSED: 2, BUFFERING: 3 }, Player: class {
  constructor(id, o) { const v = this.v = document.createElement('video'), say = d => o.events.onStateChange && o.events.onStateChange({ data: d, target: this });
    v.src = 'http://localhost:8123/moving.mp4'; v.loop = true; v.style.cssText = 'position:absolute;inset:0;width:100%;height:100%'; document.getElementById(id).replaceWith(v);
    v.onplaying = () => say(1); v.onpause = () => say(2); v.onloadeddata = () => o.events.onReady({ target: this }); }
  playVideo() { this.v.play().catch(e => { this.no = e.name; }); } pauseVideo() { this.v.pause(); } getPlayerState() { return this.v.readyState < 3 ? -1 : this.v.paused ? 2 : 1; }
  getCurrentTime() { return this.v.currentTime; } getDuration() { return this.v.duration; } seekTo(t) { this.v.currentTime = t; }
  setVolume(x) { this.v.volume = x / 100; } getVolume() { return this.v.volume * 100; } mute() { this.v.muted = true; } unMute() { this.v.muted = false; } isMuted() { return this.v.muted; }
  unloadModule() {} destroy() { this.v.remove(); } } };
window.onYouTubeIframeAPIReady && window.onYouTubeIframeAPIReady();"""
def stand_in():
    www = OUT + '/www'; os.makedirs(www); open(www + '/iframe_api.js', 'w').write(PLAYER)
    print(run('swiftc', '-O', '-o', OUT + '/moving', ROOT + '/tools/mac-moving.swift', t=120)[1][-400:], run(OUT + '/moving', www + '/moving.mp4')[1])
    class H(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a): pass
        # (WebKit plays a video only from a server that gives parts of a file)
        def do_GET(self):
            f = www + self.path; m = re.match(r'bytes=(\d+)-(\d*)', self.headers.get('Range') or '')
            if not m or not os.path.exists(f): return super().do_GET()
            b = open(f, 'rb').read(); a, z = int(m[1]), min(int(m[2] or len(b) - 1), len(b) - 1)
            self.send_response(206); self.send_header('Content-Type', 'video/mp4'); self.send_header('Accept-Ranges', 'bytes')
            self.send_header('Content-Range', 'bytes %d-%d/%d' % (a, z, len(b))); self.send_header('Content-Length', str(z - a + 1)); self.end_headers()
            try: self.wfile.write(b[a:z + 1])
            except OSError: pass
    class T(socketserver.ThreadingMixIn, http.server.HTTPServer): daemon_threads = True
    threading.Thread(target=T(('127.0.0.1', 8123), functools.partial(H, directory=www)).serve_forever, daemon=True).start()
def tv(n):
    """the display's picture as a TV gets it: n pictures"""
    out = []
    try:
        f = urllib.request.urlopen(A + '/display/picture', timeout=5); t = time.time()
        while len(out) < n and time.time() - t < 6:
            size = int.from_bytes(f.read(4), 'little')
            if size: out.append(f.read(size))
        return out, len(out) / (time.time() - t)
    except OSError as e: return out, str(e)

def colours(*at):
    """what the second screen shows at these places (parts of its width and height): r, g, b, all three, or . for dark"""
    f = OUT + '/look'
    run('screencapture', '-x', f + '1.png', f + '2.png'); run('sips', '-s', 'format', 'bmp', f + '2.png', '--out', f + '2.bmp')
    try: b = open(f + '2.bmp', 'rb').read()
    except OSError as e: return str(e)
    start, w, h, bits = struct.unpack('<i', b[10:14])[0], *struct.unpack('<ii', b[18:26]), struct.unpack('<H', b[28:30])[0]
    n, row = bits // 8, (w * bits // 8 + 3) & ~3
    def one(x, y):
        i = start + (int((1 - y) * (h - 1)) if h > 0 else int(y * (-h - 1))) * row + int(x * (w - 1)) * n
        return ''.join(l for l, v in zip('bgr', b[i:i + 3]) if v > 128)[::-1] or '.'
    return ' '.join(one(x, y) for x, y in at)
def picture():
    """a picture on the second screen: whole, turned, and a part of it moved (red, green / blue, white: 400 x 200)"""
    rows = b''.join(b'\0' + b''.join(bytes(((255, 0, 0) if x < 200 else (0, 255, 0)) if y < 100 else ((0, 0, 255) if x < 200 else (255, 255, 255))) for x in range(400)) for y in range(200))
    part = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    png = b'\x89PNG\r\n\x1a\n' + part(b'IHDR', struct.pack('>IIBBBBB', 400, 200, 8, 2, 0, 0, 0)) + part(b'IDAT', zlib.compress(rows)) + part(b'IEND', b'')
    try:
        urllib.request.urlopen(urllib.request.Request(A + '/api/images', png, {'x-file-name': 'four.png'}), timeout=5).read()
        put = lambda **k: call('/api/image', {'name': 'four.png', 'zoom': 1, 'x': .5, 'y': .5, **k})
        put(); time.sleep(1.5); lying = [(.25, .25), (.75, .25), (.25, .75), (.75, .75)]
        ok('a picture on the second screen', colours(*lying) == 'r g b rgb', colours(*lying)); shot('picture')
        call('/api/images/turn', {'name': 'four.png', 'turn': 1, 'zoom': 1, 'x': .5, 'y': .5}); time.sleep(1); standing = [(.43, .25), (.57, .25), (.43, .75), (.57, .75), (.2, .5)]
        ok('turned a quarter to the right', colours(*standing) == 'b r rgb g .', colours(*standing)); shot('picture-turned')
        call('/api/images/turn', {'name': 'four.png', 'turn': 0, 'zoom': 4, 'x': 0, 'y': 0}); time.sleep(.6); a = colours((.5, .5))
        for i in range(31): put(zoom=4, x=i / 30, y=i / 30); time.sleep(.033)
        time.sleep(.6); b = colours((.5, .5)); ok('and a part of it moved from one corner to the other', (a, b) == ('r', 'rgb'), '%s, %s' % (a, b))
        call('/api/clear', {})
    except OSError as e: ok('a picture on the second screen', False, e)

shutil.rmtree(OUT, ignore_errors=True); os.makedirs(OUT)
DATA = OUT + '/data'
arch = 'AppleSilicon' if platform.machine() == 'arm64' else 'Intel'
zips = [a for a in sys.argv[1:] if not a.startswith('--')] or glob.glob(ROOT + '/dist/release/Arabic-Church-Assistant-*-macOS-%s.zip' % arch)
APP = OUT + '/app/Arabic Church Assistant.app'
subprocess.run(['ditto', zips[0], APP] if zips[0].rstrip('/').endswith('.app') else ['ditto', '-x', '-k', zips[0], OUT + '/app'], check=True)
print(os.path.basename(zips[0]), os.path.getsize(zips[0]), 'bytes ·', run('sw_vers', '-productVersion')[1], platform.machine())
ok('its signature is right', run('codesign', '--verify', '--deep', '--strict', APP)[0] == 0)

# a microphone that is not there: what is played goes into it (BlackHole), and the leave to hear it, as a person gives it
devices = '(a person\'s own Mac)' if HERE else run('SwitchAudioSource', '-a')[1]
hole = 'BlackHole 2ch' in devices
if hole:
    for t in ('output', 'input'): run('SwitchAudioSource', '-t', t, '-s', 'BlackHole 2ch')
    db = os.path.expanduser('~/Library/Application Support/com.apple.TCC/TCC.db')
    print('leave for the microphone:', run('sqlite3', db, "INSERT OR REPLACE INTO access (service,client,client_type,auth_value,auth_reason,auth_version,indirect_object_identifier_type,indirect_object_identifier,flags) VALUES('kTCCServiceMicrophone','%s',0,2,3,1,0,'UNUSED',0);" % ID)[1] or 'given')
else: print('no made-up microphone here:', devices[:200])

if not HERE: stand_in()
s, t0 = start()
def leave():
    """the app is not left open on a person's Mac when this script stops halfway"""
    try: call('/api/app/quit', {})
    except OSError: pass
if HERE: atexit.register(leave)
if not ok('it opens, its server answers', s is not None, '%.1f s' % s if s else ''):
    print(open(OUT + '/said.txt').read()[:3000]); shot('not-open'); sys.exit(1)
threading.Thread(target=listen, daemon=True).start()
if '--picture' in sys.argv:
    print(run('clang', '-fobjc-arc', '-framework', 'Foundation', '-framework', 'CoreGraphics', '-framework', 'AppKit', '-o', OUT + '/second-screen', ROOT + '/tools/mac-second-screen.m')[1][-600:])
    second = subprocess.Popen([OUT + '/second-screen'], stdout=open(OUT + '/second.txt', 'w'), stderr=subprocess.STDOUT); atexit.register(second.kill)
    ok('the display covers a second screen that is plugged in', until(lambda: 'full screen on its own screen' in log(), 20) is not None)
    time.sleep(3); picture(); second.kill(); second.wait(); second = None; time.sleep(2); leave()
    ok('it quits', until(lambda: pid() == '', 15) is not None); print('== %s' % ('all well' if not bad else 'NOT: ' + '; '.join(bad))); sys.exit(1 if bad else 0)
s = until(lambda: get('/api/speech').get('state') == 'ready', 90)
sp = get('/api/speech'); ok('the speech model is ready', s is not None, '%s, %s, after %.1f s' % (sp.get('model'), sp.get('where') or sp.get('device'), time.time() - t0) if s is not None else sp)
time.sleep(3); shot('open')

# ---- it hears: a sentence said by the Mac
sentence = 'Please open your Bibles to the gospel of John, chapter three, verse sixteen.'
run('say', '-o', OUT + '/say.wav', '--file-format=WAVE', '--data-format=LEI16@16000', sentence)
heard = lambda: [json.loads(d) for n, d in list(events) if n == 'transcript']
try: print(call('/api/speech/input', {'kind': 'file', 'path': OUT + '/say.wav', 'play': False}))
except OSError as e: print('file:', e)
s = until(lambda: 'John 3:16' in verse(), 40)
ok('it hears a sound file and puts the verse up', s is not None, '%.1f s after it began; on the screen: %s' % (s or 0, verse()))
print('     heard:', ' | '.join(str(h.get('text') or h) for h in heard() if h.get('final', True))[-300:])
time.sleep(1.5); shot('verse')

# ---- a second screen: the display covers it, and goes back when it is taken away
exe = OUT + '/second-screen'
if not HERE or '--screen' in sys.argv: print(run('clang', '-fobjc-arc', '-framework', 'Foundation', '-framework', 'CoreGraphics', '-framework', 'AppKit', '-o', exe, ROOT + '/tools/mac-second-screen.m')[1][-600:])
if os.path.exists(exe):
    second = subprocess.Popen([exe], stdout=open(OUT + '/second.txt', 'w'), stderr=subprocess.STDOUT)
    atexit.register(second.kill)   # (whatever happens: it would stay on the Mac)
    s = until(lambda: 'full screen on its own screen' in log(), 20)
    ok('the display covers a second screen that is plugged in', s is not None, open(OUT + '/second.txt').read().strip())
    time.sleep(3); shot('two-screens')
    n = log().count('The screens changed'); time.sleep(8)
    ok('and stays there (nothing goes round)', log().count('The screens changed') == n)
    picture()

# ---- a video on the display, live in the preview and for a TV, then the verse again
try: call('/api/video', {'action': 'play', 'id': 'aqz-KE-bpKQ', 'title': 'A moving picture'})
except OSError as e: print('video:', e)
playing = lambda: [json.loads(d) for n, d in list(events) if n == 'video-status' and '"playing"' in d]
asks = lambda: any('"signIn":true' in d for n, d in list(events) if n == 'video-status')
s = until(lambda: len(playing()) > 1 or asks(), 25)
if asks(): print('     YouTube asks for a sign-in here: Settings in the app, then again')
ok('a video starts by itself, with its sound', bool(playing()) and s is not None and not playing()[-1].get('muted'), playing()[-1:] or [d[:200] for n, d in events if n == 'video-status'][-2:])
time.sleep(1); shot('video')
a, rate = tv(30)
ok('a TV gets its moving picture', len(a) > 10 and a[0] != a[-1], '%s pictures a second, %d bytes each' % (rate if isinstance(rate, str) else '%.0f' % rate, sum(map(len, a)) / max(1, len(a))))
for i, b in enumerate(a[:1] + a[-1:]): open('%s/tv-%d.jpg' % (OUT, i), 'wb').write(b)
print('     the video:', '\n                '.join(l[:220] for l in log().split('\n') if re.search('  video |ideo\'s view|YouTube', l))[:2500])
print('     meanwhile:', run('ps', '-o', '%cpu=', '-p', pid())[1], '% of one core;', [l for l in log().split('\n') if 'he preview' in l][-1:])
shot('video-later')
try: call('/api/video', {'action': 'stop'}); time.sleep(1); call('/api/clear', {}); call('/api/speech/input', {'kind': 'file', 'path': OUT + '/say.wav', 'play': False})
except OSError as e: print('video:', e)
s = until(lambda: 'John 3:16' in verse(), 30); time.sleep(1.5)
ok('the verse comes back after it', s is not None); shot('verse-after-video')
if second:
    second.kill(); second.wait(); second = None
    s = until(lambda: log().count('in a window: there is one screen') > 1, 20)
    ok('the second screen taken away: the display is a window again', s is not None)
    time.sleep(2); shot('one-screen')
# ---- one screen, and the main window over the display: a video draws all the same (Safari's engine does not draw a page
# that is covered: the preview stood still and the video began again after 8 s, 24 Dec 2026)
drew = lambda: log().count("'s view drew")
try: call('/api/app/second-instance', {}); time.sleep(1.5); n = drew(); events.clear(); call('/api/video', {'action': 'play', 'id': 'aqz-KE-bpKQ', 'title': 'A moving picture'})
except OSError as e: print('video:', e)
s = until(lambda: drew() > n, 12)
ok('a video draws behind the main window', s is not None and s < 4, '%.1f s' % s if s is not None else 'not in 12 s')
a, rate = tv(12); ok('and moves', len(set(a)) > 5, '%d pictures, %d different' % (len(a), len(set(a)))); shot('video-behind')
try: call('/api/video', {'action': 'stop'}); time.sleep(1)
except OSError as e: print('video:', e)
print('     the screens:', '\n                  '.join(l[14:250] for l in log().split('\n') if re.search('screens|console', l))[:3000])

# ---- the microphone (what the Mac plays goes into it)
if hole:
    events.clear()
    try: call('/api/clear', {}); call('/api/speech/input', {'kind': 'mic', 'name': ''}); call('/api/listening', {'on': True})
    except OSError as e: print('mic:', e)
    time.sleep(3)
    run('say', '-o', OUT + '/say2.aiff', 'Now turn with me to the book of Romans, chapter eight, verse twenty eight.')
    run('afplay', OUT + '/say2.aiff'); s = until(lambda: 'Romans 8:28' in verse(), 20)
    ok('it hears the microphone and puts the verse up', s is not None, 'on the screen: %s' % verse())
    print('     heard:', ' | '.join(str(h.get('text') or h) for h in heard())[-300:])
    print('     kept awake:', 'yes' if 'Listening during a service' in run('pmset', '-g', 'assertions')[1] else 'NO')

# ---- at rest
p = pid(); time.sleep(4)
print('     at rest:', run('ps', '-o', '%cpu=,rss=', '-p', p)[1], '(% of one core, KB);', ' '.join(l.strip() for l in run('footprint', p, t=30)[1].split('\n') if 'ootprint' in l)[:200])

# ---- the menu bar: Settings, and Quit asks first
if not HERE:
    print('settings:', key('keystroke ","', 'command')); time.sleep(3); shot('settings'); key('keystroke "w"', 'command'); time.sleep(1)
    print('quit:', key('keystroke "q"', 'command')); time.sleep(2)
    ok('⌘Q asks first', pid() == p and p != ''); shot('quit-asked')
    key('key code 53'); time.sleep(1)
    print('menus:', run('osascript', '-e', 'tell application "System Events" to tell process "Arabic Church Assistant" to get name of every menu bar item of every menu bar')[1])

try: call('/api/app/quit', {})
except OSError: pass
ok('it quits', until(lambda: pid() == '', 15) is not None)

# ---- the Mac's own question about the microphone, at a first start
if hole:
    run('tccutil', 'reset', 'Microphone', ID); DATA = OUT + '/data-2'; s, _ = start('ar'); time.sleep(9); shot('microphone-asked')
    # (its question left without an answer: the engine goes on, is not taken for dead, and nobody is asked twice)
    time.sleep(24); dead = log().count('no answer from the speech engine')
    ok('the engine goes on while the question waits', dead == 0 and get('/api/speech').get('state') in ('ready', 'listening'), 'asked %d times' % log().count('The Mac asks whether'))
    try: call('/api/app/quit', {})
    except OSError: pass
    until(lambda: pid() == '', 15)
    print('--- the second start\'s log'); print('\n'.join(l[:200] for l in log().split('\n') if re.search('icrophone|nput', l))[:1500])
for f in glob.glob(os.path.expanduser('~/Library/Logs/DiagnosticReports/*Arabic*')):
    if os.path.getmtime(f) < T0: continue
    bad.append('a crash report'); shutil.copy(f, OUT); print('CRASH', open(f, errors='replace').read()[:3000])
print('--- what it said'); print(open(OUT + '/said.txt', errors='replace').read()[:1500])
shutil.rmtree(OUT + '/app')
print('== %s' % ('all well' if not bad else 'NOT: ' + '; '.join(bad))); sys.exit(1 if bad else 0)
