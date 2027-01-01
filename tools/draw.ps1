# Developer helper: what drawing the window costs while a song (only pretended) plays and when it changes: graphics card and processor of the app's own process.
param([string]$Exe, [string]$Label)
$env:RT_DRY = 1; $log = "shots\draw.log"; $p = Start-Process $Exe '--mute --quiet --far' -PassThru -RedirectStandardOutput $log; $p.PriorityClass = 'BelowNormal'
$t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt 20 -and -not (Select-String -Path $log -Pattern 'player ready' -Quiet)) { Start-Sleep -Milliseconds 300 }; Start-Sleep 2
function Take($n) { $a = $p.TotalProcessorTime.TotalMilliseconds; $s = [Diagnostics.Stopwatch]::StartNew(); $g = Get-Counter "\GPU Engine(pid_$($p.Id)_*)\Utilization Percentage" -SampleInterval 1 -MaxSamples $n -ErrorAction SilentlyContinue | ForEach-Object { ($_.CounterSamples | Measure-Object CookedValue -Sum).Sum }; $p.Refresh(); 'graphics {0:n1} % on average, {1:n1} % at most; processor {2:n2} %; memory {3:n0} MB' -f ($g | Measure-Object -Average).Average, ($g | Measure-Object -Maximum).Maximum, (($p.TotalProcessorTime.TotalMilliseconds - $a) / $s.ElapsedMilliseconds / [Environment]::ProcessorCount * 100), ((Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)").WorkingSetPrivate / 1MB) }
function Poke { powershell -NoProfile -ExecutionPolicy Bypass -File tools\poke.ps1 @args | Out-Null }
"$Label, paused:        $(Take 3)"
Poke 'click 756 697' 'move 400 300'; Start-Sleep 3; "$Label, playing:       $(Take 4)"
Poke 'click 806 697' 'move 400 300'; "$Label, song changes:  $(Take 2)"
Poke 'wheel 700 400 -6'; "$Label, scrolling:     $(Take 1)"
& $Exe --far --quit; Start-Sleep 1; if (-not $p.HasExited) { $p.Kill() }
