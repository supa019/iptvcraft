$ErrorActionPreference='Stop'
$msvc='C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\MSVC\14.51.36231'
$kit='C:\Program Files (x86)\Windows Kits\10\Lib\10.0.26100.0'
$env:LIB="$msvc\lib\x64;$kit\um\x64;$kit\ucrt\x64"
$rust=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\tools\rust\bin\rustc.exe").Path
$version = & $rust -V
if ($LASTEXITCODE -or $version -notlike 'rustc 1.90.0 *') { throw "Unexpected compiler $version" }
Write-Output $version
$dir=New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot ([guid]::NewGuid().ToString()))
Push-Location -LiteralPath $dir.FullName
try {
@"
#[cfg(not(all(target_arch="x86_64", target_env="msvc", windows)))]
compile_error!("wrong target");
fn main(){println!("{}",std::env::consts::ARCH);}
#[test] fn width(){assert_eq!(usize::BITS,64);}
"@ | Set-Content -LiteralPath 'probe.rs' -Encoding ASCII
foreach($mode in 'bin','test'){
$options=@('--edition=2021','-C',"linker=$msvc\bin\Hostx64\x64\link.exe",'probe.rs','-o',"$mode.exe")
if($mode -eq 'test'){$options+='--test'}
& $rust @options
if($LASTEXITCODE){throw 'compile failed'}
& ".\$mode.exe"
if($LASTEXITCODE){throw 'run failed'}
}
} finally {
    Pop-Location
}
foreach ($name in 'probe.rs','bin.exe','test.exe','bin.pdb','test.pdb') {
    $file = Join-Path $dir.FullName $name
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
}
[IO.Directory]::Delete($dir.FullName)
