# Developer helper: what the app takes while songs start, process by process. Runs a silent copy outside the screen with a signed-out profile of its
# own, so it can run next to the owner's copy without stopping their music. AG_* variables change the hidden page.
# -Real: with the owner's own account instead, while their copy is closed (YouTube Music lets nobody in here without one).
# -Shared: the same while their copy is open but silent: both use one engine, so only its helpers and this copy's own page are counted.
# usage: lab.ps1 [-Label x] [-Songs 2] [-Each 12] [-Face 2 (small player) | 1 (window) | 0 (tray only)] [-Every 250]
param([string]$Exe = '..\afterglow\target\release\rusttube.exe', [string]$Label = '', [int]$Songs = 2, [int]$Each = 12, [int]$Settle = 6, [int]$Face = 1, [int]$Every = 250, [switch]$Real, [string]$Class = 'RustTubeLab', [switch]$Shared)
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class L {
  [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int c, IntPtr b, int n, out int need);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] struct CD { public IntPtr d; public int n; public IntPtr p; }
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, ref CD l);
  static IntPtr buf = Marshal.AllocHGlobal(8 << 20);
  public static Dictionary<int, long[]> All() {
    int need; var r = new Dictionary<int, long[]>(); if (NtQuerySystemInformation(5, buf, 8 << 20, out need) != 0) return r;
    for (long at = buf.ToInt64(); ; ) { var p = new IntPtr(at); int next = Marshal.ReadInt32(p);
      r[(int)Marshal.ReadInt64(p, 80)] = new long[] { Marshal.ReadInt64(p, 88), Marshal.ReadInt64(p, 8), Marshal.ReadInt64(p, 40) + Marshal.ReadInt64(p, 48) };
      if (next == 0) return r; at += next; } }
  public static void Song(IntPtr h, string json) { var b = Encoding.UTF8.GetBytes(json); var c = new CD { d = new IntPtr(0x52540001), n = b.Length, p = Marshal.AllocHGlobal(b.Length) }; Marshal.Copy(b, 0, c.p, b.Length); SendMessage(h, 0x4A, IntPtr.Zero, ref c); }
}
"@
$env:RT_LAB = 1
if ($Shared) { $Real = $true; $old = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ProcessId, CommandLine | Where-Object CommandLine -match 'Afterglow'); $engine = ($old | Where-Object CommandLine -notmatch '--type=').ProcessId; $help = @(($old | Where-Object CommandLine -notmatch '--type=renderer').ProcessId); $was = @($old.ProcessId) }
elseif ($Real) { if (Get-Process rusttube -ErrorAction SilentlyContinue | Where-Object Path -like '*\Programs\RustTube\*') { 'the owner''s copy is running'; exit 1 } }
else { $env:LOCALAPPDATA = "$env:TEMP\rusttube-lab"; [void](New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Afterglow") }
if ([L]::FindWindow($Class, [NullString]::Value) -ne [IntPtr]::Zero) { 'a lab copy is running already'; exit 1 }
$log = "shots\lab$Label.log"; $app = Start-Process $Exe "--mute --quiet --far" -PassThru -RedirectStandardOutput $log; $app.PriorityClass = 'BelowNormal'
$t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt 28 -and -not (Select-String -Path $log -Pattern 'player ready' -Quiet)) { Start-Sleep -Milliseconds 300 }
Start-Sleep $Settle; $h = [L]::FindWindow($Class, [NullString]::Value); $cores = [Environment]::ProcessorCount
if ($Face -ne 1) { [void][L]::PostMessage($h, 0x8002, [IntPtr]$Face, [IntPtr]::Zero); Start-Sleep 1 }
$kind = @{ $app.Id = 'ours' }
function Family { $all = [L]::All(); $ids = [Collections.Generic.HashSet[int]]::new(); [void]$ids.Add($app.Id); if ($Shared) { foreach ($i in $help) { [void]$ids.Add([int]$i) }; foreach ($k in @($all.Keys)) { if ($all[$k][0] -eq $engine -and $was -notcontains $k) { [void]$ids.Add($k) } } } else { do { $n = $ids.Count; foreach ($k in $all.Keys) { if ($ids.Contains([int]$all[$k][0])) { [void]$ids.Add($k) } } } while ($ids.Count -gt $n) }; $m = 0; $c = 0; $each = @{}; foreach ($i in $ids) { if ($all[$i]) { $m += $all[$i][1]; $c += $all[$i][2]; $each[$i] = $all[$i][1] / 1MB } }; [pscustomobject]@{ MB = $m / 1MB; Ms = $c / 1e4; Each = $each } }
function Name($f) { $new = $f.Each.Keys | Where-Object { -not $kind[$_] }; if ($new) { Get-CimInstance Win32_Process -Filter (($new | ForEach-Object { "ProcessId=$_" }) -join ' OR ') -Property ProcessId, CommandLine | ForEach-Object { $kind[[int]$_.ProcessId] = if ($_.CommandLine -match '--type=([\w-]+)(?:.*--utility-sub-type=\S*?([A-Za-z]+)Service)?') { if ($Matches[2]) { $Matches[2] } else { $Matches[1] } } else { 'browser' } } } }
function Parts($f) { Name $f; ($f.Each.Keys | Sort-Object { -$f.Each[$_] } | ForEach-Object { "$($kind[$_]) $([math]::Round($f.Each[$_], 1))" }) -join ', ' }
function Gpu { try { [math]::Round(((Get-Counter "\GPU Engine(pid_$($app.Id)_*)\Utilization Percentage" -ErrorAction Stop).CounterSamples | Measure-Object CookedValue -Sum).Sum, 1) } catch { '?' } }
$idle = Family; "##### $Label   ready: $((Select-String -Path $log -Pattern 'after \d+ ms' -AllMatches | ForEach-Object { $_.Matches.Value }) -join ', ')"; "at rest $([math]::Round($idle.MB, 1)) MB: $(Parts $idle)"
$ids = 'vabnZ9-ex7o', '5NV6Rdv1a3I', 'hTWKbfoikeg', 'NF-kLy44Hls'
for ($s = 0; $s -lt $Songs; $s++) {
  $t = [Diagnostics.Stopwatch]::StartNew(); $seen = @()
  [L]::Song($h, "{`"video`":`"$($ids[$s % 4])`",`"title`":`"test`",`"by`":`"test`"}")
  while ($t.Elapsed.TotalSeconds -lt $Each) { $seen += Family; Start-Sleep -Milliseconds ([math]::Max(1, $Every * $seen.Count - $t.ElapsedMilliseconds)) }
  $top = $seen | Sort-Object MB -Descending | Select-Object -First 1; $k = [int](1000 / $Every)
  $sec = for ($i = 0; $i + $k -lt $seen.Count; $i += $k) { [math]::Round(($seen[$i + $k].Ms - $seen[$i].Ms) / 1000 / $cores * 100, 1) }
  $mb = for ($i = 0; $i -lt $seen.Count; $i += $k) { [math]::Round(($seen[$i..([math]::Min($i + $k - 1, $seen.Count - 1))] | Measure-Object MB -Maximum).Maximum) }
  "song $($s + 1): highest $([math]::Round($top.MB)) MB, average $([math]::Round(($seen | Measure-Object MB -Average).Average)); CPU $([math]::Round($seen[-1].Ms - $seen[0].Ms)) ms, worst second $(($sec | Measure-Object -Maximum).Maximum) %, graphics $(Gpu) %"
  "   at the highest: $(Parts $top)"; "   MB per second: $($mb -join ' ')   CPU %: $($sec -join ' ')"
}
$f = Family; Name $f; 'set aside in all (in memory or not): ' + (($f.Each.Keys | ForEach-Object { [pscustomobject]@{ K = $kind[$_]; MB = [math]::Round((Get-Process -Id $_ -ErrorAction SilentlyContinue).PrivateMemorySize64 / 1MB) } } | Sort-Object MB -Descending | ForEach-Object { "$($_.K) $($_.MB)" }) -join ', ')
"position: $((Select-String -Path $log -Pattern 'clock ([0-9.-]+)' | Select-Object -Last 4 | ForEach-Object { $_.Matches[0].Groups[1].Value }) -join ' ')"
if ($env:KEEP) { "still running: $($app.Id)" } else { [void][L]::PostMessage($h, 0x8002, [IntPtr]4, [IntPtr]::Zero); if (-not $app.WaitForExit(4000)) { $app.Kill() } }
