# Installs the release build for this Windows user: no admin rights, nothing outside the user's own folders and settings.
#   install.ps1            copy the app, add shortcuts, let the browser extension find it
#   install.ps1 -Remove    take all of that away again (add -Data to also sign out and delete the cache)
param([switch]$Remove, [switch]$Data)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dir = Join-Path $env:LOCALAPPDATA 'Programs\RustTube'
$own = Join-Path $env:LOCALAPPDATA 'Afterglow' # the sign-in and covers, still under the app's first name
$places = [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')
$links = foreach ($p in $places) { Join-Path $p 'RustTube.lnk'; Join-Path $p 'RustTube Mini.lnk' }
$hosts = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.rusttube.app', 'HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.rusttube.app'

function Gone($path) { # a program that was just closed can hold its files a little longer
  for ($i = 0; (Test-Path $path) -and $i -lt 12; $i++) { try { Remove-Item $path -Recurse -Force } catch { Start-Sleep 1 } }
  if (Test-Path $path) { throw "still there, something is using it: $path" }
}

$exe = Join-Path $dir 'rusttube.exe'
$running = @(Get-Process rusttube, afterglow -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$env:LOCALAPPDATA\Programs\*" })
if ($running) {
  if (Test-Path $exe) { & $exe --quit | Out-Null }
  $running | Where-Object ProcessName -eq 'afterglow' | ForEach-Object { [void]$_.CloseMainWindow() }
  foreach ($p in $running) { if (-not $p.WaitForExit(6000)) { $p.Kill(); [void]$p.WaitForExit(5000) } }
}
# what the app was called until 1 January 2027
foreach ($p in $places) { $old = Join-Path $p 'Afterglow.lnk'; if (Test-Path $old) { Gone $old } }
Gone (Join-Path $env:LOCALAPPDATA 'Programs\Afterglow')

if ($Remove) {
  $links + $hosts + $dir | Where-Object { Test-Path $_ } | ForEach-Object { Gone $_; "removed $_" }
  Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name RustTube -ErrorAction SilentlyContinue
  if ($Data -and (Test-Path $own)) { Gone $own; "removed $own" }
  return
}

$first = -not (Test-Path $exe)
New-Item -ItemType Directory -Force $dir | Out-Null
foreach ($f in 'rusttube.exe', 'WebView2Loader.dll') { Copy-Item (Join-Path $root "target\release\$f") $dir -Force }
Copy-Item (Join-Path $root 'assets\Onest-OFL.txt') $dir -Force
Copy-Item (Join-Path $root 'assets\icons\LICENSE') (Join-Path $dir 'Phosphor-icons-LICENSE.txt') -Force
$sh = New-Object -ComObject WScript.Shell
foreach ($l in $links) {
  $s = $sh.CreateShortcut($l); $s.TargetPath = $exe; $s.WorkingDirectory = $dir; $s.Description = 'YouTube Music player'
  if ($l -like '*Mini.lnk') { $s.Arguments = '--mini'; $s.Description = 'YouTube Music in the tray, without a window' }
  $s.Save(); "shortcut $l"
}

# The browser starts the app only for this one extension; its ID follows from the key in its manifest.
$ext = Join-Path $root 'extension'
if (Test-Path (Join-Path $ext 'manifest.json')) {
  Gone (Join-Path $dir 'extension') # copying a folder onto itself would put it inside
  Copy-Item $ext $dir -Recurse -Force
  $key = [Convert]::FromBase64String((Get-Content (Join-Path $ext 'manifest.json') -Raw | ConvertFrom-Json).key)
  $hash = [Security.Cryptography.SHA256]::Create().ComputeHash($key)
  $id = -join ($hash[0..15] | ForEach-Object { [char](97 + ($_ -shr 4)); [char](97 + ($_ -band 15)) })
  $json = Join-Path $dir 'com.rusttube.app.json'
  $text = @{ name = 'com.rusttube.app'; description = 'RustTube'; path = $exe; type = 'stdio'; allowed_origins = @("chrome-extension://$id/") } | ConvertTo-Json
  [IO.File]::WriteAllText($json, $text)
  foreach ($h in $hosts) { New-Item $h -Force -Value $json | Out-Null }
  "extension $id"
}

# The WinRust taskbar keeps its own list of the tray icons that stay visible. It reads it when it starts. Only the first time: whoever takes
# the icon off that list later means it.
$tray = Join-Path $env:APPDATA 'topbar-tray.txt'
if ($first -and (Test-Path $tray) -and (Get-Content $tray) -notcontains 'rusttube.exe') { [IO.File]::WriteAllText($tray, ((@(Get-Content $tray) + 'rusttube.exe') -join "`n")); 'tray icon: visible from the next start of the taskbar' }
Get-ChildItem $dir | Select-Object Name, Length | Format-Table -AutoSize | Out-String
