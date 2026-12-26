# PowerPoint's own pictures and lines of some presentations, to set ours against them. It works on copies: put the files to
# compare in a folder of their own first. PowerPoint stays unseen, opens them read-only and saves nothing; one that is
# running already is left alone (nothing is done then).
#
#   powershell -ExecutionPolicy Bypass -File powerpoint.ps1 -From <folder of copies> -Out <folder> [-Filter *.pps] [-Most 12]
#
# Then ours, with how much each slide differs (0 to 255), and the lines that are broken somewhere else:
#   REF=<folder> MOST=12 cargo run --profile fast -p aca-decks --example draw -- <folder for ours> 1920 <folder of copies>/*
#   cargo run --profile fast -p aca-decks --example lines -- <folder>/lines.txt <folder of copies>
param([Parameter(Mandatory)][string]$From, [Parameter(Mandatory)][string]$Out, [string]$Filter = "*.*", [int]$Width = 1920, [int]$Most = 12)
$ErrorActionPreference = 'Stop'
if (Get-Process POWERPNT -ErrorAction SilentlyContinue) { Write-Output "PowerPoint is running: close it first. Nothing was done."; exit 2 }
$From = (Resolve-Path $From).Path
$Out = (New-Item -ItemType Directory -Force $Out).FullName
$files = Get-ChildItem $From -File -Filter $Filter | Where-Object { $_.Extension -match '^\.(pptx?|pptm|pps[xm]?|pot[xm]?|odp)$' } | Sort-Object Name
$list = New-Object IO.StreamWriter((Join-Path $Out 'lines.txt'), $false, (New-Object Text.UTF8Encoding($false)))
$app = New-Object -ComObject PowerPoint.Application
function Write-Boxes($shapes, $file, $n) {
  foreach ($h in $shapes) {
    if ($h.Type -eq 6) { Write-Boxes $h.GroupItems $file $n; continue }
    if (-not $h.HasTextFrame -or $h.TextFrame.TextRange.Text.Length -eq 0) { continue }
    $l = @($h.TextFrame.TextRange.Lines() | ForEach-Object { $_.Text -replace "[`r`v`n]", '|' -replace "`t", ' ' })
    $list.WriteLine((@($file, [string]$n) + $l) -join "`t")
  }
}
try {
  $app.DisplayAlerts = 1        # (none)
  $app.AutomationSecurity = 3   # (no macros)
  foreach ($f in $files) {
    try {
      $p = $app.Presentations.Open($f.FullName, -1, 0, 0)
      $high = [int][math]::Round($Width * $p.PageSetup.SlideHeight / $p.PageSetup.SlideWidth)
      foreach ($s in $p.Slides) {
        if ($s.SlideIndex -gt $Most) { break }
        $s.Export((Join-Path $Out ('{0}-{1:d3}.png' -f $f.Name, $s.SlideIndex)), 'PNG', $Width, $high)
        Write-Boxes $s.Shapes $f.Name $s.SlideIndex
      }
      Write-Output ('{0}: {1} slides' -f $f.Name, $p.Slides.Count)
      $p.Saved = -1
      $p.Close()
    } catch { Write-Output ('{0}: {1}' -f $f.Name, $_.Exception.Message) }
  }
} finally {
  $list.Close()
  $app.Quit()
  # (it needs a while to close)
  for ($i = 0; $i -lt 160 -and (Get-Process POWERPNT -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
  [void][Runtime.InteropServices.Marshal]::ReleaseComObject($app)
}
