#Requires -Version 5.1
<#
.SYNOPSIS
    Cria um zip de release do linkedin-auto-apply.

.DESCRIPTION
    Compila em modo release (salvo -SkipBuild) e empacota o executável, o
    README e os ficheiros de exemplo em dist/. Nunca inclui config.json,
    profile.json nem pending_questions.json (podem conter dados pessoais).

.EXAMPLE
    ./scripts/package.ps1

.EXAMPLE
    ./scripts/package.ps1 -SkipBuild
#>
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    if (-not $SkipBuild) {
        Write-Host 'A compilar em modo release...'
        & cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release falhou (exit $LASTEXITCODE)."
        }
    }

    $exe = Join-Path $root 'target\release\linkedin-auto-apply.exe'
    if (-not (Test-Path $exe)) {
        throw "Executável não encontrado: $exe. Corra sem -SkipBuild."
    }

    $manifest = Get-Content -Raw (Join-Path $root 'Cargo.toml')
    $match = [regex]::Match($manifest, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) {
        throw 'Não foi possível ler a versão do Cargo.toml.'
    }
    $version = $match.Groups[1].Value
    $name = "linkedin-auto-apply-v$version-windows-x64"
    $dist = Join-Path $root 'dist'
    $stage = Join-Path $dist $name
    $zip = Join-Path $dist "$name.zip"

    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item $exe $stage
    foreach ($file in @('README.md', 'config.example.json', 'profile.example.json')) {
        $source = Join-Path $root $file
        if (Test-Path $source) { Copy-Item $source $stage }
    }

    @"
linkedin-auto-apply $version (Windows x64)
==========================================

1. Copie config.example.json para config.json e profile.example.json para
   profile.json (na mesma pasta do executável).
2. Abra linkedin-auto-apply.exe e preencha os seus dados na UI.
3. Mantenha dry_run = true na primeira execução e confirme o fluxo.
4. Leia o README.md antes de ativar o envio real.

Automação viola os Termos de Uso do LinkedIn. Use por sua conta e risco.
"@ | Set-Content -Path (Join-Path $stage 'LEIA-ME.txt') -Encoding UTF8

    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force

    $size = [math]::Round((Get-Item $zip).Length / 1MB, 2)
    Write-Host "Pacote criado: $zip ($size MB)"
}
finally {
    Pop-Location
}
