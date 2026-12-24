# Build the shipped shell without local folder names and without the panels of debug builds. Load env.ps1 first.
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").Path
$old=$env:CARGO_ENCODED_RUSTFLAGS
node.exe "$root\checks\angular.cjs" --release
if($LASTEXITCODE){throw 'Staging failed'}
try{
 $env:CARGO_ENCODED_RUSTFLAGS=@("--remap-path-prefix=$root\toolchain\home\registry\src=crates","--remap-path-prefix=$root=iptvcraft") -join [char]31
 cargo.exe build --frozen --profile candidate --manifest-path "$root\shell\Cargo.toml" -q
 if($LASTEXITCODE){throw 'Candidate build failed'}
}finally{
 $env:CARGO_ENCODED_RUSTFLAGS=$old
 # The debug builds need their panels back.
 node.exe "$root\checks\angular.cjs"
 if($LASTEXITCODE){throw 'Staging failed'}
}
$file="$root\target\candidate\iptvcraft-shell.exe"
$text=[Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($file))
if($text -match '[A-Z]:\\(Codex|Users)\\'){throw 'Local path left in the shell'}
Write-Output "Shell $((Get-Item -LiteralPath $file).Length) bytes"
