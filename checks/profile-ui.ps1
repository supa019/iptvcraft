param([string]$Exe,[string]$Profile,[string]$Expected,[string]$Mode='profile')
$ErrorActionPreference='Stop'
$info=New-Object System.Diagnostics.ProcessStartInfo
$info.FileName=$Exe
$info.Arguments="--profile $Profile --check-$Mode"
$info.UseShellExecute=$false
$info.CreateNoWindow=$true
$info.RedirectStandardError=$true
$app=[Diagnostics.Process]::Start($info)
try {
    for($i=0;$i -lt 500;$i++){
        Start-Sleep -Milliseconds 100
        $app.Refresh()
        if($app.HasExited){throw $app.StandardError.ReadToEnd()}
        if($app.MainWindowTitle -match '^(Profile OK|Bridge error)'){break}
    }
    if($Mode -eq 'embedded' -and $Expected -eq 'Embedded' -and $app.MainWindowTitle -match '^Profile OK Embedded ([1-9][0-9]+)$'){ $Expected="Embedded $($Matches[1])" }
    if($app.MainWindowTitle -ne "Profile OK $Expected"){throw "Unexpected title $($app.MainWindowTitle)"}
    Write-Output $app.MainWindowTitle
} finally {
    if(!$app.HasExited){[void]$app.CloseMainWindow()}
}
if(!$app.WaitForExit(15000) -or $app.ExitCode -ne 0){throw "Profile exit failed"}
$profilePath=Join-Path (Split-Path -LiteralPath $Exe) "Data\Profiles\user-$Profile\active\WebView2"
for($i=0;$i -lt 50;$i++){
    $running=Get-CimInstance Win32_Process -Filter "name='msedgewebview2.exe'" | Where-Object {$_.CommandLine -and $_.CommandLine.Contains($profilePath)}
    if(!$running){return}
    Start-Sleep -Milliseconds 150
}
throw 'Fixture WebView2 did not exit'
