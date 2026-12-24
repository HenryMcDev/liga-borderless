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
/// Mod do Modo janela (`window-mod/`): o mesmo arquivo, com o nome que o jogo carrega.
const WINDOW_MARKER: &[u8] = b"LIGA-BORDERLESS-WINDOW-V1";
const WINDOW_X86: &[u8] = include_bytes!("../window-mod/dist/window-x86.dll");
const WINDOW_X64: &[u8] = include_bytes!("../window-mod/dist/window-x64.dll");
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

/// Jogos em Unreal Engine 3 recriam a própria janela e desfazem o modo sem bordas, então o
/// app já avisa sem tentar. Reconhecidos pela estrutura `Binaries\Win32` + `*Game\CookedPC*`.
fn unreal3(executable: &Path) -> bool {
    let named = |path: &Path, names: &[&str]| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| names.iter().any(|expected| name.eq_ignore_ascii_case(expected)))
    };
    let Some(platform) = executable.parent() else {
        return false;
    };
    let Some(binaries) = platform.parent() else {
        return false;
    };
    let Some(root) = binaries.parent() else {
        return false;
    };
    named(platform, &["Win32", "Win64"])
        && named(binaries, &["Binaries"])
        && fs::read_dir(root).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.file_name().to_string_lossy().to_lowercase().ends_with("game")
                    && ["CookedPC", "CookedPCConsole"]
                        .iter()
                        .any(|cooked| entry.path().join(cooked).is_dir())
            })
        })
}

/// O jogo só fica sem bordas com o mod, e o mod pode ser instalado nele.
pub fn needed(executable: &Path) -> bool {
    unreal3(executable) && check(executable).is_ok()
}

/// Bibliotecas gráficas e de controle que jogos usam e programas comuns quase nunca importam.
const GAME_IMPORTS: &[&str] = &[
    "d3d8.dll", "d3d9.dll", "d3d10.dll", "d3d11.dll", "d3d12.dll", "ddraw.dll", "opengl32.dll",
    "vulkan-1.dll", "dinput.dll", "dinput8.dll", "xinput1_3.dll", "xinput1_4.dll",
    "xinput9_1_0.dll", "unityplayer.dll", "sdl2.dll", "sdl3.dll",
];

/// Palpite para sugerir um programa aberto como jogo; a decisão continua sendo da pessoa.
pub fn looks_like_game(executable: &Path) -> bool {
    let lower = executable.to_string_lossy().to_lowercase().replace('/', "\\");
    if lower.contains(r"\windows\") || lower.contains(r"\windowsapps\microsoft.") {
        return false;
    }
    // Executáveis enormes não são lidos inteiros só para um palpite.
    if fs::metadata(executable).map_or(true, |file| file.len() > 256 * 1024 * 1024) {
        return false;
    }
    fs::read(executable)
        .ok()
        .and_then(|bytes| pe_imports(&bytes))
        .is_some_and(|(_, imports)| {
            imports.iter().any(|name| GAME_IMPORTS.contains(&name.as_str()))
        })
}

/// O mod pode ser instalado neste jogo, mesmo que ele não precise.
pub fn available(executable: &Path) -> bool {
    check(executable).is_ok()
}

/// Versão do DirectX que o executável carrega, para distinguir versões do mesmo jogo.
pub fn graphics(executable: &Path) -> Option<&'static str> {
    if fs::metadata(executable).map_or(true, |file| file.len() > 256 * 1024 * 1024) {
        return None;
    }
    let (_, imports) = pe_imports(&fs::read(executable).ok()?)?;
    [
        ("d3d12.dll", "DX12"),
        ("d3d11.dll", "DX11"),
        ("d3d10.dll", "DX10"),
        ("d3d9.dll", "DX9"),
        ("d3d8.dll", "DX8"),
    ]
    .into_iter()
    .find(|(library, _)| imports.iter().any(|name| name == library))
    .map(|(_, label)| label)
}

/// Nomes com que o Modo janela entra neste jogo: `d3d9.dll` no DirectX 9 e, nos que criam a
/// tela pela DXGI, `dinput8.dll` (só se o jogo já carregar esse arquivo).
fn window_files(imports: &[String]) -> Vec<&'static str> {
    let imports = |library: &str| imports.iter().any(|name| name == library);
    let mut files = Vec::new();
    if imports("d3d9.dll") {
        files.push("d3d9.dll");
    }
    if imports("dxgi.dll") && imports(PROXY) {
        files.push(PROXY);
    }
    files
}

fn window_mod(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| contains(&bytes, WINDOW_MARKER))
}

/// Verificações do Modo janela; devolve o mod da arquitetura do jogo e onde ele deve ficar.
fn window_check(executable: &Path) -> io::Result<(&'static [u8], Vec<PathBuf>)> {
    let (machine, imports) = safe_to_modify(executable)?;
    let files = window_files(&imports);
    if files.is_empty() {
        return Err(io::Error::other("O Modo janela não se aplica a este jogo."));
    }
    let payload = match machine {
        MACHINE_X86 => WINDOW_X86,
        MACHINE_X64 => WINDOW_X64,
        _ => return Err(io::Error::other("Arquitetura do jogo não suportada.")),
    };
    let paths: Vec<PathBuf> = files.iter().map(|file| executable.with_file_name(file)).collect();
    if let Some(taken) = paths.iter().find(|path| path.exists() && !window_mod(path)) {
        return Err(refuse(format!(
            "Já existe outro arquivo em {} (de outro mod). O Liga Borderless não vai sobrescrevê-lo.",
            taken.display()
        )));
    }
    Ok((payload, paths))
}

/// `None` quando o Modo janela não se aplica; senão, os arquivos que este executável usa.
pub fn window_targets(executable: &Path) -> Option<Vec<PathBuf>> {
    window_check(executable).ok().map(|(_, paths)| paths)
}

/// Só olha os arquivos deste executável: outra versão do jogo na mesma pasta tem os dela.
pub fn window_installed(targets: &[PathBuf]) -> bool {
    targets.iter().all(|path| window_mod(path))
}

pub fn window_install(executable: &Path) -> io::Result<()> {
    let (payload, paths) = window_check(executable)?;
    for path in paths {
        write_atomic(&path, payload)?;
    }
    Ok(())
}

/// Remove só os arquivos do Modo janela que este executável usa: outra versão do jogo na mesma
/// pasta mantém o dela.
pub fn window_remove(executable: &Path) -> io::Result<()> {
    let bytes = fs::read(executable)?;
    let (_, imports) = pe_imports(&bytes)
        .ok_or_else(|| io::Error::other("O executável do jogo não pôde ser lido."))?;
    for file in window_files(&imports) {
        let path = executable.with_file_name(file);
        if window_mod(&path) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Argumento com que o app se reabre como administrador só para mexer no mod de um jogo.
pub const ELEVATED_ARGUMENT: &str = "--window-mode";

fn window_change(executable: &Path, install: bool) -> io::Result<()> {
    if install {
        window_install(executable)
    } else {
        window_remove(executable)
    }
}

/// Liga ou desliga o Modo janela. Se o Windows negar a pasta (Program Files, por exemplo),
/// pede a permissão de administrador só para essa operação.
pub fn window_set(executable: &Path, install: bool) -> io::Result<()> {
    // As recusas do app (jogo online, arquivo de outro mod) saem antes: não se elevam.
    if install {
        window_check(executable)?;
    }
    match window_change(executable, install) {
        // Só o tipo importa: o erro da gravação temporária chega sem o código do Windows.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => elevate(executable, install),
        result => result.map_err(friendly),
    }
}

/// O lado elevado: devolve o código de saída do processo.
pub fn run_elevated(arguments: &[std::ffi::OsString]) -> i32 {
    let [action, executable] = arguments else {
        return 2;
    };
    let install = match action.to_str() {
        Some("on") => true,
        Some("off") => false,
        _ => return 2,
    };
    i32::from(window_change(Path::new(executable), install).is_err())
}

fn elevate(executable: &Path, install: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
    };
    let wide = |text: &std::ffi::OsStr| text.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide("runas".as_ref());
    let program = wide(std::env::current_exe()?.as_os_str());
    // Caminhos do Windows não têm aspas, então elas bastam para proteger os espaços.
    let action = if install { "on" } else { "off" };
    let parameters = wide(
        format!("{ELEVATED_ARGUMENT} {action} \"{}\"", executable.display()).as_ref(),
    );
    // SAFETY: a estrutura zerada é válida e os textos vivem até o fim da chamada.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = program.as_ptr();
        info.lpParameters = parameters.as_ptr();
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err(refuse("A permissão de administrador não foi concedida. Nada foi alterado."));
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if code != 0 {
            return Err(io::Error::other(
                "Não foi possível alterar a pasta do jogo. Feche o jogo e tente novamente.",
            ));
        }
    }
    Ok(())
}

/// Recusa jogos online e com anti-cheat; devolve a arquitetura e as DLLs importadas.
fn safe_to_modify(executable: &Path) -> io::Result<(u16, Vec<String>)> {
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
    pe_imports(&bytes).ok_or_else(|| io::Error::other("O executável do jogo não pôde ser lido."))
}

/// Verificações do Modo compatibilidade; devolve o mod da arquitetura do jogo.
fn check(executable: &Path) -> io::Result<&'static [u8]> {
    let (machine, imports) = safe_to_modify(executable)?;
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
    if proxy_path(executable)?.exists() && !installed(executable) {
        return Err(refuse(
            "Já existe outro dinput8.dll na pasta do jogo (provavelmente de outro mod). O Liga Borderless não vai sobrescrevê-lo.",
        ));
    }
    Ok(payload)
}

/// Instala o mod ao lado do executável, depois de todas as verificações de segurança.
pub fn install(executable: &Path) -> io::Result<()> {
    let payload = check(executable)?;
    write_atomic(&proxy_path(executable)?, payload).map_err(friendly)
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
    fn suggests_programs_that_use_game_libraries() {
        let (_root, executable) = game("Jogo Solto");
        assert!(looks_like_game(&executable));
        fs::write(&executable, MOD_X86).unwrap(); // importa só bibliotecas do sistema
        assert!(!looks_like_game(&executable));
    }

    #[test]
    fn only_unreal3_games_need_the_mod_up_front() {
        let (_root, executable) = game("Single Player Game");
        assert!(!needed(&executable));
        let root = game_root(&executable);
        fs::create_dir_all(root.join("SingleGame").join("CookedPCConsole")).unwrap();
        assert!(needed(&executable));
        fs::create_dir_all(root.join("BattlEye")).unwrap();
        assert!(!needed(&executable));
    }

    #[test]
    fn window_mode_follows_the_directx_version_and_keeps_foreign_files() {
        let (_root, executable) = game("Jogo DirectX 9");
        let mut image = fs::read(&executable).unwrap();
        // A importação fica onde o MOD_X86 tinha kernel32.dll.
        let at = MOD_X86.windows(12).position(|window| window.eq_ignore_ascii_case(b"kernel32.dll")).unwrap();
        image[at..at + 12].copy_from_slice(b"d3d9.dll\0\0\0\0");
        fs::write(&executable, image).unwrap();
        let library = executable.with_file_name("d3d9.dll");

        assert_eq!(graphics(&executable), Some("DX9"));
        assert!(!window_installed(&window_targets(&executable).unwrap()));
        window_install(&executable).unwrap();
        assert!(window_installed(&window_targets(&executable).unwrap()));
        // O dinput8.dll de outra versão na mesma pasta não liga a chave desta.
        let targets = window_targets(&executable).unwrap();
        fs::write(executable.with_file_name(PROXY), WINDOW_X86).unwrap();
        fs::remove_file(&library).unwrap();
        assert!(!window_installed(&targets));
        window_install(&executable).unwrap();
        window_remove(&executable).unwrap();
        assert!(!library.exists());

        fs::write(&library, b"outro mod").unwrap();
        assert_eq!(window_targets(&executable), None);
        assert!(window_install(&executable).is_err());
        window_remove(&executable).unwrap();
        assert_eq!(fs::read(&library).unwrap(), b"outro mod");
    }

    #[test]
    fn window_mode_is_refused_for_online_games() {
        let (_root, executable) = game("cs2");
        assert_eq!(window_targets(&executable), None);
        assert_eq!(window_install(&executable).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn finds_the_game_root_inside_libraries() {
        let path = Path::new(r"C:\Steam\steamapps\common\DmC Devil May Cry\Binaries\Win32\DMC-DevilMayCry.exe");
        assert_eq!(game_root(path), PathBuf::from(r"C:\Steam\steamapps\common\DmC Devil May Cry"));
        let loose = Path::new(r"D:\Jogos\Meu Jogo\Binaries\Win64\jogo.exe");
        assert_eq!(game_root(loose), PathBuf::from(r"D:\Jogos\Meu Jogo"));
    }
}
