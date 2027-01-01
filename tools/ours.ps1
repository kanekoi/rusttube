# Developer helper: what the app's own process holds (without the engine's), four times a second, while tools/poke.ps1 walks it through its pages.
# usage: ours.ps1 [-Path *bench*] [-Seconds 30]
param([int]$Seconds = 30, [string]$Path = '*\bench\*')
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class O {
  [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int c, IntPtr b, int n, out int need); static IntPtr buf = Marshal.AllocHGlobal(8 << 20);
  public static long Own(int pid) { int need; if (NtQuerySystemInformation(5, buf, 8 << 20, out need) != 0) return 0;
    for (long at = buf.ToInt64(); ; ) { var p = new IntPtr(at); if ((int)Marshal.ReadInt64(p, 80) == pid) return Marshal.ReadInt64(p, 8); int next = Marshal.ReadInt32(p); if (next == 0) return 0; at += next; } }
}
"@
$app = Get-Process rusttube, lab -ErrorAction SilentlyContinue | Where-Object { $_.Path -like $Path } | Select-Object -First 1; if (-not $app) { 'not running'; exit 1 }
$seen = @(); $set = @(); for ($i = 0; $i -lt $Seconds * 4; $i++) { $seen += [O]::Own($app.Id) / 1MB; if ($i % 4 -eq 0) { $app.Refresh(); $set += $app.PrivateMemorySize64 / 1MB }; Start-Sleep -Milliseconds 240 }
$m = $seen | Measure-Object -Maximum -Average; $s = $set | Measure-Object -Maximum
'in memory: highest {0:n1} MB, average {1:n1}, last {2:n1}   set aside: highest {3:n1}, last {4:n1}   processor {5:n0} ms' -f $m.Maximum, $m.Average, $seen[-1], $s.Maximum, $set[-1], $app.TotalProcessorTime.TotalMilliseconds
'per second: ' + ((0..($Seconds - 1) | ForEach-Object { '{0:n0}' -f ($seen[($_ * 4)..($_ * 4 + 3)] | Measure-Object -Maximum).Maximum }) -join ' ')
