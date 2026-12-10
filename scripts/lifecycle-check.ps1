# Lifecycle check (AC1): single recorder, viewer opens and closes without leaving a WebView,
# exit ends the recorder. Uses the release build and a private home directory.
#   pnpm build:all
#   powershell -ExecutionPolicy Bypass -File scripts/lifecycle-check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\activity-archive.exe'
$viewerExe = Join-Path $root 'target\release\activity-archive-viewer.exe'
if (-not (Test-Path $recorderExe) -or -not (Test-Path $viewerExe)) { throw 'Run pnpm build:all first.' }

$env:ACTIVITY_ARCHIVE_HOME = Join-Path $env:TEMP "aa-lifecycle-$PID"
New-Item -ItemType Directory -Force $env:ACTIVITY_ARCHIVE_HOME | Out-Null
$script:failed = 0

# The leading comma keeps the result an array: a function otherwise unrolls a one-element
# array, and a lone CimInstance has no Count in Windows PowerShell 5.1.
function Get-Ours([string]$exe) {
    , @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $exe })
}
function Get-WebViews($viewers) {
    $ids = @($viewers | ForEach-Object { $_.ProcessId })
    , @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" | Where-Object { $ids -contains $_.ParentProcessId })
}
function Wait-Until([scriptblock]$condition, [int]$seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Output "PASS $name $detail" } else { Write-Output "FAIL $name $detail"; $script:failed++ }
}
function Close-Viewer {
    foreach ($p in Get-Ours $viewerExe) {
        (Get-Process -Id $p.ProcessId).CloseMainWindow() | Out-Null
    }
}

try {
    Check 'nothing of this build is running beforehand' ((Get-Ours $recorderExe).Count -eq 0 -and (Get-Ours $viewerExe).Count -eq 0)

    Start-Process $recorderExe
    $up = Wait-Until { (Get-Ours $recorderExe).Count -eq 1 -and (Get-Ours $viewerExe).Count -eq 1 -and (Get-WebViews (Get-Ours $viewerExe)).Count -ge 1 }
    Check 'first start: one recorder, viewer open with its WebView' $up
    $recorderPid = (Get-Ours $recorderExe | Select-Object -First 1).ProcessId
    Start-Sleep -Seconds 2

    Start-Process $recorderExe
    Start-Sleep -Seconds 3
    $recorders = Get-Ours $recorderExe
    Check 'second start: still one recorder with the same process id' ($recorders.Count -eq 1 -and $recorders[0].ProcessId -eq $recorderPid) "count=$($recorders.Count)"
    Check 'second start: still one viewer' ((Get-Ours $viewerExe).Count -eq 1)

    $viewers = Get-Ours $viewerExe
    Close-Viewer
    $closed = Wait-Until { (Get-Ours $viewerExe).Count -eq 0 -and (Get-WebViews $viewers).Count -eq 0 }
    Check 'closing the viewer ends the viewer and its WebView processes' $closed
    Check 'recorder keeps running after the viewer closed' ((Get-Ours $recorderExe).Count -eq 1)

    Start-Process $recorderExe
    $reopened = Wait-Until { (Get-Ours $viewerExe).Count -eq 1 }
    Check 'starting again reopens the viewer without a second recorder' ($reopened -and (Get-Ours $recorderExe).Count -eq 1)
    Start-Sleep -Seconds 2
    Close-Viewer
    Wait-Until { (Get-Ours $viewerExe).Count -eq 0 } | Out-Null

    $rec = Get-Process -Id $recorderPid
    # Seven threads are the recorder's own; the rest are Windows thread-pool workers.
    Check 'recorder thread count stays small' ($rec.Threads.Count -le 20) "threads=$($rec.Threads.Count) workingSetMB=$([math]::Round($rec.WorkingSet64 / 1MB, 1))"

    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    $gone = Wait-Until { (Get-Ours $recorderExe).Count -eq 0 } 10
    Check 'exit ends the recorder' $gone
    $log = Get-Content (Join-Path $env:ACTIVITY_ARCHIVE_HOME 'recorder.log') -ErrorAction SilentlyContinue
    Check 'log shows an orderly stop' (($log -join "`n") -match 'recorder stopped') ($log -join ' | ')
}
finally {
    foreach ($p in (Get-Ours $viewerExe) + (Get-Ours $recorderExe)) {
        Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
}
if ($script:failed -gt 0) { Write-Output "$($script:failed) check(s) failed"; exit 1 }
Write-Output 'all checks passed'
