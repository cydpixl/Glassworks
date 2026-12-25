# Live test: presses the real shortcut, drags a box, and checks the snip lands in a throwaway window.
# Takes over the mouse for a few seconds. Uses its own profile folder.
param([string]$Prof, [switch]$Installed)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
}
'@
function Wait-Ms($ms) { $t = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $t) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 10 } }
function Get-Front { $s = [Text.StringBuilder]::new(64); [void][K]::GetClassName([K]::GetForegroundWindow(), $s, 64); "$s" }
$exe = Join-Path (Split-Path $PSScriptRoot) 'target\release\cut.exe'
$log = Join-Path $Prof 'live.log'
Remove-Item $log -ErrorAction SilentlyContinue
if (-not $Installed) {
    @{ dest = 'Agent'; print_screen = $false } | ConvertTo-Json | Set-Content (Join-Path $Prof 'settings.json')
    $env:CUT_DATA = $Prof; $env:CUT_LOG = $log; $env:CUT_TEST_TARGET = 'Cut test box'
    Start-Process $exe '--background'
}
$f = [Windows.Forms.Form]@{ Text = 'Cut test box'; Width = 700; Height = 460; StartPosition = 'Manual'; Location = '200,200'; TopMost = $true }
$b = [Windows.Forms.RichTextBox]@{ Dock = 'Fill'; Font = [Drawing.Font]::new('Segoe UI', 14); Text = "Password: hunter22x`nHello from the test`n" }
$f.Controls.Add($b); $f.Show(); $f.Activate(); $b.Select($b.TextLength, 0); $b.Focus() | Out-Null
$old = [Windows.Forms.Cursor]::Position
Wait-Ms 1500
try {
    foreach ($k in 0x5B, 0x10, 0x53) { [K]::keybd_event($k, 0, 0, [UIntPtr]::Zero); Wait-Ms 30 }
    foreach ($k in 0x53, 0x10, 0x5B) { [K]::keybd_event($k, 0, 2, [UIntPtr]::Zero); Wait-Ms 30 }
    Wait-Ms 900
    "in front after the shortcut: $(Get-Front)"
    if ((Get-Front) -ne 'Cut.Window') { 'STOPPED: Cut did not come up'; return }
    [void][K]::SetCursorPos(212, 236); Wait-Ms 60
    [K]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Wait-Ms 60
    foreach ($i in 1..10) { [void][K]::SetCursorPos(212 + 40 * $i, 236 + 12 * $i); Wait-Ms 20 }
    [K]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Wait-Ms 2800
    "pasted a picture: $($b.Rtf.Contains('\pict'))"
    $i = [Windows.Forms.Clipboard]::GetImage(); "clipboard: $($i.Width)x$($i.Height)"
    "formats: $([Windows.Forms.Clipboard]::GetDataObject().GetFormats($false) -join ', ')"
    $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $n = Get-Process cut -ErrorAction SilentlyContinue; "memory: $([math]::Round(($n | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)) MB"
} finally {
    [K]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    [Windows.Forms.Cursor]::Position = $old
    $f.Close()
    if (-not $Installed) { Get-Process cut -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Stop-Process }
    if (Test-Path $log) { Get-Content $log }
}
