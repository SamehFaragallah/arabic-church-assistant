"""The church model on the processor through CrispASR (C++/ggml, MIT licence, github.com/CrispStrobe/CrispASR), not
PyTorch (since 3.4.26; tried in the AI model test copy on 11 Dec 2026, the user: "Add CrispASR to the app", and on 12 Dec:
"We will only be using the 4 bit version of this model"). The church model is Cohere Transcribe 2 Nano trained on Arabic
church services and worship (round four, 11 Dec 2026: My AI Model\\README.md), here in 4 bits: 284 MB, about 0.6 GB in use,
34x real time on 4 desktop cores, ready in half a second; with round three, 4 bits wrote 25.5 % of the words of three test
services differently from Soniox against 24.7 % for PyTorch, and held-back singing 28.5 % against 27.9 %.

CrispASR runs as its own small server (engine\\crispasr\\crispasr.exe, the Windows build for processors with AVX2, with the
Visual C++ runtime beside it), started once with the model file (engine\\models\\church-model-4\\model-q4_k.gguf) and asked one
sentence at a time, each with the language the app's rule asks for. The rule itself (Arabic, the model's own choice,
English when unsure, the interpreter's two languages) is asr.Transcriber's, unchanged: only the decoding is CrispASR's. A
Windows job object ends the server with the engine, however the engine ends. Both come in one download (church-model-4.zip,
a file of the 3.4.26 release on GitHub; engine\\setup.ps1 -Nano)."""
import ctypes
import io
import json
import math
import os
import socket
import subprocess
import time
import urllib.error
import urllib.request
import uuid
import wave

import numpy as np

from asr import Transcriber, RATE

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = os.path.join(HERE, "crispasr", "crispasr.exe")
_job = None


def usable():
    """CrispASR can run here: its program is there and the processor has AVX2 (the Windows build needs it)."""
    if os.name != "nt" or not os.path.isfile(EXE):
        return False
    try:
        return bool(ctypes.windll.kernel32.IsProcessorFeaturePresent(40))      # PF_AVX2_INSTRUCTIONS_AVAILABLE
    except Exception:
        return False


def total_memory():
    """The PC's memory in bytes (Windows' GlobalMemoryStatusEx; 0 when it cannot be read)."""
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
    """The church model's CrispASR file in its folder (4 bits), or None."""
    p = os.path.join(model_dir or "", "model-q4_k.gguf")
    return p if os.path.isfile(p) else None


def _kill_with_engine(proc):
    """The server ends when the engine ends, even when the engine is stopped hard (a Windows job object)."""
    global _job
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


class CrispTranscriber(Transcriber):
    """asr.Transcriber's rules with CrispASR decoding (the processor; one answer for each sentence)."""
    nano = True
    v2 = True
    beams = 1
    streaming = False
    torch = None
    label = "Church model"

    def __init__(self, gguf, threads=None, log=print):
        self.log = log
        self.gguf = os.path.abspath(gguf)
        self.bits = 4 if "q4" in os.path.basename(gguf) else 8
        self.device, self.gpu_name, self.dtype = "cpu", "", None
        self.threads = threads or max(2, min(8, (os.cpu_count() or 4) // 2))
        self.speed = 0.0
        self.proc = None
        self._start()
        took = self._warm_up()
        self.test_s = round(took, 3)
        log(f"Speech model on the {self.describe}: 3 seconds of sound took {took:.2f}s")

    def _start(self):
        self.port = _free_port()
        self.url = f"http://127.0.0.1:{self.port}"
        flags = 0x08000000 if os.name == "nt" else 0                            # CREATE_NO_WINDOW
        self.proc = subprocess.Popen([EXE, "--server", "-m", self.gguf, "--backend", "cohere_v2", "--host", "127.0.0.1",
                                      "--port", str(self.port), "-t", str(self.threads)],
                                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                     cwd=os.path.dirname(EXE), creationflags=flags)
        _kill_with_engine(self.proc)
        t0 = time.time()
        while True:
            if self.proc.poll() is not None:
                raise RuntimeError(f"CrispASR stopped as it started (code {self.proc.returncode})")
            try:
                with urllib.request.urlopen(self.url + "/health", timeout=2) as r:
                    if r.status == 200 and b"ok" in r.read():
                        break
            except Exception:
                pass
            if time.time() - t0 > 120:
                self.close()
                raise RuntimeError("CrispASR did not get ready in 2 minutes")
            time.sleep(0.1)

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
        return f"processor (CPU, CrispASR {self.bits}-bit)"

    def _post(self, audio, lang, max_new):
        pcm = np.clip(np.asarray(audio, np.float32) * 32768.0, -32768, 32767).astype("<i2")
        wav = io.BytesIO()
        with wave.open(wav, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(RATE)
            w.writeframes(pcm.tobytes())
        fields = {"language": lang or "auto", "response_format": "verbose_json", "temperature": "0",
                  "no_fallback": "true", "max_tokens": str(max_new)}
        b = "----crisp" + uuid.uuid4().hex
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
            j = self._post(audio, lang, max_new)
        except (urllib.error.URLError, ConnectionError, OSError):
            # (the server is gone: started again, once, and the sentence asked again)
            self.log("CrispASR stopped answering: starting it again.")
            self.close()
            self._start()
            j = self._post(audio, lang, max_new)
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
