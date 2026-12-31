# Developer helper: memory of the app with every process it owns, every few seconds, the way Task Manager counts it. Only reads.
param([int]$Seconds = 30, [int]$Every = 3)
$all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name
$app = ($all | Where-Object Name -eq 'afterglow.exe' | Select-Object -First 1).ProcessId
if (-not $app) { 'not running'; exit 1 }
$ids = @($app); do { $n = $ids.Count; $ids += $all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId } while ($ids.Count -gt $n)
$q = ($ids | ForEach-Object { "IDProcess=$_" }) -join ' OR '; $t = [Diagnostics.Stopwatch]::StartNew(); $out = @()
while ($t.Elapsed.TotalSeconds -lt $Seconds) {
  $r = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $q -Property IDProcess, WorkingSetPrivate
  $out += [math]::Round(($r | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB); Start-Sleep -Seconds $Every
}
"MB every ${Every}s: $($out -join ' ')   lowest $(($out | Measure-Object -Minimum).Minimum), average $([math]::Round(($out | Measure-Object -Average).Average)), highest $(($out | Measure-Object -Maximum).Maximum)"
