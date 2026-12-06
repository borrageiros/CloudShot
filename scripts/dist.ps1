# Builds and packages CloudShot for Windows.
#
#   scripts\dist.ps1 -Target <target-triple> [-Kind portable|installer|all] [-Tesseract <dir>]
#
# Examples:
#   scripts\tesseract.ps1 -Triplet x64-windows-static
#   scripts\dist.ps1 -Target x86_64-pc-windows-msvc -Tesseract target\tesseract\x64-windows-static\tesseract
#   scripts\dist.ps1 -Target i686-pc-windows-msvc -Kind portable
#
# Output in dist\:
#   portable   -> .zip with CloudShot.exe (static CRT: no VC++ Redistributable needed)
#                 and tesseract\
#   installer  -> -setup.exe (NSIS, packaging\windows\installer.nsi)
#
# -Tesseract: the folder made by scripts\tesseract.ps1, bundled as tesseract\
# next to the executable. Without it the package has no OCR engine (CloudShot
# then looks for an installed Tesseract).
#
# Installers require cargo-packager:  cargo install cargo-packager --locked
# (cargo-packager downloads NSIS automatically on first use.)
param(
    [Parameter(Mandatory = $true)][string]$Target,
    [ValidateSet("portable", "installer", "all")][string]$Kind = "all",
    [string]$Tesseract = ""
)

$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $Root

$Name = "cloudshot"
$Product = "CloudShot"
$Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value

if ($Target -notlike "*-windows-*") {
    throw "Unsupported target for this script: $Target (for Linux/macOS use scripts/dist.sh)"
}

$Arch = switch -Wildcard ($Target) {
    "x86_64-*"  { "x64" }
    "i686-*"    { "x86" }
    "aarch64-*" { "arm64" }
    default     { $Target.Split("-")[0] }
}

if ($Tesseract) {
    $Tesseract = (Resolve-Path $Tesseract).Path
    if (-not (Test-Path (Join-Path $Tesseract "tesseract.exe"))) { throw "No tesseract.exe in $Tesseract" }
} else {
    Write-Warning "No -Tesseract folder: the package will have no OCR engine."
}

$Dist = Join-Path $Root "dist"
$BinDir = Join-Path $Root "target\$Target\release"
$Stage = Join-Path $Root "target\dist-stage\$Target"
$BaseName = "$Product-$Version-windows-$Arch"

New-Item -ItemType Directory -Force -Path $Dist | Out-Null
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

function Invoke-Checked {
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Failed: $Exe $($Arguments -join ' ')" }
}

Write-Host "==> Building $Name $Version for $Target"
Invoke-Checked rustup @("target", "add", $Target)
Invoke-Checked cargo @("build", "--release", "--locked", "--target", $Target)

if ($Kind -in @("portable", "all")) {
    Write-Host "==> Portable"
    $Port = Join-Path $Stage $BaseName
    New-Item -ItemType Directory -Force -Path $Port | Out-Null
    Copy-Item (Join-Path $BinDir "$Name.exe") (Join-Path $Port "$Product.exe")
    Copy-Item README.md, LICENSE $Port
    if ($Tesseract) { Copy-Item -Recurse $Tesseract (Join-Path $Port "tesseract") }
    $Zip = Join-Path $Dist "$BaseName-portable.zip"
    if (Test-Path $Zip) { Remove-Item $Zip }
    Compress-Archive -Path $Port -DestinationPath $Zip
    Write-Host "    -> dist\$BaseName-portable.zip"
}

if ($Kind -in @("installer", "all")) {
    # No MSI: it could neither remove an earlier all-users install nor clean
    # up on uninstall.
    Write-Host "==> Installer (nsis)"
    $Pkg = Join-Path $Stage "pkg"
    # Read by packaging\windows\installer.nsi at compile time.
    $env:CLOUDSHOT_TESSERACT = $Tesseract
    Invoke-Checked cargo @("packager", "--release", "--target", $Target, "--formats", "nsis", "--out-dir", $Pkg)

    $Setup = Get-ChildItem -Path $Pkg -Recurse -Depth 1 -Filter "*-setup.exe" | Select-Object -First 1
    if (-not $Setup) { throw "Installer not found in $Pkg" }

    Copy-Item $Setup.FullName (Join-Path $Dist "$BaseName-setup.exe")
    Write-Host "    -> dist\$BaseName-setup.exe"
}

Write-Host "==> Done"
