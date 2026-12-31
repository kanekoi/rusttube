# Developer helper: what Windows' own media controls (media keys, volume panel) see right now.
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$as = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
function Wait($op, $type) { $t = $as.MakeGenericMethod($type).Invoke($null, @($op)); [void]$t.Wait(5000); $t.Result }
$mt = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime]
$m = Wait ($mt::RequestAsync()) $mt
foreach ($s in $m.GetSessions()) {
  $p = Wait ($s.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType = WindowsRuntime])
  $c = $s.GetPlaybackInfo().Controls
  '{0} | {1} | has title: {2} | next {3} prev {4} toggle {5}' -f $s.SourceAppUserModelId, $s.GetPlaybackInfo().PlaybackStatus, [bool]$p.Title, $c.IsNextEnabled, $c.IsPreviousEnabled, $c.IsPlayPauseToggleEnabled
}
