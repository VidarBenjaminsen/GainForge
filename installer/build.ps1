param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $Version) {
    $match = Select-String -Path "Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1
    if (-not $match) {
        throw "Could not read version from Cargo.toml"
    }
    $Version = $match.Matches[0].Groups[1].Value
}

$exe = Join-Path $root "target\release\gainforge.exe"
if (-not (Test-Path $exe)) {
    throw "Build target\release\gainforge.exe before creating the installer."
}

New-Item -ItemType Directory -Force -Path (Join-Path $root "dist") | Out-Null
Copy-Item $exe (Join-Path $root "dist\GainForge.exe") -Force

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles}\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $iscc) {
    throw "Inno Setup 6 is not installed. Install it, then run installer\build.ps1 again."
}

& $iscc "/DAppVersion=$Version" (Join-Path $root "installer\gainforge.iss")
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup failed with exit code $LASTEXITCODE"
}

$setup = Join-Path $root "GainForge-Setup-x64.exe"
if (-not (Test-Path $setup)) {
    throw "Installer was not created."
}

Write-Host "Created $setup"
