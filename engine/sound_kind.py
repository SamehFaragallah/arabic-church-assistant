"""What is being heard, live, for the app's speech engine: quiet, speech, singing, or music with no voice.

Fed the same 16 kHz sound as the speech engine; twice a second it looks at the last 2 s (64 log-mel bands, exactly as
tools/sound_kind.py learned them) with the small network sound_kind.onnx beside this file (onnxruntime, on the
processor: under a millisecond a look) and gives the chances of the four kinds, smoothed over the last looks.
Only numpy and onnxruntime, which the engine already has.

    kind = SoundKind(path_to_onnx)
    for frame in frames:                 # float32, 16 kHz, any length
        out = kind.feed(frame)           # None, or {"kind": "singing", "p": [quiet, speech, singing, music], "t": seconds}
"""
import numpy as np

RATE = 16000
N_FFT, WIN, HOP, N_MELS = 512, 400, 160, 64
CTX = 200                      # 2 s of frames
KINDS = ["quiet", "speech", "singing", "music"]


def mel_filters():
    def hz2mel(f):
        return 2595.0 * np.log10(1.0 + f / 700.0)

    def mel2hz(m):
        return 700.0 * (10 ** (m / 2595.0) - 1.0)
    pts = mel2hz(np.linspace(hz2mel(50.0), hz2mel(7600.0), N_MELS + 2))
    bins = np.fft.rfftfreq(N_FFT, 1.0 / RATE)
    fb = np.zeros((N_MELS, len(bins)), np.float32)
    for m in range(N_MELS):
        lo, c, hi = pts[m], pts[m + 1], pts[m + 2]
        up = (bins - lo) / max(c - lo, 1e-6)
        down = (hi - bins) / max(hi - c, 1e-6)
        fb[m] = np.maximum(0, np.minimum(up, down))
    return fb


FB = mel_filters()
WINDOW = np.hanning(WIN).astype(np.float32)


def features(audio):
    """(frames, 64) log-mel, one frame every 10 ms (the same as tools/sound_kind.py)."""
    audio = np.asarray(audio, np.float32)
    n = 1 + max(0, (len(audio) - WIN) // HOP)
    idx = np.arange(WIN)[None, :] + HOP * np.arange(n)[:, None]
    fr = audio[idx] * WINDOW
    spec = np.abs(np.fft.rfft(fr, N_FFT)) ** 2
    return np.log(spec @ FB.T + 1e-6).astype(np.float32)


class SoundKind:
    def __init__(self, path, every_s=0.5, smooth=3):
        import onnxruntime
        opts = onnxruntime.SessionOptions()
        opts.intra_op_num_threads = 1
        opts.inter_op_num_threads = 1
        opts.log_severity_level = 4
        self.sess = onnxruntime.InferenceSession(path, providers=["CPUExecutionProvider"], sess_options=opts)
        self.need = WIN + HOP * (CTX - 1)            # samples for 200 frames
        self.buf = np.zeros(0, np.float32)
        self.every = int(every_s * RATE)
        self.since = 0
        self.t = 0.0
        self.hist = []
        self.smooth = smooth

    def reset(self):
        self.buf = np.zeros(0, np.float32)
        self.since = 0
        self.hist = []

    def feed(self, frame):
        frame = np.asarray(frame, np.float32).ravel()
        self.t += len(frame) / RATE
        self.buf = np.concatenate([self.buf, frame])[-self.need:]
        self.since += len(frame)
        if self.since < self.every or len(self.buf) < self.need:
            return None
        self.since = 0
        f = features(self.buf)[-CTX:][None]
        logits = self.sess.run(None, {"mels": f})[0][0]
        p = np.exp(logits - logits.max())
        p /= p.sum()
        self.hist = (self.hist + [p])[-self.smooth:]
        ps = np.mean(self.hist, axis=0)
        return {"kind": KINDS[int(np.argmax(ps))], "p": [round(float(x), 3) for x in ps], "t": round(self.t, 2)}
