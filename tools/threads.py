# Which threads of a program use the processor: python tools/threads.py <words of its command line> [seconds] [times]
import sys, time, ctypes as C, subprocess
from ctypes import wintypes as W
k=C.WinDLL("kernel32",use_last_error=True)
class TE(C.Structure): _fields_=[("s",W.DWORD),("u",W.DWORD),("tid",W.DWORD),("pid",W.DWORD),("b",W.LONG),("d",W.LONG),("f",W.DWORD)]
k.CreateToolhelp32Snapshot.restype=W.HANDLE; k.OpenThread.restype=W.HANDLE; k.OpenThread.argtypes=[W.DWORD,W.BOOL,W.DWORD]
k.GetThreadDescription.argtypes=[W.HANDLE,C.POINTER(W.LPWSTR)]; k.GetThreadTimes.argtypes=[W.HANDLE]+[C.POINTER(W.FILETIME)]*4; k.Thread32First.argtypes=k.Thread32Next.argtypes=[W.HANDLE,C.POINTER(TE)]; k.CloseHandle.argtypes=[W.HANDLE]
def pid(words):
    o=subprocess.run(["powershell","-NoProfile","-Command","Get-CimInstance Win32_Process -Filter \"Name='arabic-church-assistant.exe'\" | ForEach-Object { '{0}|{1}' -f $_.ProcessId,$_.CommandLine }"],capture_output=True,text=True).stdout
    return [int(l.split("|")[0]) for l in o.splitlines() if words in l][:1]
def look(p):
    out={}; h=k.CreateToolhelp32Snapshot(4,0); e=TE(); e.s=C.sizeof(TE); ok=k.Thread32First(h,C.byref(e))
    while ok:
        if e.pid==p:
            t=k.OpenThread(0x0800,False,e.tid)
            if t:
                a=[W.FILETIME() for _ in range(4)]; k.GetThreadTimes(t,*[C.byref(x) for x in a]); s=W.LPWSTR(); k.GetThreadDescription(t,C.byref(s))
                out[e.tid]=(s.value or "?", sum((x.dwHighDateTime<<32)+x.dwLowDateTime for x in a[2:])/1e7); k.CloseHandle(t)
        ok=k.Thread32Next(h,C.byref(e))
    k.CloseHandle(h); return out
P=pid(sys.argv[1]); S=float(sys.argv[2]) if len(sys.argv)>2 else 5; N=int(sys.argv[3]) if len(sys.argv)>3 else 1
if not P: sys.exit("not running")
a=look(P[0])
for i in range(N):
    time.sleep(S); b=look(P[0]); d=sorted(((v[1]-a.get(t,(0,0))[1],v[0],t) for t,v in b.items()),reverse=True)
    print(f"{(i+1)*S:4.0f} s: total {sum(x[0] for x in d)/S*100:.1f} % |"," ".join(f"{n} {x/S*100:.1f}%" for x,n,t in d[:5] if x>0)); a=b
