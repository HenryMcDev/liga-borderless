param([switch] $Offline)

# Compila o mod de compatibilidade (proxy de dinput8.dll) em 32 e 64 bits e copia para dist\.
# O mod é no_std: as funções do Windows são importadas via raw-dylib e o link usa o GNU ld
# do MinGW local nas emulações i386pe/i386pep, sem depender de CRT ou toolchain i686 hospedeiro.
$ErrorActionPreference = 'Stop'
$crate = $PSScriptRoot
$tools = Join-Path (Split-Path $crate -Parent) '.toolchain'
$cargo = Join-Path $tools 'cargo\bin\cargo.exe'
$linker = Join-Path $tools 'mingw64\bin\ld.exe'
if (!(Test-Path -LiteralPath $cargo)) { $cargo = 'cargo' } else {
    $env:CARGO_HOME = Join-Path $tools 'cargo'
    $env:RUSTUP_HOME = Join-Path $tools 'rustup'
}
if (!(Test-Path -LiteralPath $linker)) { throw "GNU ld não encontrado em $linker." }

# O rustc sempre pede as bibliotecas do MinGW no link; o mod não usa nenhuma delas.
$stubs = Join-Path $crate 'target\stubs'
New-Item -ItemType Directory -Force -Path $stubs | Out-Null
foreach ($name in 'msvcrt', 'mingwex', 'mingw32', 'gcc', 'gcc_eh', 'gcc_s', 'pthread', 'user32', 'kernel32', 'advapi32', 'ntdll', 'userenv', 'ws2_32', 'synchronization', 'bcrypt') {
    [IO.File]::WriteAllBytes((Join-Path $stubs "lib$name.a"), [Text.Encoding]::ASCII.GetBytes("!<arch>`n"))
}

$dist = Join-Path $crate 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$targets = @(
    @{ Triple = 'i686-pc-windows-gnu'; Entry = '_DllMain@12'; Output = 'dinput8-x86.dll' },
    @{ Triple = 'x86_64-pc-windows-gnu'; Entry = 'DllMain'; Output = 'dinput8-x64.dll' }
)
$previous = $env:RUSTFLAGS
$previousPath = $env:Path
# raw-dylib em alvos GNU gera as bibliotecas de importação com o dlltool do binutils.
$env:Path = "$(Split-Path $linker -Parent);$env:Path"
try {
    foreach ($target in $targets) {
        $env:RUSTFLAGS = "--cfg windows_raw_dylib -C linker-flavor=ld -C linker=$linker -L native=$stubs -C link-arg=--entry=$($target.Entry) -C link-arg=--kill-at -C link-arg=--enable-stdcall-fixup -C link-arg=--no-insert-timestamp"
        $options = @('build', '--release', '--locked', '--target', $target.Triple, '--manifest-path', (Join-Path $crate 'Cargo.toml'))
        if ($Offline) { $options += '--offline' }
        & $cargo @options
        if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar o mod de compatibilidade ($($target.Triple))." }
        Copy-Item -LiteralPath (Join-Path $crate "target\$($target.Triple)\release\dinput8.dll") -Destination (Join-Path $dist $target.Output) -Force
    }
}
finally {
    $env:RUSTFLAGS = $previous
    $env:Path = $previousPath
}
Get-ChildItem -LiteralPath $dist -Filter 'dinput8-*.dll'
