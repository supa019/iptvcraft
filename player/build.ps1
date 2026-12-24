# Build the small mpv.exe. Load env.ps1 first. The pinned program gives its icon, version and manifest.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").Path
$old=$env:CARGO_ENCODED_RUSTFLAGS
try{
 $env:CARGO_ENCODED_RUSTFLAGS=@('-Ctarget-feature=+crt-static',"--remap-path-prefix=$root=iptvcraft") -join [char]31
 cargo.exe build --frozen --release --manifest-path "$root\player\Cargo.toml" -q
 if($LASTEXITCODE){throw 'Player build failed'}
}finally{$env:CARGO_ENCODED_RUSTFLAGS=$old}
$file="$root\target\release\mpv.exe"
& "$PSScriptRoot\resources.ps1" -From "$root\target\Player fixtures\Pinned\MPV\mpv.exe" -To $file
if([Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($file)) -match '[A-Z]:\\(Codex|Users)\\'){throw 'Local path left in the player'}
Write-Output "Player $((Get-Item -LiteralPath $file).Length) bytes"
