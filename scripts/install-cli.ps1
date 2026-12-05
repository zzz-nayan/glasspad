param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Programs\Glasspad"),
    [string]$Version = "1.0.0",
    [string]$Repo = "zzz-nayan/glasspad",
    [string]$FromLocalExe = "",
    [switch]$FromSource
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$destExe = Join-Path $InstallDir "glasspad.exe"

if ($FromLocalExe -and (Test-Path $FromLocalExe)) {
    Copy-Item -Force $FromLocalExe $destExe
} elseif ($FromSource) {
    $root = Split-Path -Parent $PSScriptRoot
    Write-Host "Building glasspad-cli from source..." -ForegroundColor Cyan
    cargo build --release -p glasspad-cli --manifest-path (Join-Path $root "Cargo.toml")
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    Copy-Item -Force (Join-Path $root "target\release\glasspad.exe") $destExe
} else {
    $zipUrl = "https://github.com/$Repo/releases/download/v$Version/glasspad-cli-v$Version-win64.zip"
    $tmpZip = Join-Path $env:TEMP "glasspad-cli.zip"
    Write-Host "Downloading Glasspad CLI from $zipUrl ..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $zipUrl -OutFile $tmpZip -UseBasicParsing
    Expand-Archive -Force -Path $tmpZip -DestinationPath $InstallDir
    Remove-Item -Force $tmpZip -ErrorAction SilentlyContinue
}

$curPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $curPath) { $curPath = "" }
$parts = $curPath -split ";" | Where-Object { $_ -ne "" -and $_.TrimEnd("\") -ne $InstallDir.TrimEnd("\") }
$nextPath = (@($parts) + $InstallDir) -join ";"
[Environment]::SetEnvironmentVariable("Path", $nextPath, "User")

Write-Host "Installed glasspad CLI to $destExe and added to User PATH." -ForegroundColor Green
Write-Host "Open a new terminal and run: glasspad doctor" -ForegroundColor Gray
