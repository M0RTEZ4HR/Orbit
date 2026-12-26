[CmdletBinding()]
param([switch]$Ui,[switch]$InstalledCli)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path $PSScriptRoot -Parent)
function Invoke-OrbitTool {
    param([string]$Command, [string[]]$Arguments)
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Command failed with exit code $LASTEXITCODE" }
}
$meta = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$target = $meta.target_directory
Invoke-OrbitTool cargo @('fmt','--all','--','--check')
Invoke-OrbitTool cargo @('clippy','--all-targets','--locked','--','-D','warnings')
Invoke-OrbitTool cargo @('test','--locked')
$fixture = Join-Path $target 'orbit-fixture.exe'
Invoke-OrbitTool rustc @('--edition=2024','checks/mock.rs','-o',$fixture)
$prior = $env:CODEX_CLI_PATH
try {
    $env:CODEX_CLI_PATH = $fixture
    Invoke-OrbitTool cargo @('test','--locked','offline_transport','--','--ignored')
} finally {
    $env:CODEX_CLI_PATH = $prior
}
$fakeDesktop = Join-Path $target 'orbit-desktop-fixture.exe'
Invoke-OrbitTool rustc @('--edition=2024','checks/desktop.rs','-o',$fakeDesktop)
$priorDesktop = $env:ORBIT_TEST_DESKTOP
try {
    $env:ORBIT_TEST_DESKTOP = $fakeDesktop
    Invoke-OrbitTool cargo @('test','--locked','desktop_flow_','--','--ignored')
} finally {
    $env:ORBIT_TEST_DESKTOP = $priorDesktop
}
if ($InstalledCli) { Invoke-OrbitTool cargo @('test','--locked','installed_codex','--','--ignored') }
$priorFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $cargoRoot = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static'
        # rustc applies the last matching prefix. Keep nested build roots more specific.
        "--remap-path-prefix=$HOME=home"
        "--remap-path-prefix=$target=target"
        "--remap-path-prefix=$($PWD.Path)=orbit"
        "--remap-path-prefix=$cargoRoot=cargo"
    ) -join [char]31
    Invoke-OrbitTool cargo @('build','--release','--locked')
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $priorFlags
}
$exe = Join-Path $target 'release\Orbit.exe'
$bytes = [IO.File]::ReadAllBytes($exe)
foreach ($encoding in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode)) {
    $strings = $encoding.GetString($bytes)
    if ($strings -match '(?i)[A-Z]:[\\/]Users[\\/]|/home/|home[\\/](Downloads|Documents|Desktop)[\\/]|\.work-rust[\\/]') {
        throw 'Local build path found in portable executable'
    }
}
$proc = Start-Process -FilePath $exe -ArgumentList '--self-test' -WindowStyle Hidden -Wait -PassThru
if ($proc.ExitCode -ne 0) { throw 'Isolated self-test failed' }
if ($Ui) { & "$PSScriptRoot\..\checks\ui.ps1" -Exe $exe -OutDir $target }
$dist = Join-Path $PWD 'dist'
New-Item -ItemType Directory -Path $dist -Force | Out-Null
Copy-Item -LiteralPath $exe,'LICENSE','THIRD-PARTY-NOTICES.txt','QUICKSTART.txt' -Destination $dist -Force
$hash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  Orbit.exe" | Set-Content -LiteralPath "$dist\SHA256SUMS.txt" -Encoding ascii
Get-Item "$dist\Orbit.exe" | Select-Object FullName,Length
