# Developer helper: CPU per second and memory of the app with every process it owns, second by second, so spikes show too.
param([int]$Seconds = 20, [string]$Label = '')
$all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CommandLine
$app = ($all | Where-Object Name -eq 'afterglow.exe' | Select-Object -First 1).ProcessId
if (-not $app) { 'not running'; exit 1 }
$ids = @($app); do { $n = $ids.Count; $ids += $all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId } while ($ids.Count -gt $n)
$kind = @{}; foreach ($p in $all) { if ($p.ProcessId -in $ids) { $kind[[int]$p.ProcessId] = if ($p.ProcessId -eq $app) { 'afterglow' } elseif ($p.CommandLine -match '--type=([\w-]+)(?:.*--utility-sub-type=(\S+))?') { $Matches[1] + ' ' + ($Matches[2] -replace '.*\.', '') } else { 'browser' } } }
$cores = [Environment]::ProcessorCount; $tot = @{}; $prev = @{}; $line = @(); $t = [Diagnostics.Stopwatch]::StartNew(); $last = 0.0
foreach ($i in $ids) { $p = Get-Process -Id $i -ErrorAction SilentlyContinue; if ($p) { $prev[$i] = $p.TotalProcessorTime.TotalMilliseconds; $tot[$i] = 0.0 } }
for ($s = 1; $s -le $Seconds; $s++) {
  Start-Sleep -Milliseconds ([math]::Max(1, 1000 * $s - $t.Elapsed.TotalMilliseconds)); $now = $t.Elapsed.TotalMilliseconds; $sum = 0.0
  foreach ($i in @($prev.Keys)) { $p = Get-Process -Id $i -ErrorAction SilentlyContinue; if ($p) { $c = $p.TotalProcessorTime.TotalMilliseconds; $d = $c - $prev[$i]; $prev[$i] = $c; $tot[$i] += $d; $sum += $d } }
  $line += [math]::Round($sum / ($now - $last) / $cores * 100, 1); $last = $now
}
$rows = foreach ($i in $tot.Keys) { $p = Get-Process -Id $i -ErrorAction SilentlyContinue; if ($p) { $w = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$i" -Property WorkingSetPrivate -ErrorAction SilentlyContinue).WorkingSetPrivate
  [pscustomobject]@{ Part = $kind[[int]$i]; CpuPercent = [math]::Round($tot[$i] / $last / $cores * 100, 2); TaskManagerMB = [math]::Round($w / 1MB, 1); CommitMB = [math]::Round($p.PrivateMemorySize64 / 1MB) } } }
$rows | Sort-Object TaskManagerMB -Descending | Format-Table -AutoSize | Out-String
"$Label  TOTAL: average $([math]::Round(($rows | Measure-Object CpuPercent -Sum).Sum, 2))% CPU, highest second $(($line | Measure-Object -Maximum).Maximum)%, memory $([math]::Round(($rows | Measure-Object TaskManagerMB -Sum).Sum)) MB (commit $(($rows | Measure-Object CommitMB -Sum).Sum) MB)"
"CPU % each second: $($line -join ' ')"
