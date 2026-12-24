# Compare every packaged file with its manifest, then run the built-in component check.
$ErrorActionPreference='Stop'
$base=Split-Path -Parent $PSScriptRoot
$bad=0;$count=0
$sha=[Security.Cryptography.SHA256]::Create()
foreach($list in Get-ChildItem -LiteralPath $base -Filter 'Manifest*.tsv'){
 foreach($row in [IO.File]::ReadAllLines($list.FullName)){
  $hash,$size,$name=$row.Split("`t")
  $file=Join-Path $base $name
  $count++
  if(![IO.File]::Exists($file)){Write-Output "Missing $name";$bad++;continue}
  $in=[IO.File]::OpenRead($file)
  try{$got=[BitConverter]::ToString($sha.ComputeHash($in)).Replace('-','').ToLower()}finally{$in.Dispose()}
  if($got -ne $hash -and $name -eq 'Runtime/MPV/libmpv-2.dll' -and [IO.File]::Exists("$base\Runtime\own-mpv.txt") -and [IO.File]::ReadAllText("$base\Runtime\own-mpv.txt").Contains($got)){Write-Output 'Your own MPV library is in use';continue}
  if($got -ne $hash){Write-Output "Changed $name";$bad++}
 }
}
if(!$count){Write-Output 'No manifest found'; exit 1}
$p=Start-Process -FilePath "$base\IPTVCraft.exe" -ArgumentList '--verify-runtime' -Wait -PassThru -WindowStyle Hidden
if($p.ExitCode){Write-Output 'Component check failed';$bad++}
if($bad){Write-Output "$bad problem(s). Extract a fresh ZIP and keep your Data folder."; exit 1}
Write-Output "$count files verified"
