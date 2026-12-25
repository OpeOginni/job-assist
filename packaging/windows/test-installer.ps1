# Checks a built installer on a throwaway Windows machine (CI): silent install, the app's
# --self-test, a normal start with a screenshot, an update over the running app, then a silent uninstall.
#   packaging\windows\test-installer.ps1 -Installer 'dist\Jb Assist Setup 0.1.1 windows-x64.exe' -Screenshot shot.png
param(
    [Parameter(Mandatory)] [string]$Installer,
    [Parameter(Mandatory)] [string]$Screenshot
)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'Programs\Jb Assist'
$exe = Join-Path $app 'job-search-assistant.exe'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Jb Assist.lnk'
$work = New-Item -ItemType Directory -Force (Join-Path ([IO.Path]::GetTempPath()) 'jsa-installer-test')
$env:JSA_DATA_DIR = Join-Path $work 'data'  # inherited by the app started below

function Check([bool]$ok, [string]$what) {
    if (-not $ok) { throw "FAIL: $what" }
    Write-Output "ok - $what"
}
# Waits for the process itself, not for any helper it leaves behind, and returns its exit code.
function Run([string]$file, [string[]]$arguments, [int]$seconds = 180) {
    $p = Start-Process $file -ArgumentList $arguments -PassThru
    $null = $p.Handle  # keeps the exit code readable
    if (-not $p.WaitForExit($seconds * 1000)) { Stop-Process -Id $p.Id -Force; throw "FAIL: $file $arguments took over $seconds s" }
    $p.ExitCode
}
function Silent([string]$file, [string]$log) { Run $file '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=$work\$log" }

Check ((Silent $Installer 'install.log') -eq 0) 'silent install exits 0'
foreach ($file in 'job-search-assistant.exe', 'opencode.exe', 'browse.exe', 'THIRD_PARTY_NOTICES.md', 'LICENSE.txt') {
    Check (Test-Path (Join-Path $app $file)) "$file is installed"
}
Check ((New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath -eq $exe) 'the Start menu shortcut opens the app'

# Release builds have no console, so the self-test reports through a file.
$code = Run $exe '--self-test'
$report = Join-Path $env:JSA_DATA_DIR 'logs\selftest.txt'
$text = if (Test-Path $report) { (Get-Content $report -Raw).Trim() } else { '(no selftest.txt)' }
Write-Output "self-test: exit $code, $text"
if ($text -ne 'ok') { Get-Content (Join-Path $env:JSA_DATA_DIR 'logs\opencode.log') -ErrorAction SilentlyContinue | Select-Object -Last 40 }
Check ($code -eq 0 -and $text -eq 'ok') 'the installed app passes its self-test'

$run = Start-Process $exe -PassThru
Start-Sleep -Seconds 20
Check (-not $run.HasExited) 'the app is still running after 20 seconds'
Check ($null -ne (Get-Process opencode -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $app 'opencode.exe') })) 'the app started its bundled engine'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bitmap = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
[System.Drawing.Graphics]::FromImage($bitmap).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$bitmap.Save($Screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output "screenshot saved to $Screenshot"

# Close the window the way a person would, then make sure the engine went with it.
$run.Refresh()
$null = $run.CloseMainWindow()
if (-not $run.WaitForExit(15000)) { Write-Output 'the window did not close; stopping it'; Stop-Process -Id $run.Id -Force }
Start-Sleep -Seconds 3
Check ($null -eq (Get-Process opencode, browse -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$app\*" })) 'no helper keeps running after the app closes'

# An update: the installer run again over the app while it is open. The person's files are kept, then and
# after the uninstall.
$kept = foreach ($dir in (Join-Path $env:USERPROFILE 'Jb Assist'), (Join-Path $env:APPDATA 'JobSearchAssistant')) {
    $null = New-Item -ItemType Directory -Force $dir
    $file = Join-Path $dir 'kept.txt'
    Set-Content $file 'kept'
    $file
}
$run = Start-Process $exe -PassThru
Start-Sleep -Seconds 10
Check (-not $run.HasExited) 'the app is open before the update'
Check ((Silent $Installer 'update.log') -eq 0) 'installing over the open app exits 0'
Check ($run.WaitForExit(5000)) 'the update closed the app'
Remove-Item $report
Check ((Run $exe '--self-test') -eq 0 -and (Get-Content $report -Raw).Trim() -eq 'ok') 'the updated app passes its self-test'
foreach ($file in $kept) { Check (Test-Path $file) "the update kept $file" }

$uninstaller = Join-Path $app 'unins000.exe'
Check ((Silent $uninstaller 'uninstall.log') -eq 0) 'silent uninstall exits 0'
# The uninstaller finishes from a temporary copy of itself.
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $app) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
Check (-not (Test-Path $app)) 'the install folder is gone'
Check (-not (Test-Path $shortcut)) 'the Start menu shortcut is gone'
foreach ($file in $kept) { Check (Test-Path $file) "the uninstall kept $file" }
