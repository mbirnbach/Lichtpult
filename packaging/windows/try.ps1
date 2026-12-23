# Installs Lichtpult quietly, starts it and takes a picture of the screen.
param([string]$Picture)
$ErrorActionPreference = 'Stop'
$setup = Get-ChildItem target\dist\*-setup.exe | Select-Object -First 1
$p = Start-Process $setup.FullName '/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER' -Wait -PassThru
if ($p.ExitCode) { throw "The installer ended with $($p.ExitCode)" }
$exe = "$env:LOCALAPPDATA\Programs\Lichtpult\Lichtpult.exe"
$show = Resolve-Path crates\ofl\tests\files\stage.mvr
$app = Start-Process $exe "`"$show`"" -PassThru
Start-Sleep 15
if ($app.HasExited) { throw "Lichtpult stopped by itself with $($app.ExitCode)" }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
[System.Drawing.Graphics]::FromImage($image).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$image.Save((Join-Path (Get-Location) $Picture))
Stop-Process $app
