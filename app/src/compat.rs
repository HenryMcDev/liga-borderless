//! Modo compatibilidade: instala, na pasta de um jogo single-player, o mod `dinput8.dll` que
//! mantém a janela sem bordas por dentro do processo (veja `compat-mod/`).
//!
//! Segurança: o mod só é instalado por pedido explícito do usuário, nunca pela automação, e é
//! recusado para jogos online conhecidos e para qualquer jogo cuja pasta contenha um anti-cheat.
//! A remoção só apaga arquivos que tenham o marcador do Liga Borderless.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const PROXY: &str = "dinput8.dll";
const MARKER: &[u8] = b"LIGA-BORDERLESS-COMPAT-MOD-V1";
const MOD_X86: &[u8] = include_bytes!("../compat-mod/dist/dinput8-x86.dll");
const MOD_X64: &[u8] = include_bytes!("../compat-mod/dist/dinput8-x64.dll");
const MACHINE_X86: u16 = 0x014c;
const MACHINE_X64: u16 = 0x8664;
const ERROR_SHARING_VIOLATION: i32 = 32;

/// Executáveis de jogos online, com VAC ou anti-cheat, que nunca recebem o mod.
/// O VAC não deixa arquivos detectáveis na pasta, por isso a lista é necessária.
const ONLINE: &[&str] = &[
    "cs2", "csgo", "dota2", "tf_win64", "tf", "hl2", "left4dead2", "portal2", "insurgency",
    "dayofdefeat", "valorant", "valorant-win64-shipping", "fortniteclient-win64-shipping",
    "league of legends", "leagueclient", "overwatch", "rocketleague", "r5apex", "r5apex_dx12",
    "destiny2", "tslgame", "rainbowsix", "rainbowsix_be", "rainbowsix_vulkan", "cod", "modernwarfare",
    "blackops6", "blackops4", "blackopscoldwar", "gta5", "gta5_enhanced", "playgtav", "rdr2",
    "deadbydaylight-win64-shipping", "warframe.x64", "robloxplayerbeta", "eldenring",
    "nightreign", "dbd", "pubg", "thefinals", "marvel-win64-shipping", "eft", "escapefromtarkov",
    "rust", "rustclient", "dayz_x64", "arma3_x64", "bf2042", "bfv", "bf1", "naraka",
    "lostark", "newworld", "fallguys_client", "palworld-win64-shipping", "helldivers2",
    "deltaforce", "splitgate", "xdefiant", "hunt", "huntgame", "seaofthieves", "fifa23",
    "fc24", "fc25", "fc26", "nba2k24", "nba2k25", "mk12", "sf6", "tekken8", "gw2-64",
    "wow", "wowclassic", "ffxiv_dx11", "pso2", "bdo", "blackdesert64", "genshinimpact",
    "starrail", "zenlesszonezero", "wutheringwaves", "osu!",
];

/// Trechos de nomes de arquivos ou pastas que indicam anti-cheat na pasta do jogo.
const ANTI_CHEAT: &[&str] = &[
    "easyanticheat", "eac_launcher", "start_protected_game", "battleye", "beservice",
    "beclient", "anticheat", "anti-cheat", "anti_cheat", "punkbuster", "pnkbstr", "gameguard",
    "nprotect", "xigncode", "faceit", "equ8", "vanguard", "vgk.sys", "mhyprot", "ricochet",
    "ace-base", "acebase", "nexon game security", "hackshield", "wellbia", "xhunter",
];

/// Pastas de bibliotecas: a pasta do jogo é o primeiro nível abaixo delas.
const LIBRARIES: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\gog games\",
    r"\xboxgames\",
    r"\ea games\",
    r"\origin games\",
    r"\ubisoft game launcher\games\",
];

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

fn proxy_path(executable: &Path) -> io::Result<PathBuf> {
    executable
        .parent()
        .map(|directory| directory.join(PROXY))
        .ok_or_else(|| io::Error::other("Pasta do jogo indisponível."))
}

/// Indica se o mod do Liga Borderless está instalado ao lado do executável.
pub fn installed(executable: &Path) -> bool {
    proxy_path(executable)
        .and_then(fs::read)
        .is_ok_and(|bytes| contains(&bytes, MARKER))
}

fn refuse(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message.into())
}

fn game_root(executable: &Path) -> PathBuf {
    let text = executable.to_string_lossy().replace('/', "\\");
    let lower = text.to_lowercase();
    for library in LIBRARIES {
        if let Some(start) = lower.find(library).map(|index| index + library.len()) {
            let end = lower[start..].find('\\').map_or(lower.len(), |offset| start + offset);
            return PathBuf::from(&text[..end]);
        }
    }
    // Fora das bibliotecas conhecidas, sobe pelas pastas típicas de binários (Binaries\Win64).
    let mut root = executable.parent().map(Path::to_path_buf).unwrap_or_default();
    for _ in 0..3 {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let binary_folder = matches!(
            name.as_str(),
            "win32" | "win64" | "x86" | "x64" | "bin" | "bin32" | "bin64" | "binaries" | "shipping"
        );
        match root.parent() {
            Some(parent) if binary_folder && parent.parent().is_some() => root = parent.to_path_buf(),
            _ => break,
        }
    }
    root
}

/// Procura sinais de anti-cheat na pasta do jogo; devolve o primeiro caminho encontrado.
fn find_anti_cheat(root: &Path) -> Option<PathBuf> {
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut visited = 0;
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 60_000 {
                return None;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if ANTI_CHEAT.iter().any(|pattern| name.contains(pattern)) {
                return Some(entry.path());
            }
            if depth < 6 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push((entry.path(), depth + 1));
            }
        }
    }
    None
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

/// Lê a arquitetura e as DLLs importadas de um executável PE.
fn pe_imports(bytes: &[u8]) -> Option<(u16, Vec<String>)> {
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let header = read_u32(bytes, 0x3c)? as usize;
    if bytes.get(header..header + 4)? != b"PE\0\0" {
        return None;
    }
    let file = header + 4;
    let machine = read_u16(bytes, file)?;
    let sections = read_u16(bytes, file + 2)? as usize;
    let optional_size = read_u16(bytes, file + 16)? as usize;
    let optional = file + 20;
    let directories = match read_u16(bytes, optional)? {
        0x10b => optional + 96,
        0x20b => optional + 112,
        _ => return None,
    };
    let import_rva = read_u32(bytes, directories + 8)?;
    let section_table = optional + optional_size;
    let offset_of = |rva: u32| -> Option<usize> {
        (0..sections).find_map(|index| {
            let section = section_table + index * 40;
            let size = read_u32(bytes, section + 8)?.max(read_u32(bytes, section + 16)?);
            let address = read_u32(bytes, section + 12)?;
            let raw = read_u32(bytes, section + 20)?;
            (rva >= address && rva < address + size).then(|| (rva - address + raw) as usize)
        })
    };
    let mut names = Vec::new();
    if import_rva != 0 {
        let mut descriptor = offset_of(import_rva)?;
        loop {
            let name_rva = read_u32(bytes, descriptor + 12)?;
            if name_rva == 0 || names.len() > 4096 {
                break;
            }
            let start = offset_of(name_rva)?;
            let length = bytes.get(start..)?.iter().position(|&byte| byte == 0)?;
            names.push(String::from_utf8_lossy(&bytes[start..start + length]).to_lowercase());
            descriptor += 20;
        }
    }
    Some((machine, names))
}

fn write_atomic(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = destination
        .parent()
        .ok_or_else(|| io::Error::other("Pasta do jogo indisponível."))?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(destination).map_err(|error| error.error)?;
    Ok(())
}

fn friendly(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::PermissionDenied if error.raw_os_error().is_some() => io::Error::new(
            error.kind(),
            "O Windows negou acesso à pasta do jogo. Abra o Liga Borderless como administrador para alterar esta pasta.",
        ),
        _ if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => io::Error::new(
            error.kind(),
            "O jogo está usando o arquivo do mod. Feche o jogo e tente novamente.",
        ),
        _ => error,
    }
}

/// Instala o mod ao lado do executável, depois de todas as verificações de segurança.
pub fn install(executable: &Path) -> io::Result<()> {
    let key = executable
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ONLINE.contains(&key.as_str()) {
        return Err(refuse(
            "Bloqueado: este é um jogo online com anti-cheat. O modo compatibilidade é exclusivo para jogos single-player.",
        ));
    }
    if let Some(found) = find_anti_cheat(&game_root(executable)) {
        return Err(refuse(format!(
            "Bloqueado: a pasta do jogo contém um anti-cheat ({}). O modo compatibilidade é exclusivo para jogos single-player.",
            found.display()
        )));
    }
    let bytes = fs::read(executable)?;
    let (machine, imports) = pe_imports(&bytes)
        .ok_or_else(|| io::Error::other("O executável do jogo não pôde ser lido."))?;
    if !imports.iter().any(|name| name == PROXY) {
        return Err(io::Error::other(
            "Este jogo não carrega dinput8.dll, então o modo compatibilidade não se aplica a ele.",
        ));
    }
    let payload = match machine {
        MACHINE_X86 => MOD_X86,
        MACHINE_X64 => MOD_X64,
        _ => return Err(io::Error::other("Arquitetura do jogo não suportada.")),
    };
    let destination = proxy_path(executable)?;
    if destination.exists() && !installed(executable) {
        return Err(refuse(
            "Já existe outro dinput8.dll na pasta do jogo (provavelmente de outro mod). O Liga Borderless não vai sobrescrevê-lo.",
        ));
    }
    write_atomic(&destination, payload).map_err(friendly)
}

/// Remove o mod, apagando apenas o arquivo instalado pelo Liga Borderless.
pub fn remove(executable: &Path) -> io::Result<()> {
    let destination = proxy_path(executable)?;
    if !destination.exists() {
        return Ok(());
    }
    if !installed(executable) {
        return Err(refuse(
            "O dinput8.dll desta pasta não foi instalado pelo Liga Borderless e não será removido.",
        ));
    }
    fs::remove_file(destination).map_err(friendly)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str) -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let binaries = root.path().join("steamapps").join("common").join(name).join("Binaries").join("Win32");
        fs::create_dir_all(&binaries).unwrap();
        // Executável mínimo de 32 bits que importa dinput8.dll: usa o próprio mod como base
        // e troca o nome de importação de kernel32.dll (mesmo tamanho com o terminador) pelo do proxy.
        let mut image = MOD_X86.to_vec();
        let at = image.windows(12).position(|window| window.eq_ignore_ascii_case(b"kernel32.dll")).unwrap();
        image[at..at + 12].copy_from_slice(b"dinput8.dll\0");
        let executable = binaries.join(format!("{name}.exe"));
        fs::write(&executable, image).unwrap();
        (root, executable)
    }

    #[test]
    fn reads_architecture_and_imports() {
        let (machine, imports) = pe_imports(MOD_X64).unwrap();
        assert_eq!(machine, MACHINE_X64);
        assert!(imports.contains(&"kernel32.dll".to_string()));
        assert_eq!(pe_imports(MOD_X86).unwrap().0, MACHINE_X86);
    }

    #[test]
    fn installs_and_removes_only_its_own_file() {
        let (_root, executable) = game("Single Player Game");
        install(&executable).unwrap();
        assert!(installed(&executable));
        assert_eq!(fs::read(proxy_path(&executable).unwrap()).unwrap(), MOD_X86);
        install(&executable).unwrap(); // reinstalação substitui o próprio mod
        remove(&executable).unwrap();
        assert!(!installed(&executable));
        assert!(!proxy_path(&executable).unwrap().exists());

        fs::write(proxy_path(&executable).unwrap(), b"outro mod").unwrap();
        assert_eq!(install(&executable).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(remove(&executable).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(proxy_path(&executable).unwrap()).unwrap(), b"outro mod");
    }

    #[test]
    fn refuses_games_with_anti_cheat_anywhere_in_the_game_folder() {
        let (_root, executable) = game("Protected Game");
        let eac = game_root(&executable).join("EasyAntiCheat");
        fs::create_dir_all(&eac).unwrap();
        let error = install(&executable).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!proxy_path(&executable).unwrap().exists());
    }

    #[test]
    fn refuses_known_online_games() {
        let (_root, executable) = game("cs2");
        assert_eq!(install(&executable).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(!proxy_path(&executable).unwrap().exists());
    }

    #[test]
    fn finds_the_game_root_inside_libraries() {
        let path = Path::new(r"C:\Steam\steamapps\common\DmC Devil May Cry\Binaries\Win32\DMC-DevilMayCry.exe");
        assert_eq!(game_root(path), PathBuf::from(r"C:\Steam\steamapps\common\DmC Devil May Cry"));
        let loose = Path::new(r"D:\Jogos\Meu Jogo\Binaries\Win64\jogo.exe");
        assert_eq!(game_root(loose), PathBuf::from(r"D:\Jogos\Meu Jogo"));
    }
}
