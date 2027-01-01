# Developer helper: plays input into the off-screen test window (never the real mouse) and asks it for pictures.
# usage: poke.ps1 "click 400 300" "right 400 300" "drag 400 300 400 420" "face 2" "wait 500" "wheel 400 300 -3" "text hello" "key 0x0D" "shot name"   coordinates in DIPs
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Steps)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class P {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
}
"@
[void][P]::SetProcessDpiAwarenessContext([IntPtr](-4))
$h = [P]::FindWindow($(if ($env:RT_DRY) { 'RustTubeDry' } elseif ($env:RT_LAB) { 'RustTubeLab' } else { 'RustTube' }), [NullString]::Value)
if ($h -eq [IntPtr]::Zero) { 'no window'; exit 1 }
$k = [P]::GetDpiForWindow($h) / 96.0
function At($x, $y) { [IntPtr]((([int]([double]$y * $k)) -shl 16) -bor (([int]([double]$x * $k)) -band 0xffff)) }
$root = Split-Path $PSScriptRoot
foreach ($s in $Steps) {
  $a = $s -split ' '
  switch ($a[0]) {
    'move'  { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])) }
    'click' { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x201, [IntPtr]1, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x202, [IntPtr]0, (At $a[1] $a[2])) }
    'right' { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x204, [IntPtr]2, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x205, [IntPtr]0, (At $a[1] $a[2])) }
    'drag'  { # from x1 y1 to x2 y2, the way a hand does it
      [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); [void][P]::PostMessage($h, 0x201, [IntPtr]1, (At $a[1] $a[2]))
      for ($i = 1; $i -le 12; $i++) { Start-Sleep -Milliseconds 35; [void][P]::PostMessage($h, 0x200, [IntPtr]1, (At ([double]$a[1] + ([double]$a[3] - [double]$a[1]) * $i / 12) ([double]$a[2] + ([double]$a[4] - [double]$a[2]) * $i / 12))) }
      if ($a.Count -gt 5) { Start-Sleep -Milliseconds ([int]$a[5]) }
      [void][P]::PostMessage($h, 0x202, [IntPtr]0, (At $a[3] $a[4]))
    }
    'size'  { [void][P]::SetWindowPos($h, [IntPtr]0, 0, 0, [int]([double]$a[1] * $k), [int]([double]$a[2] * $k), 0x16) }
    'face'  { [void][P]::PostMessage($h, 0x8002, [IntPtr][int]$a[1], [IntPtr]1) } # 0 tray only, 1 window, 2 small player, 4 quit
    'wheel' { [void][P]::PostMessage($h, 0x200, [IntPtr]0, (At $a[1] $a[2])); Start-Sleep -Milliseconds 80; [void][P]::PostMessage($h, 0x20A, [IntPtr]([int64]([int]$a[3] * 120) -shl 16), [IntPtr]0) }
    'text'  { foreach ($c in ($s.Substring(5)).ToCharArray()) { [void][P]::PostMessage($h, 0x102, [IntPtr][int]$c, [IntPtr]0) } }
    'key'   { [void][P]::PostMessage($h, 0x100, [IntPtr][int]$a[1], [IntPtr]0); [void][P]::PostMessage($h, 0x101, [IntPtr][int]$a[1], [IntPtr]0) }
    'post'  { [void][P]::PostMessage($h, [uint32]$a[1], [IntPtr][int]$a[2], [IntPtr][int]$a[3]) } # any window message: number, wParam, lParam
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
