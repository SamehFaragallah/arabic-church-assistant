# Installs the Arabic Church Assistant speech engine (run by Setup.bat, and by the app when "On this PC" is chosen or
# Automatic finds that this PC can run the model). Nothing has to be installed on the PC first: the engine gets a Python
# of its own in engine\python (the official Python from nuget.org, 15 MB), and its packages go inside that folder. The
# whole app folder can then be copied to another PC and run there.
#   -Light   Google speech or a paid service only: no speech model on this PC
#   (none)   also Sameh's AI Speech Model (since 3.4.30): Cohere Transcribe 2 Nano trained on Arabic and English church
#            speech, in 4 bits (about 0.3 GB), with SamehASR to run it on the graphics card or the processor
#            (engine\get_model.py). -Nano says the same (the app and Setup.bat pass it). Until 3.4.30 there was also
#            Cohere Transcribe 2, the large model with PyTorch for an NVIDIA card: a PC that had it gets Sameh's model,
#            and its 4.3 GB and PyTorch go.
#   -Repair  install the Python and its packages again
#   -App     run by the app: no questions
# (-Cpu, for the large model's PyTorch, is still taken and does nothing.)
param([switch]$Cpu, [switch]$Repair, [switch]$Light, [switch]$App, [switch]$Nano)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $here
function Say($m, $c = 'Gray') { Write-Host "  $m" -ForegroundColor $c }
function Fail($m) { Write-Host ""; Write-Host "  !! $m" -ForegroundColor Red; Write-Host ""; exit 1 }

# What the engine was tested with
$PyVersion = '3.14.7'
$PySha256 = '46A4DA5529A92D18FF894911F6E6033A8253198D705B8161BF28C9123C87D46B'
$VcVersion = '14.51.36231'                         # the msvc-runtime package on pypi.org (its file for Python 3.14)
$VcSha256 = '55A017355394FA78F87DBAB6967CF2131398671CA0A77F8C97DADFC6C6F3DE38'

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

# ---- 1b. Microsoft's Visual C++ runtime. The voice detector loads two of its libraries (msvcp140.dll and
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

# ---- Sameh's AI Speech Model (the default; -Nano): its 4-bit file and SamehASR, which runs it on the graphics card or the
# processor, in one zip from the app's release on GitHub (church-model.json: its address, size and SHA-256;
# engine\get_model.py, which a Mac uses too), on top of the light install's packages. A broken-off download carries on
# where it stopped. No PyTorch.
# (Root Setup passes -Nano with -Light too: then Light wins.)
if (-not $Light) {
  $null = & $py -c "import numpy, onnxruntime, soundcard, sounddevice, av, websockets" 2>&1
  if ($LASTEXITCODE -ne 0 -or $Repair) {
    Say "Installing the speech engine's packages..." Cyan
    & $py -m pip install @up numpy onnxruntime soundcard sounddevice av "websockets>=15"
    if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
  }
  & $py -I (Join-Path $here 'get_model.py') $here
  if ($LASTEXITCODE -ne 0) { Fail "Could not download Sameh's AI Speech Model. Check the internet connection and run Setup again: it carries on from where it stopped." }
  # (the models it replaces: the church model of 3.4.26 to 3.4.29, Cohere Transcribe 2 (4.3 GB, the large model for an
  #  NVIDIA card until 3.4.30), Cohere Transcribe 2 Nano as it came (the model of 3.4.25), Cohere Transcribe Arabic (the
  #  model until 10 Dec 2026) and the v2 blend of Sameh's model (a test of 3.4.30))
  foreach ($old in @('church-model-4', 'cohere-transcribe-2.0', 'cohere-transcribe-2.0-nano', 'cohere-transcribe-arabic-07-2026', 'sameh-speech-model-v2')) {
    $o = Join-Path $here "models\$old"
    if (Test-Path $o) {
      Remove-Item -Recurse -Force $o -ErrorAction SilentlyContinue
      if (-not (Test-Path $o)) { Say "Removed a speech model Sameh's AI Speech Model replaces ($old)." Green }
    }
  }
  # (PyTorch and the packages it came with, from the large model's install: no longer used, often several GB)
  $big = & $py -m pip list --format=freeze 2>$null | ForEach-Object { ($_ -split '==')[0] } |
    Where-Object { $_ -match '^(torch|torchvision|torchaudio|transformers|tokenizers|safetensors|huggingface[-_]hub|hf[-_]xet|accelerate|pytorch[-_]triton.*|nvidia[-_].*|intel[-_].*|onemkl[-_].*|mkl|tbb|tcmlib|umf|dpcpp[-_]cpp[-_]rt|impi[-_]rt|oneccl.*)$' }
  if ($big) {
    Say "Removing PyTorch and what came with it (the large model's; no longer used)..." Cyan
    & $py -m pip uninstall -y @big 2>$null | Out-Null
  }
  # (CrispASR, which ran the model until 3.4.30: SamehASR does it now)
  $crisp = Join-Path $here 'crispasr'
  if (Test-Path $crisp) { Remove-Item -Recurse -Force $crisp -ErrorAction SilentlyContinue }
  # SamehASR starts on this PC
  $exe = Join-Path $here 'SamehASR\SamehASR.exe'
  $null = & $exe --version 2>&1
  if ($LASTEXITCODE -ne 0) { Fail "SamehASR, which runs Sameh's AI Speech Model, does not start on this PC (code $LASTEXITCODE). Google listens instead." }
  Ready "light (with Sameh's AI Speech Model: SamehASR)"
  Say "Speech engine ready: Sameh's AI Speech Model, with SamehASR." Green
  exit 0
}

# ---- light install (Google speech or a paid service only): no speech model on this PC
if ($Light) {
  Say "Light install: for Google speech or a paid service (no speech model on this PC)..." Cyan
  & $py -m pip install @up numpy onnxruntime soundcard sounddevice av "websockets>=15"
  if ($LASTEXITCODE -ne 0) { Fail "Could not install the speech engine's packages. Check the internet connection and run Setup again." }
  $null = & $py -c "import numpy, onnxruntime, soundcard, sounddevice, av, websockets" 2>&1
  if ($LASTEXITCODE -ne 0) { Fail "The speech engine is not working yet. Run Setup again." }
  Ready 'light (cloud speech only)'
  Say "Ready. Arabic Church Assistant listens with Google speech (through Chrome); Sameh's AI Speech Model or a paid service can be chosen in Settings -> Speech recognition." Green
  exit 0
}
