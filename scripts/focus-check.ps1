# Focus session check (AC39): on the release build with a home of its own, without the viewer. A
# session survives killing the recorder, completes on time, goes on from its prompt, and a planned
# one starts. Takes about three minutes; nothing appears but the tray icon.
#   pnpm build:all
#   powershell -ExecutionPolicy Bypass -File scripts/focus-check.ps1
. (Join-Path $PSScriptRoot 'check-common.ps1')

try {
    $refused = Call 'focus_start' '{"minutes":1}'
    Check 'without the recorder a start is refused' ($refused.error -match 'recorder is not running') $refused.error

    Start-Recorder
    $started = (Call 'focus_start' '{"minutes":1,"intention":"Check","goals":["One","Two"],"reference":{"source":"check","id":"7"}}').current
    Check 'a session starts' ($started.status -eq 'running' -and $started.goals.Count -eq 2) "ends=$($started.ends)"
    Check 'its timer runs' ((Call 'status' | ConvertTo-Json -Depth 8) -match '"description":\s*"Check"')
    $second = Call 'focus_start' '{"minutes":1}'
    Check 'a second one is refused' ($second.error -match 'running already') $second.error
    $ticked = (Call 'focus_goal' "{`"do`":`"done`",`"id`":$($started.goals[0].id)}").current
    Check 'a goal is ticked' ([bool]$ticked.goals[0].done)

    $script:recorder.Kill(); $script:recorder.WaitForExit()
    Check 'with the recorder killed the record still has it' ((Call 'focus').current.id -eq $started.id)
    Start-Sleep -Seconds 2
    Start-Recorder
    $after = (Call 'focus').current
    Check 'after a restart it still runs with the same end' ($after.status -eq 'running' -and $after.ends_ts -eq $started.ends_ts)

    $done = Wait-Until { $null -eq (Call 'focus').current } 75
    $late = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() - $started.ends_ts
    Check 'it completes at its end' ($done -and $late -ge 0 -and $late -lt 3000) "seen $late ms after"
    $list = Call 'focus_sessions' '{"after_no":0}'
    Check 'it is read once by number' ($list.count -eq 1 -and $list.sessions[0].status -eq 'completed' -and $list.sessions[0].reference.id -eq '7' -and $list.sessions[0].ended_ts -eq $started.ends_ts) "last_no=$($list.last_no)"
    Check 'and not again' ((Call 'focus_sessions' "{`"after_no`":$($list.last_no)}").count -eq 0)

    Press-Main | Out-Null
    $next = $null
    Wait-Until { $script:next = (Call 'focus').current; $null -ne $script:next } 5 | Out-Null
    Check 'Continue in the prompt starts the next one' ($script:next.continues_id -eq $started.id -and $script:next.goals.Count -eq 1 -and $script:next.goals[0].text -eq 'Two') "goals=$($script:next.goals.Count)"
    $paused = (Call 'focus_control' '{"do":"pause"}').current
    $more = (Call 'focus_control' '{"do":"add_time","minutes":5}').current
    Check 'it pauses and takes more time' ($paused.status -eq 'paused' -and $more.left_ms - $paused.left_ms -eq 300000) "left=$($more.left)"
    $ended = (Call 'focus_control' '{"do":"end"}')
    Check 'it ends early' ($null -eq $ended.current -and $ended.finished.status -eq 'ended_early')

    $at = (Get-Date).AddSeconds(80); $at = $at.AddSeconds(-$at.Second)
    $plan = Call 'schedule_create' "{`"day`":`"$($at.ToString('yyyy-MM-dd'))`",`"start`":`"$($at.ToString('HH:mm'))`",`"minutes`":25,`"intention`":`"Planned`"}"
    Check 'a session is planned' ($null -eq $plan.error) "for $($at.ToString('HH:mm')) $($plan.error)"
    Wait-Until { (Call 'focus_schedules').schedules[0].today } 90 | Out-Null
    $day = (Call 'focus_schedules').schedules[0].today
    # Nobody at the computer, or its screen is off: then it is missed and can be started late.
    if ($day -eq 'missed' -and [EndrollPrompt]::IdleSeconds() -gt 180) {
        Write-Output 'NOTE nobody is at the computer: the planned session has to be missed, not started'
        $missed = @((Call 'focus').missed)
        Check 'the missed session is offered' ($missed.Count -eq 1 -and $missed[0].name -eq 'Planned')
        Call 'focus_control' "{`"do`":`"start_missed`",`"schedule_id`":$($plan.schedule.id)}" | Out-Null
    }
    $current = (Call 'focus').current
    Check 'the planned session starts' ($current.status -eq 'running' -and [math]::Abs($current.started_ts - ([DateTimeOffset]$at).ToUnixTimeMilliseconds()) -lt 5000) "$day, started=$($current.started)"

    $script:recorder.Refresh()
    Check 'the recorder stays under 30 MB' ($script:recorder.WorkingSet64 -lt 30MB) "$([math]::Round($script:recorder.WorkingSet64 / 1MB, 1)) MB, private $([math]::Round($script:recorder.PrivateMemorySize64 / 1MB, 1)) MB"
    $cpu = $script:recorder.TotalProcessorTime.TotalMilliseconds
    Start-Sleep -Seconds 10
    $script:recorder.Refresh()
    Check 'a running session costs next to nothing' (($script:recorder.TotalProcessorTime.TotalMilliseconds - $cpu) -lt 100) "$($script:recorder.TotalProcessorTime.TotalMilliseconds - $cpu) ms in 10 s"

    Check 'exit ends the recorder' (Stop-Recorder)
    Check 'the session is kept for the next start' ((Call 'focus').current.intention -eq 'Planned')
    $log = (Get-Content (Join-Path $env:ENDROLL_HOME 'recorder.log') -ErrorAction SilentlyContinue) -join ' | '
    Check 'the log has no error lines' (-not ($log -match '(?i)error|panic|could not|not written')) $log
}
finally { Remove-CheckHome }
Complete-Check
