# Developer helper: CPU and memory of the app and of the hidden player pages it owns, over some seconds.
param([int]$Seconds = 20, [string]$Label = '')
$all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name
$app = ($all | Where-Object Name -eq 'afterglow.exe' | Select-Object -First 1).ProcessId
if (-not $app) { 'not running'; exit 1 }
$ids = @($app); do { $n = $ids.Count; $ids += $all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId } while ($ids.Count -gt $n)
function Cpu { $h = @{}; foreach ($i in $ids) { $p = Get-Process -Id $i -ErrorAction SilentlyContinue; if ($p) { $h[$i] = $p.TotalProcessorTime.TotalMilliseconds } }; $h }
$a = Cpu; $t = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep -Seconds $Seconds; $b = Cpu; $ms = $t.Elapsed.TotalMilliseconds; $cores = [Environment]::ProcessorCount
$sum = { param($which) $c = 0.0; $m = 0.0; $n = 0; foreach ($i in $which) { if ($a.ContainsKey($i) -and $b.ContainsKey($i)) { $c += $b[$i] - $a[$i]; $m += (Get-Process -Id $i).PrivateMemorySize64 / 1MB; $n++ } }; [pscustomobject]@{ State = $Label; Part = ''; Processes = $n; CpuMsPerSec = [math]::Round($c / $ms * 1000, 1); CpuPercent = [math]::Round($c / $ms / $cores * 100, 2); PrivateMB = [math]::Round($m) } }
$x = & $sum @($app); $x.Part = 'Afterglow itself'; $y = & $sum @($ids | Where-Object { $_ -ne $app }); $y.Part = 'hidden player (WebView2)'
$x, $y | Format-Table -AutoSize | Out-String
