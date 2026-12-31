# Draws the app icon (a lit record on a dark tile) in every size Windows asks for and writes assets/app.ico.
Add-Type -AssemblyName System.Drawing
$out = Join-Path (Split-Path $PSScriptRoot) 'assets\app.ico'
$sizes = 256, 128, 64, 48, 40, 32, 24, 20, 16
$png = foreach ($s in $sizes) {
  $b = New-Object Drawing.Bitmap $s, $s; $g = [Drawing.Graphics]::FromImage($b)
  $g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'
  $r = [single]($s * 0.23); $d = 2 * $r; $e = [single]($s - 1)
  $tile = New-Object Drawing.Drawing2D.GraphicsPath
  $tile.AddArc(0, 0, $d, $d, 180, 90); $tile.AddArc($e - $d, 0, $d, $d, 270, 90); $tile.AddArc($e - $d, $e - $d, $d, $d, 0, 90); $tile.AddArc(0, $e - $d, $d, $d, 90, 90); $tile.CloseFigure()
  $bg = New-Object Drawing.Drawing2D.LinearGradientBrush ([Drawing.PointF]::new(0, 0)), ([Drawing.PointF]::new($s, $s)), ([Drawing.Color]::FromArgb(255, 58, 26, 52)), ([Drawing.Color]::FromArgb(255, 14, 12, 24))
  $g.FillPath($bg, $tile); $g.SetClip($tile)
  $glow = New-Object Drawing.Drawing2D.GraphicsPath; $glow.AddEllipse([single](-0.02 * $s), [single](-0.02 * $s), [single](1.04 * $s), [single](1.04 * $s))
  $pg = New-Object Drawing.Drawing2D.PathGradientBrush $glow; $pg.CenterColor = [Drawing.Color]::FromArgb(190, 255, 128, 96); $pg.SurroundColors = , [Drawing.Color]::FromArgb(0, 255, 90, 120)
  $g.FillPath($pg, $glow)
  $o = [single]($s * 0.24); $w = [single]($s * 0.52)
  $ring = New-Object Drawing.Drawing2D.LinearGradientBrush ([Drawing.PointF]::new($o, $o)), ([Drawing.PointF]::new($o + $w, $o + $w)), ([Drawing.Color]::FromArgb(255, 255, 214, 170)), ([Drawing.Color]::FromArgb(255, 255, 120, 120))
  $g.FillEllipse($ring, $o, $o, $w, $w)
  $h = [single]($s * 0.17); $c = [single](($s - $h) / 2)
  $g.FillEllipse((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(255, 24, 14, 28))), $c, $c, $h, $h)
  $g.Dispose(); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); , $m.ToArray()
}
$f = New-Object IO.BinaryWriter ([IO.File]::Create($out))
$f.Write([uint16]0); $f.Write([uint16]1); $f.Write([uint16]$sizes.Count); $at = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
  $v = [byte]($sizes[$i] -band 255); $f.Write($v); $f.Write($v); $f.Write([byte]0); $f.Write([byte]0); $f.Write([uint16]1); $f.Write([uint16]32); $f.Write([uint32]$png[$i].Length); $f.Write([uint32]$at); $at += $png[$i].Length
}
foreach ($p in $png) { $f.Write([byte[]]$p) }; $f.Close(); "icon: $((Get-Item $out).Length) bytes"
