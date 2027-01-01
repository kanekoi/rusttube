# Developer helper: which process of the running app holds how much memory, once a second, and how busy it keeps processor and graphics card. Only reads.
param([int]$Seconds = 12, [string]$Path = '*Programs\RustTube*')
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class P {
  [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int c, IntPtr b, int n, out int need);
  [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l); delegate bool E(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int id);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r); [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  public struct R { public int l, t, r, b; }
  static IntPtr buf = Marshal.AllocHGlobal(8 << 20);
  public static Dictionary<int, long[]> All() {
    int need; var r = new Dictionary<int, long[]>(); if (NtQuerySystemInformation(5, buf, 8 << 20, out need) != 0) return r;
    for (long at = buf.ToInt64(); ; ) { var p = new IntPtr(at); int next = Marshal.ReadInt32(p);
      r[(int)Marshal.ReadInt64(p, 80)] = new long[] { Marshal.ReadInt64(p, 88), Marshal.ReadInt64(p, 8), Marshal.ReadInt64(p, 40) + Marshal.ReadInt64(p, 48) };
      if (next == 0) return r; at += next; } }
  public static string Windows(int pid) { var s = ""; EnumWindows((h, l) => { int id; GetWindowThreadProcessId(h, out id); if (id == pid && IsWindowVisible(h)) { R r; GetWindowRect(h, out r); s += (r.r - r.l) + "x" + (r.b - r.t) + " at " + r.l + "," + r.t + (IsIconic(h) ? " minimised" : "") + (GetForegroundWindow() == h ? " in front" : "") + "; "; } return true; }, IntPtr.Zero); return s == "" ? "no window" : s; }
}
"@
$app = Get-Process rusttube -ErrorAction SilentlyContinue | Where-Object { $_.Path -like $Path } | Select-Object -First 1; if (-not $app) { 'not running'; exit 1 }
$all = [P]::All(); $ids = [Collections.Generic.HashSet[int]]::new(); [void]$ids.Add($app.Id); do { $n = $ids.Count; foreach ($k in @($all.Keys)) { if ($ids.Contains([int]$all[$k][0])) { [void]$ids.Add($k) } } } while ($ids.Count -gt $n)
$kind = @{}; foreach ($c in Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ProcessId, CommandLine) { $kind[[int]$c.ProcessId] = if ($c.CommandLine -match '--type=([\w-]+)(?:.*--utility-sub-type=\S*?([A-Za-z]+)Service)?') { if ($Matches[2]) { $Matches[2] } else { $Matches[1] } } else { 'browser' } }; $kind[$app.Id] = 'ours'
$order = $ids | Sort-Object; "window: $([P]::Windows($app.Id))"
'{0,-8}{1}   sum    cpu%   gpu%' -f 'time', (($order | ForEach-Object { '{0,10}' -f $(if ($kind[$_]) { $kind[$_].Substring(0, [math]::Min(9, $kind[$_].Length)) } else { '?' }) }) -join '')
$cores = [Environment]::ProcessorCount; $was = $null; $t = [Diagnostics.Stopwatch]::StartNew(); $last = 0
for ($i = 0; $i -lt $Seconds; $i++) {
  $gpu = 0; try { $gpu = ((Get-Counter "\GPU Engine(pid_$($app.Id)_*)\Utilization Percentage" -ErrorAction Stop).CounterSamples | Measure-Object CookedValue -Sum).Sum } catch { $gpu = -1; Start-Sleep 1 }
  $all = [P]::All(); $ms = 0; $sum = 0; $row = foreach ($id in $order) { $v = $all[$id]; if ($v) { $ms += $v[2] / 1e4; $sum += $v[1]; '{0,10:n1}' -f ($v[1] / 1MB) } else { '{0,10}' -f '-' } }
  $now = $t.ElapsedMilliseconds; $cpu = if ($null -ne $was) { ($ms - $was) / ($now - $last) / $cores * 100 } else { 0 }; $was = $ms; $last = $now
  '{0,-8}{1} {2,6:n1} {3,6:n1} {4,6:n1}' -f (Get-Date -Format 'mm:ss'), ($row -join ''), ($sum / 1MB), $cpu, $gpu
}
