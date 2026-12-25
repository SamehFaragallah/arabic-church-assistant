# Every crate's tests: built once, then run side by side (about 5 minutes): python tools/alltests.py. What fails is written to
# target/rel/failed-<crate>-<test>.txt. On a Mac as well (python3; the tests' programs may then have more files open than the
# 256 a Mac's Terminal gives them).
import json,os,subprocess,sys,time,re
from concurrent.futures import ThreadPoolExecutor
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)),'..'))
WIN=os.name=='nt'; LOW={'creationflags':0x4000} if WIN else {}
CARGO=os.path.join(os.environ.get('CARGO_HOME') or os.path.join(os.path.expanduser('~'),'.cargo'),'bin','cargo.exe' if WIN else 'cargo')
env=dict(os.environ,PATH=os.environ['PATH']+os.pathsep+os.path.dirname(CARGO))
if not WIN:
    import resource
    resource.setrlimit(resource.RLIMIT_NOFILE,(8192,resource.getrlimit(resource.RLIMIT_NOFILE)[1])); os.nice(5)
t=time.time()
b=subprocess.run([CARGO,'test','--profile','fast','--workspace','--no-run','--message-format=json','--target-dir','target/rel'],env=env,capture_output=True,text=True,encoding='utf-8',errors='replace',**LOW)
if b.returncode: print(b.stderr[-3000:]); sys.exit(1)
ex=[]
for l in b.stdout.splitlines():
    try: j=json.loads(l)
    except ValueError: continue
    if j.get('reason')=='compiler-artifact' and j.get('executable') and j['profile'].get('test'): ex.append((j['executable'],os.path.dirname(j['manifest_path']),j['target']['name']))
print('built %d test programs in %.0f s'%(len(ex),time.time()-t),flush=True); t=time.time()
def run(x):
    s=time.time()
    try: r=subprocess.run([x[0],'--test-threads','4'],cwd=x[1],env=dict(env,CARGO_MANIFEST_DIR=x[1]),capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=540,**LOW)
    except subprocess.TimeoutExpired: return x,None,'',540
    return x,r.returncode,r.stdout+r.stderr,time.time()-s
ok=bad=ign=0
with ThreadPoolExecutor(6) as p:
    for x,c,o,s in p.map(run,ex):
        n=[tuple(map(int,m)) for m in re.findall(r'(\d+) passed; (\d+) failed; (\d+) ignored',o)]
        a=[sum(k[i] for k in n) for i in range(3)]; ok+=a[0]; bad+=a[1]; ign+=a[2]
        if c or s>60: print(('FAILED ' if c else 'slow ')+os.path.basename(x[1]),x[2],'%.0f s'%s,a,flush=True)
        if c: open('target/rel/failed-%s-%s.txt'%(os.path.basename(x[1]),x[2]),'w',encoding='utf-8').write(o); print('\n'.join(l for l in o.splitlines() if 'panicked' in l or l.startswith('test ') and 'FAILED' in l)[:1500],flush=True)
print('passed %d, failed %d, left out %d, in %.0f s'%(ok,bad,ign,time.time()-t))
