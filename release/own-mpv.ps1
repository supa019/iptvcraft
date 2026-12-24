# Allow the file Runtime\MPV\libmpv-2.dll that is there now, also if it is not the one of the package.
param([switch]$Yes)
$ErrorActionPreference='Stop'
$base=Split-Path -Parent $PSScriptRoot
$dll="$base\Runtime\MPV\libmpv-2.dll";$list="$base\Runtime\own-mpv.txt"
if(![IO.File]::Exists($dll)){Write-Output 'Copy your libmpv-2.dll to Runtime\MPV first.'; exit 1}
$bytes=[IO.File]::ReadAllBytes($dll)
$pe=if($bytes.Length -gt 4096){[BitConverter]::ToInt32($bytes,60)}else{0}
if($pe -le 0 -or $pe -gt $bytes.Length-6 -or $bytes[0] -ne 77 -or $bytes[1] -ne 90 -or [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664){Write-Output 'This is not a library for 64-bit Windows (x64).'; exit 1}
$sha=[Security.Cryptography.SHA256]::Create()
$sum=[BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-','').ToLower()
$row=[IO.File]::ReadAllLines("$base\Manifest.tsv")|Where-Object{$_.EndsWith("`tRuntime/MPV/libmpv-2.dll")}
if($row -and $row.Split("`t")[0] -eq $sum){
 if([IO.File]::Exists($list)){[IO.File]::Delete($list)}
 Write-Output 'This is the original MPV library of IPTVCraft. Nothing to allow.'; exit 0
}
Write-Output 'This MPV library is not from IPTVCraft. Allow it only if you made it or trust its source.'
Write-Output "SHA-256 $sum"
if(!$Yes -and (Read-Host 'Use it with IPTVCraft? (y/n)') -ne 'y'){Write-Output 'Nothing changed'; exit 1}
[IO.File]::WriteAllText($list,"$sum`r`n")
$p=Start-Process -FilePath "$base\IPTVCraft.exe" -ArgumentList '--verify-runtime' -Wait -PassThru -WindowStyle Hidden
if($p.ExitCode){[IO.File]::Delete($list);Write-Output 'Another file of the app is changed. Run Verify files.cmd.'; exit 1}
Write-Output 'IPTVCraft now uses your MPV library.'
