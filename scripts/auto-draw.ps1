Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win32 {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, int dwExtraInfo);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$p = Get-Process mengaying-native -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Host 'NO-PROCESS'; exit 1 }
$hwnd = $p.MainWindowHandle
Write-Host "HWND: $hwnd"

for ($i = 0; $i -lt 5; $i++) {
    [Win32]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 200
    $fg = [Win32]::GetForegroundWindow()
    if ($fg -eq $hwnd) { break }
}
$fg = [Win32]::GetForegroundWindow()
if ($fg -eq $hwnd) { Write-Host 'FOCUS: OK' } else { Write-Host 'FOCUS: FAIL' }

$r = New-Object Win32+RECT
[Win32]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$w = $r.Right - $r.Left
$h = $r.Bottom - $r.Top
Write-Host "RECT: $w x $h at ($($r.Left), $($r.Top))"

function Capture($path) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($w, $h)))
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

$cx = $r.Left + 50 + (($w - 50 - 280) / 2)
$cy = $r.Top + 30 + (($h - 30 - 34) / 2)
Write-Host "CENTER: $cx, $cy"

Capture (Join-Path $env:TEMP 'shot-before.png')

[Win32]::SetCursorPos($cx, $cy)
Start-Sleep -Milliseconds 400
[Win32]::mouse_event(0x0002, 0, 0, 0, 0); Start-Sleep -Milliseconds 80
[Win32]::mouse_event(0x0004, 0, 0, 0, 0); Start-Sleep -Milliseconds 400

[Win32]::SetCursorPos($cx, $cy - 150)
Start-Sleep -Milliseconds 300
[Win32]::mouse_event(0x0002, 0, 0, 0, 0)
Start-Sleep -Milliseconds 150
$rr = 150
for ($i = 0; $i -le 120; $i++) {
    $ang = ($i / 120.0) * [math]::PI * 2
    $x = [int]($cx + $rr * [math]::Cos($ang))
    $y = [int]($cy + $rr * [math]::Sin($ang))
    [Win32]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 12
}
[Win32]::mouse_event(0x0004, 0, 0, 0, 0)
Start-Sleep -Milliseconds 800

Capture (Join-Path $env:TEMP 'shot-after.png')
Write-Host 'DONE'
