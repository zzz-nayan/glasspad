param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Programs\Glasspad"),
    [string]$Repo = "zzz-nayan/glasspad",
    [string]$FromLocalExe = ""
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$destExe = Join-Path $InstallDir "glasspad.exe"

if ($FromLocalExe -and (Test-Path $FromLocalExe)) {
    Copy-Item -Force $FromLocalExe $destExe
} else {
    $zipUrl = "https://github.com/$Repo/releases/latest/download/glasspad-cli-win64.zip"
    $tmpZip = Join-Path $env:TEMP "glasspad-cli-win64.zip"
    Write-Host "Downloading Glasspad CLI..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri $zipUrl -OutFile $tmpZip -UseBasicParsing
    Expand-Archive -Force -Path $tmpZip -DestinationPath $InstallDir
    Remove-Item -Force $tmpZip -ErrorAction SilentlyContinue
}

$curPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $curPath) { $curPath = "" }
$parts = $curPath -split ";" | Where-Object { $_ -ne "" -and $_.TrimEnd("\") -ne $InstallDir.TrimEnd("\") }
$nextPath = (@($parts) + $InstallDir) -join ";"
[Environment]::SetEnvironmentVariable("Path", $nextPath, "User")

Write-Host "Installed glasspad CLI to $destExe" -ForegroundColor Green
Write-Host "Open a new terminal and run: glasspad monitor" -ForegroundColor Gray
