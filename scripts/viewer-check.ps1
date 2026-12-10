# Viewer check (AC7): starts the release recorder and viewer with a private home, lets the
# recorder capture for a few seconds, then reads the real viewer window through the WebView2
# debugging port. The captures are of whatever is on screen and are deleted afterwards.
#   powershell -ExecutionPolicy Bypass -File scripts/viewer-check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\activity-archive.exe'
if (-not (Test-Path $recorderExe)) { throw 'Run pnpm build:all first.' }

$env:ACTIVITY_ARCHIVE_HOME = Join-Path $env:TEMP "aa-viewer-$PID"
New-Item -ItemType Directory -Force $env:ACTIVITY_ARCHIVE_HOME | Out-Null
Set-Content -Encoding ascii (Join-Path $env:ACTIVITY_ARCHIVE_HOME 'settings.json') '{"periodic_interval_s": 5}'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'

Start-Process $recorderExe
try {
    Start-Sleep -Seconds 14
    node (Join-Path $PSScriptRoot 'viewer-probe.mjs') 9333
    $probeExit = $LASTEXITCODE
}
finally {
    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    Get-CimInstance Win32_Process |
        Where-Object { $_.ExecutablePath -eq (Join-Path $root 'target\release\activity-archive-viewer.exe') } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Seconds 1
    Remove-Item -Recurse -Force $env:ACTIVITY_ARCHIVE_HOME -ErrorAction SilentlyContinue
}
exit $probeExit
