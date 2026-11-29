Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class K {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, int dwExtraInfo);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$p = Get-Process mengaying-native -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Host 'NO-PROCESS'; exit 1 }
$hwnd = $p.MainWindowHandle
for ($i = 0; $i -lt 5; $i++) {
    [K]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 200
    if ([K]::GetForegroundWindow() -eq $hwnd) { break }
}
Write-Host "FOCUS: $(if ([K]::GetForegroundWindow() -eq $hwnd) { 'OK' } else { 'FAIL' })"

$r = New-Object K+RECT
[K]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top

function Capture($path) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($w, $h)))
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

Capture (Join-Path $env:TEMP 'f12-before.png')
[K]::keybd_event(0x7B, 0, 0, 0)  # F12 down
Start-Sleep -Milliseconds 60
[K]::keybd_event(0x7B, 0, 2, 0)  # F12 up
Start-Sleep -Milliseconds 900
Capture (Join-Path $env:TEMP 'f12-after.png')
Write-Host 'DONE'
