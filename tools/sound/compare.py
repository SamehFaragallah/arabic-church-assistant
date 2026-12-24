# How exactly a kept sound is the part that was chosen: python tools/sound/compare.py <the stand-in's folder> <kept file> <from, s>
# The kept file is decoded by ffmpeg, and the stand-in's own sound looked for in it: its place (ms), how alike they are.
import subprocess, sys, wave
import numpy as np
D, f, at = sys.argv[1], sys.argv[2], float(sys.argv[3]); R = 48000
x = np.frombuffer(subprocess.run(["ffmpeg", "-v", "error", "-i", f, "-f", "s16le", "-ac", "2", "-ar", str(R), "-"], capture_output=True, check=True).stdout, "<i2").reshape(-1, 2) / 32768
w = wave.open(f"{D}/sound.wav"); n = len(x); pad = 9600
def off(k, m):
    "the piece of m frames from frame k of the kept sound: how far it is from its place"
    a = int(round(at * R)) + k - pad; lo = max(0, a); w.setpos(lo); y = np.frombuffer(w.readframes(m + 2 * pad - (lo - a)), "<i2").reshape(-1, 2) / 32768
    y = np.concatenate([np.zeros((lo - a, 2)), y]); y = np.concatenate([y, np.zeros((m + 2 * pad - len(y), 2))]); s = x[k:k+m]
    N = 1 << (len(y) + m).bit_length(); c = sum(np.fft.irfft(np.fft.rfft(y[:, i], N) * np.conj(np.fft.rfft(s[:, i], N)), N) for i in (0, 1))[:2 * pad + 1]
    i = int(np.argmax(c)); z = y[i:i+m]; return i - pad, float((s * z).sum() / max(1e-9, np.sqrt((s * s).sum() * (z * z).sum())))
m = min(n, 24000)
for name, k in (("start", 0), ("middle", (n - m) // 2), ("end", n - m)):
    o, like = off(k, m); print(f"  {name}: {o} frames ({o / 48:.2f} ms) off, {like:.3f} alike")
print(f"  {n / R:.4f} s long")
