$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml"

$klasor = New-Item -ItemType Directory -Force "$PSScriptRoot\plugin\bin"
$hedef = Join-Path $klasor 'santral.exe'
Get-ChildItem $klasor -Filter '*.eski' | Remove-Item -ErrorAction SilentlyContinue
if (Test-Path $hedef) { Move-Item $hedef "$hedef.$([DateTime]::Now.Ticks).eski" }
Copy-Item "$PSScriptRoot\target\release\santral.exe" $hedef
Write-Output "Hazır: $hedef"
