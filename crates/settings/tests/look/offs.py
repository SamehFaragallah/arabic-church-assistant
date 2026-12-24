"""offs.py <name> [min px shift] [what]: for each piece of text, icon and box of the old page: how far it is off in the new
picture (points of the screen at 1.5), and how much it differs once lined up"""
import sys, json, os
B=os.environ.get('LOOK_DIR','target/look')
import numpy as np
from PIL import Image
sys.stdout.reconfigure(encoding='utf-8')
name=sys.argv[1]; least=float(sys.argv[2]) if len(sys.argv)>2 else 2; what=sys.argv[3] if len(sys.argv)>3 else ''
S=float(os.environ.get('S','1.5'))
OLD=os.environ.get('OLD','old'); NEW=os.environ.get('NEW','new')
o=np.asarray(Image.open(f'{B}/{OLD}/{name}.png').convert('RGB')).astype(np.int16)
n=np.asarray(Image.open(f'{B}/{NEW}/{name}.png').convert('RGB')).astype(np.int16)
H,W=o.shape[:2]; R=14
P=json.load(open(f'{B}/{OLD}/{name}.json',encoding='utf-8'))
res=[]
for p in P:
    if what and p['k']!=what: continue
    x,y,w,h=p['r']; m=1 if p['k']=='text' else 2
    x0,y0,x1,y1=int(x*S)-m,int(y*S)-m,int((x+w)*S)+m+1,int((y+h)*S)+m+1
    x0=max(x0,0); y0=max(y0,0); x1=min(x1,W); y1=min(y1,H)
    if x1-x0<4 or y1-y0<4: continue
    a=o[y0:y1,x0:x1]
    if a.std()<1.0: continue
    best=(1e9,0,0)
    for dy in range(-R,R+1):
        if y0+dy<0 or y1+dy>H: continue
        for dx in range(-R,R+1):
            if x0+dx<0 or x1+dx>W: continue
            if p['k']!='text' and (abs(dx)>6 or abs(dy)>6): continue
            e=np.abs(a-n[y0+dy:y1+dy,x0+dx:x1+dx]).mean()+0.002*(abs(dx)+abs(dy))
            if e<best[0]: best=(e,dx,dy)
    e,dx,dy=best
    res.append((p,e,dx,dy,e/max(a.std(),1),'main' if os.environ.get('WC') or 232<x<1028 else 'side'))
# (the two columns are scrolled to whole px: their own common shift is taken off)
med={c:sorted(r[3] for r in res if r[5]==c)[len([r for r in res if r[5]==c])//2] if any(r[5]==c for r in res) else 0 for c in ('main','side')}
bad=0; lim=float(sys.argv[4]) if len(sys.argv)>4 else 0.5
for p,e,dx,dy,rel,c in res:
    dy-=med[c]
    if max(abs(dx),abs(dy))>=least or rel>lim:
        bad+=1; x,y,w,h=p['r']
        print(f"{p['k']:4} {dx:+3d},{dy:+3d} rel {rel:.2f} e {e:5.1f} [{x:.0f},{y:.0f} {w:.0f}x{h:.0f}] {p.get('f','')} {p['t'][:70]}")
print(name,bad,'of',len(res),'shift',med)
