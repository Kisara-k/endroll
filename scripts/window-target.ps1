# Test windows for scripts/window-check.mjs, on a monitor that is not the primary one and without taking
# the keyboard. Prints "ready" and then the place of the still window whenever it changes, or "none" when there is no such monitor. Ends when its input is closed.
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public class Quiet : Form {
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    protected override bool ShowWithoutActivation { get { return true; } }
}
'@
[Quiet]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
$screen = [System.Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1
if (-not $screen) { Write-Output 'none'; exit }
function New-Window([string]$title, [int]$x, [int]$y, [string]$color) {
    $w = New-Object Quiet
    $w.Text = $title; $w.StartPosition = 'Manual'; $w.BackColor = $color
    $w.SetBounds($screen.WorkingArea.Left + $x, $screen.WorkingArea.Top + $y, 700, 450)
    $w
}
$moving = New-Window 'Endroll check moving' 60 60 'LightBlue'
$label = New-Object System.Windows.Forms.Label
$label.Dock = 'Fill'; $label.Font = New-Object System.Drawing.Font 'Segoe UI', 60; $moving.Controls.Add($label)
$still = New-Window 'Endroll check still' 60 700 'LightGreen'
$small = New-Window 'Endroll check stubborn' 60 1300 'Khaki'
$small.FormBorderStyle = 'FixedSingle'; $small.MaximumSize = New-Object System.Drawing.Size 800, 500
# Covers the moving window completely, whatever its size.
$cover = New-Window 'Endroll check cover' 0 0 'Tomato'
$cover.TopMost = $true; $cover.ShowInTaskbar = $false
$script:n = 0
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 500
$timer.add_Tick({ $script:n++; $label.Text = "$($script:n * 7919)"; $cover.Bounds = [System.Drawing.Rectangle]::Inflate($moving.Bounds, 30, 30) })
$timer.Start()
$small.Show(); $still.Show(); $moving.Show(); $cover.Show()
$parent = [System.Diagnostics.Process]::GetProcessById([int]$args[0])
$end = New-Object System.Windows.Forms.Timer
$end.Interval = 1000
$end.add_Tick({ if ($parent.HasExited) { [System.Windows.Forms.Application]::Exit() } })
$end.Start()
$script:place = ''
$timer.add_Tick({
    $b = $still.Bounds; $now = "still $($b.X) $($b.Y) $($b.Width) $($b.Height)"
    if ($now -ne $script:place) { $script:place = $now; [Console]::Out.WriteLine($now); [Console]::Out.Flush() }
})
[Console]::Out.WriteLine('ready'); [Console]::Out.Flush()
[System.Windows.Forms.Application]::Run()
