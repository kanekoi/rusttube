# Developer helper: is the owner listening right now? Asks Windows' own volume meter for three seconds whether any sound comes out of the installed
# copy (test copies are muted, they do not count). Says "silent" or "music is on". The processor time of its sound process is no sign: it works in
# slices too small to be counted. -Wait 60: comes back once it has been silent for that many seconds.
param([int]$Seconds = 3, [int]$Wait = 0)
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Devices { }
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDevices { [PreserveSig] int All(int flow, int mask, out IntPtr list); [PreserveSig] int Default(int flow, int role, out IDevice d); }
[Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IDevice { [PreserveSig] int Activate(ref Guid id, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
[Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IManager { [PreserveSig] int a(IntPtr g, int f, out IntPtr c); [PreserveSig] int b(IntPtr g, int f, out IntPtr v); [PreserveSig] int Sessions(out ISessions s); }
[Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ISessions { [PreserveSig] int Count(out int n); [PreserveSig] int Get(int i, out ISession s); }
[Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface ISession {
  [PreserveSig] int State(out int s); [PreserveSig] int c(out IntPtr x); [PreserveSig] int d(IntPtr x, IntPtr g); [PreserveSig] int e(out IntPtr x); [PreserveSig] int f(IntPtr x, IntPtr g); [PreserveSig] int g(out Guid x); [PreserveSig] int h(IntPtr x, IntPtr g);
  [PreserveSig] int i(IntPtr x); [PreserveSig] int j(IntPtr x); [PreserveSig] int k(out IntPtr x); [PreserveSig] int l(out IntPtr x); [PreserveSig] int Process(out int id); }
[Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] interface IMeter { [PreserveSig] int Peak(out float v); }
public static class Ears {
  /// The loudest moment of each program right now: process id -> 0 to 1.
  public static Dictionary<int, float> Hear() {
    var r = new Dictionary<int, float>(); IDevice d; object o; ISessions all; int n; var id = new Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F");
    if (((IDevices)new Devices()).Default(0, 1, out d) != 0 || d.Activate(ref id, 23, IntPtr.Zero, out o) != 0 || ((IManager)o).Sessions(out all) != 0 || all.Count(out n) != 0) return r;
    for (int i = 0; i < n; i++) { ISession s; int pid; float v; if (all.Get(i, out s) != 0) continue; s.Process(out pid); var m = s as IMeter; if (m == null || m.Peak(out v) != 0) continue; if (!r.ContainsKey(pid) || r[pid] < v) r[pid] = v; }
    return r; }
}
"@
function Sounds {
  $own = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ProcessId, CommandLine | Where-Object { $_.CommandLine -match 'Afterglow' } | ForEach-Object { [int]$_.ProcessId })
  for ($i = 0; $i -lt $Seconds * 5; $i++) { foreach ($e in [Ears]::Hear().GetEnumerator()) { if ($own -contains $e.Key -and $e.Value -gt 0) { return $true } }; Start-Sleep -Milliseconds 200 }
  $false
}
for ($quiet = 0; $quiet -lt $Wait; $quiet += 10) { if (Sounds) { $quiet = -10 }; Start-Sleep ([math]::Max(1, 10 - $Seconds)) }
if (Sounds) { 'music is on'; exit 1 } else { 'silent' }
