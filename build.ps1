param(
    [switch] $Offline
)

# Compila o Liga Borderless e gera, em dist\:
#   liga-borderless\                      o app solto, para testes
#   Liga-Borderless-Setup-<versão>.exe     o instalador para distribuir
$ErrorActionPreference = 'Stop'

$project = Join-Path $PSScriptRoot 'app'
$tools = Join-Path $project '.toolchain'
$localCargo = Join-Path $tools 'cargo\bin\cargo.exe'
$previousPath = $env:Path
$previousCargo = $env:CARGO_HOME
$previousRustup = $env:RUSTUP_HOME

try {
    $cargo = 'cargo'
    if (Test-Path -LiteralPath $localCargo) {
        $cargo = $localCargo
        $env:CARGO_HOME = Join-Path $tools 'cargo'
        $env:RUSTUP_HOME = Join-Path $tools 'rustup'
    }
    $mingw = @('mingw64\bin', 'msys\ucrt64\bin') |
        ForEach-Object { Join-Path $tools $_ } |
        Where-Object { Test-Path -LiteralPath (Join-Path $_ 'windres.exe') } |
        Select-Object -First 1
    if ($mingw) { $env:Path = "$mingw;$env:Path" }

    # O mod de compatibilidade (dinput8.dll de 32 e 64 bits) é embutido no executável.
    & (Join-Path $project 'compat-mod\build.ps1') -Offline:$Offline | Out-Null
    # O mod do Modo janela (32 e 64 bits) também.
    & (Join-Path $project 'window-mod\build.ps1') -Offline:$Offline | Out-Null

    $options = @('build', '--release', '--locked', '--manifest-path', (Join-Path $project 'Cargo.toml'))
    if ($Offline) { $options += '--offline' }
    & $cargo @options
    if ($LASTEXITCODE -ne 0) { throw 'Falha na compilação do Liga Borderless.' }

    $destination = Join-Path $PSScriptRoot 'dist\liga-borderless'
    New-Item -ItemType Directory -Force -Path $destination | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -Destination (Join-Path $destination 'LICENSE.txt')
    $release = Join-Path $project 'target\release'
    Copy-Item -LiteralPath (Join-Path $release 'ligaborderless.exe') -Destination (Join-Path $destination 'Liga Borderless.exe')
    $loader = Join-Path $release 'WebView2Loader.dll'
    if (Test-Path -LiteralPath $loader) {
        Copy-Item -LiteralPath $loader -Destination $destination
    }

    # Instalador: liga-setup.exe com os arquivos do app anexados ao final.
    # Formato: [executável][arquivos][índice JSON][início dos dados u64][tamanho do índice u64]["LBSETUP1"]
    $version = (Select-String -LiteralPath (Join-Path $project 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $installer = Join-Path $PSScriptRoot "dist\Liga-Borderless-Setup-$version.exe"
    $setup = Join-Path $destination '..\liga-setup-interno.exe'
    Copy-Item -LiteralPath (Join-Path $release 'liga-setup.exe') -Destination $setup -Force
    $stream = [System.IO.File]::Open($setup, [System.IO.FileMode]::Append)
    try {
        $dataStart = [uint64]$stream.Position
        $entries = @()
        foreach ($name in @('Liga Borderless.exe', 'WebView2Loader.dll', 'LICENSE.txt')) {
            $file = Join-Path $destination $name
            if (!(Test-Path -LiteralPath $file)) { continue }
            $bytes = [System.IO.File]::ReadAllBytes($file)
            $stream.Write($bytes, 0, $bytes.Length)
            $entries += [ordered]@{ name = $name; size = [uint64]$bytes.Length }
        }
        $index = [System.Text.Encoding]::UTF8.GetBytes((ConvertTo-Json -InputObject @($entries) -Compress))
        $stream.Write($index, 0, $index.Length)
        $stream.Write([BitConverter]::GetBytes($dataStart), 0, 8)
        $stream.Write([BitConverter]::GetBytes([uint64]$index.Length), 0, 8)
        $magic = [System.Text.Encoding]::ASCII.GetBytes('LBSETUP1')
        $stream.Write($magic, 0, $magic.Length)
    }
    finally {
        $stream.Dispose()
    }
    # O arquivo distribuido e o inicializador, que leva o instalador e a DLL de que ele precisa.
    # Formato: [inicializador][instalador][dll][tamanho do instalador u64][tamanho da dll u64]["LBLAUNC1"]
    Copy-Item -LiteralPath (Join-Path $release 'liga-launcher.exe') -Destination $installer -Force
    $inner = [System.IO.File]::ReadAllBytes($setup)
    $library = [System.IO.File]::ReadAllBytes($loader)
    $stream = [System.IO.File]::Open($installer, [System.IO.FileMode]::Append)
    try {
        $stream.Write($inner, 0, $inner.Length)
        $stream.Write($library, 0, $library.Length)
        $stream.Write([BitConverter]::GetBytes([uint64]$inner.Length), 0, 8)
        $stream.Write([BitConverter]::GetBytes([uint64]$library.Length), 0, 8)
        $stream.Write([System.Text.Encoding]::ASCII.GetBytes('LBLAUNC1'), 0, 8)
    }
    finally {
        $stream.Dispose()
    }
    Remove-Item -LiteralPath $setup

    # latest.json: o app instalado lê este arquivo para saber se há versão nova. Anexe à release.
    $manifest = Join-Path $PSScriptRoot 'dist\latest.json'
    $hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant()
    [System.IO.File]::WriteAllText($manifest, (ConvertTo-Json -Compress ([ordered]@{ version = $version; sha256 = $hash })))
    Get-Item -LiteralPath (Join-Path $destination 'Liga Borderless.exe'), $installer, $manifest
}
finally {
    $env:Path = $previousPath
    $env:CARGO_HOME = $previousCargo
    $env:RUSTUP_HOME = $previousRustup
}
