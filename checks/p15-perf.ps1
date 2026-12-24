param([switch]$Trial,[switch]$Idle)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..").Path
$sizeReport=if($Trial -or $Idle){'p15-size.json'}else{'p15-compact.json'}
$size=Get-Content -LiteralPath "$PSScriptRoot\$sizeReport" -Raw | ConvertFrom-Json
if($size.fixture -notmatch '^P15-[a-zA-Z0-9]{6}$'){throw 'Unknown fixture'}
$root=(Resolve-Path -LiteralPath "$project\target\$($size.fixture)").Path
if([IO.Path]::GetDirectoryName($root) -ne "$project\target"){throw 'Fixture path'}
$clip=Join-Path $root 'sample.mp4'
if(!(Test-Path -LiteralPath $clip)){
 & ffmpeg.exe -nostdin -v error -f lavfi -i 'testsrc2=duration=32:size=1280x720:rate=30' -f lavfi -i 'sine=frequency=440:duration=32' -c:v libx264 -threads 3 -preset veryfast -g 60 -c:a aac $clip
 if($LASTEXITCODE){throw 'Clip generation failed'}
}
function Get-FixtureStats([int]$rootId){
 $rows=Get-CimInstance -ClassName Win32_Process -Property ParentProcessId,ProcessId
 $ids=@($rootId)
 do{
  $count=$ids.Count
  foreach($row in $rows){
   if($row.ParentProcessId -in $ids -and $row.ProcessId -notin $ids){$ids+=$row.ProcessId}
  }
 }while($count -ne $ids.Count)
 $ps=@(Get-Process -Id $ids -ErrorAction SilentlyContinue)
 if($ps.Count -lt 2){throw 'Missing child process'}
 $ws=0L;$private=0L;$cpu=0.0
 foreach($item in $ps){$ws+=$item.WorkingSet64;$private+=$item.PrivateMemorySize64;$cpu+=$item.TotalProcessorTime.TotalMilliseconds}
 [pscustomobject]@{count=$ps.Count;workingSet=$ws;privateBytes=$private;cpuMs=$cpu;ids=($ps.Id | Sort-Object) -join ','}
}
function Send-MpvRequest([array]$command){
 $script:seq++
 $writer.WriteLine((@{command=$command;request_id=$script:seq} | ConvertTo-Json -Compress))
 do{
  $read=$reader.ReadLineAsync()
  if(!$read.Wait(5000) -or !$read.Result){throw 'MPV IPC timeout'}
  $reply=$read.Result | ConvertFrom-Json
 }until($reply.request_id -eq $script:seq)
 if($reply.error -ne 'success'){throw "MPV $($reply.error)"}
 return $reply.data
}
function Measure-MpvFixture($base){
 $name='iptvcraft-p15-'+[guid]::NewGuid().ToString('N')
 $info=New-Object System.Diagnostics.ProcessStartInfo
 $info.FileName="$base\Runtime\MPV\mpv.exe"
 $info.WorkingDirectory=$root
 $info.UseShellExecute=$false
 $info.CreateNoWindow=$true
 $info.Arguments='--no-config --no-terminal --load-scripts=no --no-ytdl --hwdec=no --vo=null --ao=null --keep-open=no --input-ipc-server=\\.\pipe\'+$name+' sample.mp4'
 $pipe=[IO.Pipes.NamedPipeClientStream]::new('.',$name,[IO.Pipes.PipeDirection]::InOut)
 $player=[Diagnostics.Process]::Start($info)
 try{
  $pipe.Connect(8000)
  $writer=[IO.StreamWriter]::new($pipe,[Text.UTF8Encoding]::new($false))
  $writer.AutoFlush=$true
  $reader=[IO.StreamReader]::new($pipe)
  Start-Sleep -Milliseconds 1200
  $start=Send-MpvRequest @('get_property','time-pos')
  $player.Refresh()
  $cpu=$player.TotalProcessorTime.TotalMilliseconds
  $timer=[Diagnostics.Stopwatch]::StartNew()
  Start-Sleep -Seconds 5
  $player.Refresh()
  $usage=($player.TotalProcessorTime.TotalMilliseconds-$cpu)*100/$timer.Elapsed.TotalMilliseconds
  $finish=Send-MpvRequest @('get_property','time-pos')
  if($finish-$start -lt 4.5){throw 'Playback stalled'}
  $seeks=@()
  foreach($position in 18,5,24){
   $timer.Restart()
   $null=Send-MpvRequest @('seek',$position,'absolute+exact')
   do {
    Start-Sleep -Milliseconds 10
    $busy=Send-MpvRequest @('get_property','seeking')
    $current=Send-MpvRequest @('get_property','time-pos')
    if($timer.ElapsedMilliseconds -gt 5000){throw 'Seek timeout'}
   }until(!$busy -and [Math]::Abs($current-$position) -lt 0.35)
   $seeks+=[pscustomobject]@{target=$position;seconds=$current;ms=$timer.ElapsedMilliseconds}
  }
  [pscustomobject]@{oneCorePercent=[Math]::Round($usage,2);advancedSeconds=($finish-$start);seeks=$seeks}
 }finally{
  if($pipe.IsConnected -and $writer){$writer.WriteLine('{"command":["quit"]}')}
  $pipe.Dispose()
  if(!$player.WaitForExit(35000)){throw 'MPV fixture failed to exit'}
 }
}
function Measure-DesktopFixture([string]$label,[int]$round){
 $base=Join-Path $root $label
 $appPath=if($label -eq 'Portable'){"$base\Runtime\App\IPTVCraft.exe"}else{"$base\IPTVCraft.exe"}
 if(Get-Process -Name IPTVCraft -ErrorAction SilentlyContinue | Where-Object Path -eq $appPath){throw 'Fixture already running'}
 $info=New-Object System.Diagnostics.ProcessStartInfo
 $info.FileName="$base\IPTVCraft.exe";$info.WorkingDirectory=$base
 $info.UseShellExecute=$false;$info.CreateNoWindow=$true
 foreach($key in @($info.EnvironmentVariables.Keys)){
  if($key -match '^(IPTVNATOR_|IPTVCRAFT_|WEBVIEW2_|ELECTRON_|NODE_OPTIONS|NODE_PATH)'){$info.EnvironmentVariables.Remove($key)}
 }
 $watch=[Diagnostics.Stopwatch]::StartNew()
 $launcher=[Diagnostics.Process]::Start($info)
 $window=$null
 try{
  do{
   if($launcher.HasExited){throw 'Launcher exited early'}
   $window=Get-Process -Name IPTVCraft -ErrorAction SilentlyContinue | Where-Object {$_.Path -eq $appPath -and $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -match 'IPTVCraft'} | Select-Object -First 1
   if($watch.ElapsedMilliseconds -gt 25000){throw 'No titled fixture window'}
   if(!$window){Start-Sleep -Milliseconds 25}
  }until($window)
  $startup=$watch.ElapsedMilliseconds
  Start-Sleep -Seconds 15
  if($Idle){
   $tree=Get-FixtureStats $launcher.Id
   $processes=Get-Process -Id ([int[]]$tree.ids.Split(','))
   $last=@{}
   foreach($p in $processes){$last[$p.Id]=$p.CPU}
   foreach($j in 1..4){
    Start-Sleep -Seconds 5
    foreach($p in $processes){
     if($p.HasExited){continue}
     $p.Refresh()
     $usage=[Math]::Round(($p.CPU-$last[$p.Id])*20,1)
     $last[$p.Id]=$p.CPU
     if($usage -gt 0.2){
      $line=(Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)" -Property CommandLine).CommandLine
      $kind=if($line -match '--type=([a-z-]+)'){$Matches[1]}else{'main'}
      Write-Output "$j $($p.ProcessName) $kind $usage"
     }
    }
   }
   return
  }
  $a=Get-FixtureStats $launcher.Id
  $watch.Restart()
  Start-Sleep -Seconds 5
  $b=Get-FixtureStats $launcher.Id
  $idle=if($a.ids -eq $b.ids){[Math]::Round(($b.cpuMs-$a.cpuMs)*100/$watch.Elapsed.TotalMilliseconds,2)}else{$null}
  $mpv=Measure-MpvFixture $base
  [pscustomobject]@{app=$label;round=$round;windowMs=$startup;processes=$b.count;workingSet=$b.workingSet;privateBytes=$b.privateBytes;idleOneCorePercent=$idle;mpv=$mpv}
 }finally{
  if($window -and !$window.HasExited -and $window.Path -eq $appPath){[void]$window.CloseMainWindow()}
  if(!$launcher.WaitForExit(15000)){throw "Fixture did not close $label"}
  if($launcher.ExitCode -ne 0){throw 'Unexpected exit'}
 }
}
if($Idle){Measure-DesktopFixture Tauri 0; return}
if($Trial){
 foreach($app in 'Portable','Tauri'){Measure-DesktopFixture $app 0}
 return
}
$results=@()
foreach($round in 1,2,3){
 $order=if($round -eq 2){'Tauri','Portable'}else{'Portable','Tauri'}
 foreach($label in $order){
  $row=Measure-DesktopFixture $label $round
  $results+=$row
  Write-Output "$label $round window $($row.windowMs) ms private $($row.privateBytes) MPV $($row.mpv.oneCorePercent)%"
  [IO.File]::WriteAllText("$PSScriptRoot\p15-perf.json",(ConvertTo-Json -InputObject $results -Depth 6))
 }
}
