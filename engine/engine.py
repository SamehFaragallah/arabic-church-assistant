"""
Arabic Church Assistant speech engine.

Turns live speech into text, for as long as the service lasts: on this computer with Sameh's AI Speech Model (Arabic,
Egyptian and other dialects, and English, also mixed in one sentence; no internet; asr.py, and samehasr.py, which runs it
with SamehASR), or with Google's speech recognition through a hidden Chrome (free, online) or Soniox (paid, online; both
in live.py).

The app starts it and talks to it:
  stdin  : one JSON command per line   {"cmd": "listen", "on": true}
  stdout : one JSON event per line     {"ev": "final", "text": "..."}
  stderr : log lines (Settings -> Speech engine -> log)

By hand, for testing:
  python\\python engine.py --file sermon.mp3        transcribe a recording (prints the text)
  python\\python engine.py --list-devices           show the microphones and speakers
"""
import argparse
import json
import os
import queue
import sys
import threading
import time
import traceback

os.environ.setdefault("TRANSFORMERS_VERBOSITY", "error")
os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
os.environ.setdefault("PYTHONWARNINGS", "ignore")

import warnings  # noqa: E402

warnings.filterwarnings("ignore")

import numpy as np  # noqa: E402

import audio_io  # noqa: E402
from asr import CHURCH_FILE, MODEL_LABEL, Segmenter, VoiceDetector, find_model, latin_share, two_languages  # noqa: E402
from music import MusicMeter  # noqa: E402
try:   # what is being heard (quiet, speech, singing, music): sound_kind.py; the engine runs without it
    from sound_kind import SoundKind  # noqa: E402
except Exception:  # noqa: BLE001
    SoundKind = None

VERSION = "3.4.29"
START = time.time()
LIVE_NAMES = ("google", "soniox")   # services sent the sound as it is heard (live.py); anything else is the model on this PC
SONG_HOLD = 10.0     # seconds after singing was last heard that the songs' lines are still listened for


# --------------------------------------------------------------------------------------------- talking to the app
class Out:
    def __init__(self, json_mode):
        self.json_mode = json_mode
        self.lock = threading.Lock()

    def __call__(self, obj):
        if not self.json_mode:
            ev = obj.get("ev")
            if ev == "final":
                print(f"[{obj.get('lang')} {obj.get('ms')}ms] {obj.get('text')}", flush=True)
            elif ev in ("status", "warn", "input") and obj.get("message"):
                print("--", obj["message"], flush=True)
            return
        data = (json.dumps(obj, ensure_ascii=False) + "\n").encode("utf-8")
        with self.lock:
            try:
                sys.stdout.buffer.write(data)
                sys.stdout.buffer.flush()
            except Exception:
                os._exit(0)             # the app is gone


def log(*parts):
    msg = " ".join(str(p) for p in parts)
    try:
        sys.stderr.write(time.strftime("%H:%M:%S ") + msg + "\n")
        sys.stderr.flush()
    except Exception:
        pass


# --------------------------------------------------------------------------------------------- the engine
class Engine:
    def __init__(self, out, args):
        self._out = out
        self.recorder = None
        self.args = args
        self.cfg = {"language": "auto", "pause": 0.5, "maxLen": 15.0, "sensitivity": 0.5,
                    "provider": args.provider or "local", "keyterms": [], "record": "", "autoGain": True,
                    "boost": None}                  # how strongly the lines on the screen are preferred (None: samehasr's default)
        self.phrase_verses = []             # the lines on the screen, for the model on this PC to listen out for: the verses
        self.phrase_songs = []              # on the screen and the next ones, always; the songs' lines while singing is
        self.phrases = []                   # heard (use_phrases)
        self.songs_on = False
        self.force_cpu = False              # the graphics card failed: the model runs on the processor from then on
        self.gain = audio_io.AutoGain()     # evens out a quiet microphone (not a test recording played in)
        self.listening = False
        self.frames = queue.Queue(maxsize=2000)
        self.input = None
        self.want_input = {"kind": "mic", "name": ""}
        self.input_fail = 0
        self.input_retry_at = 0.0
        self.devices_at = 0.0               # (devices plugged in or out: watch_devices)
        self.devices_last = None
        self.devices_seen = None
        self.portaudio_stale = False        # a device came or went since PortAudio started: start it again before a microphone opens
        self.chosen_at = 0.0                # (on the default microphone, the chosen one not there: chosen_back)
        self.chosen_tries = 0
        self.vad = VoiceDetector()
        self.seg = Segmenter()
        self.asr = None
        self.state = "loading"
        self.message = ""
        self.finals = []                # waiting to be transcribed, in order
        self.partial = None             # only the newest live preview is worth doing
        self.done_ids = set()
        self.lock = threading.Lock()
        self.wake = threading.Event()
        self.level = 0.0
        self.speech_p = 0.0
        self.last_level_emit = 0.0
        self.music = MusicMeter()          # is a band playing (for a song's slides when no words are heard)
        self.music_on = False              # (and, without the sound kind, when the songs' lines are listened for)
        # the sound's own clock: seconds of sound taken in (a test recording read at full speed runs far ahead of the wall
        # clock; live, the two agree)
        self.audio_t = 0.0
        self.music_at = -1e9               # (the music meter looks every half second of sound)
        self.music_off_at = -1e9           # when the music last stopped (the songs' lines for SONG_HOLD after)
        # what is heard, twice a second (sound_kind.onnx beside this file; from the AI model test copy, since 3.4.30):
        # singing over a band, which the voice detector mostly takes for no voice, counts as voice, so the songs reach
        # the model on this computer, and a band playing alone does not (21 Dec 2026, against letting every sound over the
        # music through: our church's singing 45.9 -> 19.9 % word errors, song videos 70.9 -> 24.6 %, a band before the
        # singing 200 -> 30 %)
        self.kind = None
        self.sing_p = 0.0
        self.sing_at = -1e9
        self.kind_now = "quiet"
        kp = os.path.join(os.path.dirname(os.path.abspath(__file__)), "sound_kind.onnx")
        if SoundKind is not None and os.path.isfile(kp):
            try:
                self.kind = SoundKind(kp)
            except Exception as e:  # noqa: BLE001
                log(f"Sound kind: {e}")
        self.last_music_emit = 0.0
        self.last_hb = 0.0
        self.behind_warned = False
        self.errors_in_row = 0
        self.said_in = []                     # the language of the last sentences: "en", "ar" or "both"
        self.interp = False                   # an interpreter is at work (the sentences keep changing language)
        self.asr_lock = threading.Lock()      # the live worker and spoken commands take turns with the model
        self.chosen = self.cfg["provider"]    # what the app asked for (a fallback to "local" ends when listening stops)
        self.worker_thread = None
        self.busy_since = 0.0                 # when the worker started the sentence it is on (0: it is waiting)
        self.busy_len = 0.0                   # … and how long that sentence is, in seconds
        self.load_tries = 0                   # failed tries to start the model or service (tried again after 30 s, 2 min, 5 min)
        self.last_sound = time.time()         # when the microphone last gave anything but digital silence
        self.last_loud = time.time()          # … and anything above -65 dB
        self.silent = False                   # "no sound is coming from the input" has been reported
        self.silence_reopened = 0.0
        self.recorder = None                  # the sound file of this stretch of listening (Settings -> keep a recording)

    # ---------------------------------------------------------------- status
    def status(self, state=None, message=None, **kw):
        if state:
            self.state = state
        if message is not None:
            self.message = message
            if message:
                log(message)
        ev = {"ev": "status", "state": self.state, "message": self.message, "listening": self.listening}
        asr = self.asr
        if asr:
            model = getattr(asr, "label", "") or (asr.p.label if hasattr(asr, "p") else MODEL_LABEL)
            ev.update(device=asr.device, where=asr.describe, gpu=asr.gpu_name, model=model)
            if getattr(asr, "test_s", None) is not None:
                ev.update(test=asr.test_s)      # (3 seconds of sound, timed when the model was loaded)
        ev.update(kw)
        self.out(ev)

    # ---------------------------------------------------------------- model
    def load_model(self):
        if self.cfg["provider"] in LIVE_NAMES:
            return self.load_live()
        path = find_model(self.args.model)
        if not path:
            self.status("no-model", f"{MODEL_LABEL} isn't on this computer yet. Settings → Speech recognition → On this "
                                    "computer downloads it.")
            return
        try:
            # Sameh's AI Speech Model with SamehASR (samehasr.py): on the graphics card when there is one, else the processor
            from samehasr import SamehTranscriber, usable
            if not usable():
                raise RuntimeError("SamehASR, which runs the model, is not beside the engine (downloading the model again "
                                   "puts it back)")
            self.status("loading", f"Loading {MODEL_LABEL}… (a few seconds)")
            try:
                self.asr = SamehTranscriber(os.path.join(path, CHURCH_FILE), device="cpu" if self.force_cpu else "auto", log=log)
            except Exception as e:
                if self.force_cpu:
                    raise
                # (the graphics card could not be used: the processor, from now on)
                log(traceback.format_exc())
                log(f"The graphics card could not be used ({e}); loading the model on the processor.")
                self.force_cpu = True
                self.asr = SamehTranscriber(os.path.join(path, CHURCH_FILE), device="cpu", log=log)
            self.apply_decoding()
            self.seg.configure(partial_every=1.0)          # (the words still being said: every second)
            self.load_tries = 0
            self.status("listening" if self.listening else "ready", f"Ready — {self.asr.label} running on the {self.asr.describe}.")
        except Exception as e:
            log(traceback.format_exc())
            self.status("error", f"Could not load the speech model: {e}")
            self.retry_load()

    def use_phrases(self):
        """The lines the model listens out for now: the verses' always, the songs' while singing is heard (and for
        SONG_HOLD seconds after)."""
        self.phrases = (self.phrase_verses + (self.phrase_songs if self.songs_on else []))[:400]
        self.apply_decoding()

    def apply_decoding(self):
        """The lines on the screen and how strongly they are preferred (Settings), for the model on this PC."""
        fn = getattr(self.asr, "set_decoding", None)
        if fn:
            try:
                fn(1, self.phrases, self.cfg.get("boost"))
            except Exception as e:
                log(f"The lines on the screen: {e}")

    def singing_now(self, on):
        """Singing started or stopped being heard (with SONG_HOLD after): the songs' lines are listened for, or set aside."""
        if on == self.songs_on:
            return
        self.songs_on = on
        if self.phrase_songs:
            log("Singing heard: the song's lines are listened for too." if on else
                f"No singing for {SONG_HOLD:g} s: the song's lines are set aside.")
            self.use_phrases()

    def retry_load(self):
        """The model or the service could not be started: it is tried again after 30 seconds, 2 minutes and 5 minutes."""
        delays = (30, 120, 300)
        if self.load_tries >= len(delays):
            return
        wait = delays[self.load_tries]
        self.load_tries += 1
        log(f"It will be tried again in {wait} s.")

        def again():
            if self.asr is None and self.state == "error":
                self.load_model()
        t = threading.Timer(wait, again)
        t.daemon = True
        t.start()

    def service_failed(self, e):
        """The online service could not be started. A lasting reason (no key, key refused, out of credit): the model on
        this PC takes over if it is installed. Anything else is tried again."""
        permanent = getattr(e, "permanent", False)
        if not permanent:
            log(traceback.format_exc())
        if permanent and self.fall_back_to_local(str(e), permanent=True):
            return
        self.status("error", str(e))
        if not permanent:
            self.retry_load()

    def load_live(self):
        """A service that is sent the sound as it is heard (live.py): Google through Chrome, or Soniox."""
        name = self.cfg["provider"]
        try:
            from live import LIVE
            self.status("loading", f"Starting {LIVE[name].label}…")
            asr = LIVE[name](emit=self.out, log=log, ready=self.live_ready, trouble=self.live_trouble,
                             language=self.cfg["language"], sensitivity=self.cfg["sensitivity"], pause=self.cfg["pause"],
                             key=os.environ.get("VF_STT_KEY", ""), keyterms=self.cfg.get("keyterms"))
            self.asr = asr
            if self.listening:
                asr.set_listening(True)
        except Exception as e:
            self.service_failed(e)

    def live_ready(self, message):
        self.load_tries = 0
        self.status("listening" if self.listening else "ready", message)

    def live_trouble(self, message, permanent=False):
        if self.cfg["provider"] not in LIVE_NAMES:
            return                                   # it has already been replaced by the model on this PC
        if not self.fall_back_to_local(message, permanent=permanent) and permanent:
            self.status("error", message)

    def fall_back_to_local(self, why, permanent=False):
        """The online service keeps failing (no internet?): use the model on this PC if it is installed, until listening
        stops (then the chosen service is tried again: switch_back). permanent: the service refuses (key, credit), so
        it is not tried again until the engine is restarted (which a new key in Settings does). -> True if it switched."""
        why = str(why).strip()
        if why[-1:] not in ".?!":
            why += "."
        have = bool(find_model(self.args.model))
        if have:
            try:
                from samehasr import usable          # (SamehASR, which runs the model, is there and can run here)
                have = usable()
            except Exception:
                have = False
        if not have:
            # No model on this PC either: Google (free, through Chrome) listens instead, when the service has no key, refuses
            # it or is out of credit (29 Nov: Soniox chosen before its key was in heard nothing for a minute and a half).
            # Until the engine starts again, which a new key in Settings does.
            if permanent and self.cfg["provider"] not in ("google", "local"):
                from live import find_chrome
                if find_chrome():
                    self.out({"ev": "warn", "message": f"{why} Google listens instead until then (free)."})
                    log(f"Using Google instead of {self.cfg['provider']} until the engine starts again.")
                    with self.asr_lock:
                        self.cfg["provider"] = "google"
                        self.chosen = "google"
                        old, self.asr = self.asr, None
                    if getattr(old, "streaming", False):
                        threading.Thread(target=old.close, daemon=True).start()
                    threading.Thread(target=self.load_model, daemon=True).start()
                    return True
            if not permanent:
                self.out({"ev": "warn", "message": f"{why} Retrying…"})
            return False
        self.out({"ev": "warn", "message": f"{why} Using the speech model on this PC " + (
            "instead. (Settings → Listening has the service's key.)" if permanent
            else "for now; the chosen service is tried again when listening is stopped.")})
        with self.asr_lock:                           # (a sentence being sent to the service finishes first)
            self.cfg["provider"] = "local"
            if permanent:
                self.chosen = "local"
            old, self.asr = self.asr, None
        if getattr(old, "streaming", False):          # (not on this thread: it may be one of the service's own)
            threading.Thread(target=old.close, daemon=True).start()
        threading.Thread(target=self.load_model, daemon=True).start()
        return True

    def switch_back(self):
        """Listening stopped after a fallback to the model on this PC: go back to the service that was chosen."""
        def go():
            t0 = time.time()
            while self.finals and time.time() - t0 < 15:      # the last sentences are finished first
                time.sleep(0.2)
            if self.listening or self.cfg["provider"] == self.chosen or self.chosen not in LIVE_NAMES:
                return
            log(f"Listening stopped: going back to the chosen speech service ({self.chosen}).")
            with self.asr_lock:
                old, self.asr = self.asr, None
                self.cfg["provider"] = self.chosen
            try:
                if not getattr(old, "streaming", False) and hasattr(old, "close"):
                    old.close()                          # (the model's SamehASR server)
            except Exception:
                pass
            self.load_model()
        threading.Thread(target=go, daemon=True, name="switch-back").start()

    @property
    def live(self):
        """The live service in use, if the chosen one is live (None while it starts)."""
        asr = self.asr
        return asr if self.cfg["provider"] in LIVE_NAMES and getattr(asr, "streaming", False) else None

    # ---------------------------------------------------------------- inputs
    def open_input(self):
        self.gain = audio_io.AutoGain()     # (another microphone: its own level)
        old = self.input
        if old:
            old.stop()
            self.input = None
        w = self.want_input
        if w.get("kind") == "mic" and self.portaudio_stale:
            if old:
                old.join()                   # (its stream closed first: PortAudio must have none open)
            r = audio_io.refresh_portaudio()
            self.portaudio_stale = False
            if r is not True:
                log("Could not read the microphones afresh:", r)
        try:
            if w.get("kind") == "file":
                inp = audio_io.FileInput(w["path"], self.frames, self.out, play=w.get("play", True),
                                         realtime=w.get("realtime", True), start_at=w.get("t", 0))
            else:
                inp = audio_io.LiveInput(w.get("name", ""), w.get("kind") == "loopback", self.frames, self.out)
            self.input = inp.start()
            time.sleep(0.15)
            self.out({"ev": "input", "kind": inp.kind, "name": inp.label or w.get("name", ""), "ok": not inp.error,
                      "message": inp.error})
        except Exception as e:
            self.out({"ev": "input", "kind": w.get("kind"), "name": w.get("name", ""), "ok": False, "message": str(e)})
            log("Could not open the input:", e)

    def check_input(self, now):
        """Never stop listening: an input that died or went quiet is reopened."""
        inp = self.input
        if inp is None:
            if now >= self.input_retry_at:
                self.open_input()
            return
        if inp.kind == "file":
            if (inp.finished and self.frames.empty()) or inp.error:
                if inp.error:
                    self.out({"ev": "file", "state": "error", "message": inp.error, "name": inp.label})
                self.input = None
                self.want_input = dict(self.want_input.get("after") or {"kind": "mic", "name": ""})
                self.input_retry_at = now + 0.5
            return
        quiet = now - inp.last_data
        if inp.error or not inp.running() or quiet > 2.5:
            why = inp.error or ("no sound for a few seconds" if inp.running() else "it stopped")
            self.input_fail += 1
            log(f"Input '{inp.label or inp.kind}' problem ({why}); reopening (attempt {self.input_fail}).")
            if self.input_fail in (1, 3) or self.input_fail % 10 == 0:
                self.out({"ev": "warn", "message": f"The input stopped ({why}). Reconnecting…"})
            inp.stop()
            self.input = None
            self.input_retry_at = now + min(5.0, 0.3 * self.input_fail)
        elif getattr(inp, "fallback", False):
            self.chosen_back(inp, now)
        elif now - inp.started > 5:
            if quiet < 0.5 and self.input_fail:
                self.input_fail = 0
            self.chosen_tries = 0                # (the chosen microphone is open)

    def chosen_back(self, inp, now):
        """On the Windows default microphone because the chosen one was not there: it is opened again when Windows lists
        the chosen one (the list the device watch reads every 2 s), not every 15 s whatever the list says, as until
        3.4.17 (3-4 Dec: the chosen microphone, not plugged in, was tried every 15 s all day). Listed but still not
        opened: tried again less and less often (15 s, 30 s, 1 min ... 10 min)."""
        name = self.want_input.get("name", "")
        if not name or now - inp.started < 15 or now < self.chosen_at:
            return
        self.chosen_at = now + 15
        mics = self.devices_last[0] if self.devices_last else ()
        if not audio_io.has_device(mics, name):
            return
        self.chosen_tries += 1
        self.chosen_at = now + min(600.0, 15.0 * 2 ** (self.chosen_tries - 1))
        log(f"The microphone “{name}” is listed by Windows: opening it (try {self.chosen_tries}).")
        self.portaudio_stale = True          # (PortAudio may not know it yet: it reads the devices again first)
        inp.stop()
        self.input = None
        self.input_retry_at = now

    # ---------------------------------------------------------------- devices plugged in or out
    @staticmethod
    def device_sig(d):
        mics, spk = d.get("mics") or [], d.get("speakers") or []
        return (tuple(sorted(m["name"] for m in mics)), next((m["name"] for m in mics if m.get("default")), ""),
                tuple(sorted(s["name"] for s in spk)), next((s["name"] for s in spk if s.get("default")), ""))

    def send_devices(self, d=None):
        d = d or audio_io.list_devices()
        self.devices_last = self.device_sig(d)
        self.out(dict(ev="devices", **d))

    def watch_devices(self, now):
        """A device plugged in or out while the app is open (it used to take a restart): the lists go to the app again,
        PortAudio is started again before the next microphone opens, and the input moves when it has to: to the chosen
        microphone when it comes back, to the new Windows default, away from a device that is gone."""
        if now - self.devices_at < 2.0:
            return
        self.devices_at = now
        if self.input is not None and self.input.kind == "file":
            return                           # (a test recording: looked at again when it is over)
        d = audio_io.list_devices()
        sig, old = self.device_sig(d), self.devices_last
        if old is None or sig == old or (d.get("error") and not sig[0] and not sig[2]):
            if old is None:
                self.devices_last = sig
            return
        if sig != self.devices_seen:         # (a device plugged in shows up in steps: act on a list read the same twice)
            self.devices_seen = sig
            return
        self.devices_seen = None
        self.send_devices(d)
        self.portaudio_stale = True
        came = [n for n in sig[0] if n not in old[0]]
        went = [n for n in old[0] if n not in sig[0]]
        said = ([f"plugged in: {', '.join(came)}"] if came else []) + ([f"unplugged: {', '.join(went)}"] if went else [])
        if sig[1] != old[1]:
            said.append(f"default microphone now: {sig[1] or '(none)'}")
        if sig[2] != old[2] or sig[3] != old[3]:
            said.append("speakers changed")
        log("Sound devices changed: " + "; ".join(said or ["(names only)"]))
        w, inp = self.want_input, self.input
        kind, name = w.get("kind"), w.get("name", "")
        label = getattr(inp, "label", "") if inp is not None else ""
        if kind == "mic":
            if not name:                     # the Windows default: follow it, as Windows does
                move = sig[1] != old[1] or audio_io.has_device(went, label)
            else:
                move = (audio_io.has_device(came, name) or audio_io.has_device(went, name)
                        or (getattr(inp, "fallback", False) and sig[1] != old[1]))
        elif kind == "loopback":
            move = (sig[3] != old[3]) if not name else (audio_io.has_device(sig[2], name) != audio_io.has_device(old[2], name))
        else:
            move = False
        if move or inp is None:
            log("Opening the input again on the devices there now.")
            self.input_fail = 0
            self.open_input()

    def check_silence(self, now):
        """A microphone that gives digital silence for 20 s, or next to nothing for a minute, while listening: the sound
        desk's feed is muted or unplugged, and the app would sit there "listening" to nothing. The input is opened
        afresh once (some drivers go quiet after a device change); if it stays silent, the app is told, until the
        sound is back."""
        inp = self.input
        if not self.listening or inp is None or inp.kind != "mic":
            self.last_sound = self.last_loud = now
            if self.silent:
                self.set_silent(False)
            return
        if now - self.last_sound <= 20 and now - self.last_loud <= 60:
            if self.silent and now - self.last_loud < 2:
                self.set_silent(False)
            return
        if now - self.silence_reopened > 300:
            self.silence_reopened = now
            self.last_sound = self.last_loud = now           # (the fresh input gets its 20 s / 60 s)
            log(f"No sound from '{inp.label or inp.kind}' for a while: opening it afresh.")
            inp.stop()
            self.input = None
            self.input_retry_at = now
        elif not self.silent:
            self.set_silent(True)

    def set_silent(self, on):
        self.silent = on
        inp = self.input
        name = (inp.label if inp else "") or self.want_input.get("name", "") or "the microphone"
        if on:
            msg = f"No sound is coming from “{name}”. Is the sound desk's feed to this PC muted or unplugged?"
            log(msg)
            self.out({"ev": "warn", "message": msg})
        else:
            log("Sound is coming from the input again.")
        self.out({"ev": "input", "kind": inp.kind if inp else "mic", "name": name, "ok": True, "silent": on, "message": ""})

    def pause(self):
        """The silence that ends a sentence. With an interpreter it is short (0.3 s at most), so that the pastor's
        sentence and the interpreter's fall into sentences of their own: the model writes one language at a time best."""
        p = float(self.cfg["pause"])
        return min(p, 0.3) if self.interp else p

    def note_language(self, text):
        """Notices an interpreter: of the last ten sentences, the language changed three times or more (a sentence
        holding both counts double). It is over when ten sentences in a row were in one language."""
        if len(text) < 8:
            return
        self.said_in.append("both" if two_languages(text) else "en" if latin_share(text) > 0.5 else "ar")
        del self.said_in[:-10]
        h = self.said_in
        changes = sum(1 for a, b in zip(h, h[1:]) if a != b) + h.count("both")
        on = changes >= 3 if not self.interp else not (len(h) >= 10 and changes == 0)
        if on != self.interp:
            self.interp = on
            self.seg.configure(pause=self.pause())
            log("English and Arabic by turns: an interpreter is at work. Sentences are now cut at shorter pauses and asked for in both languages."
                if on else "One language again: sentences are cut as usual.")
            self.out({"ev": "interp", "on": on})

    def out(self, ev):
        """Sends an event to the app. A finished sentence also says where it is in the recording, when there is one
        ("rec": the file, "at": seconds into it), so the sound of any line in the log can be found again."""
        if ev.get("ev") == "final" and ev.get("start") and "rec" not in ev:
            r = self.rec_at(ev["start"])
            if r:
                ev["rec"], ev["at"] = r
        self._out(ev)

    # ---------------------------------------------------------------- the recording
    def record(self, frame):
        """Keeps what is listened to as a sound file, when that is turned on (never a test recording being played). One
        file for each stretch of listening: the microphone opened again in the middle of it (unplugged, plugged in, the
        chosen one tried again, a stream that stopped) goes on in the same file. Until 3.4.17 the file ended whenever the
        input was opened again: on 3 and 4 Dec the chosen microphone was not plugged in, the default one was opened
        again every 15 s, and every recording, and every report to the developer, was 15 s long."""
        folder = self.cfg.get("record")
        inp = self.input
        if not folder or not self.listening or (inp is not None and inp.kind == "file"):
            if self.recorder:
                self.close_recorder()
            return
        if self.recorder is None:
            try:
                self.recorder = audio_io.Recorder(folder, log)
                log("Recording what is listened to:", self.recorder.path)
                self.out({"ev": "recording", "file": self.recorder.name, "on": True, "began": round(self.recorder.began, 3)})
            except Exception as e:
                log("Could not start the recording:", e)
                self.cfg["record"] = ""
                return
        self.recorder.write(frame)

    def close_recorder(self):
        rec, self.recorder = self.recorder, None
        if rec:
            self.out({"ev": "recording", "file": rec.name, "on": False, "seconds": round(rec.pos, 1)})
            rec.close()

    def rec_at(self, started):
        """Where in the recording a sound that began at the time `started` is: (file name, seconds into it), or None.
        Worked out from how much sound the file holds now, so it stays right over a long service."""
        rec = self.recorder
        if rec is None or not started:
            return None
        return (rec.name, round(max(0.0, rec.pos - (time.time() - started)), 2))

    # ---------------------------------------------------------------- commands
    def command(self, c):
        cmd = c.get("cmd")
        if cmd == "listen":
            on = bool(c.get("on"))
            if on != self.listening:
                self.listening = on
                if not on:
                    for ev in self.seg.flush(time.time()):
                        self.schedule(ev)
                self.seg.reset()
                self.vad.reset()
                live = self.live
                if live:
                    live.set_listening(on)
                if not on and self.cfg["provider"] != self.chosen:
                    self.switch_back()
                if not on:
                    self.close_recorder()
            if self.asr:
                self.status("listening" if on else "ready")
        elif cmd == "config":
            for k in ("language", "pause", "maxLen", "sensitivity", "keyterms", "record", "autoGain", "boost"):
                if k in c and c[k] is not None:
                    self.cfg[k] = c[k]
            self.seg.configure(pause=self.pause(), max_len=self.cfg["maxLen"] if self.cfg["provider"] == "local" else 10.0, sensitivity=self.cfg["sensitivity"])
            live = self.live
            if live:
                live.configure(language=self.cfg["language"], sensitivity=self.cfg["sensitivity"], pause=self.cfg["pause"],
                               keyterms=self.cfg.get("keyterms"))
            self.apply_decoding()
        elif cmd == "phrases":
            # the lines likely to be said now (server.js phraseList): the verses on the screen and the next ones, and the
            # songs shown lately ([] when Settings has it off)
            clean = lambda xs: [str(x)[:300] for x in (xs or []) if str(x).strip()][:400]  # noqa: E731
            self.phrase_songs, self.phrase_verses = clean(c.get("songs")), clean(c.get("verses"))
            self.use_phrases()
        elif cmd == "input":
            spec = {k: c[k] for k in ("kind", "name", "path", "play", "realtime", "t") if k in c}
            if spec.get("kind") == "file":
                prev = self.want_input if self.want_input.get("kind") != "file" else self.want_input.get("after")
                spec["after"] = prev or {"kind": "mic", "name": ""}
            if spec.get("kind") == "mic" and spec.get("name") and not audio_io.portaudio_has(spec["name"]):
                self.portaudio_stale = True  # (plugged in since PortAudio started: it must read the devices again)
            if spec != self.want_input or self.input is None or getattr(self.input, "fallback", False):
                self.want_input = spec
                self.input_fail = 0
                self.open_input()
        elif cmd == "file":
            if self.input is not None and self.input.kind == "file":
                self.input.control(c.get("action"), c.get("t"))
                if c.get("action") == "seek":
                    self.seg.reset()
        elif cmd == "transcribe":
            threading.Thread(target=self.transcribe_command, args=(c.get("id"), c.get("path")), daemon=True).start()
        elif cmd == "devices":
            self.send_devices()
        elif cmd == "quit":
            self.close_recorder()
            raise SystemExit(0)

    # ---------------------------------------------------------------- transcribing
    def schedule(self, ev):
        kind, sid, audio, started = ev
        if kind == "final" and os.environ.get("VF_SEG_LOG"):          # (tests: how much sound goes to the model)
            log(f"sentence {sid}: {len(audio) / audio_io.RATE:.2f} s of sound, at {self.audio_t:.2f} s")
        job = (sid, audio, started, time.time(), self.asr is None)      # (… when it was heard, and whether a model was there)
        with self.lock:
            if kind == "final":
                self.finals.append(job)
                if self.partial and self.partial[0] == sid:
                    self.partial = None
            elif sid not in self.done_ids:
                self.partial = job
        self.wake.set()

    def start_worker(self):
        self.worker_thread = threading.Thread(target=self.worker, daemon=True, name="asr")
        self.worker_thread.start()

    def worker(self):
        """Turns the waiting sentences into text, one at a time, for as long as the engine runs. Nothing that goes wrong
        with one sentence may stop it (the main loop also starts it again if it ever ends)."""
        while True:
            self.wake.wait(0.2)
            self.wake.clear()
            try:
                self.work()
            except Exception:
                log("The transcribing thread hit a problem and carries on:\n" + traceback.format_exc())
                time.sleep(0.2)
            finally:
                self.busy_since = 0.0

    def work(self):
        while True:
            asr = self.asr                   # (this one, to the end of the sentence, whatever happens to self.asr meanwhile)
            now = time.time()
            with self.lock:
                if asr is None or getattr(asr, "streaming", False):
                    # No model at the moment (it is loading, or being changed): the sentences wait for it, 40 s at most.
                    while self.finals and now - self.finals[0][3] > 40:
                        self.finals.pop(0)
                    self.partial = None
                    return
                job, kind = None, None
                if self.finals:
                    job, kind = self.finals.pop(0), "final"
                elif self.partial:
                    job, kind = self.partial, "partial"
                    self.partial = None
                backlog = len(self.finals)
            if job is None:
                return
            sid, audio, started, queued, no_model = job
            if kind == "partial" and (sid in self.done_ids or backlog):
                continue
            dur = len(audio) / audio_io.RATE
            late = kind == "final" and no_model and time.time() - queued > 3      # it waited for a model to load
            self.busy_since, self.busy_len = time.time(), dur
            try:
                with self.asr_lock:
                    if self.asr is not asr:              # the model was changed while this sentence waited its turn
                        if kind == "final":
                            with self.lock:
                                self.finals.insert(0, job)
                        continue
                    more = {"both": True} if self.interp else {}
                    text, lang, score, took = asr.transcribe(audio, self.cfg["language"], final=(kind == "final"), **more)
                self.errors_in_row = 0
            except Exception as e:
                self.errors_in_row += 1
                log("Could not transcribe a sentence:", e)
                log(traceback.format_exc())
                if self.errors_in_row >= 3:
                    self.recover(e)
                continue
            finally:
                self.busy_since = 0.0
            if kind == "final":
                self.done_ids.add(sid)
                if len(self.done_ids) > 500:
                    self.done_ids = set(sorted(self.done_ids)[-200:])
                if text:
                    self.note_language(text)
                    ev = {"ev": "final", "seg": sid, "text": text, "lang": lang, "start": round(started, 2),
                          "dur": round(dur, 2), "ms": int(took * 1000), "score": round(score, 3), "billed": 0,
                          "provider": self.cfg["provider"]}
                    if late:
                        ev["late"] = True                # heard a while ago: for the transcript, not for the screen
                    self.out(ev)
                if backlog >= 4 and not self.behind_warned:
                    self.behind_warned = True
                    self.out({"ev": "warn", "message": f"The speech model is {backlog} sentences behind — this PC is struggling to keep up."})
                elif backlog == 0:
                    self.behind_warned = False
            elif text:
                self.out({"ev": "partial", "seg": sid, "text": text, "lang": lang})

    def transcribe_command(self, cid, path):
        """A spoken command from the phone remote: a short recording, transcribed on its own."""
        try:
            if self.asr is None:
                raise RuntimeError("the speech model is still loading")
            import av
            c = av.open(path)
            rs = av.AudioResampler(format="flt", layout="mono", rate=audio_io.RATE)
            parts = [x.to_ndarray().reshape(-1) for fr in c.decode(c.streams.audio[0]) for x in rs.resample(fr)]
            parts += [x.to_ndarray().reshape(-1) for x in rs.resample(None)]
            c.close()
            audio = np.concatenate(parts).astype(np.float32)[: audio_io.RATE * 30] if parts else np.zeros(0, np.float32)
            if len(audio) < audio_io.RATE * 0.3:
                raise RuntimeError("the recording was empty")
            peak = float(np.abs(audio).max()) or 1.0
            audio = audio * min(10.0, 0.5 / peak)      # phone recordings can be quiet
            with self.asr_lock:
                asr = self.asr
                if asr is None:
                    raise RuntimeError("the speech model is still loading")
                text, lang, score, took = asr.transcribe(audio, self.cfg["language"], final=True)
            self.out({"ev": "command-text", "id": cid, "text": text, "lang": lang})
        except Exception as e:
            self.out({"ev": "command-text", "id": cid, "error": str(e)})

    def recover(self, err):
        """The model failed three sentences in a row: it is loaded again (its SamehASR server started afresh), on the
        processor if it was on the graphics card (a card that fails once in a service tends to fail again)."""
        self.errors_in_row = 0
        asr = self.asr
        if asr is None or getattr(asr, "streaming", False):
            return
        if getattr(asr, "device", "") == "gpu":
            self.force_cpu = True
        self.out({"ev": "warn", "message": f"The speech model had a problem ({err}). Starting it again" +
                  (" on the processor." if self.force_cpu and getattr(asr, "device", "") == "gpu" else ".")})
        with self.asr_lock:
            self.asr = None
        try:
            asr.close()
        except Exception:
            pass
        self.load_model()

    # ---------------------------------------------------------------- main loop
    def first_commands(self, commands):
        """The app sends its settings (language, Bible-name hints, input, listening) the moment the engine starts. They
        are taken before the speech service is set up, so that it starts with them."""
        end, got = time.time() + 1.5, False
        while time.time() < end:
            try:
                c = commands.get(timeout=0.05)
            except queue.Empty:
                if got:
                    return
                continue
            got = True
            try:
                self.command(c)
            except SystemExit:
                raise
            except Exception as e:
                log("Bad command:", e)

    def run(self, commands, preload=False):
        if preload:                                  # testing a file by hand: load the model first
            self.load_model()
            if self.asr is None:
                return
            t0 = time.time()                         # (a live service: until it is connected)
            while self.state not in ("ready", "listening", "error") and time.time() - t0 < 40:
                time.sleep(0.1)
        else:
            if self.args.managed:
                self.first_commands(commands)
            threading.Thread(target=self.load_model, daemon=True, name="load-model").start()
        self.start_worker()
        self.out({"ev": "hello", "version": VERSION, "pid": os.getpid()})
        self.send_devices()
        if self.input is None:
            self.open_input()
        rms_acc, n_acc = 0.0, 0
        while True:
            now = time.time()
            try:
                while True:
                    self.command(commands.get_nowait())
            except queue.Empty:
                pass
            self.check_input(now)
            self.watch_devices(now)
            inp = self.input
            fast_file = inp is not None and inp.kind == "file" and not inp.realtime
            if fast_file and len(self.finals) >= 2:
                time.sleep(0.02)                         # testing a file at full speed: let the model catch up
                frame = None
            else:
                try:
                    frame = self.frames.get(timeout=0.05)
                except queue.Empty:
                    frame = None
            if frame is not None:
                self.audio_t += len(frame) / audio_io.RATE
                power = float(np.mean(frame * frame))
                rms_acc += power
                n_acc += 1
                if power > 0:
                    self.last_sound = now
                    if power > 3.2e-7:                   # above -65 dB
                        self.last_loud = now
                raw = frame
                if self.cfg.get("autoGain", True) and not (inp is not None and inp.kind == "file"):
                    try:
                        frame = self.gain.process(frame)
                    except Exception as e:  # (never the reason the engine stops)
                        log(f"Auto gain: {e}")
                        self.gain = audio_io.AutoGain()
                self.record(frame)
                try:
                    self.music.feed(raw, now)
                except Exception as e:  # (never the reason the engine stops)
                    log(f"Music meter: {e}")
                    self.music = MusicMeter()
                if self.kind is not None:
                    try:
                        k = self.kind.feed(raw)
                        if k:
                            self.sing_p, self.kind_now = k["p"][2], k["kind"]
                            if k["kind"] == "singing":
                                self.sing_at = self.audio_t
                    except Exception as e:  # (never the reason the engine stops)
                        log(f"Sound kind: {e}")
                        self.kind, self.sing_p = None, 0.0
                # the songs' lines while singing is heard, and SONG_HOLD seconds after
                if self.kind is not None:
                    self.singing_now(self.audio_t - self.sing_at < SONG_HOLD)
                else:
                    self.singing_now(self.music_on or self.audio_t - self.music_off_at < SONG_HOLD)
                if self.listening:
                    p = self.vad(frame)
                    self.speech_p = max(p, self.speech_p * 0.8)
                    if self.cfg["provider"] in LIVE_NAMES:
                        live = self.live
                        if live:                         # (while it starts, the sound isn't kept for later)
                            live.level = power           # (its pause in silence goes by the sound as it came in)
                            live.feed(frame, p, now)
                    elif self.kind is not None:
                        # singing counts as voice (else the songs never reach the model), and the band playing between
                        # the lines of a song keeps the sentence open for 3 s, so a sung line reaches the model whole
                        if self.sing_p >= 0.5:
                            p_seg = max(p, self.sing_p)
                        elif self.audio_t - self.sing_at < 3.0 and self.kind_now in ("singing", "music"):
                            p_seg = max(p, 0.6)
                        else:
                            p_seg = p
                        for ev in self.seg.feed(frame, p_seg, now):
                            self.schedule(ev)
                    else:
                        for ev in self.seg.feed(frame, p, now):
                            self.schedule(ev)
                    if self.frames.qsize() > 600 and not fast_file:   # 20 s waiting: the PC is overloaded
                        log("Audio is piling up; skipping some to catch up.")
                        for _ in range(300):
                            self.frames.get_nowait()
            live = self.live
            if live:
                live.tick(now)
            self.check_silence(now)
            # the transcribing thread must be there, and must not sit on one sentence for ever
            busy = now - self.busy_since if self.busy_since else 0.0
            if not self.worker_thread.is_alive():
                log("The transcribing thread had stopped: starting it again.")
                self.out({"ev": "warn", "message": "The speech engine had a problem and put itself right."})
                self.start_worker()
            elif busy > max(90.0, 8 * self.busy_len) and self.args.managed:
                log(f"One sentence has taken {busy:.0f} s: the speech model is stuck. Stopping, for the app to start the engine afresh.")
                self.close_recorder()
                os._exit(43)
            if now - self.last_level_emit >= 0.1 and n_acc:
                rms = (rms_acc / n_acc) ** 0.5
                db = 20 * np.log10(rms) if rms > 1e-9 else -100.0
                self.out({"ev": "level", "db": round(float(db), 1), "speech": round(self.speech_p, 2)})
                rms_acc, n_acc, self.last_level_emit = 0.0, 0, now
                self.speech_p *= 0.5
            # (every half second of sound, by the sound's own clock: a test recording read at full speed is looked at as
            # often as live sound)
            if self.audio_t - self.music_at >= 0.5 and self.listening:
                self.music_at = self.audio_t
                try:
                    m = self.music.analyze()
                    if m:
                        level = float(m["music"])
                        on = level >= 0.5 or (self.music_on and level >= 0.3)
                        if on != self.music_on:
                            self.music_on = on
                            if not on:
                                self.music_off_at = self.audio_t
                        self.out({"ev": "music", "music": round(level, 2), "bpm": round(float(m["bpm"] or 0))})
                except Exception as e:
                    log(f"Music meter: {e}")
            if now - self.last_hb >= 2.0:
                self.last_hb = now
                with self.lock:
                    backlog = len(self.finals)
                    oldest = now - self.finals[0][3] if self.finals else 0.0
                inp, asr = self.input, self.asr
                self.out({"ev": "hb", "uptime": int(now - START), "backlog": backlog, "listening": self.listening,
                          "input": inp.label if inp else "", "inputKind": inp.kind if inp else "",
                          "busy": round(busy, 1), "oldest": round(oldest, 1), "silent": self.silent,
                          "recording": bool(self.recorder),
                          "speed": round(asr.speed, 3) if asr and getattr(asr, "speed", None) is not None else None})


def read_commands(q):
    try:
        for line in sys.stdin.buffer:
            line = line.strip()
            if not line:
                continue
            try:
                q.put(json.loads(line.decode("utf-8")))
            except Exception as e:
                log("Bad command:", e)
    except Exception:
        pass
    # the app is gone: finish the recording properly, then stop (at once, if that takes more than a few seconds)
    log("The app closed; stopping the speech engine.")
    q.put({"cmd": "quit"})
    time.sleep(5)
    os._exit(0)


def main():
    ap = argparse.ArgumentParser(description="Arabic Church Assistant speech engine")
    ap.add_argument("--file", help="transcribe an audio/video file and print the text")
    ap.add_argument("--fast", action="store_true", help="with --file: as fast as possible, without playing it")
    ap.add_argument("--quiet", action="store_true", help="with --file: in real time, without playing it on the speakers")
    ap.add_argument("--list-devices", action="store_true")
    ap.add_argument("--model", help="the speech model's folder (default: models\\" + "sameh-speech-model-v3 beside this file)")
    ap.add_argument("--language", default="auto", choices=["auto", "ar", "en"])
    ap.add_argument("--provider", default="local", help="local; google (through Chrome, free); or soniox (paid, key in VF_STT_KEY)")
    ap.add_argument("--managed", action="store_true", help="started by the app (JSON on stdin/stdout)")
    ap.add_argument("--phrases", help="with --file: a file of songs' lines to listen out for while singing is heard, one a line")
    ap.add_argument("--verse-phrases", help="with --file: a file of verses' lines to listen out for (always), one a line")
    ap.add_argument("--boost", type=float, help="how strongly the lines are preferred (default: samehasr.BOOST_DEFAULT)")
    args = ap.parse_args()

    if args.list_devices:
        d = audio_io.list_devices()
        print("Microphones:")
        for m in d["mics"]:
            print("  ", m["name"], "(Windows default)" if m["default"] else "")
        print("Speakers (\"this PC's sound\"):")
        for s in d["speakers"]:
            print("  ", s["name"], "(Windows default)" if s["default"] else "")
        return

    out = Out(json_mode=args.managed)
    eng = Engine(out, args)
    eng.cfg["language"] = args.language
    eng.cfg["boost"] = args.boost
    for name, attr in (("phrases", "phrase_songs"), ("verse_phrases", "phrase_verses")):
        f = getattr(args, name)
        if f:
            setattr(eng, attr, [l.strip() for l in open(f, encoding="utf-8") if l.strip()][:400])
    eng.phrases = list(eng.phrase_verses)
    commands = queue.Queue()
    if args.managed:
        threading.Thread(target=read_commands, args=(commands,), daemon=True, name="stdin").start()
    else:
        fast = args.fast and args.provider not in LIVE_NAMES     # a live service has to hear the sound in real time
        eng.want_input = ({"kind": "file", "path": args.file, "play": not (args.fast or args.quiet), "realtime": not fast}
                          if args.file else {"kind": "mic", "name": ""})
        eng.listening = True

        def stop_when_done():
            while True:
                time.sleep(0.5)
                inp = eng.input
                if args.file and (inp is None or inp.kind != "file") and eng.asr and not eng.finals and eng.frames.empty() and eng.want_input.get("kind") != "file":
                    if eng.live:                     # the last sentence: close it and wait for its text
                        eng.live.set_listening(False)
                        time.sleep(4)
                    time.sleep(1.5)
                    os._exit(0)
        threading.Thread(target=stop_when_done, daemon=True).start()
    try:
        eng.run(commands, preload=bool(args.file) and not args.managed)
    except SystemExit:
        pass
    except KeyboardInterrupt:
        pass
    os._exit(0)


if __name__ == "__main__":
    main()
