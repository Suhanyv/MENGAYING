param([int]$Seconds = 8)
$pipeName = 'UgeeTabletLocalSocket6b0c3a70'
try {
    $pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', $pipeName, [System.IO.Pipes.PipeDirection]::InOut)
    $pipe.Connect(2000)
    Write-Host "✔ 已连接管道 $pipeName"
    $pipe.ReadMode = [System.IO.Pipes.PipeTransmissionMode]::Byte
    $buf = New-Object byte[] 4096
    $deadline = (Get-Date).AddSeconds($Seconds)
    $total = 0
    $out = New-Object System.Text.StringBuilder
    while ((Get-Date) -lt $deadline) {
        if ($pipe.IsConnected -eq $false) { Write-Host '管道断开'; break }
        $n = $pipe.Read($buf, 0, $buf.Length)
        if ($n -gt 0) {
            $total += $n
            $hex = ($buf[0..([Math]::Min($n, 64) - 1)] | ForEach-Object { $_.ToString('X2') }) -join ' '
            [void]$out.AppendLine("收到 $n 字节: $hex")
            if ($total -gt 200000) { break }
        }
    }
    Write-Host "总收到 $total 字节"
    Write-Host $out.ToString()
    $pipe.Dispose()
} catch {
    Write-Host "连接失败: $($_.Exception.Message)"
}
