# MENGAYING automated feature test (pure ASCII)
# 启动干净实例（跳过自动保存恢复弹窗，避免遮挡画布）
Get-Process mengaying-native -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 1500
$env:MENGAYING_NORESTORE = '1'
Start-Process 'F:\MEngAYiNg\target\release\mengaying-native.exe'
Start-Sleep -Seconds 7

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class T {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, int e);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, int extra);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$proc = Get-Process mengaying-native -ErrorAction SilentlyContinue | Where-Object { $_.WorkingSet64 -gt 50MB } | Select-Object -First 1
if (-not $proc) { Write-Host 'NO-APP'; exit 1 }
$hwnd = $proc.MainWindowHandle
[T]::SetForegroundWindow($hwnd) | Out-Null
Start-Sleep -Milliseconds 600
$r = New-Object T+RECT
[T]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$W = $r.Right - $r.Left; $H = $r.Bottom - $r.Top
$cx = $r.Left + 50 + [int](($W - 330) / 2)
$cy = $r.Top + 30 + [int](($H - 64) / 2)

function Cap {
    $bmp = New-Object System.Drawing.Bitmap $W, $H
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($W, $H)))
    $g.Dispose()
    return $bmp
}
function DiffCount($b1, $b2) {
    $c = 0
    for ($y = 40; $y -lt $H - 40; $y += 12) {
        for ($x = 60; $x -lt $W - 300; $x += 12) {
            $p1 = $b1.GetPixel($x, $y); $p2 = $b2.GetPixel($x, $y)
            if ([Math]::Abs($p1.R - $p2.R) + [Math]::Abs($p1.G - $p2.G) + [Math]::Abs($p1.B - $p2.B) -gt 40) { $c++ }
        }
    }
    return $c
}
function Alive { return [bool](Get-Process -Id $proc.Id -ErrorAction SilentlyContinue) }
function Key($vk) {
    [T]::keybd_event($vk, 0, 0, 0); Start-Sleep -Milliseconds 60
    [T]::keybd_event($vk, 0, 2, 0); Start-Sleep -Milliseconds 200
}
$results = @()

# dismiss any startup modal first (Esc + backdrop click)
[T]::keybd_event(0x1B, 0, 0, 0); Start-Sleep -Milliseconds 60
[T]::keybd_event(0x1B, 0, 2, 0); Start-Sleep -Milliseconds 400
[T]::SetCursorPos($r.Left + 60, $r.Bottom - 80); Start-Sleep -Milliseconds 150
[T]::mouse_event(0x0002, 0, 0, 0, 0); Start-Sleep -Milliseconds 60
[T]::mouse_event(0x0004, 0, 0, 0, 0); Start-Sleep -Milliseconds 400

# T1 brush
$b = Cap
[T]::SetCursorPos($cx - 150, $cy); Start-Sleep -Milliseconds 200
[T]::mouse_event(0x0002, 0, 0, 0, 0); Start-Sleep -Milliseconds 80
for ($i = 0; $i -le 60; $i++) { [T]::SetCursorPos($cx - 150 + $i * 5, $cy + [int](20 * [Math]::Sin($i / 6.0))); Start-Sleep -Milliseconds 10 }
[T]::mouse_event(0x0004, 0, 0, 0, 0); Start-Sleep -Milliseconds 600
$a = Cap
$results += "T1 brush draw: $(if ((DiffCount $b $a) -gt 5) { 'PASS' } else { 'FAIL' }) alive=$(Alive)"
$b.Dispose(); $a.Dispose()

# T2 undo
$b = Cap
[T]::keybd_event(0x11, 0, 0, 0); Start-Sleep -Milliseconds 60
Key 0x5A
[T]::keybd_event(0x11, 0, 2, 0); Start-Sleep -Milliseconds 500
$a = Cap
$results += "T2 undo: $(if ((DiffCount $b $a) -gt 3) { 'PASS' } else { 'FAIL' }) alive=$(Alive)"
$b.Dispose(); $a.Dispose()

# T3 tool shortcuts
$toolOk = 0
foreach ($vk in @(0x42, 0x45, 0x47, 0x54, 0x49, 0x48, 0x5A, 0x56)) {
    Key $vk
    if (Alive) { $toolOk++ }
}
$results += "T3 tool keys: alive after $toolOk/8"

# T4 wheel zoom
$b = Cap
[T]::SetCursorPos($cx, $cy); Start-Sleep -Milliseconds 200
[T]::mouse_event(0x0800, 0, 0, 120, 0)
Start-Sleep -Milliseconds 300
[T]::mouse_event(0x0800, 0, 0, 120, 0)
Start-Sleep -Milliseconds 500
$a = Cap
$results += "T4 wheel zoom: $(if ((DiffCount $b $a) -gt 2) { 'PASS' } else { 'FAIL' }) alive=$(Alive)"
$b.Dispose(); $a.Dispose()

# T5 F9 panel toggle
$b = Cap
Key 0x78
Start-Sleep -Milliseconds 500
$a = Cap
$results += "T5 F9 panels: $(if ((DiffCount $b $a) -gt 5) { 'PASS' } else { 'FAIL' }) alive=$(Alive)"
$b.Dispose(); $a.Dispose()
Key 0x78

# T6 F12 self-test circle
$b = Cap
Key 0x7B
Start-Sleep -Milliseconds 1200
$a = Cap
$results += "T6 F12 circle: $(if ((DiffCount $b $a) -gt 5) { 'PASS' } else { 'FAIL' }) alive=$(Alive)"
$b.Dispose(); $a.Dispose()

# T7 stress: 15 strokes
$before = [math]::Round((Get-Process -Id $proc.Id).WorkingSet64 / 1MB, 0)
for ($s = 0; $s -lt 15; $s++) {
    $x0 = $cx - 200 + ($s % 5) * 80
    $y0 = $cy - 100 + [int]($s / 5) * 90
    [T]::SetCursorPos($x0, $y0); Start-Sleep -Milliseconds 60
    [T]::mouse_event(0x0002, 0, 0, 0, 0); Start-Sleep -Milliseconds 40
    for ($i = 0; $i -le 25; $i++) { [T]::SetCursorPos($x0 + $i * 4, $y0 + $i * 2); Start-Sleep -Milliseconds 6 }
    [T]::mouse_event(0x0004, 0, 0, 0, 0); Start-Sleep -Milliseconds 60
}
Start-Sleep -Milliseconds 800
$after = [math]::Round((Get-Process -Id $proc.Id -ErrorAction SilentlyContinue).WorkingSet64 / 1MB, 0)
$results += "T7 stress 15 strokes: alive=$(Alive) mem=${before}MB->${after}MB"

Write-Host '================ RESULTS ================'
$results | ForEach-Object { Write-Host $_ }
Write-Host '========================================='
$panic = Get-Content 'F:\temp\native-panic.log' -ErrorAction SilentlyContinue | Select-Object -First 3
if ($panic) { $panic | ForEach-Object { Write-Host "PANIC: $_" } } else { Write-Host 'no panic log' }
