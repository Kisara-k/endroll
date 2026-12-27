# Blocked application check (AC41): test programs that close, refuse, ask, hide and come back,
# against the release recorder with a home of its own. The list names only these programs, their
# windows are off the desktop or on a second monitor, and nothing takes the keyboard.
#   pnpm build:all
#   cargo build --release -p end-recorder --example block_target
#   powershell -ExecutionPolicy Bypass -File scripts/block-check.ps1
. (Join-Path $PSScriptRoot 'check-common.ps1')
$targetExe = Join-Path $root 'target\release\examples\block_target.exe'
if (-not (Test-Path $targetExe)) { throw 'Build the example block_target first.' }
$env:BLOCK_TARGET_FRONT = '1'
$script:targets = @()

# Start a copy under a name of its own, so that each is an application for itself.
function Start-Target([string]$name, [string]$mode, [int]$place = 0) {
    $exe = Join-Path $env:ENDROLL_HOME "$name.exe"
    if (-not (Test-Path $exe)) { Copy-Item $targetExe $exe }
    $out = Join-Path $env:ENDROLL_HOME "$name-$([guid]::NewGuid().ToString('N')).txt"
    $process = Start-Process $exe -ArgumentList $mode, $place -RedirectStandardOutput $out -WindowStyle Hidden -PassThru
    $target = [pscustomobject]@{ Name = $name; Process = $process; Out = $out }
    $script:targets += $target
    Wait-Until { (Said $target) -match 'ready' } 5 | Out-Null
    $target
}
function Said($target) {
    try {
        $stream = [System.IO.File]::Open($target.Out, 'Open', 'Read', 'ReadWrite')
        $reader = New-Object System.IO.StreamReader $stream
        $reader.ReadToEnd(); $reader.Dispose()
    } catch { '' }
}
function Count([string]$text, [string]$word) { [regex]::Matches($text, "(?m)^$word").Count }
function Events {
    $r = Call 'focus_sessions' '{"limit":1}'
    @($r.sessions[0].events | ForEach-Object { "$($_.kind):$($_.subject)" })
}

try {
    Start-Recorder
    $names = 'closes', 'refuses', 'asks', 'hides', 'restores', 'open'
    $items = ($names | ForEach-Object { "{`"kind`":`"app`",`"pattern`":`"etest-$_.exe`"}" }) -join ','
    $list = Call 'block_list_create' "{`"name`":`"Check`",`"mode`":`"block`",`"items`":[$items]}"
    Check 'a list is made' ($null -eq $list.error) $list.error

    $open = Start-Target 'etest-open' 'closes' 0
    $free = Start-Target 'etest-free' 'closes' 1
    Start-Sleep -Milliseconds 500
    Check 'nothing is asked to close without a session' ((Count (Said $open) 'close-requested') -eq 0)
    $s = Call 'focus_start' '{"intention":"Check","list":"Check"}'
    Check 'a session with the list starts' ($s.current.status -eq 'running') $s.error
    Start-Sleep -Milliseconds 700
    Check 'what was open is not closed without a yes' ((Count (Said $open) 'close-requested') -eq 0)
    Press-Main | Out-Null
    Check 'after the yes it closes' ($open.Process.WaitForExit(3000) -and (Count (Said $open) 'close-requested') -eq 1)

    $closes = Start-Target 'etest-closes' 'closes' 2
    Check 'one opened during the session closes' ($closes.Process.WaitForExit(3000)) ((Said $closes) -replace '\s+', ' ')
    if ((Said $closes) -match '(?s)front (\d+).*asked (\d+)') {
        $took = [long]$Matches[2] - [long]$Matches[1]
        Check 'the request leaves within 300 ms' ($took -lt 300) "$took ms"
    } else { Check 'the request leaves within 300 ms' $false 'no times' }

    $hides = Start-Target 'etest-hides' 'hides' 3
    $asks = Start-Target 'etest-asks' 'asks' 4
    $refuses = Start-Target 'etest-refuses' 'refuses' 5
    Start-Sleep -Seconds 7
    $said = Said $refuses
    Check 'one that refuses is asked once, then minimized' ((Count $said 'close-requested') -eq 1 -and (Count $said 'minimized') -eq 1) ($said -replace '\s+', ' ')
    $said = Said $asks
    Check 'one with a question of its own is left alone' ((Count $said 'close-requested') -eq 1 -and (Count $said 'minimized') -eq 0 -and -not $asks.Process.HasExited) ($said -replace '\s+', ' ')
    $said = Said $hides
    Check 'one that hides counts as closed' ((Count $said 'hidden') -eq 1 -and (Count $said 'minimized') -eq 0) ($said -replace '\s+', ' ')

    $restores = Start-Target 'etest-restores' 'restores' 6
    Start-Sleep -Seconds 10
    $said = Said $restores
    Check 'one that keeps returning is minimized three times at most' ((Count $said 'close-requested') -eq 1 -and (Count $said 'minimized') -eq 3) ($said -replace '\s+', ' ')

    Check 'one that is not listed is left alone' ((Count (Said $free) 'close-requested') -eq 0)
    $events = Events
    Check 'blocks are in the record' (@($names | Where-Object { $events -notcontains "blocked:etest-$_.exe" }).Count -eq 0) ($events -join ', ')

    Call 'focus_control' '{"do":"allow","app":"etest-closes.exe","minutes":1}' | Out-Null
    $allowed = Start-Target 'etest-closes' 'closes' 2
    Start-Sleep -Seconds 1
    Check 'an allowed one stays' (-not $allowed.Process.HasExited)
    Start-Target 'etest-closes' 'closes' 2 | Out-Null

    Call 'focus_control' '{"do":"pause"}' | Out-Null
    $paused = Start-Target 'etest-open' 'closes' 0
    Start-Sleep -Seconds 1
    Check 'a pause lifts the block' (-not $paused.Process.HasExited)
    Call 'focus_control' '{"do":"resume"}' | Out-Null
    Start-Sleep -Milliseconds 700
    Check 'what was opened in the pause is asked about, not closed' (-not $paused.Process.HasExited)

    $script:recorder.Kill(); $script:recorder.WaitForExit()
    $after = Start-Target 'etest-hides' 'closes' 3
    Start-Sleep -Seconds 1
    Check 'without the recorder nothing is kept away' (-not $after.Process.HasExited)
    $log = (Get-Content (Join-Path $env:ENDROLL_HOME 'recorder.log') -ErrorAction SilentlyContinue) -join ' | '
    Check 'the log has no error lines' (-not ($log -match '(?i)error|panic|could not|not written')) $log
}
finally {
    foreach ($t in $script:targets) { if (-not $t.Process.HasExited) { $t.Process.Kill(); $t.Process.WaitForExit(3000) | Out-Null } }
    Remove-CheckHome
}
Complete-Check
