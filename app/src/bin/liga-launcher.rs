//! Arquivo que o usuário baixa. O instalador precisa da `WebView2Loader.dll` ao lado dele
//! para abrir; este inicializador não depende dela: extrai os dois para uma pasta
//! temporária nova, executa o instalador de lá e apaga a pasta no fim.
//!
//! Formato, montado pelo `build.ps1`:
//! `[inicializador][instalador][dll][tamanho do instalador: u64][tamanho da dll: u64]["LBLAUNC1"]`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const MAGIC: &[u8; 8] = b"LBLAUNC1";
const SETUP: &str = "Liga-Borderless-Setup.exe";
const LOADER: &str = "WebView2Loader.dll";

fn extract(package: &Path, folder: &Path) -> io::Result<()> {
    let broken = || io::Error::other("Pacote corrompido. Baixe o instalador de novo.");
    let mut source = fs::File::open(package)?;
    let length = source.metadata()?.len();
    source.seek(SeekFrom::Start(length.checked_sub(24).ok_or_else(broken)?))?;
    let mut trailer = [0u8; 24];
    source.read_exact(&mut trailer)?;
    if &trailer[16..] != MAGIC {
        return Err(broken());
    }
    let setup = u64::from_le_bytes(trailer[..8].try_into().unwrap());
    let loader = u64::from_le_bytes(trailer[8..16].try_into().unwrap());
    let start = setup
        .checked_add(loader)
        .and_then(|total| (length - 24).checked_sub(total))
        .ok_or_else(broken)?;
    source.seek(SeekFrom::Start(start))?;
    for (name, size) in [(SETUP, setup), (LOADER, loader)] {
        io::copy(&mut (&mut source).take(size), &mut fs::File::create(folder.join(name))?)?;
    }
    Ok(())
}

fn run() -> io::Result<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    let folder = std::env::temp_dir().join(format!("liga-borderless-run-{}-{stamp}", std::process::id()));
    // `create_dir` falha se a pasta já existir: nada que estava lá é carregado.
    fs::create_dir(&folder)?;
    let result = extract(&std::env::current_exe()?, &folder).and_then(|()| {
        Command::new(folder.join(SETUP))
            .args(std::env::args_os().skip(1))
            .current_dir(&folder)
            .status()
            .map(|_| ())
    });
    // O Windows pode demorar um instante para liberar os arquivos.
    for _ in 0..20 {
        if fs::remove_dir_all(&folder).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    result
}

fn main() {
    if let Err(error) = run() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let message = wide(&format!("Não foi possível abrir o instalador.\n{error}"));
        let title = wide("Liga Borderless");
        unsafe { MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    }
}
