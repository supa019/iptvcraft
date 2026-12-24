$ErrorActionPreference='Stop'
$env:IPTVCRAFT_PANELS='1' # The small panels of the shell, debug builds only.
$base=(Resolve-Path -LiteralPath "$PSScriptRoot\..\target").Path
$root=(New-Item -ItemType Directory -Path (Join-Path $base ("Shell test "+[guid]::NewGuid()))).FullName
$exe=Join-Path $root 'IPTVCraft.exe'
Copy-Item -LiteralPath "$base\debug\iptvcraft-shell.exe" -Destination $exe
function Start-Fixture($id) {
    $info=New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName=$exe
    $info.Arguments='--check-bridge'
    $info.WorkingDirectory=$base
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WindowStyle='Hidden'
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    [Diagnostics.Process]::Start($info)
}
function Assert-Exit($process,$code,$id) {
    if (!$process.WaitForExit(15000)) {throw "$id timeout"}
        $process.StandardOutput.ReadToEnd() | Set-Content -LiteralPath "$root\$id.out"
    $process.StandardError.ReadToEnd() | Set-Content -LiteralPath "$root\$id.err"
    if ($process.ExitCode -ne $code) {throw "$id exit $($process.ExitCode) $(Get-Content -LiteralPath "$root\$id.err")"}
}
Write-Output $root
foreach ($n in 1,2) {
    $app=Start-Fixture $n
    try {
        for($i=0;$i -lt 150;$i++){
            Start-Sleep -Milliseconds 100
            $app.Refresh()
            if($app.HasExited -or $app.MainWindowTitle -eq "IPTVCraft | Angular bridge $n"){break}
        }
        if ($app.MainWindowTitle -ne "IPTVCraft | Angular bridge $n"){throw "Window '$($app.MainWindowTitle)' "}
        Write-Output $app.MainWindowTitle
        if(!(Test-Path -LiteralPath "$root\Data\WebView2\EBWebView\Default\Local Storage")){throw 'storage missing'}
        if($n -eq 1){
            Assert-Exit (Start-Fixture 'duplicate') 0 'duplicate'
            if(!(Select-String -LiteralPath "$root\duplicate.out" -Pattern 'already running') -or $app.HasExited){throw 'duplicate failed'}
        }
    } finally {
        if(!$app.HasExited){[void]$app.CloseMainWindow()}
    }
    Assert-Exit $app 0 $n
    if(!(Select-String -LiteralPath "$root\$n.out" -Pattern "Blocked nonlocal navigation")){throw "Missing origin rejection"}
}
$old=$env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER
try {
    $env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=(New-Item -ItemType Directory -Path "$root\empty runtime").FullName
    Assert-Exit (Start-Fixture 'missing') 1 'missing'
    if(!(Select-String -LiteralPath "$root\missing.err" -Pattern 'WebView2 Runtime unavailable')){throw 'wrong diagnostic'}
} finally { $env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=$old }
Write-Output 'Angular bridge checks passed'


