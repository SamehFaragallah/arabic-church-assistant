"""Downloads Sameh's AI Speech Model: the zip that church-model.json names (on the app's release on GitHub), carrying on
where a broken-off download stopped, checked against its size and SHA-256, then unpacked.

  python get_model.py <engine folder>                    Windows (engine\\setup.ps1 -Nano): the model into
                                                         engine\\models\\<name>, SamehASR into engine\\SamehASR
  python get_model.py <engine folder> --models-into DIR  a Mac (server.js): only the model, into DIR\\<name> (the Mac
                                                         app carries its own SamehASR, and nothing may be written inside it)

Prints a line for each step ("Downloading …", "Installing …", "ok"); exits 1 when it could not.
The part downloaded so far is kept in the model's own folder (<name>.zip.part), so the app shows its size as progress."""
import argparse
import hashlib
import json
import os
import shutil
import sys
import time
import urllib.error
import urllib.request
import zipfile

ap = argparse.ArgumentParser()
ap.add_argument("engine")
ap.add_argument("--models-into")
a = ap.parse_args()

info = json.load(open(os.path.join(a.engine, "church-model.json"), encoding="utf-8-sig"))
name, file, url = info["name"], info.get("file") or "model-q4_k.gguf", info["url"]
size, sha = int(info.get("size") or 0), (info.get("sha256") or "").lower()
models = a.models_into or os.path.join(a.engine, "models")
mdir = os.path.join(models, name)
exe = os.path.join(a.engine, "SamehASR", "SamehASR.exe")
if os.path.isfile(os.path.join(mdir, file)) and (a.models_into or os.path.isfile(exe)):
    print("The model is here already.")
    sys.exit(0)
os.makedirs(mdir, exist_ok=True)
part = os.path.join(mdir, name + ".zip.part")
print(f"Downloading Sameh's AI Speech Model ({round(size / 1048576) if size else '?'} MB)...", flush=True)
fails = 0
while True:
    have = os.path.getsize(part) if os.path.exists(part) else 0
    if size and have >= size:
        break
    head = {"User-Agent": "ArabicChurchAssistant-Setup"}
    if have:
        head["Range"] = f"bytes={have}-"
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=head), timeout=60) as r:
            whole = have and r.status != 206                  # (the whole file came: from the start again)
            with open(part, "wb" if whole or not have else "ab") as f:
                while True:
                    b = r.read(1 << 20)
                    if not b:
                        break
                    f.write(b)
        if not size:
            break
    except Exception as e:
        if isinstance(e, urllib.error.HTTPError) and e.code == 416:
            break                                             # (nothing more to get: checked below)
        got = os.path.getsize(part) if os.path.exists(part) else 0
        fails = 0 if got > have else fails + 1
        if fails > 6:
            print("Model download failed:", type(e).__name__, str(e).splitlines()[0][:200] if str(e) else "")
            sys.exit(1)
        time.sleep(min(30, 2 ** fails))
h = hashlib.sha256()
with open(part, "rb") as f:
    for b in iter(lambda: f.read(1 << 20), b""):
        h.update(b)
if (size and os.path.getsize(part) != size) or (sha and h.hexdigest() != sha):
    os.remove(part)
    print("Model download failed: the file did not arrive whole (try again).")
    sys.exit(1)
print("Installing Sameh's AI Speech Model" + ("..." if a.models_into else " and SamehASR..."), flush=True)
zp = os.path.join(models, name + ".zip")
os.replace(part, zp)
with zipfile.ZipFile(zp) as z:
    for m in z.infolist():
        n = m.filename.replace("\\", "/")
        if m.is_dir() or n.startswith("/") or ".." in n.split("/") or ":" in n:
            continue
        if a.models_into:                                     # (a Mac: the model only, from models/<name>/…)
            if not n.startswith("models/"):
                continue
            dest = os.path.join(models, *n.split("/")[1:])
        else:
            dest = os.path.join(a.engine, *n.split("/"))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        tmp = dest + ".new"
        with z.open(m) as src, open(tmp, "wb") as out:
            shutil.copyfileobj(src, out, 1 << 20)
        try:
            os.replace(tmp, dest)
        except OSError:
            os.remove(tmp)                                    # (in use: SamehASR running; the copy there stays if it is the same)
            if not (os.path.isfile(dest) and os.path.getsize(dest) == m.file_size):
                raise
os.remove(zp)
if not os.path.isfile(os.path.join(mdir, file)):
    print(f"Model download failed: the zip has no models/{name}/{file}.")
    sys.exit(1)
print("ok")
