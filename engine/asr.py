"""Voice detection (Silero VAD), sentence cutting, and speech-to-text (Cohere Transcribe 2, or its Nano)."""
import gc
import os
import re
import time

import numpy as np

from audio_io import FRAME, RATE

HERE = os.path.dirname(os.path.abspath(__file__))
FRAME_S = FRAME / RATE


# --------------------------------------------------------------------------------------------- voice detection
class VoiceDetector:
    """Silero VAD (MIT licence): the chance that a 32 ms frame contains speech. Unlike a loudness threshold
    it isn't fooled by music, the PA system's hum or the room getting louder."""

    def __init__(self, path=None):
        import onnxruntime
        opts = onnxruntime.SessionOptions()
        opts.inter_op_num_threads = 1
        opts.intra_op_num_threads = 1
        opts.log_severity_level = 4
        self.sess = onnxruntime.InferenceSession(path or os.path.join(HERE, "silero_vad.onnx"),
                                                 providers=["CPUExecutionProvider"], sess_options=opts)
        self.reset()

    def reset(self):
        self.h = np.zeros((1, 1, 128), np.float32)
        self.c = np.zeros((1, 1, 128), np.float32)
        self.ctx = np.zeros(64, np.float32)

    def __call__(self, frame):
        x = np.concatenate([self.ctx, frame]).reshape(1, -1).astype(np.float32)
        out, self.h, self.c = self.sess.run(None, {"input": x, "h": self.h, "c": self.c})
        self.ctx = frame[-64:]
        return float(np.asarray(out).reshape(-1)[0])


# --------------------------------------------------------------------------------------------- sentence cutting
class Segmenter:
    """Collects the frames of one stretch of speech. Gives:
       ("partial", id, audio) every ~0.7 s while someone speaks (live preview), and
       ("final", id, audio)   after a short pause, or after max_len seconds without one — then it cuts at
                               the quietest moment of the last few seconds, between two words."""

    def __init__(self, pause=0.5, max_len=15.0, sensitivity=0.5, partial_every=0.7):
        self.configure(pause, max_len, sensitivity, partial_every)
        self.seg_id = 0
        self.reset()

    def configure(self, pause=None, max_len=None, sensitivity=None, partial_every=None):
        if pause is not None:
            self.end_frames = max(6, int(round(float(pause) / FRAME_S)))
        if max_len is not None:
            self.max_frames = int(float(max_len) / FRAME_S)
        if sensitivity is not None:
            s = min(0.9, max(0.1, float(sensitivity)))
            self.start_p = 1.0 - s            # sensitivity 0.5 -> starts at 0.5
            self.cont_p = max(0.15, self.start_p - 0.15)
        if partial_every is not None:
            self.partial_frames = max(10, int(float(partial_every) / FRAME_S))

    def reset(self):
        self.frames, self.probs = [], []
        self.pre = []
        self.in_speech = False
        self.silence = 0
        self.speech = 0
        self.since_partial = 0
        self.started_at = 0.0

    PRE = 10        # 0.32 s kept from before the speech starts
    POST = 6        # 0.19 s kept after it ends
    MIN_SPEECH = 8  # shorter sounds are coughs and clicks

    def feed(self, frame, prob, now):
        out = []
        if not self.in_speech:
            self.pre.append(frame)
            if len(self.pre) > self.PRE:
                self.pre.pop(0)
            if prob >= self.start_p:
                self.in_speech = True
                self.seg_id += 1
                self.frames = list(self.pre)
                self.probs = [0.0] * (len(self.frames) - 1) + [prob]
                self.pre = []
                self.speech, self.silence, self.since_partial = 1, 0, 0
                self.started_at = now - len(self.frames) * FRAME_S
            return out
        self.frames.append(frame)
        self.probs.append(prob)
        self.since_partial += 1
        if prob >= self.cont_p:
            self.silence = 0
            self.speech += 1
        else:
            self.silence += 1
        if self.silence >= self.end_frames:
            keep = len(self.frames) - self.silence + self.POST
            if self.speech >= self.MIN_SPEECH:
                out.append(("final", self.seg_id, np.concatenate(self.frames[:keep]), self.started_at))
            tail = self.frames[-self.PRE:]
            self.reset()
            self.pre = tail
            return out
        if len(self.frames) >= self.max_frames:
            # no pause for a long time: cut at the quietest moment of the last 4 seconds
            look = min(len(self.frames) - 1, int(4.0 / FRAME_S))
            lo = max(int(3.0 / FRAME_S), len(self.frames) - look)
            win = np.convolve(np.array(self.probs[lo:]), np.ones(5) / 5, mode="same")
            cut = lo + int(np.argmin(win)) + 1
            out.append(("final", self.seg_id, np.concatenate(self.frames[:cut]), self.started_at))
            rest, rest_p = self.frames[cut:], self.probs[cut:]
            self.seg_id += 1
            self.started_at = self.started_at + cut * FRAME_S
            self.frames, self.probs = rest, rest_p
            self.speech = sum(1 for p in rest_p if p >= self.cont_p)
            self.since_partial = 0
            return out
        if self.since_partial >= self.partial_frames and self.speech >= 12:
            self.since_partial = 0
            out.append(("partial", self.seg_id, np.concatenate(self.frames), self.started_at))
        return out

    def flush(self, now):
        out = []
        if self.in_speech and self.speech >= self.MIN_SPEECH:
            out.append(("final", self.seg_id, np.concatenate(self.frames), self.started_at))
        self.reset()
        return out


# --------------------------------------------------------------------------------------------- text clean-up
# Phrases speech models invent on silence, music or applause (YouTube subtitles they were trained on).
HALLUCINATIONS = ("نانسي قنقر", "اشتركوا في القناة", "اشترك في القناة", "شكرا للمشاهدة", "شكراً للمشاهدة",
                  "لا تنسوا الاشتراك", "ترجمة نانسي", "thank you for watching", "thanks for watching", "please subscribe",
                  "like and subscribe", "subtitles by", "amara.org")
_LATIN = re.compile(r"[A-Za-z]")
_ARABIC = re.compile(r"[؀-ۿ]")


def latin_share(text):
    lat, ar = len(_LATIN.findall(text)), len(_ARABIC.findall(text))
    return lat / max(1, lat + ar)


# with an interpreter: how sure the model must be of an answer for it to be kept beside the other language's
BOTH_MIN = -0.30


# asked for Arabic, the model is this unsure or worse: it may have been English
UNSURE = -0.20
_AR_WORD = re.compile(r"[\u0621-\u064A]{2,}")


def two_languages(text):
    """A sentence of English and a sentence of Arabic in one text (a pastor and, straight after, his interpreter).
    (Letters only: «فـو غـــد himself is with you» is not Arabic and English, it is English written badly.
     And sentences: "For the Bid's, خلق Allah السماوات والأرض" changes script word by word, which is one Arabic
     sentence written badly.)"""
    ar = _AR_WORD.findall(text)
    if not (len(_LATIN.findall(text)) >= 12 and len(ar) >= 2 and sum(len(w) for w in ar) >= 8):
        return False
    runs, last = 0, ""
    for w in text.split():
        lat, arb = bool(_LATIN.search(w)), bool(_ARABIC.search(w))
        if lat and arb:
            return False                      # one word in both scripts
        k = "l" if lat else "a" if arb else ""
        if k and k != last:
            runs, last = runs + 1, k
    return runs <= 3


def looped(text):
    """The model went round in circles: one phrase written over and over ("I'm not sure." eight times) is most of
    the text. Such an answer is not what was said, however sure the model is of it."""
    w = (text or "").split()
    return len(w) >= 8 and len(clean_text(text).split()) * 2 <= len(w)


# the model's own marks for silence / noise / music ("@@@فراغ", "@@@ضوضاء") and for speech it could not make out
# ("###", "غير_واضح")
NONSPEECH = re.compile(r"@@@\S*|#{2,}|غير[_ ]واضح")


def clean_text(text):
    text = NONSPEECH.sub(" ", text or "")
    text = " ".join(text.split())
    if not text or re.fullmatch(r"[(\[（][^()\[\]]*[)\]）][.!?]?", text):   # "(تأتأة)", "(Where)": a remark, not speech
        return ""
    low = text.lower()
    if any(h in low for h in HALLUCINATIONS):
        return ""
    text = re.sub(r"(.)\1{3,}", r"\1", text)                    # "يااااااا" -> "يا"
    words = text.split()
    out, i = [], 0
    while i < len(words):                                       # a phrase repeated 4+ times in a row is a loop
        done = False                                            # (a whole sentence of 6+ words: 3 times)
        for n in (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12):
            unit = words[i:i + n]
            if len(unit) < n:
                break
            reps = 1
            while words[i + reps * n:i + (reps + 1) * n] == unit:
                reps += 1
            if reps >= (4 if n < 6 else 3):
                out.extend(unit)
                i += reps * n
                done = True
                break
        if not done:
            out.append(words[i])
            i += 1
    text = " ".join(out)
    if re.fullmatch(r"[\W_]*", text):
        return ""
    return text


# --------------------------------------------------------------------------------------------- speech-to-text
# The models "On this PC" can use (Settings -> Listening -> Which model), both Cohere's, Apache-2.0, December 2026; they
# need a transformers with cohere_asr_v2 (requirements.txt). They replaced Cohere Transcribe Arabic (July 2026) on 10 Dec
# 2026: on two church services, against Soniox's text, 12.8 / 18.8 % different words (Nano 16.1 / 21.5, the Arabic model
# 17.3 / 24.1), the same verses found. "t2": Cohere Transcribe 2 (2B, 4.3 GB, about 4.3 GB of the graphics card's memory).
# "nano": since 3.4.26 the church model: Cohere Transcribe 2 Nano (450M) trained on Arabic church services and worship
# (round four, 11 Dec 2026), in 4 bits (284 MB), run by CrispASR on the processor (crisp.py), not PyTorch. Against Soniox
# on three services 12.1 / 17.1 / 53.8 % different words (Transcribe 2 12.9 / 18.7 / 56.7, Nano 16.3 / 21.6 / 65.4), and
# far better on worship singing; weaker on English words inside Arabic sentences. (Before 3.4.26, "nano" was the stock
# Nano, cohere-transcribe-2.0-nano, run by PyTorch.)
MODELS = {"t2": ("cohere-transcribe-2.0", "Cohere Transcribe 2"),
          "nano": ("church-model-4", "Church model")}
CHURCH_FILE = "model-q4_k.gguf"            # (the church model's CrispASR file, in its folder)


def find_model(explicit=None, which="t2"):
    """The model folder: given on the command line, inside engine\\models, or in the Hugging Face cache (Transcribe 2)."""
    name = MODELS.get(which, MODELS["t2"])[0]
    cands = [explicit] if explicit else []
    cands.append(os.path.join(HERE, "models", name))
    if which == "nano":                        # (the church model: its CrispASR file)
        return next((c for c in cands if c and os.path.isfile(os.path.join(c, CHURCH_FILE))), None)
    for c in cands:
        if c and os.path.isfile(os.path.join(c, "config.json")) and os.path.isfile(os.path.join(c, "model.safetensors")):
            return c
    try:
        from huggingface_hub import snapshot_download
        p = snapshot_download("CohereLabs/" + name, local_files_only=True)
        if os.path.isfile(os.path.join(p, "model.safetensors")):
            return p
    except Exception:
        pass
    return None


# letters of a script that is neither Arabic nor Latin (Japanese, Chinese, Korean, Greek, Cyrillic…), and the accented
# Latin letters of the other languages Transcribe 2 knows: an answer in a language nobody in church speaks
OTHER_SCRIPT = re.compile(r"[Ͱ-ϿЀ-ӿ぀-ヿ㐀-鿿가-힯"
                          r"àâçéèêëîïôûùüÿñãõąćęłńóśźżđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹäöß]", re.I)


def gpu_device(torch):
    """The graphics card the model can run on: "cuda" (NVIDIA), "xpu" (Intel Arc: the Core Ultra laptops' graphics and
    the Arc cards, with PyTorch's Intel graphics build that Setup installs), or None."""
    try:
        if torch.cuda.is_available():
            return "cuda"
    except Exception:
        pass
    try:
        if hasattr(torch, "xpu") and torch.xpu.is_available():
            return "xpu"
    except Exception:
        pass
    return None


def free_gpu(torch, device):
    """The graphics card's memory back, after the model was let go."""
    try:
        if device == "cuda":
            torch.cuda.empty_cache()
        elif device == "xpu":
            torch.xpu.empty_cache()
    except Exception:
        pass


class Transcriber:
    """Cohere Transcribe 2 (or its Nano): Arabic (MSA, Egyptian and other dialects) and English, also mixed."""
    beams = 1          # (answers weighed for a finished sentence: set when the model is loaded)
    nano = False
    v2 = False         # it finds the language itself on longer sounds (True once loaded; the drills also try it off)
    label = "Cohere Transcribe 2"

    def __init__(self, model_dir, device="auto", log=print):
        import torch
        self.torch = torch
        self.log = log
        try:
            from transformers import AutoModelForSpeechSeq2Seq as ModelClass, AutoProcessor, CohereAsrV2Processor  # noqa: F401
        except ImportError:
            raise RuntimeError("the speech model needs a newer transformers (run Setup again, or choose the model again in Settings)")
        self.v2 = True
        self.nano = "nano" in model_dir.replace("\\", "/").lower()     # (the Hugging Face cache: …--cohere-transcribe-2.0-nano/snapshots/<hash>)
        self.label = "Cohere Transcribe 2 Nano" if self.nano else "Cohere Transcribe 2"
        gpu = gpu_device(torch) if device != "cpu" else None
        self.device = gpu or "cpu"
        self.gpu_name = torch.cuda.get_device_name(0) if gpu == "cuda" else torch.xpu.get_device_name(0) if gpu == "xpu" else ""
        if not gpu:
            torch.set_num_threads(max(2, min(16, (os.cpu_count() or 4) // 2)))
        self.processor = AutoProcessor.from_pretrained(model_dir)
        self.tok = self.processor.tokenizer
        if not gpu:
            # bfloat16 first only on a processor with instructions for it (AVX-512 BF16 or AMX: Ryzen 7000 and newer, recent
            # Xeons); elsewhere float32 straight away. Trying bfloat16 on the others loaded the model twice before the test
            # threw it away (10 Dec 2026, Nano on AVX2: 3.2 GB of memory instead of 2).
            ok = [getattr(torch.cpu, n, None) for n in ("_is_avx512_bf16_supported", "_is_amx_tile_supported")]
            bf16 = not all(ok) or any(f() for f in ok)
            dtypes = [torch.bfloat16, torch.float32] if bf16 else [torch.float32]
        else:
            # (Transcribe 2 was made in bfloat16: on a card that has it, that; else half precision)
            bf16 = False
            try:
                bf16 = torch.cuda.is_bf16_supported() if gpu == "cuda" else bool(torch.xpu.is_bf16_supported())
            except Exception:
                pass
            dtypes = [torch.bfloat16] if bf16 else [torch.float16]
        self.model = None
        for dt in dtypes:
            self.dtype = dt
            model = ModelClass.from_pretrained(model_dir, dtype=dt)
            self.model = model.to(self.device).eval()
            took = self._warm_up()
            # bfloat16 is fast only on processors made for it; otherwise float32 is quicker
            if gpu or dt != torch.bfloat16 or took < 0.6:
                break
            log(f"bfloat16 is slow on this processor ({took:.2f}s for the test); trying float32")
            del model, self.model
            gc.collect()
        # Nano: a finished sentence is decoded weighing 4 answers (beam search) where the card is fast enough for it: an
        # NVIDIA card always, an Intel one when the 3-second test took under 0.4 s (10 Dec: 17.5 % word errors on mixed
        # Arabic and English instead of 18.4). Transcribe 2: one answer (4 gave 12.9 % instead of 13.2, for more of the
        # card's time; it already keeps an RTX 4070 busy a third of the time while someone speaks).
        self.beams = 4 if self.nano and (gpu == "cuda" or (gpu and took < 0.4)) else 1
        self.test_s = round(took, 3)     # (the app's check: Nano on a processor too slow for Automatic, server.js NANO_SLOW)
        log(f"Speech model on the {self.describe}: 3 seconds of sound took {took:.2f}s"
            + (f"; {self.beams} answers weighed for each sentence" if gpu else ""))
        self.speed = 0.0

    def _warm_up(self):
        a = (np.random.default_rng(1).standard_normal(RATE * 3) * 0.01).astype(np.float32)
        self._decode(a, "ar", beams=1)
        t0 = time.time()
        self._decode(a, "ar", beams=1)
        return time.time() - t0

    @property
    def describe(self):
        if self.device in ("cuda", "xpu"):
            return f"graphics card ({self.gpu_name})"
        return "processor (CPU, " + ("bfloat16" if self.dtype == self.torch.bfloat16 else "float32") + ")"

    def _decode(self, audio, lang, beams=1):
        """lang: 'ar', 'en', or None (it finds the language itself)."""
        torch = self.torch
        inputs = self.processor.apply_transcription_request(audio, language=lang)
        inputs = inputs.to(self.device, dtype=self.dtype)
        chunks = inputs.pop("audio_chunk_index", None)
        max_new = int(min(440, len(audio) / RATE * 12 + 16))
        with torch.inference_mode():
            o = self.model.generate(**inputs, max_new_tokens=max_new, num_beams=beams,
                                    output_scores=True, return_dict_in_generate=True)
        if beams > 1 and getattr(o, "sequences_scores", None) is not None:
            score = float(o.sequences_scores[0])
        else:
            sc = self.model.compute_transition_scores(o.sequences, o.scores, normalize_logits=True)
            score = float(sc[0].float().mean()) if sc.numel() else -9.0
        kw = {"audio_chunk_index": chunks} if chunks is not None else {}
        text = self.processor.decode(o.sequences, skip_special_tokens=True, **kw)
        text = " ".join(text) if isinstance(text, list) else text
        return text.strip(), score

    def transcribe(self, audio, mode="auto", final=True, both=False):
        """mode: 'ar' (Arabic, English quotes still come out in English), 'en', or 'auto'.
        The model writes the language it is asked for. Asked for Arabic when English was spoken it usually writes the
        English anyway, but sometimes a few Arabic words it is unsure of («ما قمنا به يبدو» for "What he started, he will
        continue"). So in 'auto' it is asked for English too whenever its Arabic answer is English, or unsure, and
        the surer answer is kept.
        both: an interpreter is at work. The pastor's English and the interpreter's Arabic then run into each other
        and even overlap, so it is always asked for both, and when the answers are an English sentence and an Arabic
        one, both are kept (English first: "He needs us to cooperate with him. يريدنا أن نتعاون معه"). An answer it
        is unsure of is left out: asked for a language nobody spoke, it makes up a translation, and is unsure of it.
        An English answer that is not what was said never replaces the Arabic one, and is never put beside it: a
        loop, or one with fewer than half the Arabic answer's words ("What is this?" for a sound of four seconds).
        Nor are two sentences kept where the sound is too short to hold them both (a short sentence, and the
        model's own translation of it).
        Returns (text, lang, score, seconds)."""
        t0 = time.time()
        beams = self.beams if final else 1
        lang = "en" if mode == "en" else "ar"
        # (since 3.4.26, from the AI model test copy) the church model learned interpreted services as they are, the
        # English and its Arabic in one answer when it is asked for no language: with an interpreter at work it is asked
        # that way first, and its answer is kept when it holds both languages (else the two answers below, as before)
        if self.v2 and self.nano and both and len(audio) >= RATE * 2:
            text, score = self._decode(audio, None, beams)
            lat = latin_share(text)
            if not OTHER_SCRIPT.search(text) and (two_languages(text) or 0.15 <= lat <= 0.85) and not looped(text):
                return clean_text(text), ("en" if lat > 0.5 else "ar"), score, time.time() - t0
        if self.v2 and mode == "auto" and not both and len(audio) >= RATE * 4:
            # Transcribe 2 on 4 s or more: it finds the language itself (Cohere's advice; the same or better on mixed and
            # dialect speech). An answer in a language nobody in church speaks is asked again in Arabic. (Shorter sounds go
            # the Arabic model's way below: left to itself, it wrote «حاضر يا فندم» as Japanese.)
            text, score = self._decode(audio, None, beams)
            if OTHER_SCRIPT.search(text):
                text, score = self._decode(audio, "ar", beams)
            mode = "done"
        else:
            text, score = self._decode(audio, lang, beams)
        if mode == "auto" and lang == "ar" and len(audio) > RATE * 0.6 and (both or latin_share(text) > 0.5 or score < UNSURE):
            t2, s2 = self._decode(audio, "en", beams)
            a_en, e_en = latin_share(text) > 0.5, latin_share(t2) > 0.5
            a_two, e_two = two_languages(text), two_languages(t2)
            dur = len(audio) / RATE
            wa, we = len(clean_text(text).split()), len(clean_text(t2).split())
            # an English answer that is not what was said: a loop, or far too little beside the Arabic answer
            bad_e = (looped(t2) and not looped(text)) or (e_en and not a_en and we * 2 < wa)
            if both and (a_two or e_two):
                if e_two and not bad_e and (not a_two or s2 >= score):
                    text, score = t2, s2                          # the model wrote both by itself
            elif both and e_en and not a_en:
                keep_e = s2 >= BOTH_MIN and we >= 3 and not bad_e
                keep_a = score >= BOTH_MIN and wa >= 2
                # (is there room in the sound for both sentences? about 3 English or 2.3 Arabic words a second)
                room = dur >= 2.5 or we / 3.0 + wa / 2.3 <= dur * 1.15
                if keep_e and keep_a and room:
                    text, score = clean_text(t2) + " " + clean_text(text), min(score, s2)
                elif keep_e and keep_a:
                    if s2 > score:                                # one sentence, written twice: the surer answer
                        text, score = t2, s2
                elif (keep_e or s2 >= score + 0.1) and not bad_e:
                    text, score = t2, s2
            elif e_en and not bad_e and ((a_en and s2 >= score - 0.02) or (not a_en and s2 >= score + 0.1)):
                text, score = t2, s2                              # English: written the English way
        if latin_share(text) > 0.5:
            lang = "en"
        took = time.time() - t0
        self.speed = 0.8 * self.speed + 0.2 * (took / max(0.5, len(audio) / RATE)) if self.speed else took / max(0.5, len(audio) / RATE)
        # Intel graphics: the 3-second test is quiet noise, quickly written, so it can promise more than real speech
        # gives (29 Nov, the Arc 140V: the test 0.24 s, but 0.5-1.4 s for sentences of one or two seconds, with 4 answers
        # weighed). A finished sentence that took over 0.6 s and over a third of its own length: one answer from then on.
        if final and self.beams > 1 and self.device == "xpu" and took > 0.6 and took > 0.35 * len(audio) / RATE:
            self.beams = 1
            self.log(f"A sentence of {len(audio) / RATE:.1f} s took {took:.2f}s on the graphics card: one answer for each sentence from now on, for speed.")
        return clean_text(text), lang, score, took
