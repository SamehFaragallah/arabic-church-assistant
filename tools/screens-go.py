# A screen that goes out and comes back a second later, with the real program on hidden desktops: once the screens are at
# rest the display is there to be seen and fills its screen (24 Dec 2026: it stayed hidden for good when the screen came
# back while the display was being made again). This PC's two real screens stay as they are; the program is told that one
# is out (ACA_TEST_SCREENS).
#   python tools/screens-go.py <first port> [<exe>] [card|processor]      36 starts, 12 at a time: the screen is back 0 to 17 ms
#   after the old display's window has gone (making the new one takes 20 ms and more): half a minute
import concurrent.futures, json, os, shutil, subprocess, sys, time, urllib.request
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
P0 = int(sys.argv[1]); exe = sys.argv[2] if len(sys.argv) > 2 else r'target\rel\fast\arabic-church-assistant.exe'; by = sys.argv[3] if len(sys.argv) > 3 else 'card'
VERSE = json.load(open(r'tools\wincheck\verse.json', encoding='utf-8')); TOP = r'target\rel\go-%s-%s' % (os.path.splitext(os.path.basename(exe))[0], by); shutil.rmtree(TOP, ignore_errors=True)
def once(i):
    out, P, D = .0005 * i, P0 + 2 * i, r'%s\%02d' % (TOP, i); A, C = 'http://127.0.0.1:%d' % P, 'http://127.0.0.1:%d' % (P + 1); os.makedirs(D + r'\data'); os.makedirs(D + r'\shots')
    s = json.load(open(r'tools\wincheck\settings.json', encoding='utf-8')); s.pop('consoleDisplayId', None); s.update(uiLang='en', displayAutoOpen=True, sendReports=False, autoUpdate=False, remoteTunnel=False)
    json.dump(s, open(D + r'\data\settings.json', 'w', encoding='utf-8')); F = os.path.abspath(D + r'\screens.txt')
    def plug(which):
        for _ in range(200):
            try:
                with open(F, 'w') as f: f.write(which)
                return
            except OSError: time.sleep(.001)       # (the program is reading it)
    plug('1 2'); env = dict(os.environ, ACA_TEST_SCREENS=F, **({'ICED_BACKEND': 'tiny-skia'} if by == 'processor' else {}))
    h = subprocess.Popen([r'target\rel\fast\examples\hidden.exe', '--seconds', '60', '--out', D + r'\hidden.txt', '--', r'target\rel\fast\qa.exe', '--ctl', str(P + 1), '--shots', D + r'\shots', '--out', D + r'\app.txt', '--',
                          exe, '--root', '.', '--data', D + r'\data', '--port', str(P), '--host', '127.0.0.1', '--offline', '--speech', 'off'], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    def post(p, b): urllib.request.urlopen(urllib.request.Request(A + p, json.dumps(b).encode(), {'content-type': 'application/json', 'x-aca-app': '1'}), timeout=5).read()
    def display():
        try: return next(w['rect'] for w in json.loads(urllib.request.urlopen(C + '/windows', timeout=5).read())['windows'] if 'Display' in w['title'])
        except (StopIteration, OSError, ValueError): return None
    try:
        t = time.time()
        while not display() and time.time() - t < 30: time.sleep(.1)
        time.sleep(1.5); full = display(); post('/api/show', VERSE); plug('1'); t = time.time()
        while display() == full and time.time() - t < 5: pass
        time.sleep(out); plug('1 2'); time.sleep(3.2); now = display()
        urllib.request.urlopen(C + '/snap?w=display&name=display&scale=0.3', timeout=5).read() if now else None
    finally:
        try: post('/api/app/quit', {})
        except OSError: pass
        try: h.wait(15)
        except subprocess.TimeoutExpired: h.kill()
    log = ''.join(open(D + r'\data\logs' + '\\' + f, encoding='utf-8').read() for f in os.listdir(D + r'\data\logs')).split('\n')
    sec = lambda l: sum(float(x) * k for x, k in zip(l.split()[0].split(':'), (3600, 60, 1))); at = [sec(l) for l in log if 'The display window was opened' in l]
    said = [l[13:].strip() for l in log if any(w in l for w in ('was hidden', 'ERROR', 'panick', 'keep changing'))]
    return out, full, now, [round(b - a, 2) for a, b in zip(at, at[1:])], said
bad = close = 0
with concurrent.futures.ThreadPoolExecutor(12) as pool:
    for out, full, now, gaps, said in pool.map(once, range(36)):
        good = bool(full) and now == full; bad += not good; near = len(gaps) > 1 and gaps[-1] < .7; close += near
        print('%s back %4.1f ms after; made again after %s s%s %s %s' % ('ok  ' if good else 'NOT ', out * 1000, gaps, ' <- while it was being made' if near else '', '' if good else 'the display: %s, before: %s' % (now, full), said or ''))
print('the critical moment met %d times of 36' % close); print('== all well' if not bad else '== NOT: the display was gone %d times' % bad)
