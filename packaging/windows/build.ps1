# Builds the installer and the portable version for Windows in target\dist.
# Needs Inno Setup 6.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot\..\.."
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"')[0].Matches.Groups[1].Value

# With Microsoft's C library inside, nothing else has to be installed.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked -p lichtwerk-app

$stage = 'target\stage\Lichtwerk'
if (Test-Path $stage) { Remove-Item -Recurse $stage }
New-Item -ItemType Directory -Force $stage, 'target\dist' | Out-Null
Copy-Item target\release\lichtwerk-app.exe "$stage\Lichtwerk.exe"
Copy-Item LICENSE "$stage\License.txt"
Copy-Item assets\Manrope-OFL.txt "$stage\"
python packaging\licenses.py "$stage\Third-party licenses.txt"

$iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (-not $iscc) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $iscc "/DVersion=$version" packaging\windows\lichtwerk.iss

# The folder "Data" is what makes it portable.
New-Item -ItemType Directory "$stage\Data" | Out-Null
Set-Content "$stage\Data\Read me.txt" 'Lichtwerk keeps its settings and light types in this folder. Without the folder, it keeps them in your user account.'
Compress-Archive -Force $stage "target\dist\Lichtwerk-$version-windows-x64-portable.zip"
Get-ChildItem target\dist
