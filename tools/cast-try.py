# A TV's page (/display?cast=1 in a fresh browser) while the program's own display plays a real video: hidden and muted, with
# a scratch copy of the user's sign-in (deleted after). python cast-real.py <exe> <video id>
import base64,json,os,shutil,subprocess,sys,time,urllib.request,io,ctypes
from PIL import Image,ImageChops,ImageStat
R=r'C:\Users\sameh\Downloads\Arabic Church Assistant - Rust'; os.chdir(R); sys.path.insert(0,R+r'\tools\sound')
from cdp import Page
exe,vid=sys.argv[1:3]; D=R+r'\target\rel\cast-data'; A='http://127.0.0.1:5394'; C='http://127.0.0.1:5395'
shutil.rmtree(D,ignore_errors=True); os.makedirs(D+r'\shots')
s=json.load(open(R+r'\tools\wincheck\settings.json',encoding='utf-8')); s.update(sendReports=False,autoUpdate=False,remoteTunnel=False,uiLang='en',recordService=False,welcomeSeen=True,displayAutoOpen=True); json.dump(s,open(D+r'\settings.json','w',encoding='utf-8'))
shutil.copytree(R+r'\dist\Arabic Church Assistant\data\webview',D+r'\webview',ignore=shutil.ignore_patterns('*lock*','LOCK'))
e=dict(os.environ,ACA_SOUNDS_OUT='none',ACA_VIDEO_MUTED='1')
hid=subprocess.Popen([r'target\rel\fast\examples\hidden.exe','--seconds','150','--out',D+r'\hidden.out','--',R+r'\target\rel\fast\qa.exe','--ctl','5395','--shots',D+r'\shots','--out',D+r'\app.out','--',exe,'--root',R,'--data',D,'--port','5394','--host','127.0.0.1','--speech','off'],env=e,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
def post(p,b,h={}): return urllib.request.urlopen(urllib.request.Request(A+p,json.dumps(b).encode(),dict({'Content-Type':'application/json'},**h)),timeout=6).read()
def ok(w,y,s=''): print(('pass  ' if y else 'FAIL  ')+w,('(%s)'%s) if s!='' else '',flush=True)
def cpu(): return float(subprocess.run(['powershell','-NoProfile','-Command',"(Get-CimInstance Win32_Process -Filter \"Name='%s'\" | Where-Object { $_.CommandLine -like '*cast-data*' -and $_.CommandLine -like '*--port 5394*' -and $_.Name -ne 'qa.exe' } | ForEach-Object { (Get-Process -Id $_.ProcessId).TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum"%os.path.basename(exe)],capture_output=True,text=True).stdout.strip() or 0)
edge=None
def shot(p): return Image.open(io.BytesIO(base64.b64decode(p.ask('Page.captureScreenshot',format='png')['data']))).convert('RGB')
def far(a,b): return sum(ImageStat.Stat(ImageChops.difference(a,b)).mean)/3
try:
    for _ in range(60):
        try:
            if 'Display' in urllib.request.urlopen(C+'/windows',timeout=2).read().decode(): break
        except OSError: pass
        time.sleep(.5)
    edge=subprocess.Popen([r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe','--headless=new','--no-first-run','--remote-debugging-port=5413','--remote-allow-origins=*','--mute-audio','--user-data-dir='+D+r'\edge','--window-size=1280,720',A.replace('127.0.0.1','localhost')+'/display?cast=1'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    p=Page(5413,'/display'); post('/api/show',{'ref':{'book':43,'chapter':3,'verse':16},'why':'search'}); time.sleep(2); verse=shot(p); verse.save(D+r'\shots\1-verse.png')
    p.js("window.__n=0;(()=>{const d=CanvasRenderingContext2D.prototype.drawImage;CanvasRenderingContext2D.prototype.drawImage=function(){window.__n++;return d.apply(this,arguments)}})()")
    post('/api/video',{'action':'play','id':vid,'title':'A song video'}); t=time.time()
    p.until("!!document.querySelector('#video canvas')",15); ok('the display comes to the TV',True,'%.1f s'%(time.time()-t))
    time.sleep(9); a=shot(p); a.save(D+r'\shots\2-video.png'); n,c,t=p.js('window.__n'),cpu(),time.time(); time.sleep(6); b=shot(p); b.save(D+r'\shots\3-later.png'); dt=time.time()-t
    ok('the picture goes on (not one frame)',p.js('window.__n')-n>20,'%.1f new pictures a second; the two moments differ by %.1f of 255'%((p.js('window.__n')-n)/dt,far(a,b)))
    print('      the program used %.0f %% of one core meanwhile; no second player: %s; size %s'%((cpu()-c)/dt*100,p.js("document.querySelectorAll('iframe').length===0"),p.js("(c=>c.width+'x'+c.height)(document.querySelector('#video canvas'))")))
    urllib.request.urlopen(C+'/snap?w=display&name=4-display',timeout=8).read(); st=json.loads(urllib.request.urlopen(A+'/api/state').read()); print('      the display says:',{k:st.get(k) for k in ('type','paused')})
    post('/api/video',{'action':'stop'}); post('/api/show',{'ref':{'book':43,'chapter':3,'verse':16},'why':'search'}); time.sleep(2); ok('the verse comes back after it',far(verse,shot(p))<3)
    time.sleep(1.5); c,t=cpu(),time.time(); time.sleep(4); print('      with a verse up: %.0f %% of one core'%((cpu()-c)/(time.time()-t)*100))
    post('/api/video',{'action':'play','id':vid,'title':'A song video'}); p.until("!!document.querySelector('#video canvas')",15); post('/api/app/display',{'action':'close'}); time.sleep(3); ok('the display closed: the page plays by itself again',p.js("!document.querySelector('#video canvas')")); 
    post('/api/app/display',{'action':'open'}); 
    try: p.until("!!document.querySelector('#video canvas')",20); ok('opened again: the TV has it again',True)
    except SystemExit as x: ok('opened again: the TV has it again',False,str(x))
finally:
    if edge: edge.terminate()
    try: post('/api/app/quit',{},{'x-aca-app':'1'}); time.sleep(1.5)
    except OSError as x: print('quit',x)
    try: urllib.request.urlopen(C+'/quit',timeout=3).read()
    except OSError: pass
    try: hid.wait(15)
    except Exception: hid.kill()
