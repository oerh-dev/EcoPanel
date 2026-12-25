# Compila EcoPanel y crea dist\EcoPanel-Instalador.exe
# Requisitos: Rust (MSVC) e Inno Setup 7
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$destino = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
$iscc = "$env:ProgramFiles\Inno Setup 7\ISCC.exe"
if (-not (Test-Path $iscc)) { throw "No encuentro Inno Setup 7 en $iscc" }
& $iscc /Q "/DExe=$destino\release\ecopanel.exe" installer\EcoPanel.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Get-Item dist\EcoPanel-Instalador.exe | Select-Object FullName, Length
