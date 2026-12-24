# A plain empty window of our own on the main screen, to switch the keyboard to and back.
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form; $f.Text = 'test window'; $f.StartPosition = 'Manual'
$f.Location = New-Object Drawing.Point(300, 300); $f.Size = New-Object Drawing.Size(420, 320); $f.ShowInTaskbar = $false; $f.TopMost = $true
[Windows.Forms.Application]::Run($f)
