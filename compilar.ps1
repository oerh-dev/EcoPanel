# Compila EcoPanel y crea dist\EcoPanel-Instalador.exe
# Requisitos: Rust (MSVC) e Inno Setup 7
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$destino = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }

# Rust guarda en el ejecutable las rutas del codigo. Se cambian por nombres neutros para no
# publicar el usuario de Windows. Si coinciden varias, manda la ultima.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rutas = [ordered]@{ $env:USERPROFILE = 'usuario'; $cargoHome = 'cargo'; $PSScriptRoot = 'ecopanel'; $destino = 'target' }
$opciones = foreach ($r in $rutas.Keys) {
    "--remap-path-prefix=$r=$($rutas[$r])"
    "--remap-path-prefix=$($r.Replace('\', '/'))=$($rutas[$r])"
}
$antes = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = $opciones -join [char]0x1f
cargo build --release
$codigo = $LASTEXITCODE
$env:CARGO_ENCODED_RUSTFLAGS = $antes
if ($codigo) { exit $codigo }

# Comprueba que no quede ninguna.
$bytes = [IO.File]::ReadAllBytes("$destino\release\ecopanel.exe")
foreach ($cod in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
    if ($cod.GetString($bytes) -match "[\\/]Users[\\/]+$([regex]::Escape($env:USERNAME))\b") { throw 'El ejecutable todavia contiene rutas de tu usuario' }
}
$iscc = "$env:ProgramFiles\Inno Setup 7\ISCC.exe"
if (-not (Test-Path $iscc)) { throw "No encuentro Inno Setup 7 en $iscc" }
& $iscc /Q "/DExe=$destino\release\ecopanel.exe" installer\EcoPanel.iss
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Get-Item dist\EcoPanel-Instalador.exe | Select-Object FullName, Length
