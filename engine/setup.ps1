# Installs the Arabic Church Assistant speech engine (run by Setup.bat, and by the app when "On this PC" is chosen).
# Nothing has to be installed on the PC first: the engine gets a Python of its own in engine\python (the official
# Python from nuget.org, 15 MB), and its packages go inside that folder. The whole app folder can then be
# copied to another PC and run there.
#   -Light   Google speech or a paid service only (about 230 MB): no PyTorch and no speech model
#   (none)   also Cohere Transcribe 2, the large model that runs on this PC (PyTorch and the model: 4.5 to 8.5 GB)
#   -Cpu     install the processor-only version even when there is an NVIDIA card or Intel Arc graphics
#   -Repair  install the Python and its packages again
#   -App     run by the app: no questions; exits with 3 when the model needs a Hugging Face token (HF_TOKEN)
#   -Nano    the church model instead (since 3.4.26): Cohere Transcribe 2 Nano trained on Arabic church services, in 4
#            bits, with CrispASR to run it on the processor: about 0.3 GB, no PyTorch. (3.4.25: the stock Nano, 0.9 GB.)
param([switch]$Cpu, [switch]$Repair, [switch]$Light, [switch]$App, [switch]$Nano)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $here
function Say($m, $c = 'Gray') { Write-Host "  $m" -ForegroundColor $c }
function Fail($m) { Write-Host ""; Write-Host "  !! $m" -ForegroundColor Red; Write-Host ""; exit 1 }

# What the engine was tested with. (A newer PyTorch is taken if this one is no longer offered.)
$PyVersion = '3.14.7'
$PySha256 = '46A4DA5529A92D18FF894911F6E6033A8253198D705B8161BF28C9123C87D46B'
$TorchVersion = '2.11.0'
$VcVersion = '14.51.36231'                         # the msvc-runtime package on pypi.org (its file for Python 3.14)
$VcSha256 = '55A017355394FA78F87DBAB6967CF2131398671CA0A77F8C97DADFC6C6F3DE38'
# Cohere Transcribe 2 (Nano) is in transformers' code on GitHub but not yet in a release on pypi.org: this commit of it
# (10 Dec 2026), which runs both models (requirements.txt names the same one)
$TransformersV2 = 'https://github.com/huggingface/transformers/archive/4d70fa3c77a95414f62995c0a463c9da6444b54a.zip'

# only the packages installed here count, never ones from a Python the user happens to have
$env:PYTHONNOUSERSITE = '1'
$env:PIP_DISABLE_PIP_VERSION_CHECK = '1'
$env:PIP_NO_WARN_SCRIPT_LOCATION = '0'      # (pip reads this one upside down: 0 = don't warn that Scripts isn't on the PATH)
$env:PYTHONIOENCODING = 'utf-8'

# ---- 1. Python: the engine's own, in engine\python
$ownDir = Join-Path $here 'python'
$ownPy = Join-Path $ownDir 'python.exe'
$oldDir = Join-Path $here '.venv'                  # installs from before version 3.2: a virtual environment made from a Python on the PC
$oldPy = Join-Path $oldDir 'Scripts\python.exe'
function Works($exe) {
  if (-not (Test-Path $exe)) { return $false }
  $null = & $exe -c "import sys, pip" 2>$null
  return ($LASTEXITCODE -eq 0)
}
function Get-OwnPython {
  Say "Getting Python $PyVersion for the speech engine (15 MB). It stays inside this folder: nothing is installed on the PC." Cyan
  $pkg = Join-Path $env:TEMP "vf-python-$PyVersion.zip"
  $url = "https://api.nuget.org/v3-flatcontainer/python/$PyVersion/python.$PyVersion.nupkg"
  try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri $url -OutFile $pkg -UseBasicParsing
  } catch { Fail "Could not download Python ($($_.Exception.Message)). Check the internet connection and run Setup again." }
  if ((Get-FileHash $pkg -Algorithm SHA256).Hash -ne $PySha256) {
    Remove-Item $pkg -ErrorAction SilentlyContinue
    Fail "The Python download did not arrive whole. Run Setup again."
  }
  $tmp = Join-Path $here 'python.tmp'
  if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
  New-Item -ItemType Directory -Force $tmp | Out-Null
  # Windows' own tar unpacks the thousands of small files far faster than Expand-Archive
  $tar = Join-Path $env:SystemRoot 'System32\tar.exe'
  if (Test-Path $tar) { & $tar -xf $pkg -C $tmp tools 2>$null }
  if (-not (Test-Path (Join-Path $tmp 'tools\python.exe'))) { Expand-Archive -Path $pkg -DestinationPath $tmp -Force }
  if (-not (Test-Path (Join-Path $tmp 'tools\python.exe'))) { Fail "Could not unpack Python into $tmp." }
  if (Test-Path $ownDir) { Remove-Item $ownDir -Recurse -Force -ErrorAction SilentlyContinue }
  Move-Item (Join-Path $tmp 'tools') $ownDir
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $pkg -ErrorAction SilentlyContinue
  if (-not (Works $ownPy)) { Fail "The speech engine's Python does not start. Run Setup again; if it keeps happening, the antivirus may be blocking engine\python\python.exe." }
}

$py = $null; $pyHome = $null
if ($Repair -and (Test-Path $ownDir)) { Remove-Item $ownDir -Recurse -Force -ErrorAction SilentlyContinue }
if (Works $ownPy) { $py = $ownPy; $pyHome = $ownDir }
elseif (-not $Repair -and (Works $oldPy) -and (Test-Path (Join-Path $oldDir 'ready.txt'))) {
  $py = $oldPy; $pyHome = $oldDir
  Say "Speech engine: keeping the install that is already here (engine\.venv)."
} else {
  Get-OwnPython
  $py = $ownPy; $pyHome = $ownDir
}
Say ("Python: " + (& $py --version 2>&1) + "  (" + $py + ")")

# ---- 1b. Microsoft's Visual C++ runtime. PyTorch and the voice detector load two of its libraries (msvcp140.dll and
# msvcp140_1.dll). Most PCs have them because some other program installed them; a freshly installed Windows does not.
# A copy goes next to the engine's Python, so the engine does not depend on what the PC has: here, or on the PC this
# folder is copied to. (They come in the msvc-runtime package on pypi.org; the download is checked like Python's.)
function Add-VcRuntime($python, $dir, $sys = (Join-Path $env:SystemRoot 'System32')) {
  $names = @('msvcp140.dll', 'msvcp140_1.dll')
  if (-not ($names | Where-Object { -not (Test-Path (Join-Path $dir $_)) })) { return $true }
  $tmp = Join-Path $env:TEMP ('vf-vcrt-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
  New-Item -ItemType Directory -Force $tmp | Out-Null
  try {
    # (Out-Host: what pip prints goes to the screen, not into this function's answer)
    & $python -m pip download "msvc-runtime==$VcVersion" --no-deps --only-binary ':all:' -d $tmp -q 2>$null | Out-Host
    $whl = Get-ChildItem $tmp -Filter 'msvc_runtime-*.whl' -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($whl -and (Get-FileHash $whl.FullName -Algorithm SHA256).Hash -eq $VcSha256) {
      Add-Type -AssemblyName System.IO.Compression.FileSystem
      $zip = [IO.Compression.ZipFile]::OpenRead($whl.FullName)
      try {
        foreach ($n in $names) {
          $e = $zip.Entries | Where-Object { $_.FullName -like "*.data/data/$n" } | Select-Object -First 1
          if ($e) { [IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $dir $n), $true) }
        }
      } finally { $zip.Dispose() }
    }
  } catch { }
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  if (-not ($names | Where-Object { -not (Test-Path (Join-Path $dir $_)) })) { return $true }
  # no download: this PC's own copy, when it has one
  if (-not ($names | Where-Object { -not (Test-Path (Join-Path $sys $_)) })) {
    foreach ($n in $names) { Copy-Item (Join-Path $sys $n) $dir -Force }
    return $true
  }
  return $false
}
if ($pyHome -eq $ownDir -and -not (Add-VcRuntime $py $ownDir)) {
  Fail "The speech engine needs Microsoft's Visual C++ runtime, and it could not be downloaded. Check the internet connection and run Setup again (or install it from https://aka.ms/vs/17/release/vc_redist.x64.exe first)."
}
$up = @(); if ($Repair) { $up = @('--upgrade') }
function Ready($text) {
  Set-Content -Path (Join-Path $pyHome 'ready.txt') -Value $text
  # the engine has its own Python now: an older environment made from a Python on this PC is no longer used
  if ($pyHome -eq $ownDir -and (Test-Path $oldDir)) {
    Say "Removing the old engine\.venv (the engine uses engine\python now)..."
    Remove-Item $oldDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}

# ---- the church model (-Nano): its 4-bit file and CrispASR, which runs it on the processor, in one zip from the app's
# release on GitHub (church-model.json: its address, size and SHA-256), on top of the light install's packages. A broken-off
# download carries on where it stopped. No PyTorch. (Root Setup passes -Nano with -Light too: then Light wins.)
if ($Nano -and -not $Light) {
  $null = & $py -c "import numpy, onnxruntime, soundcard, sounddevice, av, websockets" 2>&1
  if ($LASTEXITCODE -ne 0 -or $Repair) {
    Say "Installing the speech engine's packages..." Cyan
    & $py -m pip install @up numpy onnxruntime soundcard sounddevice av "websockets>=15"
    if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
  }
  $script = @'
import hashlib, json, os, shutil, sys, time, urllib.error, urllib.request, zipfile
here = sys.argv[1]
info = json.load(open(os.path.join(here, "church-model.json"), encoding="utf-8-sig"))
name, file, url = info["name"], info.get("file") or "model-q4_k.gguf", info["url"]
size, sha = int(info.get("size") or 0), (info.get("sha256") or "").lower()
mdir = os.path.join(here, "models", name)
exe = os.path.join(here, "crispasr", "crispasr.exe")
if os.path.isfile(os.path.join(mdir, file)) and os.path.isfile(exe):
    print("The church model is here already.")
    sys.exit(0)
os.makedirs(mdir, exist_ok=True)
part = os.path.join(mdir, name + ".zip.part")       # (inside the model's folder: the app shows its size as the progress)
print(f"Downloading the church model ({round(size / 1048576) if size else '?'} MB)...", flush=True)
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
    print("Model download failed: the file did not arrive whole (run Setup again).")
    sys.exit(1)
print("Installing the church model and CrispASR...", flush=True)
zp = os.path.join(here, "models", name + ".zip")
os.replace(part, zp)
with zipfile.ZipFile(zp) as z:
    for m in z.infolist():
        n = m.filename.replace("\\", "/")
        if m.is_dir() or n.startswith("/") or ".." in n.split("/") or ":" in n:
            continue
        dest = os.path.join(here, *n.split("/"))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        tmp = dest + ".new"
        with z.open(m) as src, open(tmp, "wb") as out:
            shutil.copyfileobj(src, out, 1 << 20)
        try:
            os.replace(tmp, dest)
        except OSError:
            os.remove(tmp)                                    # (in use: CrispASR running; the copy there stays if it is the same)
            if not (os.path.isfile(dest) and os.path.getsize(dest) == m.file_size):
                raise
os.remove(zp)
print("ok")
'@
  $tmp = Join-Path $env:TEMP 'vf_get_church_model.py'
  Set-Content -Path $tmp -Value $script -Encoding UTF8
  & $py -I $tmp $here
  $got = $LASTEXITCODE
  Remove-Item $tmp -ErrorAction SilentlyContinue
  if ($got -ne 0) { Fail "Could not download the church model. Check the internet connection and run Setup again: it carries on from where it stopped." }
  # (the models it replaces: Cohere Transcribe 2 Nano as it came, 0.9 GB, the model of 3.4.25, and Cohere Transcribe
  #  Arabic, 4 GB, the model until 10 Dec 2026)
  foreach ($old in @('cohere-transcribe-2.0-nano', 'cohere-transcribe-arabic-07-2026')) {
    $o = Join-Path $here "models\$old"
    if (Test-Path $o) {
      Remove-Item -Recurse -Force $o -ErrorAction SilentlyContinue
      if (-not (Test-Path $o)) { Say "Removed the speech model the church model replaces ($old)." Green }
    }
  }
  # CrispASR starts on this PC (its Visual C++ runtime is beside it)
  $exe = Join-Path $here 'crispasr\crispasr.exe'
  $null = & $exe --help 2>&1
  if ($LASTEXITCODE -ne 0) { Fail "CrispASR, which runs the church model, does not start on this PC (code $LASTEXITCODE). Google listens instead." }
  if (-not (Test-Path (Join-Path $pyHome 'ready.txt'))) { Ready 'light (with the church model: CrispASR)' }
  Say "Speech engine ready: the church model, with CrispASR on the processor." Green
  exit 0
}

# ---- light install (Google speech or a paid service only): no PyTorch and no 4 GB model
if ($Light) {
  Say "Light install: for Google speech or a paid service (no speech model on this PC)..." Cyan
  & $py -m pip install @up numpy onnxruntime soundcard sounddevice av "websockets>=15"
  if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
  $null = & $py -c "import numpy, onnxruntime, soundcard, sounddevice, av, websockets" 2>&1
  if ($LASTEXITCODE -ne 0) { Fail "The speech engine is not working yet. Run Setup again." }
  Ready 'light (cloud speech only)'
  Say "Ready. Arabic Church Assistant listens with Google speech (through Chrome); the model for this PC or a paid service can be chosen in Settings -> Listening." Green
  exit 0
}

# ---- 2. PyTorch: the graphics-card build for NVIDIA cards, the Intel graphics build for Intel Arc (the graphics of
# Core Ultra laptops, and Arc cards), otherwise the processor build
$nvidia = $false
if (-not $Cpu) { try { $null = & nvidia-smi -L 2>$null; if ($LASTEXITCODE -eq 0) { $nvidia = $true } } catch { } }
$intel = $false
if (-not $Cpu -and -not $nvidia) {
  try { $intel = [bool](Get-CimInstance Win32_VideoController -ErrorAction Stop | Where-Object { $_.Name -match 'Intel' -and $_.Name -match '\bArc\b' }) } catch { }
}
$gpuCheck = "import torch; print('cuda' if torch.cuda.is_available() else 'xpu' if hasattr(torch, 'xpu') and torch.xpu.is_available() else 'cpu')"
$haveTorch = $false; $torchThere = $false
try {
  $t = & $py -c $gpuCheck 2>$null
  if ($LASTEXITCODE -eq 0) { $torchThere = $true; $haveTorch = ($nvidia -and $t -eq 'cuda') -or ($intel -and $t -eq 'xpu') -or (-not $nvidia -and -not $intel) }
} catch { }
function Install-Torch($index, $force) {
  $extra = @(); if ($force) { $extra = @('--force-reinstall') }
  foreach ($spec in @("torch==$TorchVersion", 'torch')) {
    # (Out-Host: what pip prints goes to the screen, not into this function's answer)
    & $py -m pip install @extra $spec --index-url "https://download.pytorch.org/whl/$index" | Out-Host
    if ($LASTEXITCODE -eq 0) { return $true }
  }
  return $false
}
if (-not $haveTorch -or $Repair) {
  if ($nvidia) {
    Say "NVIDIA graphics card found: installing the graphics-card version of PyTorch (about 2.5 GB, one time only)..." Cyan
    $ok = $false; $again = [bool]$Repair
    foreach ($cu in @('cu128', 'cu130', 'cu126')) {
      if (Install-Torch $cu $again) {
        $t = & $py -c "import torch; print(torch.cuda.is_available())" 2>$null
        if ($t -eq 'True') { $ok = $true; Say "PyTorch ($cu) can use the graphics card." Green; break }
      }
      $again = $true                             # (another build over the one just tried)
    }
    if (-not $ok) { Say "The graphics-card version did not work; installing the processor version." Yellow; $nvidia = $false }
  }
  if ($intel) {
    Say "Intel Arc graphics found: installing the Intel graphics version of PyTorch (about 2 GB, one time only)..." Cyan
    $ok = $false
    if (Install-Torch 'xpu' ($torchThere -or $Repair)) {
      $t = & $py -c $gpuCheck 2>$null
      if ($t -eq 'xpu') { $ok = $true; Say "PyTorch (xpu) can use the Intel graphics." Green }
    }
    if (-not $ok) { Say "The Intel graphics version did not work (an older graphics driver? Windows Update or intel.com/arc has a newer one); installing the processor version." Yellow; $intel = $false }
  }
  if (-not $nvidia -and -not $intel) {
    Say "Installing PyTorch for the processor (about 200 MB)..." Cyan
    if (-not (Install-Torch 'cpu' ($haveTorch -or $Repair))) { Fail "Could not install PyTorch. Check the internet connection and run Setup again." }
  }
}

# ---- 3. the rest
Say "Installing the speech engine's other parts..." Cyan
& $py -m pip install @up -r requirements.txt
if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
# (an engine set up before 10 Dec 2026 has transformers 5.23.0 from pypi.org, which pip may leave: Nano needs the newer one)
$null = & $py -c "import transformers.models.cohere_asr_v2" 2>&1
if ($LASTEXITCODE -ne 0) {
  Say "Installing the newer transformers (for Cohere Transcribe 2 Nano)..." Cyan
  & $py -m pip install --force-reinstall --no-deps "transformers @ $TransformersV2"
  if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
}

# ---- 4. the speech model (4 GB): already in engine\models, in the Hugging Face cache, or downloaded now (straight
# into engine\models: no second copy in the Hugging Face cache)
$modelName = if ($Nano) { 'cohere-transcribe-2.0-nano' } else { 'cohere-transcribe-2.0' }
$modelDir = Join-Path $here "models\$modelName"
if (-not (Test-Path (Join-Path $modelDir 'model.safetensors'))) {
  if ($Nano) { Say "Getting the speech model (Cohere Transcribe 2 Nano, about 0.9 GB)..." Cyan }
  else { Say "Getting the speech model (Cohere Transcribe 2, about 4.3 GB)..." Cyan }
  $script = @'
import os, shutil, sys
from huggingface_hub import snapshot_download
REPO = "CohereLabs/" + sys.argv[2]
dest = sys.argv[1]
os.makedirs(dest, exist_ok=True)
try:
    p = snapshot_download(REPO, local_files_only=True)
    for f in os.listdir(p):
        if os.path.isfile(os.path.join(p, f)):
            shutil.copy(os.path.join(p, f), os.path.join(dest, f))
        elif f not in ("assets", "tests"):            # (Transcribe 2's alignment_tokenizer folder)
            shutil.copytree(os.path.join(p, f), os.path.join(dest, f), dirs_exist_ok=True)
except Exception:
    try:
        # (Transcribe 2's page also holds pictures and tests the engine does not need)
        snapshot_download(REPO, local_dir=dest, token=os.environ.get("HF_TOKEN") or None, ignore_patterns=["assets/*", "tests/*", "*.md"])
    except Exception as e:
        name = type(e).__name__
        print("Model download failed:", name, str(e).splitlines()[0][:300] if str(e) else "")
        # the model's page asks everyone to sign in to Hugging Face first
        sys.exit(3 if name in ("GatedRepoError", "RepositoryNotFoundError") or " 401" in str(e) or " 403" in str(e) else 1)
print("ok")
'@
  $tmp = Join-Path $env:TEMP 'vf_get_model.py'
  Set-Content -Path $tmp -Value $script -Encoding UTF8
  # the download zip's read-only Hugging Face key (kept reversed and in base64 in hf-token.json), unless one was given
  $keyFile = Join-Path $here 'hf-token.json'
  if (-not $env:HF_TOKEN -and (Test-Path $keyFile)) {
    try {
      $k = Get-Content $keyFile -Raw | ConvertFrom-Json
      if ($k.token) { $env:HF_TOKEN = $k.token }
      elseif ($k.key) { $c = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($k.key)).ToCharArray(); [array]::Reverse($c); $env:HF_TOKEN = -join $c }
    } catch {}
  }
  & $py $tmp $modelDir $modelName
  $got = $LASTEXITCODE
  if ($got -ne 0 -and $App) { Remove-Item $tmp -ErrorAction SilentlyContinue; exit $(if ($got -eq 3) { 3 } else { 1 }) }
  if ($got -ne 0) {
    Say "The model download needs a free Hugging Face account:" Yellow
    Say "  1. Sign in at https://huggingface.co and open https://huggingface.co/CohereLabs/$modelName" Yellow
    Say "  2. Accept the terms on that page (approved straight away)." Yellow
    Say "  3. Create a 'Read' token at https://huggingface.co/settings/tokens and paste it below." Yellow
    $tok = Read-Host "  Hugging Face token (or press Enter to skip)"
    if ($tok) { $env:HF_TOKEN = $tok.Trim(); & $py $tmp $modelDir $modelName }
    if ($LASTEXITCODE -ne 0) { Say "No speech model yet. You can also copy the engine\models folder from another PC with Arabic Church Assistant." Yellow }
  }
  Remove-Item $tmp -ErrorAction SilentlyContinue
}
# (Cohere Transcribe Arabic, the model until 10 Dec 2026, no longer runs: its 4 GB go once the new model is here)
$oldModel = Join-Path $here 'models\cohere-transcribe-arabic-07-2026'
if ((Test-Path (Join-Path $modelDir 'model.safetensors')) -and (Test-Path $oldModel)) {
  Remove-Item -Recurse -Force $oldModel -ErrorAction SilentlyContinue
  if (-not (Test-Path $oldModel)) { Say "Removed the old speech model (Cohere Transcribe Arabic, 4 GB): it no longer runs." Green }
}

# ---- 5. check
$check = & $py -c "import torch, transformers, onnxruntime, av, soundcard, sounddevice, websockets; print('cuda' if torch.cuda.is_available() else 'xpu' if hasattr(torch, 'xpu') and torch.xpu.is_available() else 'cpu', torch.__version__, transformers.__version__)" 2>&1
if ($LASTEXITCODE -ne 0) { Write-Host $check; Fail "The speech engine is not working yet. Run Setup again." }
Ready $check
Say ("Speech engine ready: " + $check) Green
exit 0
