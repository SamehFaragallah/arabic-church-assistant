# Measures a running Arabic Church Assistant started for a test (its own data folder, 127.0.0.1, a port of its own):
# the time it took to answer, and the memory of its process tree (working set and private bytes, sampled; the
# system's own peaks), optionally while the real speech model listens to a test recording (start the program with
# --speech silent: no microphone, nothing played). Start the program first (headless, or with its windows under the
# hidden-desktop helper), then at once:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\measure.ps1 -Port <n> [-Recording <wav>] [-Seconds 20]
#                                                                          [-Label <text>] [-Quit] [-Json <file>]
#                                                                          [-Video <YouTube id>]
#
# -Seconds: how long to sample after it answers (without a recording; with one, until the recording has been heard).
# -Quit: ask it to quit at the end (POST /api/app/quit with the app's header) and wait for its process to end.
# -Video: with -Recording, a video put on the display (POST /api/video play) once the recording has started (start the
#   program with ACA_VIDEO_MUTED=1 so nothing is heard). Its web view's processes (msedgewebview2) are in the tree.
param(
  [Parameter(Mandatory = $true)][int]$Port,
  [string]$Recording = '',
  [int]$Seconds = 20,
  [string]$Label = '',
  [switch]$Quit,
  [string]$Json = '',
  [string]$Video = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$base = "http://127.0.0.1:$Port"

function Get-Json([string]$path) {
  try { return Invoke-RestMethod -Uri "$base$path" -TimeoutSec 3 -UseBasicParsing } catch { return $null }
}

# the program: the process whose command line has this port
$deadline = (Get-Date).AddSeconds(60)
$proc = $null
while (-not $proc -and (Get-Date) -lt $deadline) {
  $proc = Get-CimInstance Win32_Process -Filter "Name like '%rabic%hurch%ssistant%' or Name = 'arabic-church-assistant.exe'" |
    Where-Object { $_.CommandLine -match "--port\s+$Port(\s|$)" } | Select-Object -First 1
  if (-not $proc) { Start-Sleep -Milliseconds 20 }
}
if (-not $proc) { Write-Host "No program with --port $Port is running."; exit 1 }
$appPid = [int]$proc.ProcessId
$created = $proc.CreationDate
# the time to answer: from the process's start to its first answer
$answered = $null
while (-not $answered -and (Get-Date) -lt $created.AddSeconds(120)) {
  if (Get-Json '/api/status') { $answered = Get-Date } else { Start-Sleep -Milliseconds 25 }
}
$startMs = if ($answered) { [int](($answered - $created).TotalMilliseconds) } else { $null }

function Get-Tree([int]$root) {
  $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId)
  $ids = New-Object System.Collections.Generic.List[int]
  $ids.Add($root)
  for ($i = 0; $i -lt $ids.Count; $i++) {
    foreach ($c in $all | Where-Object { $_.ParentProcessId -eq $ids[$i] }) { if (-not $ids.Contains([int]$c.ProcessId)) { $ids.Add([int]$c.ProcessId) } }
  }
  return $ids
}
$samples = New-Object System.Collections.Generic.List[object]
$script:tree = @($appPid)
$script:mostNames = ''
$script:mostN = 0
$script:gpuMax = $null
$script:gpuNow = $null
# the card's memory (dedicated) of every process of the tree, in MB
function Get-GpuMb {
  try {
    $c = Get-Counter '\GPU Process Memory(*)\Dedicated Usage' -ErrorAction Stop
    $sum = 0.0
    foreach ($x in $c.CounterSamples) {
      if ($x.InstanceName -match '^pid_(\d+)_' -and $script:tree -contains [int]$Matches[1]) { $sum += $x.CookedValue }
    }
    return [math]::Round($sum / 1MB, 0)
  } catch { return $null }
}
function Sample([string]$what) {
  $ws = 0L; $priv = 0L; $n = 0; $peakWs = 0L; $peakCommit = 0L
  $script:tree = @(Get-Tree $appPid)
  $names = @()
  foreach ($id in $script:tree) {
    $p = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($p) { $n++; $names += $p.ProcessName; $ws += $p.WorkingSet64; $priv += $p.PrivateMemorySize64; $peakWs += $p.PeakWorkingSet64; $peakCommit += $p.PeakPagedMemorySize64 }
  }
  if ($n -gt $script:mostN) {
    $script:mostN = $n
    $script:mostNames = ($names | Group-Object | ForEach-Object { "$($_.Count) $($_.Name)" }) -join ', '
  }
  # the card every 5 s (the counter takes a moment to read)
  if ($samples.Count % 10 -eq 0) {
    $g = Get-GpuMb
    if ($g -ne $null) { $script:gpuNow = $g; if ($script:gpuMax -eq $null -or $g -gt $script:gpuMax) { $script:gpuMax = $g } }
  }
  $s = [pscustomobject]@{ t = [math]::Round(((Get-Date) - $created).TotalSeconds, 1); what = $what; processes = $n; ws = $ws; priv = $priv; peakWs = $peakWs; peakCommit = $peakCommit; gpu = $script:gpuNow }
  $samples.Add($s)
  return $s
}

$heard = @()
$speech = $null
if ($Recording) {
  # the model ready (the program was started with --speech silent), then the recording through the file route
  $until = (Get-Date).AddSeconds(180)
  do { $speech = Get-Json '/api/speech'; if ($speech.state -ne 'ready') { [void](Sample 'loading'); Start-Sleep -Milliseconds 500 } } while ($speech.state -ne 'ready' -and (Get-Date) -lt $until)
  $readyS = [math]::Round(((Get-Date) - $created).TotalSeconds, 1)
  [void](Sample 'model ready')
  $body = @{ kind = 'file'; path = (Resolve-Path -LiteralPath $Recording).Path; play = $false } | ConvertTo-Json -Compress
  [void](Invoke-RestMethod -Uri "$base/api/speech/input" -Method Post -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($body)) -TimeoutSec 10)
  if ($Video) {
    $v = @{ action = 'play'; id = $Video; title = 'measure.ps1' } | ConvertTo-Json -Compress
    [void](Invoke-RestMethod -Uri "$base/api/video" -Method Post -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($v)) -TimeoutSec 10)
  }
  $began = Get-Date
  $until = $began.AddSeconds(600)
  do {
    Start-Sleep -Milliseconds 500
    [void](Sample 'listening')
    $speech = Get-Json '/api/speech'
    $state = if ($speech -and $speech.file) { $speech.file.state } else { '' }
  } while ($state -ne 'ended' -and (Get-Date) -lt $until)
  # the last sentence written
  Start-Sleep -Seconds 3
  [void](Sample 'after the recording')
  $day = (Get-Date).ToString('yyyy-MM-dd')
  $rows = (Get-Json "/api/history/day?d=$day").rows
  $heard = @($rows | Where-Object { $_.text -and $_.ms -ne $null } | ForEach-Object { [pscustomobject]@{ dur = $_.dur; ms = $_.ms; text = $_.text } })
} else {
  $readyS = $null
  $end = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $end) { [void](Sample 'running'); Start-Sleep -Milliseconds 500 }
}
$gpu = Get-GpuMb
if ($gpu -ne $null -and ($script:gpuMax -eq $null -or $gpu -gt $script:gpuMax)) { $script:gpuMax = $gpu }
$last = $samples[$samples.Count - 1]
$maxWs = ($samples | Measure-Object ws -Maximum).Maximum
$maxPriv = ($samples | Measure-Object priv -Maximum).Maximum
$mb = { param($b) [math]::Round($b / 1MB, 1) }
Write-Host ("{0}: answered {1} ms after the start{2}; processes {3}" -f $Label, $startMs, $(if ($readyS) { ", model ready at $readyS s" } else { '' }), $last.processes)
Write-Host ("  now:  working set {0} MB, private {1} MB" -f (& $mb $last.ws), (& $mb $last.priv))
Write-Host ("  most: working set {0} MB, private {1} MB (sampled every 0.5 s); the system's peaks: working set {2} MB, commit {3} MB" -f (& $mb $maxWs), (& $mb $maxPriv), (& $mb $last.peakWs), (& $mb $last.peakCommit))
if ($gpu -ne $null) { Write-Host "  graphics card memory (dedicated, the tree): now $gpu MB, most $($script:gpuMax) MB" }
Write-Host "  most processes in the tree: $($script:mostN) ($($script:mostNames))"
if ($heard.Count) {
  $ms = @($heard | ForEach-Object { [double]$_.ms }) | Sort-Object
  $dur = ($heard | Measure-Object dur -Sum).Sum
  $sum = ($ms | Measure-Object -Sum).Sum
  Write-Host ("  heard {0} sentences ({1:N1} s of speech): model time median {2} ms, total {3:N0} ms ({4:N3} s per second of speech)" -f $heard.Count, $dur, $ms[[int][math]::Floor($ms.Count / 2)], $sum, ($sum / 1000 / [math]::Max($dur, 0.001)))
}
if ($Json) {
  [ordered]@{ label = $Label; port = $Port; startMs = $startMs; modelReadyS = $readyS; gpuMb = $gpu; gpuMaxMb = $script:gpuMax; mostProcesses = $script:mostNames; samples = $samples; heard = $heard } |
    ConvertTo-Json -Depth 5 | Out-File -LiteralPath $Json -Encoding utf8
}
if ($Quit) {
  try { [void](Invoke-RestMethod -Uri "$base/api/app/quit" -Method Post -Headers @{ 'x-aca-app' = '1' } -TimeoutSec 5) } catch {}
  $p = Get-Process -Id $appPid -ErrorAction SilentlyContinue
  if ($p) { [void]$p.WaitForExit(20000) }
  Write-Host ("  quit: {0}" -f $(if (Get-Process -Id $appPid -ErrorAction SilentlyContinue) { 'STILL RUNNING' } else { 'ended' }))
}
