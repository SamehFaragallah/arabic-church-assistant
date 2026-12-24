# Leaves out of a speech model's file what this program never uses (24 Dec 2026, the user: "see if something like this can help
# reduce the size"): the word-timing head (ctc.*: only SamehASR's live two-pass turns ask for word times; the program gives it
# finished sentences) and the word-boundary head (wb.*: SamehASR does not read it). Every other byte stays as it is, so what
# it hears is the same to the last letter. python tools/slim_model.py <model.gguf> <smaller.gguf>
import struct,sys
src,dst=sys.argv[1:3]; f=open(src,'rb'); r=lambda n:struct.unpack('<'+n,f.read(struct.calcsize('<'+n)))
assert f.read(4)==b'GGUF'; ver,nt,nk=r('IQQ'); SZ={0:1,1:1,2:2,3:2,4:4,5:4,6:4,7:1,10:8,11:8,12:8}
B={0:(1,4),1:(1,2),8:(32,34),12:(256,144),14:(256,210)}
def s(): return f.read(r('Q')[0])
def skip(t):
    if t==8: s()
    elif t==9:
        et,n=r('IQ')
        if et==8:
            for _ in range(n): s()
        else: f.read(SZ[et]*n)
    else: f.read(SZ[t])
kv,align=[],32
for _ in range(nk):
    a=f.tell(); k=s().decode(); t=r('I')[0]; v=f.tell(); skip(t); b=f.tell(); f.seek(a); raw=f.read(b-a)
    if k=='general.alignment': align=struct.unpack('<I',raw[-4:])[0]
    if '.ctc.' in k or '.wb.' in k: continue
    kv.append(raw)
ts=[]
for _ in range(nt):
    n=s(); d=r('I')[0]; dims=r('%dQ'%d); t,off=r('IQ'); c=1
    for x in dims: c*=x
    ts.append((n,dims,t,off,c*B[t][1]//B[t][0]))
base=(f.tell()+align-1)//align*align
keep=[x for x in ts if not x[0].startswith((b'ctc.',b'wb.'))]; pad=lambda n:(align-n%align)%align
with open(dst,'wb') as o:
    o.write(b'GGUF'+struct.pack('<IQQ',ver,len(keep),len(kv))+b''.join(kv)); at=0
    for n,dims,t,off,z in keep:
        o.write(struct.pack('<Q',len(n))+n+struct.pack('<I',len(dims))+struct.pack('<%dQ'%len(dims),*dims)+struct.pack('<IQ',t,at)); at+=z+pad(z)
    o.write(b'\0'*pad(o.tell()))
    for n,dims,t,off,z in keep:
        f.seek(base+off); o.write(f.read(z)); o.write(b'\0'*pad(z))
print('left out %d of %d parts: %.1f MB'%(nt-len(keep),nt,sum(x[4] for x in ts if x not in keep)/1e6))
