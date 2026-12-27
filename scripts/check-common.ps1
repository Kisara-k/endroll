# Shared by focus-check.ps1 and block-check.ps1: a recorder with a home of its own, whose prompts
# never appear on the screen, and tools to talk to it. Only processes started here are ended.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\endroll.exe'
$cliExe = Join-Path $root 'target\release\endroll-cli.exe'
if (-not (Test-Path $recorderExe) -or -not (Test-Path $cliExe)) { throw 'Run pnpm build:all first.' }

$env:ENDROLL_HOME = Join-Path $env:TEMP "endroll-focus-$PID"
$env:ENDROLL_HIDDEN_PROMPTS = '1'
New-Item -ItemType Directory -Force $env:ENDROLL_HOME | Out-Null
# Nobody may be at the computer while this runs.
[System.IO.File]::WriteAllText((Join-Path $env:ENDROLL_HOME 'settings.json'),
    '{"idle_after_s":3600,"allow_wait_s":0,"track_activity":false}')
$script:failed = 0
$script:recorder = $null

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class EndrollPrompt {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string name, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref INPUT i);
    struct INPUT { public uint Size, Time; }
    public static double IdleSeconds() {
        INPUT i = new INPUT(); i.Size = 8; GetLastInputInfo(ref i);
        return unchecked((uint)Environment.TickCount - i.Time) / 1000.0;
    }
    struct RECT { public int Left, Top, Right, Bottom; }
    // Press the main button of the prompt this process shows: at the right, in the last row of
    // buttons or the one above.
    public static bool PressMain(uint process) {
        IntPtr before = SetThreadDpiAwarenessContext((IntPtr)(-4));
        try {
            IntPtr h = IntPtr.Zero;
            while ((h = FindWindowExW(IntPtr.Zero, h, "EndrollPrompt", null)) != IntPtr.Zero) {
                uint pid; GetWindowThreadProcessId(h, out pid);
                if (pid != process) continue;
                RECT r; GetClientRect(h, out r);
                int dpi = (int)GetDpiForWindow(h);
                int x = r.Right - 30 * dpi / 96;
                foreach (int up in new[] { 30, 70 }) {
                    IntPtr at = (IntPtr)(((r.Bottom - up * dpi / 96) << 16) | (x & 0xffff));
                    PostMessageW(h, 0x201, IntPtr.Zero, at);
                    PostMessageW(h, 0x202, IntPtr.Zero, at);
                }
                return true;
            }
            return false;
        } finally { SetThreadDpiAwarenessContext(before); }
    }
}
'@

function Wait-Until([scriptblock]$condition, [int]$seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Output "PASS $name $detail" } else { Write-Output "FAIL $name $detail"; $script:failed++ }
}
# Run one tool and return its parsed JSON; a refusal comes back as an object with `error`.
function Call([string]$tool, [string]$json = '{}') {
    # Windows PowerShell 5.1 strips the quotes of a JSON argument unless they are escaped, and
    # turns a refusal's words on standard error into a terminating error.
    $ErrorActionPreference = 'Continue'
    $out = & $cliExe --agent check call $tool $json.Replace('"', '\"') 2>$null
    $ErrorActionPreference = 'Stop'
    ($out -join "`n") | ConvertFrom-Json
}
function Start-Recorder {
    $script:recorder = Start-Process $recorderExe -ArgumentList '--background' -PassThru
    Wait-Until { (Call 'focus').recorder_running } | Out-Null
}
function Stop-Recorder {
    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    $script:recorder.WaitForExit(10000)
}
# A press in a prompt's first half second does not count.
function Press-Main {
    Start-Sleep -Milliseconds 800
    [EndrollPrompt]::PressMain($script:recorder.Id)
}
function Remove-CheckHome {
    if ($script:recorder -and -not $script:recorder.HasExited) { $script:recorder.Kill(); $script:recorder.WaitForExit(5000) | Out-Null }
    Remove-Item -Recurse -Force $env:ENDROLL_HOME -ErrorAction SilentlyContinue
}
function Complete-Check {
    if ($script:failed -gt 0) { Write-Output "$($script:failed) check(s) failed"; exit 1 }
    Write-Output 'all checks passed'
}
