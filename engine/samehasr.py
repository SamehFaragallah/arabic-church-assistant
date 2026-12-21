"""Sameh's AI Speech Model through SamehASR, on Windows PCs and Macs (since 3.4.30). The model is Cohere Transcribe 2 Nano
(Apache-2.0) trained further on about 1,170 hours of Arabic and English church speech whose words people typed or the
slides give (sermons and talks with typed captions, Bible readings matched to the Bible's text, worship songs and the
singing of five churches matched to their slides, Egyptian podcasts, the services of Kasr El-Dobara Church in Cairo), then
blended with the original: the part that hears 85 % trained, the part that writes the text 70 % (My AI Model\\from-scratch,
"v3", 21 Dec 2026), here in 4 bits: 284 MB. On the test recordings held back from its training it wrote fewer words wrong
than Soniox on church singing, worship songs, Egyptian sermons and Bible readings.

SamehASR (github.com/SamehFaragallah/SamehASR, MIT licence: one small program, no Python or PyTorch) runs as its own
server, started once with the model's file (models\\<name>\\model-q4_k.gguf) and asked one sentence at a time, each with the
language the app's rule asks for. The rule itself (Arabic, the model's own choice, English when unsure, an interpreter's
two languages) is asr.Transcriber's: only the decoding is SamehASR's. It runs the model on the graphics card when there is
one (Vulkan, DirectX 12 or Metal), else on the processor; if the card fails, the engine loads it on the processor.
- Windows: engine\\SamehASR\\SamehASR.exe. It comes with the model in one zip from the app's release on GitHub
  (church-model.json; engine\\setup.ps1 -Nano). A Windows job object ends the server with the engine, however it ends.
- Mac: engine/SamehASR/SamehASR, inside the app (macos/build.sh). The model's file is downloaded into the Mac's Application
  Support folder (get_model.py), as nothing may be written inside a signed app. A small guard process ends the server
  when the engine is gone, however it ends.

Listening for the words on the screen (set_decoding; Settings, on by default since 3.4.30): the lines likely to be said
now (the verses on the screen and the next ones; the songs' lines while singing is heard: engine.py) go with each
sentence, and SamehASR prefers them when they are said."""
import collections
import ctypes
import io
import json
import math
import os
import platform
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid
import wave

import numpy as np

from asr import Transcriber, RATE

HERE = os.path.dirname(os.path.abspath(__file__))
MAC = sys.platform == "darwin"
# (VF_SAMEHASR_EXE, for tests only: another build of SamehASR, run in place of the one here)
EXE = os.environ.get("VF_SAMEHASR_EXE") or os.path.join(HERE, "SamehASR", "SamehASR" if MAC else "SamehASR.exe")
LABEL = "Sameh's AI Speech Model"
_job = None

# How the lines on the screen are matched (20 Dec 2026, in the AI model test copy, after the user played a hymn through
# the speakers with its slides up: "Make it listen for all words in the song from the slides ... Maybe give it a
# slider"): from any word of a line, kept once 3 words match, and only for pieces the model itself finds fairly likely
# (within 5 of the best, in log-probability). Settings' slider is the strength, a letter's bonus: 1.5 by default (the
# user, 21 Dec). Stronger pulls harder on unclear singing but writes lines that were not sung; the songs' lines are
# used only while singing is heard (engine.py), as a song's lines left on pulled a sermon's words (5.8 -> 10.7 % at 1.5).
# VF_BOOST_* for tests.
BOOST_DEFAULT = 1.5


def boost_args():
    return ["--boost-suffixes", os.environ.get("VF_BOOST_SUFFIXES", "on"), "--boost-words", os.environ.get("VF_BOOST_WORDS", "3"),
            "--boost-floor", os.environ.get("VF_BOOST_FLOOR", "5")]


def boost_value(b):
    """Settings' strength (a letter's bonus), kept between 0.25 and 3."""
    try:
        return max(0.25, min(3.0, float(b)))
    except (TypeError, ValueError):
        return BOOST_DEFAULT


def _sysctl(name):
    try:
        return subprocess.run(["/usr/sbin/sysctl", "-n", name], capture_output=True, text=True, timeout=5).stdout.strip()
    except Exception:
        return ""


def usable():
    """SamehASR is here and can run on this kind of computer (a Windows PC or a Mac; it finds the processor's
    instructions itself, and the graphics card)."""
    return os.path.isfile(EXE) and (MAC or os.name == "nt")


def total_memory():
    """The computer's memory in bytes (Windows' GlobalMemoryStatusEx, a Mac's sysctl; 0 when it cannot be read)."""
    if MAC:
        try:
            return int(_sysctl("hw.memsize") or 0)
        except ValueError:
            return 0
    try:
        class Status(ctypes.Structure):
            _fields_ = [("dwLength", ctypes.c_ulong), ("dwMemoryLoad", ctypes.c_ulong), ("ullTotalPhys", ctypes.c_ulonglong),
                        ("ullAvailPhys", ctypes.c_ulonglong), ("ullTotalPageFile", ctypes.c_ulonglong),
                        ("ullAvailPageFile", ctypes.c_ulonglong), ("ullTotalVirtual", ctypes.c_ulonglong),
                        ("ullAvailVirtual", ctypes.c_ulonglong), ("ullAvailExtendedVirtual", ctypes.c_ulonglong)]
        st = Status()
        st.dwLength = ctypes.sizeof(Status)
        ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(st))
        return int(st.ullTotalPhys)
    except Exception:
        return 0


def model_file(model_dir):
    """The model's file in its folder (4 bits), or None."""
    p = os.path.join(model_dir or "", "model-q4_k.gguf")
    return p if os.path.isfile(p) else None


def where_from(lines):
    """Where SamehASR runs the model, from its "loaded in ..." line: "graphics card (NVIDIA GeForce RTX 4070)" or
    "processor"; "" while it has not said."""
    for line in lines:
        if line.startswith("loaded in") and ";" in line:
            rest = line.split(";", 1)[1].strip()
            if rest.startswith("graphics card"):
                return "graphics card (" + rest[len("graphics card"):].split("(")[0].strip() + ")"
            return "processor"
    return ""


# (a Mac) The server is started by this small guard, which ends it when the engine has gone (the guard is then given to
# the system: its parent is no longer the engine), when the guard is told to stop, or ends with it. The server's own
# lines (where it runs the model) come out through the guard.
GUARD = r"""
import os, signal, subprocess, sys, time
parent = int(sys.argv[1])
child = subprocess.Popen(sys.argv[2:], stdin=subprocess.DEVNULL, cwd=os.path.dirname(sys.argv[2]))
def stop(*_):
    try:
        child.terminate()
        child.wait(5)
    except Exception:
        try:
            child.kill()
        except Exception:
            pass
    os._exit(0)
signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
signal.signal(signal.SIGHUP, stop)
while True:
    code = child.poll()
    if code is not None:
        os._exit(code if code > 0 else 1)
    if os.getppid() != parent:
        stop()
    time.sleep(1)
"""


def _kill_with_engine(proc):
    """The server ends when the engine ends, even when the engine is stopped hard (a Windows job object; on a Mac the
    guard above does it)."""
    global _job
    if os.name != "nt":
        return
    try:
        from ctypes import wintypes
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)

        class Basic(ctypes.Structure):
            _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64), ("PerJobUserTimeLimit", ctypes.c_int64),
                        ("LimitFlags", wintypes.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                        ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", wintypes.DWORD),
                        ("Affinity", ctypes.c_size_t), ("PriorityClass", wintypes.DWORD), ("SchedulingClass", wintypes.DWORD)]

        class Io(ctypes.Structure):
            _fields_ = [(n, ctypes.c_uint64) for n in ("r", "w", "o", "rb", "wb", "ob")]

        class Extended(ctypes.Structure):
            _fields_ = [("BasicLimitInformation", Basic), ("IoInfo", Io), ("ProcessMemoryLimit", ctypes.c_size_t),
                        ("JobMemoryLimit", ctypes.c_size_t), ("PeakProcessMemoryUsed", ctypes.c_size_t),
                        ("PeakJobMemoryUsed", ctypes.c_size_t)]
        if _job is None:
            k32.CreateJobObjectW.restype = wintypes.HANDLE
            h = k32.CreateJobObjectW(None, None)
            info = Extended()
            info.BasicLimitInformation.LimitFlags = 0x2000                      # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            k32.SetInformationJobObject(wintypes.HANDLE(h), 9, ctypes.byref(info), ctypes.sizeof(info))
            _job = h
        k32.AssignProcessToJobObject(wintypes.HANDLE(_job), wintypes.HANDLE(int(proc._handle)))
    except Exception:
        pass            # (then the server is ended by close(), or when its engine's window closes)


def _free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


class SamehTranscriber(Transcriber):
    """asr.Transcriber's rules with SamehASR decoding (one answer for each sentence). device: "auto" (the graphics card
    when there is one) or "cpu"."""
    beams = 1
    streaming = False
    label = LABEL

    def __init__(self, gguf, device="auto", threads=None, log=print):
        self.log = log
        self.gguf = os.path.abspath(gguf)
        self.bits = 4 if "q4" in os.path.basename(gguf) else 8 if "q8" in os.path.basename(gguf) else 16
        self.want = "cpu" if device == "cpu" else "auto"
        self.device, self.gpu_name, self.dtype = "cpu", "", None
        self.threads = threads or max(2, min(8, (os.cpu_count() or 4) // 2))
        self.speed = 0.0
        self.proc = None
        self.tail = collections.deque(maxlen=40)        # SamehASR's last lines (where it runs; why it stopped)
        self.where = ""
        self.phrases = []                               # the lines to listen out for (set_decoding)
        self.boost = BOOST_DEFAULT                      # how strongly they are preferred (a letter's bonus)
        self._start()
        took = self._warm_up()
        self.test_s = round(took, 3)
        log(f"Speech model on the {self.describe}: 3 seconds of sound took {took:.2f}s")

    def _start(self):
        self.port = _free_port()
        self.url = f"http://127.0.0.1:{self.port}"
        self.tail.clear()
        cmd = [EXE, "--server", "-m", self.gguf, "--host", "127.0.0.1", "--port", str(self.port), "-t", str(self.threads),
               "--device", self.want] + boost_args()
        if os.name == "nt":
            self.proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                         cwd=os.path.dirname(EXE), creationflags=0x08000000)       # CREATE_NO_WINDOW
            _kill_with_engine(self.proc)
        else:
            # (-B: nothing is written inside the signed app, not even Python's compiled files)
            self.proc = subprocess.Popen([sys.executable, "-I", "-B", "-c", GUARD, str(os.getpid())] + cmd, stdin=subprocess.DEVNULL,
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=os.path.dirname(EXE))
        threading.Thread(target=self._drain, args=(self.proc,), daemon=True, name="samehasr-out").start()
        t0 = time.time()
        while True:
            if self.proc.poll() is not None:
                time.sleep(0.2)
                raise RuntimeError(f"SamehASR stopped as it started (code {self.proc.returncode}): " + " | ".join(list(self.tail)[-3:]))
            try:
                with urllib.request.urlopen(self.url + "/health", timeout=2) as r:
                    if r.status == 200 and b"ok" in r.read():
                        break
            except Exception:
                pass
            if time.time() - t0 > 120:
                self.close()
                raise RuntimeError("SamehASR did not get ready in 2 minutes")
            time.sleep(0.05)
        time.sleep(0.05)                                # (its "loaded in ..." line, just before it answers)
        self.where = where_from(list(self.tail)) or self.where
        if self.where.startswith("graphics card"):
            self.device, self.gpu_name = "gpu", self.where[len("graphics card ("):-1]
        else:
            self.device, self.gpu_name = "cpu", ""

    def _drain(self, proc):
        try:
            for line in proc.stdout:
                self.tail.append(line.decode("utf-8", "replace").rstrip())
        except Exception:
            pass

    def _warm_up(self):
        """The 3-second test: one run to warm up, then the faster of two timed ones. (Since 3.4.27. On 12 Dec 2026 an
        i5-5300U laptop's first test, just after the model had downloaded, took 0.83 s, just over the 0.8 s Automatic
        allows, and at its next start 0.55 s: the PC was still busy with the new files, and Automatic had gone back to
        Google, where the model is not loaded again to be tested.)"""
        a = (np.random.default_rng(1).standard_normal(RATE * 3) * 0.01).astype(np.float32)
        self._decode(a, "ar", beams=1)
        best = None
        for _ in range(2):
            t0 = time.time()
            self._decode(a, "ar", beams=1)
            took = time.time() - t0
            best = took if best is None else min(best, took)
        return best

    @property
    def describe(self):
        if self.where:
            return f"{self.where} (SamehASR, {self.bits}-bit)"
        if MAC and platform.machine() == "arm64":
            return f"Apple chip (SamehASR, {self.bits}-bit)"
        return f"processor (SamehASR, {self.bits}-bit)"

    def set_decoding(self, beam=1, phrases=None, boost=None):
        """The lines to listen out for ([] for none), how strongly (a letter's bonus), and the beam for each sentence's
        final text (1: greedy; SamehASR uses a beam of 4 at least while there are lines), from the next sentence on."""
        beams, phrases = max(1, min(8, int(beam or 1))), [str(p) for p in (phrases or []) if str(p).strip()]
        boost = boost_value(boost if boost is not None else self.boost)
        if (beams, phrases, boost) != (self.beams, self.phrases, self.boost):
            self.log(f"SamehASR: {'beam search ' + str(beams) + ', ' if beams > 1 else ''}"
                     + (f"listening out for {len(phrases)} lines at {boost:g}" if phrases else "no lines to listen out for") + ".")
        self.beams, self.phrases, self.boost = beams, phrases, boost

    def _post(self, audio, lang, max_new, beams=1):
        pcm = np.clip(np.asarray(audio, np.float32) * 32768.0, -32768, 32767).astype("<i2")
        wav = io.BytesIO()
        with wave.open(wav, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(RATE)
            w.writeframes(pcm.tobytes())
        fields = {"language": lang or "auto", "response_format": "verbose_json", "temperature": "0",
                  "no_fallback": "true", "max_tokens": str(max_new)}
        if beams > 1:
            fields["beam"] = str(beams)
        if self.phrases:
            fields["phrases"] = json.dumps(self.phrases, ensure_ascii=False)
            fields["boost"] = f"{self.boost:g}"
        b = "----samehasr" + uuid.uuid4().hex
        body = io.BytesIO()
        for k, v in fields.items():
            body.write(f'--{b}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode())
        body.write(f'--{b}\r\nContent-Disposition: form-data; name="file"; filename="s.wav"\r\nContent-Type: audio/wav\r\n\r\n'.encode())
        body.write(wav.getvalue())
        body.write(f"\r\n--{b}--\r\n".encode())
        req = urllib.request.Request(self.url + "/inference", data=body.getvalue(),
                                     headers={"Content-Type": f"multipart/form-data; boundary={b}"})
        with urllib.request.urlopen(req, timeout=120) as r:
            return json.loads(r.read().decode("utf-8", "replace"))

    def _decode(self, audio, lang, beams=1):
        max_new = int(min(440, len(audio) / RATE * 12 + 16))
        try:
            j = self._post(audio, lang, max_new, beams)
        except (urllib.error.URLError, ConnectionError, OSError):
            # (the server is gone: started again, once, and the sentence asked again)
            self.log("SamehASR stopped answering: starting it again. " + " | ".join(list(self.tail)[-3:]))
            self.close()
            self._start()
            j = self._post(audio, lang, max_new, beams)
        text = (j.get("text") or "").strip()
        lps = []
        for seg in j.get("segments") or []:
            for tok in seg.get("tokens") or []:
                t, p = tok.get("text", ""), tok.get("p", tok.get("confidence"))
                if p is None or (t.startswith("<|") and t.endswith("|>")):
                    continue
                lps.append(math.log(max(float(p), 1e-12)))
        score = sum(lps) / len(lps) if lps else (-9.0 if not text else 0.0)
        return text, score

    def close(self):
        p, self.proc = self.proc, None
        if p is not None and p.poll() is None:
            try:
                p.terminate()
                p.wait(5)
            except Exception:
                try:
                    p.kill()
                except Exception:
                    pass

    def __del__(self):
        try:
            self.close()
        except Exception:
            pass
