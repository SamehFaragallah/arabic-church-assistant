"""The music meter (engine/music.py) over a recording: what it says, a line every few seconds.

    engine\\python\\python.exe test\\music_check.py <recording.ogg> [--start HH:MM:SS] [--every 5] [--from S] [--to S]

--start: the time of day the recording began (the lines then show the time of day); --from/--to: seconds into it.
Needs ffmpeg. On the 4 December 2026 evening (20:03:12, the church laptop through the sound desk) the songs between
20:46 and 21:07 read as music and the sermon before them did not.
"""
import os
import subprocess
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "engine"))
from music import MusicMeter, RATE  # noqa: E402


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def main():
    path = sys.argv[1]
    start = arg("--start")
    t0 = sum(int(x) * m for x, m in zip(start.split(":"), (3600, 60, 1))) if start else 0
    every, frm, to = float(arg("--every", 5)), float(arg("--from", 0)), arg("--to")
    cmd = ["ffmpeg", "-v", "error", "-ss", str(frm)] + (["-to", str(to)] if to else []) + ["-i", path, "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"]
    pcm = np.frombuffer(subprocess.run(cmd, capture_output=True, check=True).stdout, np.float32)
    meter, out, next_at = MusicMeter(), [], 0.0
    for i in range(0, len(pcm) - 511, 512):
        now = frm + (i + 512) / RATE
        meter.feed(pcm[i:i + 512], now)
        if now >= next_at:
            next_at = now + 0.5
            a = meter.analyze()
            if a:
                out.append((now, a))
    last = -1e9
    for now, a in out:
        if now - last < every:
            continue
        last = now
        s = int(t0 + now)
        clock = f"{s // 3600 % 24:02d}:{s // 60 % 60:02d}:{s % 60:02d}" if start else f"{now:7.1f}"
        bar = "#" * int(round(a["music"] * 20))
        print(f"{clock}  music {a['music']:.2f} {bar:<20} bpm {a['bpm'] or 0:5.1f}  strength {a['strength']:.2f}  steady {a['steady']:.2f}")


if __name__ == "__main__":
    main()
