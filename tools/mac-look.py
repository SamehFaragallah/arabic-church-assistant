#!/usr/bin/env python3
"""On a Mac: the app out of dist/release's zip, opened as a person opens it but with its own scratch data, used, and looked
at (pictures in target/mac-look): does it open, hear (a sentence spoken by the Mac, through a microphone that is not there),
put the verse up, cover a second screen, play a video and come back from it, ask before it quits, and quit.
GitHub's Mac runs it (.github/workflows/mac.yml). python3 tools/mac-look.py [<zip>]"""
import glob, json, os, platform, re, shutil, subprocess, sys, threading, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT, PORT = os.path.join(ROOT, 'target', 'mac-look'), 5050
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
def pid(): return run('pgrep', '-f', 'Contents/MacOS/Arabic Church Assistant')[1].split('\n')[0]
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
               'showEnglish': True, 'displayAutoOpen': True, 'listenLang': 'auto'}, open(DATA + '/settings.json', 'w'))
    t = time.time()
    # (as the Finder does, so what the Mac allows is asked of this app and not of the terminal)
    print(run('open', '-n', '--stdout', OUT + '/said.txt', '--stderr', OUT + '/said.txt', APP, '--args', '--data', DATA, '--port', str(PORT), '--host', '127.0.0.1')[1])
    return until(lambda: get('/api/state') != {}, 60), t

shutil.rmtree(OUT, ignore_errors=True); os.makedirs(OUT)
DATA = OUT + '/data'
arch = 'AppleSilicon' if platform.machine() == 'arm64' else 'Intel'
zips = sys.argv[1:] or glob.glob(ROOT + '/dist/release/Arabic-Church-Assistant-*-macOS-%s.zip' % arch)
subprocess.run(['ditto', '-x', '-k', zips[0], OUT + '/app'], check=True)
APP = OUT + '/app/Arabic Church Assistant.app'
print(os.path.basename(zips[0]), os.path.getsize(zips[0]), 'bytes ·', run('sw_vers', '-productVersion')[1], platform.machine())
ok('its signature is right', run('codesign', '--verify', '--deep', '--strict', APP)[0] == 0)

# a microphone that is not there: what is played goes into it (BlackHole), and the leave to hear it, as a person gives it
devices = run('SwitchAudioSource', '-a')[1]
hole = 'BlackHole 2ch' in devices
if hole:
    for t in ('output', 'input'): run('SwitchAudioSource', '-t', t, '-s', 'BlackHole 2ch')
    db = os.path.expanduser('~/Library/Application Support/com.apple.TCC/TCC.db')
    print('leave for the microphone:', run('sqlite3', db, "INSERT OR REPLACE INTO access (service,client,client_type,auth_value,auth_reason,auth_version,indirect_object_identifier_type,indirect_object_identifier,flags) VALUES('kTCCServiceMicrophone','%s',0,2,3,1,0,'UNUSED',0);" % ID)[1] or 'given')
else: print('no made-up microphone here:', devices[:200])

s, t0 = start()
if not ok('it opens, its server answers', s is not None, '%.1f s' % s if s else ''):
    print(open(OUT + '/said.txt').read()[:3000]); shot('not-open'); sys.exit(1)
threading.Thread(target=listen, daemon=True).start()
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
print(run('clang', '-fobjc-arc', '-framework', 'Foundation', '-framework', 'CoreGraphics', '-framework', 'AppKit', '-o', exe, ROOT + '/tools/mac-second-screen.m')[1][-600:])
if os.path.exists(exe):
    second = subprocess.Popen([exe], stdout=open(OUT + '/second.txt', 'w'), stderr=subprocess.STDOUT)
    s = until(lambda: 'full screen on its own screen' in log(), 20)
    ok('the display covers a second screen that is plugged in', s is not None, open(OUT + '/second.txt').read().strip())
    time.sleep(3); shot('two-screens')
    n = log().count('The screens changed'); time.sleep(8)
    ok('and stays there (nothing goes round)', log().count('The screens changed') == n)

# ---- a video on the display, then the verse again
try: call('/api/video', {'action': 'play', 'id': 'aqz-KE-bpKQ', 'title': 'Big Buck Bunny'})
except OSError as e: print('video:', e)
s = until(lambda: 'view drew after' in log(), 25)
ok('a video\'s page is up in the display', s is not None)
time.sleep(9); shot('video')
print('     the video says:', [d[:200] for n, d in events if n == 'video-status'][-3:])
try: call('/api/video', {'action': 'stop'})
except OSError as e: print('video:', e)
try: print(call('/api/speech/input', {'kind': 'file', 'path': OUT + '/say.wav', 'play': False}))
except OSError as e: print('file:', e)
time.sleep(14); shot('verse-after-video')
if second:
    second.kill(); second.wait(); second = None
    s = until(lambda: log().count('in a window: there is one screen') > 1, 20)
    ok('the second screen taken away: the display is a window again', s is not None)
    time.sleep(2); shot('one-screen')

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
print('     at rest:', run('ps', '-o', '%cpu=,rss=', '-p', p)[1], '(% of one core, KB);', run('footprint', p, t=30)[1].split('\n')[0][:160])

# ---- the menu bar: Settings, and Quit asks first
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
    run('tccutil', 'reset', 'Microphone', ID); shutil.rmtree(DATA); s, _ = start('ar'); time.sleep(9); shot('microphone-asked')
    try: call('/api/app/quit', {})
    except OSError: pass
    until(lambda: pid() == '', 15)
    print('--- the second start\'s log'); print('\n'.join(l[:200] for l in log().split('\n') if re.search('icrophone|nput', l))[:1500])
for f in glob.glob(os.path.expanduser('~/Library/Logs/DiagnosticReports/*Arabic*')): bad.append('a crash report'); shutil.copy(f, OUT); print('CRASH', open(f, errors='replace').read()[:3000])
print('--- what it said'); print(open(OUT + '/said.txt', errors='replace').read()[:1500])
shutil.rmtree(OUT + '/app')
print('== %s' % ('all well' if not bad else 'NOT: ' + '; '.join(bad))); sys.exit(1 if bad else 0)
