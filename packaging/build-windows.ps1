# Build the ImageViewer Windows installer (and a portable .zip).
# Run in PowerShell from anywhere:   powershell -ExecutionPolicy Bypass -File packaging\build-windows.ps1
# Results go to dist\.
#
# Needs: a Rust toolchain (rustup) and Inno Setup 6 for the installer
#   winget install JRSoftware.InnoSetup
# Without Inno Setup, only the portable .zip is made.

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $here
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force $dist | Out-Null

Write-Host "==> Building ImageViewer $version (release)"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
$exe = Join-Path $root "target\release\imageviewer.exe"

Write-Host "==> Writing the icon"
$ico = Join-Path $here "windows\imageviewer.ico"
$p = Start-Process -FilePath $exe -ArgumentList @("--export-icon", "`"$ico`"") -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "icon export failed" }

Write-Host "==> Portable zip"
$zip = Join-Path $dist "ImageViewer-$version-windows-x64-portable.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $exe, $ico -DestinationPath $zip

Write-Host "==> Installer"
$iscc = $null
$cmd = Get-Command iscc -ErrorAction SilentlyContinue
if ($cmd) { $iscc = $cmd.Source }
foreach ($c in @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe")) {
    if (-not $iscc -and (Test-Path $c)) { $iscc = $c }
}
if (-not $iscc) {
    Write-Warning "Inno Setup 6 was not found, so only the portable zip was made. Install it with: winget install JRSoftware.InnoSetup"
} else {
    & $iscc "/DAppVersion=$version" "/DSourceExe=$exe" "/DOutDir=$dist" (Join-Path $here "windows\imageviewer.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
}

Write-Host "==> Done. Packages are in $dist"
Get-ChildItem $dist | Select-Object Name, Length
