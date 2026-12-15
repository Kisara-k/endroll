# Countdown check (AC17): a countdown created through the command-line program runs in the
# recorder, finishes on time, and a running one survives a recorder restart with its end time.
# Uses the release build and a private home directory.
#   pnpm build:all
#   powershell -ExecutionPolicy Bypass -File scripts/countdown-check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\endroll.exe'
$cliExe = Join-Path $root 'target\release\endroll-cli.exe'
if (-not (Test-Path $recorderExe) -or -not (Test-Path $cliExe)) { throw 'Run pnpm build:all first.' }

$env:ENDROLL_HOME = Join-Path $env:TEMP "endroll-countdown-$PID"
New-Item -ItemType Directory -Force $env:ENDROLL_HOME | Out-Null
$script:failed = 0

function Get-Ours([string]$exe) {
    , @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $exe })
}
function Wait-Until([scriptblock]$condition, [int]$seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Output "PASS $name $detail" } else { Write-Output "FAIL $name $detail"; $script:failed++ }
}
# Run one tool and return its parsed JSON; a refusal comes back as an object with `error`.
function Call([string]$tool, [string]$json = '{}') {
    # Windows PowerShell 5.1 strips the quotes of a JSON argument unless they are escaped.
    $escaped = $json.Replace('"', '\"')
    # A refusal also writes to standard error, which 5.1 turns into a terminating error
    # while the preference is Stop.
    $ErrorActionPreference = 'Continue'
    $out = & $cliExe call $tool $escaped 2>$null
    $ErrorActionPreference = 'Stop'
    ($out -join "`n") | ConvertFrom-Json
}
function Countdown([string]$name) {
    (Call 'countdown_list').countdowns | Where-Object { $_.name -eq $name } | Select-Object -First 1
}
function Start-Recorder {
    Start-Process $recorderExe -ArgumentList '--background'
    Wait-Until { (Get-Ours $recorderExe).Count -eq 1 -and (Call 'status').recorder.running } | Out-Null
}
function Stop-Recorder {
    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    Wait-Until { (Get-Ours $recorderExe).Count -eq 0 } 10
}

try {
    Check 'nothing of this build is running beforehand' ((Get-Ours $recorderExe).Count -eq 0)
    $refused = Call 'countdown_list'
    Check 'without the recorder the tools say so' ($refused.error -match 'recorder is not running') $refused.error

    Start-Recorder
    $first = (Call 'countdown_list').countdowns
    Check 'first start creates the two starter countdowns' ($first.Count -eq 2) (($first | ForEach-Object { $_.name }) -join ', ')

    $added = (Call 'countdown_add' '{"name":"Check","seconds":3,"start":true}').countdown
    Check 'a started countdown is running and shown in the tray' ($added.phase -eq 'running' -and $added.shown_in_tray) "phase=$($added.phase)"
    $status = Call 'status'
    Check 'status lists the countdowns' (@($status.countdowns | Where-Object { $_.name -eq 'Check' }).Count -eq 1)

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $finished = Wait-Until { (Countdown 'Check').phase -eq 'finished' } 8
    $took = $watch.ElapsedMilliseconds
    Check 'it finishes on time' ($finished -and $took -ge 2000 -and $took -le 4500) "after about ${took} ms"

    $paused = (Call 'countdown_control' '{"name":"Focus","command":"start"}').countdown
    $paused = (Call 'countdown_control' '{"name":"Focus","command":"pause"}').countdown
    Check 'pause keeps the remaining time' ($paused.phase -eq 'paused' -and $paused.remaining_ms -gt 1490000) "remaining_ms=$($paused.remaining_ms)"

    $long = (Call 'countdown_add' '{"name":"Long","minutes":10,"start":true}').countdown
    $stopped = Stop-Recorder
    Check 'exit ends the recorder' $stopped
    Check 'the state file was written' (Test-Path (Join-Path $env:ENDROLL_HOME 'countdowns.json'))
    Start-Sleep -Seconds 2
    Start-Recorder
    $after = Countdown 'Long'
    $drift = [math]::Abs($after.ends_at_ts - $long.ends_at_ts)
    Check 'after a restart the countdown still runs with the same end time' ($after.phase -eq 'running' -and $drift -le 1500) "phase=$($after.phase) drift_ms=$drift"
    Check 'a paused one is still paused and the finished one still finished' ((Countdown 'Focus').phase -eq 'paused' -and (Countdown 'Check').phase -eq 'finished')

    $removed = Call 'countdown_remove' '{"name":"Long"}'
    Check 'a countdown can be removed' ($null -eq $removed.error -and $null -eq (Countdown 'Long')) "$($removed.error)"

    Check 'exit ends the recorder again' (Stop-Recorder)
    $log = Get-Content (Join-Path $env:ENDROLL_HOME 'recorder.log') -ErrorAction SilentlyContinue
    Check 'the log has no error lines' (-not (($log -join "`n") -match '(?i)error|panic|could not')) ($log -join ' | ')
}
finally {
    foreach ($p in (Get-Ours $recorderExe)) {
        Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
    Remove-Item -Recurse -Force $env:ENDROLL_HOME -ErrorAction SilentlyContinue
}
if ($script:failed -gt 0) { Write-Output "$($script:failed) check(s) failed"; exit 1 }
Write-Output 'all checks passed'
