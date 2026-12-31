# Developer helper: closes the owner's own copy, but only while it is minimised and silent. Says so if it is in use.
Add-Type 'using System; using System.Runtime.InteropServices; public static class B { [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h); }'
$p = Get-Process afterglow -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { 'none running'; exit 0 }
$a = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 2; $p.Refresh()
if (-not [B]::IsIconic($p.MainWindowHandle) -or $p.TotalProcessorTime.TotalMilliseconds - $a -gt 40) { 'in use, left alone'; exit 1 }
[void]$p.CloseMainWindow(); "closed: $($p.WaitForExit(6000))"; Start-Sleep 2
