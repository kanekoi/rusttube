# Developer helper: the installed app's window, then its small player, then the tray again, and what is really to be seen after each step. It shows on
# the screen for a few seconds: tell the owner first.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class F {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  public struct R { public int l, t, r, b; }
  public static void Front(IntPtr h) { keybd_event(0xE8, 0, 0, UIntPtr.Zero); keybd_event(0xE8, 0, 2, UIntPtr.Zero); SetForegroundWindow(h); } // a key that means nothing: Windows then lets this program bring a window forward
  public static string Look(IntPtr h) { R r; GetWindowRect(h, out r); return IsWindowVisible(h) ? (r.r - r.l) + "x" + (r.b - r.t) + (GetForegroundWindow() == h ? ", in front" : "") : "nothing to be seen"; }
}
"@
$h = [F]::FindWindow('RustTube', [NullString]::Value); if ($h -eq [IntPtr]::Zero) { 'not running'; exit 1 }
$back = [F]::GetForegroundWindow()
[void][F]::PostMessage($h, 0x8002, [IntPtr]1, [IntPtr]0); Start-Sleep -Milliseconds 900; [F]::Front($h); Start-Sleep -Milliseconds 300; "the window:                         $([F]::Look($h))"
[void][F]::PostMessage($h, 0x8002, [IntPtr]2, [IntPtr]0); Start-Sleep -Milliseconds 900; "small player while it was open:     $([F]::Look($h))"
[void][F]::PostMessage($h, 0x8002, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 400; "tray:                               $([F]::Look($h))"
[void][F]::SetForegroundWindow($back)
