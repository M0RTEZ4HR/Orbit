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
 $held=if($Message -eq 514){0}else{1}
 [void][OrbitUi]::SendMessage($button,$Message,$held,$bits)
}
function Test-OrbitPlacement {
 $area=New-Object OrbitUi+Box
 if(![OrbitUi]::SystemParametersInfo(48,0,[ref]$area,0)){throw 'No working area'}
 $cx=($area.L+$area.W) -shr 1
 $cy=($area.T+$area.H) -shr 1
 foreach($side in 'center','interior','left','top','right','bottom','limit'){
  $box=Get-OrbitBox $button
  $half=($box.W-$box.L) -shr 1
  $x=$cx
  $y=$cy
  switch($side){
   interior {$x=($area.L+$cx) -shr 1; $y=($area.T+$cy) -shr 1}
   left  {$x=$area.L+$half+15}
   right {$x=$area.W-$half-15}
   top   {$y=$area.T+$half+15}
   bottom{$y=$area.H-$half-15}
   limit {$x=$area.L+1; $y=$area.T+1}
  }
  Send-OrbitPointer 513 $half $half
  Send-OrbitPointer 512 ($x-$box.L) ($y-$box.T)
  Send-OrbitPointer 514 $half $half
  $box=Get-OrbitBox $button
  if($box.L -ne [Math]::Max($area.L,($x-$half)) -or $box.T -ne [Math]::Max($area.T,($y-$half)) -or
     $box.W -gt $area.W -or $box.H -gt $area.H){
    throw "Button moved away from its requested position at $side"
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
 Write-Output 'Free placement at center, interior, four edges and corner passed. Popup stayed in bounds.'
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
 Invoke-OrbitClick 252 31
 Invoke-OrbitClick 199 253
 Get-OrbitCapture 'live-rotation'
 Invoke-OrbitClick 231 92
 Invoke-OrbitClick 252 206
 Get-OrbitCapture 'live-chats'
 Invoke-OrbitClick 330 87
 Get-OrbitCapture 'live-active'
 Invoke-OrbitClick 130 185
 Invoke-OrbitClick 130 324
 Get-OrbitCapture 'live-models'
 Invoke-OrbitClick 130 221
 Invoke-OrbitClick 320 324
 Get-OrbitCapture 'live-efforts'
 Invoke-OrbitClick 130 586
 Invoke-OrbitClick 144 505
 Get-OrbitCapture 'live-project'
 Invoke-OrbitClick 144 445
 Get-OrbitCapture 'live-prompt'
 Invoke-OrbitClick 329 462
 Invoke-OrbitClick 375 86
 Get-OrbitCapture 'live-telegram'
 $pages = foreach($page in 'chats','active','models','efforts','project','prompt','telegram'){(Get-FileHash -LiteralPath (Join-Path $OutDir "live-$page.png")).Hash}
 if(@($pages | Sort-Object -Unique).Count -ne 7){throw 'Automation screens did not change as expected'}
 Write-Output 'Demo reached active chats, model, reasoning, continuation and Telegram controls.'
 Invoke-OrbitClick 34 31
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
 Test-OrbitPlacement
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
