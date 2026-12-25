//! Arquivos arrastados para a janela: `.exe`, atalho do Windows (`.lnk`) e atalho de loja
//! (`.url`). Daqui sai a origem do atalho: o executável e, quando for de loja, o jogo instalado.

use crate::installed::InstalledGame;
use std::{
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
};
use windows_sys::{
    core::GUID,
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{Common::ITEMIDLIST, SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING},
    },
};

/// Programas que só abrem outra coisa: um atalho para eles vale pelo que vai nos argumentos.
const LAUNCHERS: &[&str] = &[
    "steam", "epicgameslauncher", "galaxyclient", "upc", "ubisoftconnect", "battle.net",
    "battle.net launcher", "ealauncher", "eadesktop", "origin", "explorer", "cmd", "powershell",
    "rundll32", "liga borderless", "hydra", "hydra neo", "hydralauncher",
];

#[derive(Default)]
pub struct Target {
    /// Nome do arquivo arrastado, que num atalho costuma ser o nome do jogo.
    pub name: String,
    pub executable: Option<PathBuf>,
    link: String,
    arguments: String,
    /// `Pacote!App`, nos atalhos de jogos da Xbox e da Microsoft Store.
    app_id: Option<String>,
}

impl Target {
    /// O executável é o do próprio jogo, e não um launcher ou programa do sistema.
    pub fn game_executable(&self) -> Option<&Path> {
        let executable = self.executable.as_deref()?;
        let stem = executable.file_stem()?.to_string_lossy().to_lowercase();
        (!LAUNCHERS.contains(&stem.as_str()) && executable.is_file()).then_some(executable)
    }

    /// Identificador do jogo na loja, como o catálogo de instalados usa.
    fn store_id(&self) -> Option<String> {
        let digits = |text: &str| {
            let value: String = text.chars().take_while(char::is_ascii_digit).collect();
            (!value.is_empty()).then_some(value)
        };
        let link = self.link.to_lowercase().replace("%3a", ":");
        let arguments = self.arguments.to_lowercase();
        let after = |text: &str, marker: &str| {
            text.find(marker).map(|at| text[at + marker.len()..].to_owned())
        };
        for marker in ["steam://rungameid/", "steam://run/"] {
            if let Some(id) = after(&link, marker).or_else(|| after(&arguments, marker)) {
                return digits(&id).map(|id| format!("steam:{id}"));
            }
        }
        if let Some(id) = after(&arguments, "-applaunch ") {
            return digits(id.trim_start()).map(|id| format!("steam:{id}"));
        }
        if let Some(id) = after(&link, "uplay://launch/") {
            return digits(&id).map(|id| format!("ubisoft:{id}"));
        }
        if let Some(rest) = after(&link, "com.epicgames.launcher://apps/") {
            let app = rest.split('?').next()?.rsplit(':').next()?.trim_end_matches('/');
            return (!app.is_empty()).then(|| format!("epic:{app}"));
        }
        after(&arguments, "/gameid=").and_then(|id| digits(&id)).map(|id| format!("gog:{id}"))
    }

    /// O jogo instalado de onde o atalho veio: pelo identificador da loja, pela pasta do
    /// executável ou, se o atalho abre um launcher, pelo nome.
    pub fn installed_game<'a>(&self, games: &'a [InstalledGame]) -> Option<&'a InstalledGame> {
        if let Some(app) = &self.app_id {
            let wanted = format!(r"\{app}").to_lowercase();
            return games.iter().find(|game| {
                game.launch.as_deref().is_some_and(|link| link.to_lowercase().ends_with(&wanted))
            });
        }
        if let Some(id) = self.store_id() {
            // Atalho de loja só vale para o jogo que ele indica.
            return games.iter().find(|game| game.id == id);
        }
        if let Some(executable) = self.game_executable() {
            let executable = key(executable);
            return games
                .iter()
                .filter(|game| executable.starts_with(&format!("{}\\", key(&game.directory))))
                .max_by_key(|game| key(&game.directory).len());
        }
        let simple = |text: &str| -> String {
            text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
        };
        let name = simple(&self.name);
        games.iter().find(|game| !name.is_empty() && simple(&game.title) == name)
    }
}

fn key(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn is_exe(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

pub fn read(path: &Path) -> Option<Target> {
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    let mut name = path.file_stem()?.to_string_lossy().into_owned();
    for suffix in [" - Atalho", " - Shortcut"] {
        if let Some(clean) = name.strip_suffix(suffix) {
            name = clean.to_owned();
        }
    }
    let mut target = Target { name, ..Target::default() };
    match extension.as_str() {
        "exe" => target.executable = path.is_file().then(|| path.to_owned()),
        "lnk" => {
            let (executable, arguments, shell_name) = shell_link(path)?;
            target.app_id = app_id(&shell_name).or_else(|| app_id(&arguments));
            target.executable = is_exe(&executable).then_some(executable);
            target.arguments = arguments;
        }
        "url" => {
            if fs::metadata(path).ok()?.len() > 64 * 1024 {
                return None;
            }
            let bytes = fs::read(path).ok()?;
            let text = if bytes.starts_with(&[0xff, 0xfe]) {
                let units: Vec<u16> = bytes[2..]
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let field = |name: &str| {
                text.lines().find_map(|line| line.trim().strip_prefix(name)).map(str::to_owned)
            };
            target.link = field("URL=")?;
            // Atalhos de loja (Epic, por exemplo) guardam o executável do jogo no ícone. Vale
            // mesmo quando o catálogo da loja não existe neste computador.
            target.executable = field("IconFile=")
                .map(PathBuf::from)
                .filter(|icon| is_exe(icon) && icon.is_file())
                .map(game_behind);
        }
        _ => return None,
    }
    // Atalho do Hydra: o jogo é o que está no banco dele, não o ícone nem o próprio Hydra.
    if let Some((shop, id)) = crate::hydra::link_target(&target.link)
        .or_else(|| crate::hydra::link_target(&target.arguments))
    {
        target.executable = crate::hydra::find(&shop, &id).map(|game| game.executable);
        if target.executable.is_none() {
            return None;
        }
        target.link.clear();
        target.arguments.clear();
    }
    Some(target)
}

/// `Pacote_editor!App` dentro de um nome do Shell ou de `shell:AppsFolder\...`.
fn app_id(text: &str) -> Option<String> {
    let last = text.trim().trim_matches('"').rsplit('\\').next()?;
    let (package, app) = last.split_once('!')?;
    (package.contains('_') && !package.contains(' ') && !app.is_empty()).then(|| last.to_owned())
}

/// Alguns atalhos apontam para um inicializador (Fortnite, por exemplo). Quem abre a janela é
/// o `*-Shipping.exe` ao lado dele.
fn game_behind(executable: PathBuf) -> PathBuf {
    let stem = |path: &Path| {
        path.file_stem().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default()
    };
    let name = stem(&executable);
    if !name.ends_with("bootstrapper") && !name.ends_with("launcher") {
        return executable;
    }
    executable
        .parent()
        .and_then(|folder| fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            let name = stem(path);
            is_exe(path) && (name.ends_with("-win64-shipping") || name.ends_with("-win32-shipping"))
        })
        .unwrap_or(executable)
}

#[repr(C)]
struct UnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// IShellLinkW até GetArguments, na ordem da interface.
#[repr(C)]
struct ShellLinkVtbl {
    base: UnknownVtbl,
    get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32,
    get_id_list: unsafe extern "system" fn(*mut c_void, *mut *mut ITEMIDLIST) -> i32,
    set_id_list: usize,
    get_description: usize,
    set_description: usize,
    get_working_directory: usize,
    set_working_directory: usize,
    get_arguments: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32,
}

#[repr(C)]
struct PersistFileVtbl {
    base: UnknownVtbl,
    get_class_id: usize,
    is_dirty: usize,
    load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32,
}

/// Destino, argumentos e nome do Shell (para itens sem caminho) de um `.lnk`.
fn shell_link(path: &Path) -> Option<(PathBuf, String, String)> {
    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const IID_SHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const IID_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    let file: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    let text = |buffer: &[u16]| {
        let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
        String::from_utf16_lossy(&buffer[..end])
    };
    unsafe {
        let initialized = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let result = (|| {
            let mut link = std::ptr::null_mut();
            if CoCreateInstance(
                &CLSID_SHELL_LINK,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_SHELL_LINK_W,
                &mut link,
            ) < 0
            {
                return None;
            }
            let vtbl = &**(link as *mut *const ShellLinkVtbl);
            let mut found = None;
            let mut persist = std::ptr::null_mut();
            if (vtbl.base.query_interface)(link, &IID_PERSIST_FILE, &mut persist) >= 0 {
                let persist_vtbl = &**(persist as *mut *const PersistFileVtbl);
                if (persist_vtbl.load)(persist, file.as_ptr(), 0) >= 0 {
                    let mut target = vec![0u16; 1024];
                    let mut arguments = vec![0u16; 2048];
                    (vtbl.get_path)(link, target.as_mut_ptr(), 1024, std::ptr::null_mut(), 0);
                    (vtbl.get_arguments)(link, arguments.as_mut_ptr(), 2048);
                    let mut shell_name = String::new();
                    let mut list = std::ptr::null_mut();
                    if (vtbl.get_id_list)(link, &mut list) >= 0 && !list.is_null() {
                        let mut name = std::ptr::null_mut();
                        if SHGetNameFromIDList(list, SIGDN_DESKTOPABSOLUTEPARSING, &mut name) >= 0 {
                            let length =
                                (0..).take_while(|&index| *name.add(index) != 0).count();
                            shell_name = String::from_utf16_lossy(std::slice::from_raw_parts(name, length));
                            CoTaskMemFree(name.cast());
                        }
                        CoTaskMemFree(list.cast());
                    }
                    found = Some((PathBuf::from(text(&target)), text(&arguments), shell_name));
                }
                (persist_vtbl.base.release)(persist);
            }
            (vtbl.base.release)(link);
            found
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str, arguments: &str) -> Target {
        Target { link: url.into(), arguments: arguments.into(), ..Target::default() }
    }

    #[test]
    fn recognizes_store_shortcuts() {
        let id = |url, arguments| link(url, arguments).store_id();
        assert_eq!(id("steam://rungameid/1259420", "").as_deref(), Some("steam:1259420"));
        assert_eq!(id("", "-applaunch 620 -novid").as_deref(), Some("steam:620"));
        assert_eq!(id("uplay://launch/635/0", "").as_deref(), Some("ubisoft:635"));
        assert_eq!(
            id("com.epicgames.launcher://apps/ns%3Aitem%3ASugar?action=launch", "").as_deref(),
            Some("epic:sugar")
        );
        assert_eq!(id("", "/command=runGame /gameId=12 /path=x").as_deref(), Some("gog:12"));
        assert_eq!(id("https://example.com", ""), None);
    }

    #[test]
    fn follows_shortcuts_to_their_origin() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("jogo.exe");
        fs::write(&game, b"x").unwrap();
        let shortcut = folder.path().join("Meu Jogo - Atalho.lnk");
        let script = format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='-x';$s.Save()",
            shortcut.display(),
            game.display()
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .unwrap();
        assert!(status.success());
        let target = read(&shortcut).unwrap();
        assert_eq!(target.name, "Meu Jogo");
        assert_eq!(target.arguments, "-x");
        assert_eq!(key(target.game_executable().unwrap()), key(&game));

        let url = folder.path().join("Loja.url");
        fs::write(&url, "[InternetShortcut]\r\nURL=steam://rungameid/7\r\n").unwrap();
        assert_eq!(read(&url).unwrap().store_id().as_deref(), Some("steam:7"));
        assert!(read(&folder.path().join("foto.png")).is_none());

        // Atalho da Epic em UTF-16, com o ícone apontando para o inicializador.
        let start = folder.path().join("JogoBootstrapper.exe");
        let shipping = folder.path().join("Jogo-Win64-Shipping.exe");
        fs::write(&start, b"x").unwrap();
        fs::write(&shipping, b"x").unwrap();
        let text = format!(
            "[InternetShortcut]\r\nURL=com.epicgames.launcher://apps/a:b:c?action=launch\r\nIconFile={}\r\n",
            start.display()
        );
        let bytes: Vec<u8> = [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let epic = folder.path().join("Epic.url");
        fs::write(&epic, bytes).unwrap();
        let target = read(&epic).unwrap();
        assert_eq!(target.store_id().as_deref(), Some("epic:c"));
        assert_eq!(target.game_executable(), Some(shipping.as_path()));
    }
}
