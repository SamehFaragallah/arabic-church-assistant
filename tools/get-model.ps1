# Puts Sameh's AI Speech Model into engine\models (it is too large for the repository): the zip that engine\church-model.json
# names, from the app's release on GitHub, checked against its size and SHA-256.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\get-model.ps1
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
$engine = Join-Path (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)) 'engine'
$m = Get-Content -LiteralPath (Join-Path $engine 'church-model.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$file = Join-Path $engine ('models\' + $m.name + '\' + $m.file)
if (Test-Path -LiteralPath $file) { Write-Host 'The model is here already.'; exit 0 }
$zip = Join-Path $env:TEMP ($m.name + '.zip')
Write-Host ('Downloading the speech model ({0:N0} MB)...' -f ($m.size / 1e6))
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
(New-Object Net.WebClient).DownloadFile($m.url, $zip)
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $m.sha256) { Remove-Item -LiteralPath $zip; throw 'The file did not arrive whole: try again.' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$z = [IO.Compression.ZipFile]::OpenRead($zip)
try {
  foreach ($e in $z.Entries) {
    if (-not $e.FullName.StartsWith('models/' + $m.name + '/') -or $e.FullName.Contains('..') -or -not $e.Name) { continue }
    $to = Join-Path $engine ($e.FullName -replace '/', '\')
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $to) | Out-Null
    [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $to, $true)
  }
} finally { $z.Dispose() }
Remove-Item -LiteralPath $zip
Write-Host "The model is in $(Split-Path -Parent $file)."
