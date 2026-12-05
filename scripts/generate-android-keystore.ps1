param(
    [string]$Alias = "glasspad",
    [string]$KeystorePath = "glasspad-release.jks"
)

$ErrorActionPreference = "Stop"
$androidDir = Join-Path $PSScriptRoot "..\android"
$fullKeystore = Join-Path $androidDir $KeystorePath
$propsPath = Join-Path $androidDir "keystore.properties"

if (Test-Path $fullKeystore) {
    Write-Host "Keystore already exists at $fullKeystore" -ForegroundColor Yellow
    exit 0
}

$pwdSecure = Read-Host "Enter keystore password (min 6 chars)" -AsSecureString
$bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($pwdSecure)
$plainPwd = [System.Runtime.InteropServices.Marshal]::PtrToStringAuto($bstr)
[System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)

if ($plainPwd.Length -lt 6) {
    throw "Password must be at least 6 characters."
}

& keytool -genkeypair -v `
    -keystore $fullKeystore `
    -alias $Alias `
    -keyalg RSA `
    -keysize 2048 `
    -validity 10000 `
    -storepass $plainPwd `
    -keypass $plainPwd `
    -dname "CN=Glasspad, OU=Mobile, O=Glasspad, L=Unknown, ST=Unknown, C=IN"

if ($LASTEXITCODE -ne 0) {
    throw "keytool failed with exit code $LASTEXITCODE"
}

@(
    "storeFile=$KeystorePath"
    "storePassword=$plainPwd"
    "keyAlias=$Alias"
    "keyPassword=$plainPwd"
) | Set-Content -Path $propsPath -Encoding UTF8

Write-Host "Generated $fullKeystore and $propsPath (both ignored by git)." -ForegroundColor Green
