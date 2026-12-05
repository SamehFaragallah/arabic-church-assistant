"""Is music being played, and at what beat: for keeping a song's slides in time when its words are not heard.

The console moves a song's slides by the lines it hears sung (Automatic → Follow the song). A singer often lets the
people sing a part, or the band plays a part alone: then no words come, and the slide should still move when that part
is over. This listens to the music itself, from the same sound the speech engine gets (16 kHz, frames of 512):

- how strongly the sound beats in time (the onsets of notes and drums, a beat between 70 and 180 a minute), and
- how steady the sound is (a band plays on between the lines; talk stops between its sentences).

Twice a second it says {"ev": "music", "music": 0..1, "bpm": …, "beat": time of the last beat, "strength", "steady"}.
Checked on the 4 December 2026 evening service (the church laptop, the sound desk's feed): see test/music_check.py.
"""
import numpy as np

RATE = 16000
HOP = 256                         # 16 ms: 62.5 onset values a second
WIN = 1024
ENV_RATE = RATE / HOP
SPAN = 8.0                        # seconds looked at for the beat
STEADY_SPAN = 4.0                 # seconds looked at for steadiness
QUIET = 0.1                       # a gap: the sound under a tenth of the loud level (20 dB down)
LEVEL_SPAN = 30.0                 # seconds the loud level is taken from
MIN_BPM, MAX_BPM = 70.0, 180.0


class MusicMeter:
    def __init__(self):
        self.window = np.hanning(WIN).astype(np.float32)
        self.buf = np.zeros(0, np.float32)
        self.prev = None
        n = int(LEVEL_SPAN * ENV_RATE)
        self.env = np.zeros(n, np.float32)       # onset strength, newest last
        self.rms = np.zeros(n, np.float32)
        self.count = 0                           # hops seen
        self.t_last = 0.0                        # the time of the newest hop (the caller's clock)
        self.music = 0.0

    def reset(self):
        self.__init__()

    def feed(self, frame, now):
        """frame: float32 samples at 16 kHz; now: the time the frame's end was heard (seconds)."""
        self.buf = np.concatenate([self.buf, np.asarray(frame, np.float32).ravel()])
        hops = 0
        while len(self.buf) >= WIN:
            seg = self.buf[:WIN]
            self.buf = self.buf[HOP:]
            mag = np.abs(np.fft.rfft(seg * self.window))
            lm = np.log1p(1000.0 * mag)
            flux = float(np.maximum(lm - self.prev, 0.0).sum()) if self.prev is not None else 0.0
            self.prev = lm
            self.env[:-1] = self.env[1:]
            self.env[-1] = flux
            self.rms[:-1] = self.rms[1:]
            self.rms[-1] = float(np.sqrt(np.mean(seg[WIN - HOP:] ** 2)))
            self.count += 1
            hops += 1
        if hops:
            # (the newest hop ended WIN - HOP samples before the newest sample still waiting in buf)
            self.t_last = now - (len(self.buf) + WIN - HOP - WIN // 2) / RATE

    def analyze(self):
        """-> dict, or None until there is enough sound."""
        n = int(SPAN * ENV_RATE)
        if self.count < n:
            return None
        e = self.env[-n:].astype(np.float64)
        # the onsets above their surroundings (a running mean over half a second taken off)
        k = int(0.5 * ENV_RATE) | 1
        local = np.convolve(e, np.ones(k) / k, mode="same")
        d = np.maximum(e - local, 0.0)
        d -= d.mean()
        r0 = float(np.dot(d, d))
        lo, hi = int(ENV_RATE * 60 / MAX_BPM), int(ENV_RATE * 60 / MIN_BPM) + 1
        if r0 <= 1e-9:
            strength, period, beat = 0.0, None, None
        else:
            ac = np.array([np.dot(d[:-lag], d[lag:]) for lag in range(lo, hi + 1)]) / r0
            # a beat twice as slow that is about as strong is the beat (people sing to it), so look at both
            j = int(np.argmax(ac))
            lag = lo + j
            if 2 * lag <= hi and ac[2 * lag - lo] >= 0.8 * ac[j]:
                lag = 2 * lag
            # the peak between whole lags (parabola through the three values)
            i = lag - lo
            frac = 0.0
            if 0 < i < len(ac) - 1:
                a, b, c = ac[i - 1], ac[i], ac[i + 1]
                den = a - 2 * b + c
                if den < 0:
                    frac = float(np.clip(0.5 * (a - c) / den, -0.5, 0.5))
            period = (lag + frac) / ENV_RATE
            strength = float(max(0.0, ac[i]))
            # where the beats fall: the phase whose comb of beats covers the most onset
            P = lag + frac
            best, phase = -1.0, 0.0
            for ph in np.arange(0, P, 1.0):
                idx = (n - 1 - ph - P * np.arange(int((n - 1 - ph) // P) + 1)).astype(int)
                s = float(e[idx].sum())
                if s > best:
                    best, phase = s, ph
            beat = self.t_last - phase / ENV_RATE
        # steady: the share of the last seconds that is not much quieter than the loud parts of the last half minute
        m = int(STEADY_SPAN * ENV_RATE)
        have = min(self.count, len(self.rms))
        loud = float(np.percentile(self.rms[-have:], 90)) if have else 0.0
        steady = float(np.mean(self.rms[-m:] > QUIET * loud)) if loud > 1e-5 else 0.0
        # music: the sound goes on without gaps (a band plays on between the lines; talk stops between its words and
        # sentences), more surely when it also beats in time
        score = np.clip((steady - 0.86) / 0.1, 0.0, 1.0) * (0.7 + 0.3 * np.clip((strength - 0.1) / 0.15, 0.0, 1.0))
        self.music = 0.6 * self.music + 0.4 * float(score)
        return {"music": round(self.music, 2), "bpm": round(60.0 / period, 1) if period else None,
                "beat": round(beat, 3) if beat is not None else None, "strength": round(strength, 2), "steady": round(steady, 2)}
