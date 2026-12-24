$ErrorActionPreference='Stop'
$env:IPTVCRAFT_PANELS='1' # The small panels of the shell, debug builds only.
$base=(Resolve-Path -LiteralPath "$PSScriptRoot\..\target").Path
$root=(New-Item -ItemType Directory -Path (Join-Path $base ("Desktop-"+[guid]::NewGuid()))).FullName
Write-Output $root
$exe=Join-Path $root 'IPTVCraft.exe'
Copy-Item -LiteralPath "$base\debug\iptvcraft-shell.exe" -Destination $exe
Set-Content -LiteralPath "$root\test.m3u" -Encoding ASCII -Value "#EXTM3U"
$old=$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
try {
 $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=$old+' --enable-logging --log-file="'+$root+'\browser.log"'
 Set-Content -LiteralPath "$root\second.m3u8" -Encoding ASCII -Value "#EXTM3U"
 $sent=$false
 foreach($phase in 1,2){
 $argsForTest=if($phase -eq 1){'--check-desktop --minimized test.m3u'}else{'--check-desktop'}
 if($phase -eq 2){
  $state=Get-Content -LiteralPath "$root\Data\desktop-window.json" -Raw | ConvertFrom-Json
  if($state[0] -lt 480 -or $state[1] -lt 320){throw 'Invalid saved window bounds'}
  Set-Content -LiteralPath "$root\Data\desktop-window.json" -Encoding ASCII -Value '[725,490,false]'
 }
 $p=Start-Process -FilePath $exe -ArgumentList $argsForTest -WorkingDirectory $root -WindowStyle Hidden -PassThru -RedirectStandardOutput "$root\out.txt" -RedirectStandardError "$root\err.txt"
 $pass=$false; $handle=$p.Handle
 for($i=0;$i -lt 450;$i++){
  Start-Sleep -Milliseconds 100
  $p.Refresh()
  if($p.HasExited){break}
  if(!$sent -and $p.MainWindowTitle -eq 'Ready for second playlist'){
   $sent=$true
   & $exe "$root\second.m3u8"
   if($LASTEXITCODE -ne 0){throw 'Second launch failed'}
  }
  if($p.MainWindowTitle -eq 'Desktop passed'){$pass=$true}
  if($p.MainWindowTitle -like 'Bridge error*'){throw $p.MainWindowTitle}
 }
 Write-Output "passed=$pass exit=$($p.ExitCode)"
 if(!$pass -or !$p.HasExited -or $p.ExitCode -ne 0){throw "Desktop failed $($p.Id) $($p.MainWindowTitle)"}
 if(!(Test-Path -LiteralPath "$root\Data\desktop-window.json")){throw 'Window state missing'}
 }
 Write-Output 'Desktop passed'
} finally {
 $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=$old
 if($p -and !$p.HasExited){[void]$p.CloseMainWindow()}
}
