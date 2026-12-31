# Developer helper: plays input into the off-screen test window (never the real mouse) and asks it for pictures.
# usage: poke.ps1 "click 400 300" "wait 500" "wheel 400 300 -3" "text hello" "key 0x0D" "shot name"   coordinates in DIPs
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Steps)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class P {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
}
"@
[void][P]::SetProcessDpiAwarenessContext([IntPtr](-4))
$h = [P]::FindWindow('Afterglow', [NullString]::Value)
if ($h -eq [IntPtr]::Zero) { 'no window'; exit 1 }
$k = [P]::GetDpiForWindow($h) / 96.0
function At($x, $y) { [IntPtr]((([int]([double]$y * $k)) -shl 16) -bor (([int]([double]$x * $k)) -band 0xffff)) }
$root = Split-Path $PSScriptRoot
foreach ($s in $Steps) {
  $a = $s -split ' '
  switch ($a[0]) {
    'move'  { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])) }
    'click' { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x201, [IntPtr]1, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x202, [IntPtr]0, (At $a[1] $a[2])) }
    'wheel' { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); Start-Sleep -Milliseconds 80; [void][P]::PostMessage($h, 0x20A, [IntPtr]([int64]([int]$a[3] * 120) -shl 16), [IntPtr]0) }
    'text'  { foreach ($c in ($s.Substring(5)).ToCharArray()) { [void][P]::PostMessage($h, 0x102, [IntPtr][int]$c, [IntPtr]0) } }
    'key'   { [void][P]::PostMessage($h, 0x100, [IntPtr][int]$a[1], [IntPtr]0); [void][P]::PostMessage($h, 0x101, [IntPtr][int]$a[1], [IntPtr]0) }
    'wait'  { Start-Sleep -Milliseconds ([int]$a[1]) }
    'shot'  {
      $f = Join-Path $root "shots\$($a[1]).png"; Remove-Item $f -ErrorAction SilentlyContinue
      [IO.File]::WriteAllText((Join-Path $root 'shots\ask.tmp'), $a[1]); Move-Item (Join-Path $root 'shots\ask.tmp') (Join-Path $root 'shots\ask') -Force
      for ($i = 0; $i -lt 60 -and -not (Test-Path $f); $i++) { Start-Sleep -Milliseconds 100 }
      Start-Sleep -Milliseconds 250; "$($a[1]): $(Test-Path $f)"
    }
  }
  Start-Sleep -Milliseconds 60
}
