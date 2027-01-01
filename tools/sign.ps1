param([string]$Zip,[switch]$Initialize)
$ErrorActionPreference = 'Stop'
$vault = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'ImageZipMerger-Signing'
$path = Join-Path $vault 'release-ed25519.dpapi'
if ($Initialize) {
    if ((Test-Path $path) -or (Test-Path "$PSScriptRoot\..\src\update.pub")) {throw 'Signing identity already exists'}
    New-Item -ItemType Directory -Force $vault | Out-Null
    $seed = [Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
    $sealed = [Security.Cryptography.ProtectedData]::Protect($seed,$null,'CurrentUser')
    $stream = [IO.File]::Open($path,'CreateNew','Write','None')
    try {$stream.Write($sealed,0,$sealed.Length)} finally {$stream.Dispose()}
    $Zip = '--init'
} else {
    $Zip = (Resolve-Path -LiteralPath $Zip).Path
}
$seed = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($path),$null,'CurrentUser')
try {
    [Convert]::ToHexString($seed) | cargo run --quiet --release --locked --manifest-path "$PSScriptRoot\..\Cargo.toml" --example sign -- $Zip
    if ($LASTEXITCODE -ne 0) {throw 'Signing failed'}
} finally {[Array]::Clear($seed,0,$seed.Length)}
