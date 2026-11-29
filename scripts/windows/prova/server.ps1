# The trial pages on http://localhost:8123/ (from C:\src\prova\pagine), and
# /lento.bin: 20 MB sent slowly, with ranges, to try pausing and resuming a
# download. Started by the SailServer task (vm.sh serve).
$listener = [System.Net.HttpListener]::new()
$listener.Prefixes.Add('http://localhost:8123/')
$listener.Prefixes.Add('http://127.0.0.1:8123/')
$listener.Start()
$chunk = New-Object byte[] 65536
while ($listener.IsListening) {
    $context = $listener.GetContext()
    $path = $context.Request.Url.AbsolutePath
    $response = $context.Response
    try {
        if ($path -eq '/lento.bin') {
            $size = 20MB
            $start = 0
            $response.ContentType = 'application/octet-stream'
            $response.AddHeader('Content-Disposition', 'attachment; filename="lento.bin"')
            $response.AddHeader('Accept-Ranges', 'bytes')
            $response.AddHeader('ETag', '"lento-1"')
            if ($context.Request.Headers['Range'] -match 'bytes=(\d+)-') {
                $start = [int64]$Matches[1]
                $response.StatusCode = 206
                $response.AddHeader('Content-Range', "bytes $start-$($size - 1)/$size")
            }
            $response.ContentLength64 = $size - $start
            $left = $size - $start
            while ($left -gt 0) {
                $n = [Math]::Min($left, 65536)
                $response.OutputStream.Write($chunk, 0, $n)
                $left -= $n
                Start-Sleep -Milliseconds 100
            }
        } else {
            $name = $path.TrimStart('/')
            if ($name -eq '') { $name = 'a.html' }
            $file = Join-Path 'C:\src\prova\pagine' $name
            if (Test-Path $file -PathType Leaf) {
                $bytes = [IO.File]::ReadAllBytes($file)
                $response.ContentType = if ($name -like '*.html') { 'text/html; charset=utf-8' } elseif ($name -like '*.mp4') { 'video/mp4' } else { 'application/octet-stream' }
                $response.ContentLength64 = $bytes.Length
                $response.OutputStream.Write($bytes, 0, $bytes.Length)
            } else {
                $response.StatusCode = 404
            }
        }
    } catch {
    } finally {
        try { $response.Close() } catch {}
    }
}
