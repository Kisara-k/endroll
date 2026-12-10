# Activity tracking check (AC13): starts the release recorder with a private home, shows two
# small windows in turn with a little harmless input (F15), then reads the time record through
# chronicle-cli. Takes the keyboard focus for about 15 seconds; leave the machine alone meanwhile.
#   powershell -ExecutionPolicy Bypass -File scripts/tracking-check.ps1
$ErrorActionPreference = 'Stop'
# Text piped to chronicle-cli must not start with a byte order mark.
$OutputEncoding = New-Object System.Text.ASCIIEncoding
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\chronicle.exe'
$cli = Join-Path $root 'target\release\chronicle-cli.exe'
if (-not (Test-Path $recorderExe) -or -not (Test-Path $cli)) { throw 'Run pnpm build:all first.' }

Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace ChCheck -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
'@

function Send-F15 {
    [ChCheck.Native]::keybd_event(0x7E, 0, 0, [UIntPtr]::Zero)
    [ChCheck.Native]::keybd_event(0x7E, 0, 2, [UIntPtr]::Zero)
}
function Show-InFront($form, [int]$seconds) {
    Send-F15
    $form.Activate()
    [void][ChCheck.Native]::SetForegroundWindow($form.Handle)
    for ($i = 0; $i -lt $seconds * 2; $i++) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 500
        Send-F15
    }
}
function New-CheckWindow([string]$title, [int]$left) {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = $title
    $form.Width = 360; $form.Height = 160
    $form.StartPosition = 'Manual'; $form.Left = $left; $form.Top = 120
    $form.Show()
    $form
}

$env:CHRONICLE_HOME = Join-Path $env:TEMP "ch-track-$PID"
$env:CHRONICLE_AGENT = $null
New-Item -ItemType Directory -Force $env:CHRONICLE_HOME | Out-Null
Set-Content -Encoding ascii (Join-Path $env:CHRONICLE_HOME 'settings.json') '{"periodic_interval_s": 0, "agent_window_titles": true}'

$failures = @()
$a = $null; $b = $null
Start-Process $recorderExe -ArgumentList '--background'
try {
    Start-Sleep -Seconds 3
    $a = New-CheckWindow 'Chronicle check A' 120
    $b = New-CheckWindow 'Chronicle check B' 520
    Show-InFront $a 4
    Show-InFront $b 4
    Show-InFront $a 4

    $status = (& $cli call status) -join "`n"
    $timeline = ('{"min_ms": 0}' | & $cli call activity_timeline -) -join "`n"
    Write-Output $timeline
    if ($status -notmatch '"tracking":\s*true') { $failures += 'status does not report tracking' }
    if ($timeline -notmatch 'Chronicle check A') { $failures += 'no period for window A' }
    if ($timeline -notmatch 'Chronicle check B') { $failures += 'no period for window B' }

    # With titles switched off, the same question must not return them.
    Set-Content -Encoding ascii (Join-Path $env:CHRONICLE_HOME 'settings.json') '{"periodic_interval_s": 0, "agent_window_titles": false}'
    $redacted = ('{"min_ms": 0}' | & $cli call activity_timeline -) -join "`n"
    if ($redacted -match 'Chronicle check') { $failures += 'titles returned although switched off' }
    if ($redacted -notmatch 'powershell') { $failures += 'no application in the result without titles' }
}
finally {
    if ($a) { $a.Close() }
    if ($b) { $b.Close() }
    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    Start-Sleep -Seconds 1
    Remove-Item -Recurse -Force $env:CHRONICLE_HOME -ErrorAction SilentlyContinue
}
if ($failures.Count) { Write-Output ('FAILED: ' + ($failures -join '; ')); exit 1 }
Write-Output 'tracking check passed'
exit 0
