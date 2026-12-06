# Builds the Tesseract bundled with CloudShot for Windows.
#
#   scripts\tesseract.ps1 -Triplet <x64-windows-static|x86-windows-static>
#
# Output: target\tesseract\<triplet>\tesseract\
#   tesseract.exe        the executable (static CRT and libraries: no DLLs)
#   tessdata\            fast models (eng, spa)
#   tessdata_best\       best models (eng, spa)
#   LICENSES\            licences of Tesseract, its libraries and the models
#
# vcpkg is cloned into target\vcpkg at the commit pinned in
# packaging\tesseract\vcpkg.json; VCPKG_DEFAULT_BINARY_CACHE caches builds.
# Linux/macOS: scripts/tesseract.sh.
param(
    [Parameter(Mandatory = $true)][ValidateSet("x64-windows-static", "x86-windows-static")][string]$Triplet
)

$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
$Spec = Join-Path $Root "packaging\tesseract"
$Vcpkg = Join-Path $Root "target\vcpkg"
$Out = Join-Path $Root "target\tesseract\$Triplet\tesseract"
$Installed = Join-Path $Root "target\tesseract\$Triplet\installed"
$Commit = (Get-Content (Join-Path $Spec "vcpkg.json") -Raw | ConvertFrom-Json)."builtin-baseline"

function Invoke-Checked {
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Failed: $Exe $($Arguments -join ' ')" }
}

if (-not (Test-Path (Join-Path $Vcpkg ".git"))) {
    Invoke-Checked git @("clone", "--quiet", "https://github.com/microsoft/vcpkg.git", $Vcpkg)
}
$Head = (& git -C $Vcpkg rev-parse HEAD).Trim()
if ($Head -ne $Commit) {
    Invoke-Checked git @("-C", $Vcpkg, "fetch", "--quiet", "origin", $Commit)
    Invoke-Checked git @("-C", $Vcpkg, "checkout", "--quiet", $Commit)
    Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $Vcpkg "vcpkg.exe")
}
$VcpkgExe = Join-Path $Vcpkg "vcpkg.exe"
if (-not (Test-Path $VcpkgExe)) {
    Invoke-Checked (Join-Path $Vcpkg "bootstrap-vcpkg.bat") @("-disableMetrics")
}

Write-Host "==> Building Tesseract ($Triplet)"
Invoke-Checked $VcpkgExe @(
    "install",
    "--x-manifest-root=$Spec",
    "--x-install-root=$Installed",
    "--overlay-triplets=$(Join-Path $Spec 'triplets')",
    "--triplet=$Triplet",
    "--clean-after-build"
)

if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
New-Item -ItemType Directory -Force -Path (Join-Path $Out "LICENSES") | Out-Null
Copy-Item (Join-Path $Installed "$Triplet\tools\tesseract\tesseract.exe") $Out
# vcpkg's own CMake helpers are build tools, not shipped.
Get-ChildItem -Path (Join-Path $Installed "$Triplet\share") -Directory | Where-Object { -not $_.Name.StartsWith("vcpkg-") } | ForEach-Object {
    $Copyright = Join-Path $_.FullName "copyright"
    if (Test-Path $Copyright) {
        Copy-Item $Copyright (Join-Path $Out "LICENSES\$($_.Name).txt")
    }
}

Write-Host "==> Downloading models"
Get-Content (Join-Path $Spec "models.txt") | Where-Object { $_ -and -not $_.StartsWith("#") } | ForEach-Object {
    $Folder, $Lang, $Repo, $ModelCommit, $Sha = -split $_
    $Dir = Join-Path $Out $Folder
    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    $File = Join-Path $Dir "$Lang.traineddata"
    Invoke-WebRequest -UseBasicParsing -OutFile $File "https://raw.githubusercontent.com/tesseract-ocr/$Repo/$ModelCommit/$Lang.traineddata"
    $Actual = (Get-FileHash -Algorithm SHA256 $File).Hash.ToLower()
    if ($Actual -ne $Sha) { throw "Checksum mismatch for $Repo/${Lang}: $Actual" }
    $Licence = Join-Path $Out "LICENSES\$Repo.txt"
    if (-not (Test-Path $Licence)) {
        Invoke-WebRequest -UseBasicParsing -OutFile $Licence "https://raw.githubusercontent.com/tesseract-ocr/$Repo/$ModelCommit/LICENSE"
    }
}

& (Join-Path $Out "tesseract.exe") --version | Select-Object -First 1
Write-Host "==> Done: target\tesseract\$Triplet\tesseract"
