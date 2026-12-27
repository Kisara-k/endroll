# Lifecycle check (AC1, the lifecycle part of AC31): single recorder, viewer opens and closes
# without leaving a WebView, exit ends the recorder; a background start of the viewer registers,
# shows no window and ends when idle. Uses the release build and a private home directory.
# Close any running Endroll viewer first: only one can run per Windows user.
#   pnpm build:all
#   powershell -ExecutionPolicy Bypass -File scripts/lifecycle-check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\endroll.exe'
$viewerExe = Join-Path $root 'target\release\endroll-viewer.exe'
if (-not (Test-Path $recorderExe) -or -not (Test-Path $viewerExe)) { throw 'Run pnpm build:all first.' }
# A viewer from anywhere would receive our starts.
if (Get-Process endroll-viewer -ErrorAction SilentlyContinue) { throw 'Close the running Endroll viewer first.' }

$env:ENDROLL_HOME = Join-Path $env:TEMP "ch-lifecycle-$PID"
New-Item -ItemType Directory -Force $env:ENDROLL_HOME | Out-Null
# The viewer then registers as endroll.dev in <home>\shared, never in the real shared folder.
Remove-Item Env:AGENTIC_SHARED_DIR -ErrorAction SilentlyContinue
# Ten minutes without a window or a call, shortened for this run.
$idleMs = 20000
# The window stays outside the desktop.
$env:ENDROLL_OFFSCREEN = '1'
$env:ENDROLL_IDLE_EXIT_MS = "$idleMs"
$registrationFile = Join-Path $env:ENDROLL_HOME 'shared\apps\endroll.dev.json'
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
# The process also owns invisible helper windows that Windows reports as visible (single
# instance, event loop), so the application window is found by its title.
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class EndrollWindows {
    delegate bool Callback(IntPtr handle, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr handle);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr handle, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr handle, uint message, IntPtr w, IntPtr l);
    public static IntPtr[] Of(uint wanted) {
        var found = new List<IntPtr>();
        EnumWindows((handle, data) => {
            uint pid;
            GetWindowThreadProcessId(handle, out pid);
            var title = new StringBuilder(256);
            GetWindowText(handle, title, title.Capacity);
            if (pid == wanted && IsWindowVisible(handle) && title.ToString() == "Endroll") found.Add(handle);
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
    public static void Close(IntPtr handle) { PostMessage(handle, 0x0010, IntPtr.Zero, IntPtr.Zero); }
}
'@
function Get-AppWindows {
    # In parentheses, or two processes (a second start) come as one item.
    foreach ($p in (Get-Ours $viewerExe)) { [EndrollWindows]::Of([uint32]$p.ProcessId) }
}
function Test-Window { @(Get-AppWindows).Count -gt 0 }
function Get-Registration {
    try { Get-Content -Raw $registrationFile -ErrorAction Stop | ConvertFrom-Json } catch { $null }
}
# One MCP tool call; the HTTP status, or 0, when it is refused.
function Invoke-Function($registration, [string]$token, [string]$tool, $arguments) {
    $body = @{ jsonrpc = '2.0'; id = 1; method = 'tools/call'; params = @{ name = $tool; arguments = $arguments } } | ConvertTo-Json -Depth 5
    try {
        $response = Invoke-WebRequest -UseBasicParsing -Method Post -Uri "http://127.0.0.1:$($registration.port)/mcp" `
            -Headers @{ Authorization = "Bearer $token"; Accept = 'application/json, text/event-stream' } `
            -ContentType 'application/json' -Body $body -TimeoutSec 10
        @{ status = [int]$response.StatusCode; result = ($response.Content | ConvertFrom-Json).result }
    }
    catch {
        $code = 0
        if ($_.Exception.Response) { $code = [int]$_.Exception.Response.StatusCode }
        @{ status = $code; result = $null }
    }
}
function Close-Viewer {
    foreach ($h in Get-AppWindows) { [EndrollWindows]::Close($h) }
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
    $ended = Wait-Until { (Get-Ours $viewerExe).Count -eq 0 } 10
    Check 'started normally and closed with nothing working, the viewer ends' $ended
    $registration = Get-Registration
    Check 'its registration is cleared on exit' ($null -ne $registration -and $null -eq $registration.token -and $null -eq $registration.pid)

    Start-Process $viewerExe -ArgumentList '--background'
    $registered = Wait-Until { $r = Get-Registration; $null -ne $r -and $null -ne $r.token }
    Check 'background start registers as endroll.dev' $registered
    $registration = Get-Registration
    Start-Sleep -Seconds 2
    $viewers = Get-Ours $viewerExe
    Check 'background start: one viewer, the registered process' ($viewers.Count -eq 1 -and $viewers[0].ProcessId -eq $registration.pid)
    Check 'background start: no window' (-not (Test-Window))
    Check 'background start: no WebView2 process' ((Get-WebViews $viewers).Count -eq 0)

    $refused = Invoke-Function $registration 'wrong' 'describe' @{}
    Check 'a call without the token is refused' ($refused.status -eq 401) "status=$($refused.status)"
    $described = Invoke-Function $registration $registration.token 'describe' @{}
    $app = if ($described.result) { ($described.result.content[0].text | ConvertFrom-Json).app }
    Check 'describe answers with the token' ($app -like 'Endroll: *') "status=$($described.status)"

    Start-Process $viewerExe -ArgumentList '--background'
    Start-Sleep -Seconds 3
    Check 'second background start: no window, still one viewer' (-not (Test-Window) -and (Get-Ours $viewerExe).Count -eq 1)

    Invoke-Function $registration $registration.token 'open' @{ what = 'history' } | Out-Null
    $opened = Wait-Until { (Test-Window) -and (Get-WebViews (Get-Ours $viewerExe)).Count -ge 1 }
    Check 'open creates the window' $opened
    Start-Sleep -Seconds 2
    $viewers = Get-Ours $viewerExe
    Close-Viewer
    $closed = Wait-Until { -not (Test-Window) -and (Get-WebViews $viewers).Count -eq 0 } 10
    Check 'closing it leaves no WebView2 process' $closed
    Check 'the viewer started in the background stays' ((Get-Ours $viewerExe).Count -eq 1)

    Start-Process $viewerExe
    $shown = Wait-Until { (Test-Window) -and (Get-WebViews (Get-Ours $viewerExe)).Count -ge 1 }
    Check 'a second normal start shows the window again' ($shown -and (Get-Ours $viewerExe).Count -eq 1)
    Start-Sleep -Seconds 2
    $viewers = Get-Ours $viewerExe
    Close-Viewer
    Wait-Until { -not (Test-Window) } 10 | Out-Null
    $closedAt = Get-Date
    Start-Sleep -Seconds 5
    Check 'idle: still running before the limit' ((Get-Ours $viewerExe).Count -eq 1)
    $exited = Wait-Until { (Get-Ours $viewerExe).Count -eq 0 } ([int]($idleMs / 1000) + 20)
    Check 'idle: ends by itself after the limit' $exited "after $([math]::Round(((Get-Date) - $closedAt).TotalSeconds))s (limit $($idleMs / 1000)s)"
    Check 'idle exit leaves no WebView2 process' ((Get-WebViews $viewers).Count -eq 0)
    $registration = Get-Registration
    Check 'idle exit clears the registration' ($null -ne $registration -and $null -eq $registration.token)

    $rec = Get-Process -Id $recorderPid
    # Seven threads are the recorder's own; the rest are Windows thread-pool workers.
    Check 'recorder thread count stays small' ($rec.Threads.Count -le 20) "threads=$($rec.Threads.Count) workingSetMB=$([math]::Round($rec.WorkingSet64 / 1MB, 1))"

    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    $gone = Wait-Until { (Get-Ours $recorderExe).Count -eq 0 } 10
    Check 'exit ends the recorder' $gone
    $log = Get-Content (Join-Path $env:ENDROLL_HOME 'recorder.log') -ErrorAction SilentlyContinue
    Check 'log shows an orderly stop' (($log -join "`n") -match 'recorder stopped') ($log -join ' | ')
}
finally {
    foreach ($p in (Get-Ours $viewerExe) + (Get-Ours $recorderExe)) {
        Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Seconds 1
    Remove-Item -Recurse -Force $env:ENDROLL_HOME -ErrorAction SilentlyContinue
}
if ($script:failed -gt 0) { Write-Output "$($script:failed) check(s) failed"; exit 1 }
Write-Output 'all checks passed'
