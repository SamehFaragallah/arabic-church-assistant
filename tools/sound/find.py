# The Sounds tab's search with YouTube itself, hidden and muted, with a scratch copy of the user's sign-in (deleted after)
import json,os,shutil,subprocess,sys,time,urllib.request,urllib.parse
R=r'C:\Users\sameh\Downloads\Arabic Church Assistant - Rust'; os.chdir(R); sys.path.insert(0,R+r'\tools\sound')
from cdp import Page
exe=sys.argv[1]; D=R+r'\target\rel\yt-data'; A='http://127.0.0.1:5398'; C='http://127.0.0.1:5399'
shutil.rmtree(D,ignore_errors=True); os.makedirs(D+r'\shots')
s=json.load(open(R+r'\tools\wincheck\settings.json',encoding='utf-8')); s.update(sendReports=False,autoUpdate=False,remoteTunnel=False,uiLang=os.environ.get('LANG_','en'),recordService=False,welcomeSeen=True,displayAutoOpen=True); json.dump(s,open(D+r'\settings.json','w',encoding='utf-8'))
signed=not os.environ.get('NOSIGN')
if signed: shutil.copytree(R+r'\dist\Arabic Church Assistant\data\webview',D+r'\webview',ignore=shutil.ignore_patterns('*lock*','LOCK'))
e=dict(os.environ,ACA_SOUNDS_OUT='none',ACA_VIDEO_MUTED='1',WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=5412')
hid=subprocess.Popen([r'target\rel\fast\examples\hidden.exe','--seconds','170','--out',D+r'\hidden.out','--',R+r'\target\rel\fast\qa.exe','--ctl','5399','--shots',D+r'\shots','--out',D+r'\app.out','--',exe,'--root',R,'--data',D,'--port','5398','--host','127.0.0.1','--speech','off'],env=e,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
get=lambda u:urllib.request.urlopen(u,timeout=8).read().decode()
def r(x,w=0.8): get(C+'/'+x); time.sleep(w)
def sounds(): return json.loads(get(A+'/api/sounds'))['sounds']
def ok(w,y,s=''): print(('pass  ' if y else 'FAIL  ')+w,('(%s)'%s) if s!='' else '',flush=True)
sec=lambda s: sum(float(x)*60**i for i,x in enumerate(reversed(s.split(':'))))
try:
    for _ in range(60):
        try:
            if 'Display' in get(C+'/windows'): break
        except OSError: pass
        time.sleep(0.5)
    time.sleep(1.5); r('click?w=console&x=33&y=375',1.2); r('snap?w=console&name=1-tab&scale=0.5',0.1)
    r('click?w=console&x=600&y=137',0.4); r('type?w=console&t='+urllib.parse.quote('sad music for plays'),0.5); r('snap?w=console&name=2-typed&scale=0.5',0.1); r('key?w=console&k=enter',1.0)
    p=Page(5412); t=time.time(); p.until("document.querySelectorAll('.item').length>0||!/Searching/.test(document.querySelector('#list').textContent)",20)
    n=p.js("document.querySelectorAll('.item').length"); ok('words typed in the tab are searched for',n>5,'%d found in %.1f s'%(n,time.time()-t)); time.sleep(1.2); p.shot(D+r'\shots\3-found.png')
    first=p.js("document.querySelector('.item .about b').textContent"); t=time.time(); p.click('.item')
    def plays(): p.until("/^0:0[1-9]|^0:[1-5]/.test(document.querySelector('#now').textContent)||(!document.querySelector('#over').hidden)",25); return p.js("document.querySelector('#over').hidden?'':document.querySelector('#overSays').textContent"),p.text('#now')
    o,now=plays(); ok('a press on the first one plays it',o=='' ,'%s after %.1f s %s'%(now,time.time()-t,o)); ok('its name is there',p.js("document.querySelector('#name').value")==first); time.sleep(.5); p.shot(D+r'\shots\4-first.png')
    t=time.time(); p.click('.item:nth-of-type(3)') if p.js("!!document.querySelector('.item:nth-of-type(3)')") else p.js("document.querySelectorAll('.item')[2].click()")
    third=p.js("document.querySelectorAll('.item')[2].dataset.id"); time.sleep(.3); ok('another one takes its place',p.js("document.querySelector('.item.on').dataset.id")==third and p.js("document.querySelectorAll('#video iframe').length")<=1)
    o,now=plays(); ok('... and plays',o=='','%s after %.1f s %s'%(now,time.time()-t,o))
    for box,v in (('#a','0:03'),('#b','0:09')): p.click(box); p.js(f"document.querySelector('{box}').select()"); p.type(v); p.key('Enter',vk=13); time.sleep(.2)
    k=len(sounds()); t=time.time(); p.click('#keep'); p.until("document.querySelector('#said').textContent!==''",40); new=sounds()[k:]
    ok('a part of it is kept',p.text('#said')=='Kept in Sounds.' and len(new)==1 and abs(new[0]['length']-6)<.05,'%s, %.1f s'%(p.text('#said'),time.time()-t)); ok('... and marked in the list',p.js("!!document.querySelector('.item.on .got')")); p.shot(D+r'\shots\5-kept.png')
    p.click('#words'); p.js("document.querySelector('#words').select()"); p.type('church bells'); p.key('Enter',vk=13); time.sleep(.4); p.until("document.querySelectorAll('.item').length>0&&document.querySelector('.item').dataset.id!=='%s'"%third,20)
    ok('searched again in the window; the one heard stays',p.js("document.querySelectorAll('.item').length")>5 and p.js("document.querySelectorAll('#video iframe').length")==1); time.sleep(1); p.shot(D+r'\shots\6-again.png')
    p.js("document.querySelectorAll('.item')[1].click()"); time.sleep(.2); t=time.time(); o,now=plays(); k=len(sounds()); 
    long=sec(p.text('#long')); ok('one of these plays',o=='','%s of %.0f s long %s'%(now,long,o))
    if o=='' and long<900:
        t=time.time(); p.click('#keepAll'); p.until("document.querySelector('#said').textContent!==''",100); new=sounds()[k:]; ok('all of it is kept',p.text('#said')=='Kept in Sounds.' and new and abs(new[0]['length']-sec(p.text('#long')))<1.2,'%s %.1f s for %.0f s'%(p.text('#said'),time.time()-t,new[0]['length'] if new else 0))
    r('snap?w=console&name=7-tab-after&scale=0.5',0.1)
finally:
    try: urllib.request.urlopen(urllib.request.Request(A+'/api/app/quit',b'',{'x-aca-app':'1'}),timeout=5).read(); time.sleep(1.5)
    except OSError as x: print('quit',x)
    try: get(C+'/quit')
    except OSError: pass
    try: hid.wait(15)
    except Exception: hid.kill()
