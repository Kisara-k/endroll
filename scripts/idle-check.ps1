# Idle cost check (AC8): CPU time used over an interval, memory, and loaded graphics modules
# of the release recorder. Uses a private home with periodic capture turned off. Input during
# the interval causes captures, so leave the machine alone or read the capture count.
#   powershell -ExecutionPolicy Bypass -File scripts/idle-check.ps1 [-Seconds 60] [-Paused]
param([int]$Seconds = 60, [switch]$Paused)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$recorderExe = Join-Path $root 'target\release\activity-archive.exe'
if (-not (Test-Path $recorderExe)) { throw 'Run pnpm build:all first.' }

$env:ACTIVITY_ARCHIVE_HOME = Join-Path $env:TEMP "aa-idle-$PID"
New-Item -ItemType Directory -Force $env:ACTIVITY_ARCHIVE_HOME | Out-Null
Set-Content -Encoding ascii (Join-Path $env:ACTIVITY_ARCHIVE_HOME 'settings.json') '{"periodic_interval_s": 0}'

$proc = Start-Process $recorderExe -ArgumentList '--background' -PassThru
try {
    Start-Sleep -Seconds 5
    # -Paused measures the cost of the input hooks alone while the machine is in use.
    if ($Paused) { Start-Process $recorderExe -ArgumentList '--pause' -Wait }
    $proc.Refresh()
    $cpu0 = $proc.TotalProcessorTime.TotalMilliseconds
    $images0 = @(Get-ChildItem -Recurse -File (Join-Path $env:ACTIVITY_ARCHIVE_HOME 'archive\images') -ErrorAction SilentlyContinue).Count
    Start-Sleep -Seconds $Seconds
    $proc.Refresh()
    $cpu = $proc.TotalProcessorTime.TotalMilliseconds - $cpu0
    $images = @(Get-ChildItem -Recurse -File (Join-Path $env:ACTIVITY_ARCHIVE_HOME 'archive\images') -ErrorAction SilentlyContinue).Count - $images0
    $gpuModules = @($proc.Modules | Where-Object { $_.ModuleName -match '^(d3d|dxgi|dcomp|nv|ig(d|c|xelp)|vulkan|opengl)' } | ForEach-Object { $_.ModuleName })
    Write-Output ("interval:            {0} s" -f $Seconds)
    Write-Output ("captures stored:     {0} (input during the interval)" -f $images)
    Write-Output ("CPU time used:       {0:N0} ms ({1:N3} % of one core)" -f $cpu, ($cpu / ($Seconds * 10)))
    Write-Output ("working set:         {0:N1} MB" -f ($proc.WorkingSet64 / 1MB))
    Write-Output ("private memory:      {0:N1} MB" -f ($proc.PrivateMemorySize64 / 1MB))
    Write-Output ("threads:             {0}" -f $proc.Threads.Count)
    Write-Output ("graphics modules:    {0}" -f $(if ($gpuModules.Count) { $gpuModules -join ', ' } else { 'none' }))
}
finally {
    Start-Process $recorderExe -ArgumentList '--exit' -Wait
    Start-Sleep -Seconds 1
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
