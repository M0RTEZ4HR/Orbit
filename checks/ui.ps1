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
 Get-OrbitCapture 'live-main'
 Invoke-OrbitClick 102 432
 Get-OrbitCapture 'live-confirm'
 Invoke-OrbitClick 310 491
 Get-OrbitCapture 'live-switch'
 Invoke-OrbitClick 385 34
 Get-OrbitCapture 'live-settings'
 Invoke-OrbitClick 389 130
 Invoke-OrbitClick 210 211
 Invoke-OrbitClick 434 30
 Get-OrbitCapture 'live-theme'
 [void][OrbitUi]::PostMessage($win,16,0,0)
 Start-Sleep -Milliseconds 200
 if([OrbitUi]::IsWindowVisible($win)){throw 'Failed to hide to tray'}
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
