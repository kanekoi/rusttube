# Developer helper: what one click on a song costs, several times over, with and without handing memory back right before it.
# Starts its own muted test copy (AG_LOW=0: the app itself trims nothing) and closes it again. Refuses to run next to another copy.
param([string]$Exe = '.\target\release\afterglow.exe', [int]$Rounds = 3, [string]$Rows = '211,267', [string]$Env = 'AG_LOW=0')
if (Get-Process afterglow -ErrorAction SilentlyContinue) { 'a copy is running, not touching it'; exit 1 }
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class S {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("kernel32.dll")] public static extern bool K32EmptyWorkingSet(IntPtr h);
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint a, bool i, int id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernelbase.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr s);
  public static string Name(int id) { IntPtr t = OpenThread(0x800, false, id), s; if (t == IntPtr.Zero) return "?"; string n = GetThreadDescription(t, out s) >= 0 ? Marshal.PtrToStringUni(s) : ""; CloseHandle(t); return n == "" ? "(no name)" : n; }
}
"@
[void][S]::SetProcessDpiAwarenessContext([IntPtr](-4))
foreach ($e in $Env -split ' ') { $n, $v = $e -split '=', 2; Set-Item "env:$n" $v }
$app = Start-Process $Exe '--mute --quiet --far' -PassThru -RedirectStandardOutput shots\spike.log
Start-Sleep 10; $h = [S]::FindWindow('Afterglow', [NullString]::Value); $k = [S]::GetDpiForWindow($h) / 96.0
function Post($m, $w, $x, $y) { [void][S]::PostMessage($h, $m, [IntPtr]$w, [IntPtr]((([int]($y * $k)) -shl 16) -bor ([int]($x * $k)))) }
function Click($x, $y) { Post 0x200 0 $x $y; Post 0x201 1 $x $y; Post 0x202 0 $x $y }
function Family { $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId; $ids = @($app.Id); do { $n = $ids.Count; $ids += $all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId } while ($ids.Count -gt $n); Get-Process -Id $ids -ErrorAction SilentlyContinue }
Click 400 33; foreach ($c in 'daft punk one more time'.ToCharArray()) { [void][S]::PostMessage($h, 0x102, [IntPtr][int]$c, [IntPtr]0) }; [void][S]::PostMessage($h, 0x100, [IntPtr]13, [IntPtr]0); Start-Sleep 5
$y = @($Rows -split ',' | ForEach-Object { [double]$_ }); $i = 0; Click 900 $y[0]; Start-Sleep 7
$cores = [Environment]::ProcessorCount; $fam = Family; $work = @{}
function Threads { $o = @{}; foreach ($p in $fam) { $p.Refresh(); foreach ($x in $p.Threads) { try { $o[$x.Id] = @($p.ProcessName, $p.Id, $x.TotalProcessorTime.TotalMilliseconds) } catch {} } }; $o }
foreach ($r in 1..$Rounds) { foreach ($trim in $false, $true) {
  if ($trim) { foreach ($p in $fam) { [void][S]::K32EmptyWorkingSet($p.Handle) }; Start-Sleep 1 }
  $i++; $before = Threads; $t = [Diagnostics.Stopwatch]::StartNew(); $at = @(); $sum = @(); $own = $null
  Click 900 $y[$i % $y.Count]
  while ($t.ElapsedMilliseconds -lt 2000) {
    $ms = 0; foreach ($p in $fam) { $p.Refresh(); if (-not $p.HasExited) { $c = $p.TotalProcessorTime.TotalMilliseconds; $ms += $c; if ($p.Id -eq $app.Id) { $o = $c; if ($null -eq $own) { $own = $c } } } }
    $at += $t.ElapsedMilliseconds; $sum += $ms; Start-Sleep -Milliseconds 40
  }
  $after = Threads; foreach ($x in $after.Keys) { $d = $after[$x][2] - $(if ($before[$x]) { $before[$x][2] } else { 0 }); if ($d -gt 0) { $n = "$($after[$x][0]) $($after[$x][1])  $([S]::Name($x) -replace '\d+$', '')"; if (-not $work[$n]) { $work[$n] = @{ $true = 0.0; $false = 0.0 } }; $work[$n][$trim] += $d / $Rounds } }
  $worst = 0; for ($a = 0; $a -lt $at.Count; $a++) { for ($b = $a + 1; $b -lt $at.Count; $b++) { if ($at[$b] - $at[$a] -ge 1000) { $worst = [math]::Max($worst, ($sum[$b] - $sum[$a]) / ($at[$b] - $at[$a]) / $cores * 100); break } } }
  "round $r $(if ($trim) { 'after a trim ' } else { 'without trim ' }): $([math]::Round($sum[-1] - $sum[0])) ms CPU in 2 s, of these ours $([math]::Round($o - $own)); worst second $([math]::Round($worst, 1)) %"
  Start-Sleep 4
} }
"ms per click by thread: without trim / after a trim"; $work.GetEnumerator() | Sort-Object { -($_.Value[$true] + $_.Value[$false]) } | Select-Object -First 16 | ForEach-Object { '{0,6:0} {1,6:0}  {2}' -f $_.Value[$false], $_.Value[$true], $_.Key }
"position: $((Select-String -Path shots\spike.log -Pattern 'clock ([0-9.-]+)' | Select-Object -Last 3 | ForEach-Object { $_.Matches[0].Groups[1].Value }) -join ' ')"
[void]$app.CloseMainWindow(); if (-not $app.WaitForExit(4000)) { $app.Kill() }
