param(
    [switch]$Android
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$payloadDir = Join-Path $root "crates\glasspad-installer\payload"
$distDir = Join-Path $root "dist"

New-Item -ItemType Directory -Force -Path $payloadDir | Out-Null
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

Stop-Process -Name GlasspadSetup, glasspad-desktop, glasspad -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 250

Write-Host "1/4 Building release CLI (glasspad.exe)..." -ForegroundColor Cyan
cargo build --release -p glasspad-cli --manifest-path (Join-Path $root "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "CLI release build failed" }

Write-Host "2/4 Building release Desktop App (glasspad-desktop.exe)..." -ForegroundColor Cyan
cargo build --release -p glasspad-desktop --manifest-path (Join-Path $root "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Desktop release build failed" }

$cliSrc = Join-Path $root "target\release\glasspad.exe"
$desktopSrc = Join-Path $root "target\release\glasspad-desktop.exe"
Copy-Item -Force $cliSrc (Join-Path $payloadDir "glasspad.exe")
Copy-Item -Force $desktopSrc (Join-Path $payloadDir "glasspad-desktop.exe")

Write-Host "3/4 Building Custom UI Installer (GlasspadSetup-win64.exe)..." -ForegroundColor Cyan
cargo build --release -p glasspad-installer --manifest-path (Join-Path $root "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Installer release build failed" }

$setupOut = Join-Path $distDir "GlasspadSetup-win64.exe"
Copy-Item -Force (Join-Path $root "target\release\GlasspadSetup.exe") $setupOut

$cliZip = Join-Path $distDir "glasspad-cli-win64.zip"
Compress-Archive -Force -Path $cliSrc -DestinationPath $cliZip

if ($Android) {
    Write-Host "4/4 Building Android Release APK..." -ForegroundColor Cyan
    Push-Location (Join-Path $root "android")
    try {
        .\gradlew.bat assembleRelease
        if ($LASTEXITCODE -ne 0) { throw "Android assembleRelease failed" }
        $apkDir = Join-Path $root "android\app\build\outputs\apk\release"
        $apk = Get-ChildItem -Path $apkDir -Filter "*.apk" | Select-Object -First 1
        if ($apk) {
            Copy-Item -Force $apk.FullName (Join-Path $distDir "glasspad-android.apk")
        }
    } finally {
        Pop-Location
    }
}

Write-Host "`nRelease artifacts ready in $distDir" -ForegroundColor Green
Get-ChildItem -Path $distDir | ForEach-Object { Write-Host "  - $($_.Name) ($([Math]::Round($_.Length / 1MB, 2)) MB)" }
