# Builds Arabic Church Assistant and makes (or brings up to date) the folder people run it from.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\package.ps1 [-To <folder>] [-Zip] [-From <version>]
#                                                                        [-Since <shipped.json>] [-NoBuild] [-Profile <name>]
#
# -To      the package folder (default: dist\Arabic Church Assistant beside this tools folder).
# -Zip     also makes dist\release\: Arabic-Church-Assistant-<version>-Windows.zip (the whole folder, one folder inside),
#          and the two files the app's updater looks for on a GitHub release tagged v<version>:
#          Arabic-Church-Assistant-<version>-Update.zip (files relative to the program's folder) and
#          Arabic-Church-Assistant-<version>-Update.json ({version, zip, size, sha256, from}). Nothing is uploaded.
# -From    the oldest version the update zip may be put into (default: this version, so the old Electron app (3.4.x)
#          never takes it by itself: it is told to open the download page instead).
# -Since   the shipped.json of the release the update starts from: the update zip then holds only the files that
#          changed since (default: every file the app ships with).
# -NoBuild package the program already built (target\rel\<profile>\arabic-church-assistant.exe).
# -Profile cargo's profile (default: ship when the workspace has it, else release).
#
# Safe on a folder in use: it refuses while a program runs from the folder; it only ever puts in the files the app ships
# with and never deletes anything. The six Bibles ship packed (data\<name>.json.gz, gzip at its highest level by aca-pack,
# checked by hash: 28.3 -> 7.4 MB). A file an earlier package put there that this one no longer ships (the plain Bibles,
# Amiri's font) is moved, while unchanged, to replaced-files\ beside the folder. settings.json and what the app wrote in
# data\ (history, logs, recordings, reports,
# uploads, images, plan.json, lyrics.json, videos.json, local-storage.json, ...) are never touched. The two shipped
# files the app writes itself (data\songs.json, the video database, and data\apibible-bibles.json) are put in only when
# they are missing or still as the last package left them (shipped.json in the folder records what it put there).
param(
  [string]$To = '',
  [switch]$Zip,
  [string]$From = '',
  [string]$Since = '',
  [switch]$NoBuild,
  [string]$Profile = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$rust = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$name = 'Arabic Church Assistant'
if (-not $To) { $To = Join-Path $rust "dist\$name" }
$To = [IO.Path]::GetFullPath($To)

function Say([string]$s) { Write-Host $s }
function Stop-With([string]$s) { Write-Host $s -ForegroundColor Red; exit 1 }

# --- 1. a program running from the folder: nothing is changed ---------------------------------------------------------
function Get-RunningFrom([string]$dir) {
  $prefix = $dir.TrimEnd('\') + '\'
  $found = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) })
  # the app keeps data\running.lock open while it runs (also one started elsewhere with --data in this folder)
  $lock = Join-Path $dir 'data\running.lock'
  if ($found.Count -eq 0 -and (Test-Path -LiteralPath $lock)) {
    try { $fs = [IO.File]::Open($lock, 'Open', 'ReadWrite', 'None'); $fs.Close() }
    catch { $found += [pscustomobject]@{ ProcessId = '?'; ExecutablePath = 'a program holding data\running.lock' } }
  }
  return $found
}
if (Test-Path -LiteralPath $To) {
  $running = @(Get-RunningFrom $To)
  if ($running.Count -gt 0) {
    $what = ($running | ForEach-Object { "$($_.ExecutablePath) (pid $($_.ProcessId))" }) -join '; '
    Stop-With "Not changed: Arabic Church Assistant is running from $To ($what). Quit it first, then run this again."
  }
}

# --- 2. the program -------------------------------------------------------------------------------------------------
$cargoToml = Get-Content -LiteralPath (Join-Path $rust 'Cargo.toml') -Raw
if (-not $Profile) { if ($cargoToml -match '(?m)^\[profile\.ship\]') { $Profile = 'ship' } else { $Profile = 'release' } }
$exe = Join-Path $rust "target\rel\$Profile\arabic-church-assistant.exe"
if (-not $NoBuild) {
  $cargo = (Get-Command cargo -ErrorAction SilentlyContinue | Select-Object -First 1).Source
  if (-not $cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
  if (-not (Test-Path -LiteralPath $cargo)) { Stop-With 'cargo was not found (Rust is installed with rustup: https://rustup.rs).' }
  Say "Building the program (cargo, profile $Profile, into target\rel; below-normal priority)..."
  $me = Get-Process -Id $PID
  $before = $me.PriorityClass
  # (cargo, rustc and the linker inherit it: the PC stays quick for whoever is using it)
  try { $me.PriorityClass = 'BelowNormal' } catch {}
  Push-Location $rust
  $eap = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  try {
    & $cargo build --profile $Profile -p aca-app --bin arabic-church-assistant --bin aca-pack --target-dir target/rel
    $code = $LASTEXITCODE
  } finally {
    $ErrorActionPreference = $eap
    Pop-Location
    try { $me.PriorityClass = $before } catch {}
  }
  if ($code -ne 0) { Stop-With "The build failed (cargo exit code $code): nothing was changed in $To." }
}
if (-not (Test-Path -LiteralPath $exe)) { Stop-With "There is no built program at $exe (run without -NoBuild)." }
$version = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
if (-not $version) {
  $appToml = Get-Content -LiteralPath (Join-Path $rust 'crates\app\Cargo.toml') -Raw
  if ($appToml -match '(?m)^version\s*=\s*"([^"]+)"') { $version = $Matches[1] } else { Stop-With 'The version was not found.' }
}
if (-not $From) { $From = $version }

$hashes = @{}
function Get-Sha([string]$path) {
  if (-not $hashes.ContainsKey($path)) { $hashes[$path] = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLower() }
  return $hashes[$path]
}
# cloudflared (the phones' way in from any network), the version tools\cloudflared.json names: from this computer's release kit,
# fetched there once from Cloudflare's releases; never one whose SHA-256 or signature is not Cloudflare's
function Get-Cloudflared {
  $cf = Get-Content -LiteralPath (Join-Path $rust 'tools\cloudflared.json') -Raw | ConvertFrom-Json
  $one = $cf.'windows-amd64'
  $dir = Join-Path $env:LOCALAPPDATA "ArabicChurchAssistant-ReleaseKit\cloudflared\$($cf.version)"
  $file = Join-Path $dir $one.file
  if (-not (Test-Path -LiteralPath $file)) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Say "Getting cloudflared $($cf.version) from Cloudflare (once, about 56 MB)..."
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing -Uri "$($cf.from)$($cf.version)/$($one.file)" -OutFile "$file.part"
    if ((Get-FileHash -LiteralPath "$file.part" -Algorithm SHA256).Hash -ne $one.sha256) { Remove-Item -LiteralPath "$file.part" -Force; Stop-With 'cloudflared did not arrive as Cloudflare released it: run this again.' }
    Move-Item -LiteralPath "$file.part" -Destination $file -Force
  }
  $signed = Get-AuthenticodeSignature -LiteralPath $file
  if ((Get-Sha $file) -ne $one.sha256 -or $signed.Status -ne 'Valid' -or $signed.SignerCertificate.Subject -notmatch 'O="?Cloudflare, Inc') { Stop-With "$file is not Cloudflare's: delete it and run this again." }
  return $file
}
# the sha256 of a .gz file's unpacked bytes (.NET's own unpacker: a check independent of the one that packed it)
function Get-GunzipSha([string]$gz) {
  $fs = [IO.File]::OpenRead($gz)
  try {
    $z = New-Object IO.Compression.GZipStream($fs, [IO.Compression.CompressionMode]::Decompress)
    $sha = [Security.Cryptography.SHA256]::Create()
    return ([BitConverter]::ToString($sha.ComputeHash($z)) -replace '-', '').ToLower()
  } catch { return '' } finally { $fs.Dispose() }
}

# --- 3. what the app ships with ---------------------------------------------------------------------------------------
# kind: 'program' (replaced when it differs) or 'kept' (the app writes its own copy: put in only when missing or unchanged)
$files = New-Object System.Collections.Generic.List[object]
function Add-Shipped([string]$src, [string]$rel, [string]$kind) {
  if (-not (Test-Path -LiteralPath $src -PathType Leaf)) { Stop-With "Missing from the workspace: $src" }
  $files.Add([pscustomobject]@{ Src = $src; Rel = $rel; Kind = $kind; Size = (Get-Item -LiteralPath $src).Length })
}
function Add-Folder([string]$srcDir, [string]$relDir, [string]$skip = '') {
  $base = (Get-Item -LiteralPath $srcDir).FullName.TrimEnd('\')
  foreach ($f in Get-ChildItem -LiteralPath $srcDir -Recurse -File) {
    if ($skip -and $f.Name -match $skip) { continue }
    Add-Shipped $f.FullName ($relDir + $f.FullName.Substring($base.Length)) 'program'
  }
}
Add-Shipped $exe "$name.exe" 'program'
Add-Folder (Join-Path $rust 'web') 'web'                         # the phone remote, viewer, cast page, web display (never web-dev\)
Add-Folder (Join-Path $rust 'engine') 'engine'                   # the speech model and the voice and singing detectors
Add-Folder (Join-Path $rust 'assets\fonts') 'assets\fonts'       # the windows' fonts
Add-Shipped (Get-Cloudflared) 'engine\cloudflared\cloudflared.exe' 'program'
Add-Shipped (Join-Path $rust 'assets\licenses\cloudflared.txt') 'engine\cloudflared\LICENSE.txt' 'program'
foreach ($f in @('songs.db', 'songs-given.json', 'README.txt')) {
  Add-Shipped (Join-Path $rust "data\$f") "data\$f" 'program'
}
# the six Bibles, packed (the server reads <name>.json.gz; the workspace keeps the plain ones for tests and runs)
$packer = Join-Path $rust "target\rel\$Profile\aca-pack.exe"
$packedDir = Join-Path $rust 'target\rel\packed'
New-Item -ItemType Directory -Force -Path $packedDir | Out-Null
foreach ($f in @('ar_svd.json', 'ar_vandyke.json', 'en_asv.json', 'en_bsb.json', 'en_kjv.json', 'en_web.json')) {
  $plain = Join-Path $rust "data\$f"
  $gz = Join-Path $packedDir "$f.gz"
  if (-not (Test-Path -LiteralPath $gz) -or (Get-GunzipSha $gz) -ne (Get-Sha $plain)) {
    if (-not (Test-Path -LiteralPath $packer)) { Stop-With "There is no $packer to pack the Bibles with (run without -NoBuild)." }
    & $packer $plain $gz | Out-Null
    if ($LASTEXITCODE -ne 0) { Stop-With "Packing $f failed (aca-pack exit code $LASTEXITCODE)." }
  }
  if ((Get-GunzipSha $gz) -ne (Get-Sha $plain)) { Stop-With "$gz does not unpack to the same bytes as $plain." }
  Add-Shipped $gz "data\$f.gz" 'program'
}
# the display's fonts for the web pages (not Amiri: the program has none, a saved "amiri" draws in Noto Naskh)
Add-Folder (Join-Path $rust 'data\fonts') 'data\fonts' '^(amiri\.css|s_amiri_.*)$'
Add-Shipped (Join-Path $rust 'data\songs.json') 'data\songs.json' 'kept'
Add-Shipped (Join-Path $rust 'data\apibible-bibles.json') 'data\apibible-bibles.json' 'kept'
# the Bible services' keys that come with the app (English under the verses); its contents are never shown
$keys = Join-Path $rust 'bible-keys.json'
if (Test-Path -LiteralPath $keys) { Add-Shipped $keys 'bible-keys.json' 'program' } else { Say "Note: $keys is not there: the package has no bible-keys.json (English under verses then uses the KJV on this PC)." }

# --- 4. the folder ------------------------------------------------------------------------------------------------
New-Item -ItemType Directory -Force -Path $To | Out-Null
$recordFile = Join-Path $To 'shipped.json'
$record = @{}
if (Test-Path -LiteralPath $recordFile) {
  try {
    $old = Get-Content -LiteralPath $recordFile -Raw | ConvertFrom-Json
    foreach ($p in $old.files.PSObject.Properties) { $record[$p.Name] = $p.Value }
  } catch { Say "Note: $recordFile could not be read; the app's own copies are left as they are." }
}
$newRecord = [ordered]@{}
$put = 0; $same = 0; $left = New-Object System.Collections.Generic.List[string]
foreach ($f in $files) {
  $dst = Join-Path $To $f.Rel
  $srcSha = Get-Sha $f.Src
  $exists = Test-Path -LiteralPath $dst -PathType Leaf
  $dstSha = $null
  if ($exists) { if ((Get-Item -LiteralPath $dst).Length -eq $f.Size) { $dstSha = Get-Sha $dst } else { $dstSha = 'size differs' } }
  if ($exists -and $dstSha -eq $srcSha) {
    $same++
    $newRecord[$f.Rel] = [ordered]@{ size = $f.Size; sha256 = $srcSha }
    continue
  }
  if ($f.Kind -eq 'kept' -and $exists) {
    $was = $record[$f.Rel]
    if (-not $was -or $was.sha256 -ne $dstSha) {
      # the app (or someone) changed it since: the church's own copy stays
      $left.Add($f.Rel)
      if ($was) { $newRecord[$f.Rel] = [ordered]@{ size = $was.size; sha256 = $was.sha256 } }
      continue
    }
  }
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
  Copy-Item -LiteralPath $f.Src -Destination $dst -Force
  $hashes.Remove($dst)
  $put++
  $newRecord[$f.Rel] = [ordered]@{ size = $f.Size; sha256 = $srcSha }
}
# what an earlier package put here and this one no longer ships: moved aside while unchanged (never deleted)
$shippedNow = @{}
foreach ($f in $files) { $shippedNow[$f.Rel] = $true }
$aside = Join-Path (Split-Path -Parent $To) 'replaced-files'
$moved = New-Object System.Collections.Generic.List[string]
foreach ($rel in @($record.Keys)) {
  if ($shippedNow.ContainsKey($rel)) { continue }
  $dst = Join-Path $To $rel
  if (-not (Test-Path -LiteralPath $dst -PathType Leaf)) { continue }
  if ((Get-Sha $dst) -ne $record[$rel].sha256) { $left.Add("$rel (no longer shipped; changed since, left in place)"); continue }
  # (not $to: PowerShell's names ignore case, and $To is the package folder)
  $asideFile = Join-Path $aside $rel
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $asideFile) | Out-Null
  Move-Item -LiteralPath $dst -Destination $asideFile -Force
  $moved.Add($rel)
}
$json = [ordered]@{ version = $version; made = (Get-Date).ToString('yyyy-MM-ddTHH:mm:ss'); files = $newRecord } | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText($recordFile, $json, (New-Object Text.UTF8Encoding $false))

Say ''
Say "$name $version in $To"
Say "  put in: $put files, already up to date: $same"
foreach ($r in $left) { Say "  kept the app's own copy (changed since it was shipped): $r" }
if ($moved.Count) { Say "  moved to $aside (shipped before, no longer): $($moved -join ', ')" }

# --- 5. sizes ------------------------------------------------------------------------------------------------------
$parts = [ordered]@{}
foreach ($f in $files) {
  $part = switch -Regex ($f.Rel) {
    '^engine\\cloudflared\\' { 'cloudflared'; break }
    '\.exe$' { 'program (exe)'; break }
    '^engine\\models\\' { 'speech model'; break }
    '^engine\\' { 'voice + singing detectors'; break }
    '^data\\songs\.db$' { 'songs.db'; break }
    '^data\\(ar|en)_[a-z]+\.json(\.gz)?$' { 'Bibles (6, packed)'; break }
    '^data\\fonts\\' { 'fonts (web pages)'; break }
    '^assets\\fonts\\' { 'fonts (windows)'; break }
    '^web\\' { 'web pages'; break }
    default { 'other data' }
  }
  if (-not $parts.Contains($part)) { $parts[$part] = 0L }
  $parts[$part] += $f.Size
}
$total = ($files | Measure-Object Size -Sum).Sum
Say ''
Say 'What it ships with:'
foreach ($k in $parts.Keys) { Say ('  {0,-26} {1,8:N1} MB {2,13:N0} bytes' -f $k, ($parts[$k] / 1MB), $parts[$k]) }
Say ('  {0,-26} {1,8:N1} MB {2,13:N0} bytes ({3} files)' -f 'total', ($total / 1MB), $total, $files.Count)
$noModel = $total - $(if ($parts.Contains('speech model')) { $parts['speech model'] } else { 0 })
Say ('  {0,-26} {1,8:N1} MB {2,13:N0} bytes' -f 'total without the model', ($noModel / 1MB), $noModel)

# --- 6. the release files (nothing is uploaded) -----------------------------------------------------------------------
if ($Zip) {
  Add-Type -AssemblyName System.IO.Compression
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $out = Join-Path $rust 'dist\release'
  New-Item -ItemType Directory -Force -Path $out | Out-Null
  function New-Zip([string]$path, $list, [string]$prefix) {
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
    $z = [IO.Compression.ZipFile]::Open($path, 'Create')
    try {
      foreach ($f in $list) {
        # (entries with / as zip programs and the app's updater expect)
        $entry = $prefix + ($f.Rel -replace '\\', '/')
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $f.Src, $entry, [IO.Compression.CompressionLevel]::Optimal)
      }
    } finally { $z.Dispose() }
  }
  $base = "Arabic-Church-Assistant-$version"
  # the download: Extract All gives one folder, "Arabic Church Assistant"
  $full = Join-Path $out "$base-Windows.zip"
  New-Zip $full $files "$name/"
  # the update: the files relative to the program's folder, without the app's own copies (songs.json, the API.Bible list)
  $upd = @($files | Where-Object { $_.Kind -eq 'program' })
  if ($Since) {
    $prev = @{}
    foreach ($p in (Get-Content -LiteralPath $Since -Raw | ConvertFrom-Json).files.PSObject.Properties) { $prev[$p.Name] = $p.Value.sha256 }
    $upd = @($upd | Where-Object { $prev[$_.Rel] -ne (Get-Sha $_.Src) })
  }
  $updZip = Join-Path $out "$base-Update.zip"
  New-Zip $updZip $upd ''
  $item = Get-Item -LiteralPath $updZip
  $sha = (Get-FileHash -LiteralPath $updZip -Algorithm SHA256).Hash.ToLower()
  $manifest = '{"version":"' + $version + '","zip":"' + $item.Name + '","size":' + $item.Length + ',"sha256":"' + $sha + '","from":"' + $From + '"}'
  [IO.File]::WriteAllText((Join-Path $out "$base-Update.json"), $manifest, (New-Object Text.UTF8Encoding $false))
  # what this release shipped, for the next update's -Since
  Copy-Item -LiteralPath $recordFile -Destination (Join-Path $out "$base-shipped.json") -Force
  Say ''
  Say "Release files in $out (for a GitHub release tagged v$version; nothing was uploaded):"
  foreach ($z in @($full, $updZip)) { $i = Get-Item -LiteralPath $z; Say ('  {0}: {1:N1} MB, {2:N0} bytes, sha256 {3}' -f $i.Name, ($i.Length / 1MB), $i.Length, (Get-FileHash -LiteralPath $z -Algorithm SHA256).Hash.ToLower()) }
  Say "  $base-Update.json: $manifest"
  Say "  ($($upd.Count) files in the update zip)"
}
