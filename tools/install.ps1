# Installs the release build for this Windows user: no admin rights, nothing outside the user's own folders.
#   install.ps1            copy the app, add Start menu and desktop shortcuts
#   install.ps1 -Remove    take the app and its shortcuts away again (add -Data to also sign out and delete the cache)
param([switch]$Remove, [switch]$Data)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Afterglow'
$links = @((Join-Path ([Environment]::GetFolderPath('Programs')) 'Afterglow.lnk'), (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Afterglow.lnk'))
Get-Process afterglow -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$dir\*" } | ForEach-Object { [void]$_.CloseMainWindow(); if (-not $_.WaitForExit(5000)) { $_.Kill() } }
if ($Remove) {
  $links + $dir | Where-Object { Test-Path $_ } | ForEach-Object { Remove-Item $_ -Recurse -Force; "removed $_" }
  $own = Join-Path $env:LOCALAPPDATA 'Afterglow'
  if ($Data -and (Test-Path $own)) { Remove-Item $own -Recurse -Force; "removed $own" }
  return
}
New-Item -ItemType Directory -Force $dir | Out-Null
foreach ($f in 'afterglow.exe', 'WebView2Loader.dll') { Copy-Item (Join-Path $root "target\release\$f") $dir -Force }
Copy-Item (Join-Path $root 'assets\Onest-OFL.txt') $dir -Force
Copy-Item (Join-Path $root 'assets\icons\LICENSE') (Join-Path $dir 'Phosphor-icons-LICENSE.txt') -Force
$sh = New-Object -ComObject WScript.Shell
foreach ($l in $links) { $s = $sh.CreateShortcut($l); $s.TargetPath = Join-Path $dir 'afterglow.exe'; $s.WorkingDirectory = $dir; $s.Description = 'YouTube Music player'; $s.Save(); "shortcut $l" }
Get-ChildItem $dir | Select-Object Name, Length | Format-Table -AutoSize | Out-String
