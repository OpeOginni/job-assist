# Builds the Windows installer: the release app, the pinned helpers, then Inno Setup.
#   packaging\windows\build-installer.ps1      -> dist\JobSearchAssistant-Setup-<version>-windows-x64.exe
# Needs Rust (MSVC), Git Bash (for the helper download script) and Inno Setup 6 (installed with Chocolatey if missing).
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$target = 'x86_64-pc-windows-msvc'

# Cargo reads .cargo\config.toml (static C runtime) from the working directory.
Push-Location $root
try {
    cargo build --release -p job-search-assistant
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $version = ((cargo pkgid -p job-search-assistant) -replace '.*[@#]', '').Trim()
    & "$env:ProgramFiles\Git\bin\bash.exe" scripts/fetch-sidecars.sh $target
    if ($LASTEXITCODE -ne 0) { throw 'fetching the helper programs failed' }
} finally { Pop-Location }

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) {
    choco install innosetup -y --no-progress
    if ($LASTEXITCODE -ne 0) { throw 'installing Inno Setup failed' }
}
$dist = New-Item -ItemType Directory -Force "$root\dist"
& $iscc /Qp "/DAppVersion=$version" "/DAppExe=$root\target\release\job-search-assistant.exe" `
    "/DSidecars=$root\sidecars\$target" "/DOutputDir=$($dist.FullName)" "$PSScriptRoot\installer.iss"
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
Get-Item "$($dist.FullName)\JobSearchAssistant-Setup-$version-windows-x64.exe"
