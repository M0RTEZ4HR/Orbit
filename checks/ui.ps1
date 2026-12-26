param([Parameter(Mandatory)][string]$Exe,[string]$OutDir=$PSScriptRoot)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class OrbitUi {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,IntPtr name);
 [DllImport("user32.dll")]public static extern int GetWindowThreadProcessId(IntPtr h,out int id);
 [DllImport("user32.dll")]public static extern bool GetClientRect(IntPtr h,out Box b);
 [DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out Box b);
 [DllImport("user32.dll")]public static extern bool SystemParametersInfo(uint action,uint param,out Box b,uint flags);
 [DllImport("user32.dll")]public static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
 [StructLayout(LayoutKind.Sequential)]public struct Box {public int L,T,W,H;}
 [DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
 [DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 [DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")]public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
}
'@
$ctx=[OrbitUi]::SetThreadDpiAwarenessContext(-4)
$exe=(Resolve-Path -LiteralPath $Exe).Path
$demo='Orbit.Profiles.Demo.1'
if([OrbitUi]::FindWindow($demo,0) -ne [IntPtr]::Zero){throw 'Demo already running'}
$proc=Start-Process -FilePath $exe -ArgumentList '--demo' -PassThru -WindowStyle Hidden
function Get-OrbitCapture([string]$Name) {
 Start-Sleep -Milliseconds 385
 if ($proc.HasExited){throw "Exited during $Name"}
 $bitmap=New-Object Drawing.Bitmap $bounds.W,$bounds.H
 $g=[Drawing.Graphics]::FromImage($bitmap)
 $dc=$g.GetHdc()
 try{$ok=[OrbitUi]::PrintWindow($win,$dc,2)}finally{$g.ReleaseHdc($dc);$g.Dispose()}
 if(!$ok){throw 'PrintWindow failed'}
 $bitmap.Save((Join-Path $OutDir "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
 $bitmap.Dispose()
}
function Invoke-OrbitClick([int]$x,[int]$y){
 $xy=([int]($y*$bounds.H/724) -shl 16) -bor [int]($x*$bounds.W/468)
 [void][OrbitUi]::PostMessage($win,513,1,$xy)
 [void][OrbitUi]::PostMessage($win,514,0,$xy)
 Start-Sleep -Milliseconds 150
}
function Get-OrbitBox([IntPtr]$Handle) {
 $rect=New-Object OrbitUi+Box
 if(![OrbitUi]::GetWindowRect($Handle,[ref]$rect)){throw 'Window disappeared'}
 return $rect
}
function Send-OrbitPointer([int]$Message,[int]$X,[int]$Y){
 $bits=(($Y -band 65535) -shl 16) -bor ($X -band 65535)
 [void][OrbitUi]::SendMessage($button,$Message,0,$bits)
}
function Test-OrbitDock {
 $area=New-Object OrbitUi+Box
 if(![OrbitUi]::SystemParametersInfo(48,0,[ref]$area,0)){throw 'No working area'}
 $cx=($area.L+$area.W) -shr 1
 $cy=($area.T+$area.H) -shr 1
 foreach($side in 'left','top','right','bottom'){
  $box=Get-OrbitBox $button
  $half=($box.W-$box.L) -shr 1
  $x=$cx
  $y=$cy
  switch($side){
   left  {$x=$area.L+$half+15}
   right {$x=$area.W-$half-15}
   top   {$y=$area.T+$half+15}
   bottom{$y=$area.H-$half-15}
  }
  Send-OrbitPointer 513 $half $half
  Send-OrbitPointer 512 ($x-$box.L) ($y-$box.T)
  Send-OrbitPointer 514 $half $half
  $box=Get-OrbitBox $button
  if(($side -eq 'left' -and $box.L -ne $area.L) -or ($side -eq 'right' -and $box.W -ne $area.W) -or
    ($side -eq 'top' -and $box.T -ne $area.T) -or ($side -eq 'bottom' -and $box.H -ne $area.H)){
    throw "Failed docking at $side"
  }
  if([OrbitUi]::IsWindowVisible($win)){throw 'Dragging opened the panel'}
  Send-OrbitPointer 513 $half $half
  Send-OrbitPointer 514 $half $half
  Start-Sleep -Milliseconds 150
  $panel=Get-OrbitBox $win
  if(![OrbitUi]::IsWindowVisible($win) -or $panel.L -lt $area.L -or $panel.W -gt $area.W -or
      $panel.T -lt $area.T -or $panel.H -gt $area.H){throw "Bad panel on $side"}
  [void][OrbitUi]::SendMessage($win,16,0,0)
  if(![OrbitUi]::IsWindowVisible($button)){throw 'Lost launcher on close'}
 }
 Write-Output 'All four edges snapped and reopened inside the working area.'
}
try{
 for($i=0;$i -lt 50;$i++){
  Start-Sleep -Milliseconds 100
  $win=[OrbitUi]::FindWindow($demo,0)
  if ($win -ne [IntPtr]::Zero){break}
 }
 $appId=0
 [void][OrbitUi]::GetWindowThreadProcessId($win,[ref]$appId)
 if($appId -ne $proc.Id){throw 'No matching demo window'}
 $bounds=New-Object OrbitUi+Box
 [void][OrbitUi]::GetClientRect($win,[ref]$bounds)
 Write-Output "Orbit demo $($bounds.W)x$($bounds.H)"
 for($i=0;$i -lt 40;$i++){
  $button=[OrbitUi]::FindWindow('Orbit.Button.Demo',0)
  if($button -ne [IntPtr]::Zero -and [OrbitUi]::IsWindowVisible($button)){break}
  Start-Sleep -Milliseconds 75
 }
 $buttonId=0
 [void][OrbitUi]::GetWindowThreadProcessId($button,[ref]$buttonId)
 if($buttonId -ne $proc.Id -or ![OrbitUi]::IsWindowVisible($button)){throw 'Floating button missing'}
 Get-OrbitCapture 'live-main'
 $boundsMain=$bounds
 $main=$win
 $win=$button
 $bounds=New-Object OrbitUi+Box
 [void][OrbitUi]::GetClientRect($win,[ref]$bounds)
 Get-OrbitCapture 'live-button'
 $win=$main
 $bounds=$boundsMain
 Invoke-OrbitClick 340 32
 # Exercise the tray-open path and the loss of activation that used to hide Orbit.
 [void][OrbitUi]::SendMessage($win,32780,0,514)
 [void][OrbitUi]::SendMessage($win,6,0,0)
 if(![OrbitUi]::IsWindowVisible($win)){throw 'Lost popup after deactivation'}
 $fixture=Join-Path $OutDir 'orbit-desktop-fixture.exe'
 if(Test-Path -LiteralPath $fixture){
  $testDir=Join-Path $OutDir ("ui-exit-"+[guid]::NewGuid().ToString('N'))
  [void][IO.Directory]::CreateDirectory("$testDir\codex")
  [IO.File]::WriteAllText("$testDir\fixture-mode","exit")
  [IO.File]::WriteAllText("$testDir\codex\auth.json","test-original")
  Copy-Item -LiteralPath $fixture -Destination "$testDir\fixture.exe"
  $helper=Start-Process -FilePath "$testDir\fixture.exe" -PassThru -WindowStyle Hidden
  for($i=0;$i -lt 40 -and !(Test-Path "$testDir\seen");$i++){Start-Sleep -Milliseconds 75}
  if(!(Test-Path "$testDir\seen")){throw 'Desktop fixture timeout'}
  [IO.File]::WriteAllText("$testDir\finish","done")
  if(!$helper.WaitForExit(3000) -or $proc.HasExited -or ![OrbitUi]::IsWindowVisible($button) -or ![OrbitUi]::IsWindowVisible($win)){throw 'Lost Orbit on desktop exit'}
  Write-Output 'Orbit survived desktop fixture exit and deactivation.'
 }
 Invoke-OrbitClick 102 432
 Get-OrbitCapture 'live-confirm'
 Invoke-OrbitClick 310 491
 Get-OrbitCapture 'live-switch'
 $win=$button
 $bounds=New-Object OrbitUi+Box
 [void][OrbitUi]::GetClientRect($win,[ref]$bounds)
 Get-OrbitCapture 'live-button-switched'
 $win=$main
 $bounds=$boundsMain
 if((Get-FileHash -LiteralPath (Join-Path $OutDir 'live-button.png')).Hash -eq (Get-FileHash -LiteralPath (Join-Path $OutDir 'live-button-switched.png')).Hash){throw 'Stale quota ring after demo switch'}
 Write-Output 'Floating quota updated after demo switch.'
 Invoke-OrbitClick 385 34
 Get-OrbitCapture 'live-settings'
 Invoke-OrbitClick 385 497
 if([OrbitUi]::IsWindowVisible($button)){throw 'Could not turn off floating button'}
 Invoke-OrbitClick 385 497
 if(![OrbitUi]::IsWindowVisible($button)){throw 'Could not turn on floating button'}
 Invoke-OrbitClick 389 130
 Invoke-OrbitClick 390 211
 Get-OrbitCapture 'live-settings-ar'
 Invoke-OrbitClick 175 211
 Get-OrbitCapture 'live-settings-fa'
 Invoke-OrbitClick 273 211
 Get-OrbitCapture 'live-settings-en'
 $views = foreach($lang in 'ar','fa','en'){(Get-FileHash -LiteralPath (Join-Path $OutDir "live-settings-$lang.png")).Hash}
 if(@($views | Sort-Object -Unique).Count -ne 3){throw 'Language selection failed'}
 Write-Output 'Language selection passed for Arabic, Persian and English.'
 Invoke-OrbitClick 390 211
 Invoke-OrbitClick 434 30
 Get-OrbitCapture 'live-theme'
 [void][OrbitUi]::PostMessage($win,16,0,0)
 Start-Sleep -Milliseconds 200
 if([OrbitUi]::IsWindowVisible($win)){throw 'Failed to hide to tray'}
 Test-OrbitDock
 $second=Start-Process -FilePath $exe -ArgumentList '--demo' -WindowStyle Hidden -PassThru
 if(!$second.WaitForExit(4000)){throw 'Duplicate demo process'}
 Start-Sleep -Milliseconds 400
 if(![OrbitUi]::IsWindowVisible($win)){throw 'Failed to show from second launch'}
 Invoke-OrbitClick 84 34
 Invoke-OrbitClick 86 687
 if(!$proc.WaitForExit(3000)){throw 'Settings quit failed'}
 if($proc.ExitCode -ne 0){throw "Exit code $($proc.ExitCode)"}
 Write-Output 'Demo switched, changed theme and language, hid, restored and exited.'
}finally{
 if(!$proc.HasExited){$proc.Kill();$proc.WaitForExit()}
 [void][OrbitUi]::SetThreadDpiAwarenessContext($ctx)
}
