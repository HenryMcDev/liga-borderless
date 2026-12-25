use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY,
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledGame {
    pub id: String,
    pub title: String,
    pub source: &'static str,
    pub directory: PathBuf,
    #[serde(skip)]
    pub executable: Option<PathBuf>,
    /// Link da loja que abre o jogo pelo launcher dela (Steam, Epic, Ubisoft).
    #[serde(skip)]
    pub launch: Option<String>,
    #[serde(skip)]
    updated: Option<std::time::SystemTime>,
}

fn registry_text(hive: HKEY, subkey: &str, name: &str, flags: u32) -> Option<String> {
    registry_path(hive, subkey, name, flags)
        .map(|value| value.to_string_lossy().trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn registry_subkeys(hive: HKEY, path: &str, view: u32) -> Vec<String> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut key: HKEY = std::ptr::null_mut();
    if unsafe { RegOpenKeyExW(hive, path.as_ptr(), 0, KEY_READ | view, &mut key) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    for index in 0..4096 {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut length,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    unsafe { RegCloseKey(key) };
    names
}

/// Flags de RegGetValueW que correspondem à visão do registro usada em RegOpenKeyExW.
fn value_view(view: u32) -> u32 {
    if view == KEY_WOW64_32KEY {
        RRF_SUBKEY_WOW6432KEY
    } else {
        RRF_SUBKEY_WOW6464KEY
    }
}

fn existing_directory(path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path.trim().trim_matches('"'));
    (path.is_absolute() && path.is_dir()).then_some(path)
}

fn gog_games(results: &mut Vec<InstalledGame>) {
    const ROOT: &str = r"SOFTWARE\GOG.com\Games";
    for key in registry_subkeys(HKEY_LOCAL_MACHINE, ROOT, KEY_WOW64_32KEY) {
        let subkey = format!(r"{ROOT}\{key}");
        let read = |name| registry_text(HKEY_LOCAL_MACHINE, &subkey, name, RRF_SUBKEY_WOW6432KEY);
        let (Some(title), Some(directory)) =
            (read("gameName"), read("path").and_then(|path| existing_directory(&path)))
        else {
            continue;
        };
        let executable = read("exe")
            .map(PathBuf::from)
            .and_then(|exe| canonical_executable(&exe, &directory));
        results.push(InstalledGame {
            id: format!("gog:{}", read("gameID").unwrap_or(key).to_lowercase()),
            title,
            source: "GOG",
            directory,
            executable,
            launch: None,
            updated: None,
        });
    }
}

fn ubisoft_games(results: &mut Vec<InstalledGame>) {
    const ROOT: &str = r"SOFTWARE\Ubisoft\Launcher\Installs";
    for key in registry_subkeys(HKEY_LOCAL_MACHINE, ROOT, KEY_WOW64_32KEY) {
        let Ok(app_id) = key.parse::<u32>() else {
            continue;
        };
        let Some(directory) = registry_text(
            HKEY_LOCAL_MACHINE,
            &format!(r"{ROOT}\{key}"),
            "InstallDir",
            RRF_SUBKEY_WOW6432KEY,
        )
        .and_then(|path| existing_directory(&path)) else {
            continue;
        };
        let Some(title) = directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        results.push(InstalledGame {
            id: format!("ubisoft:{app_id}"),
            title,
            source: "Ubisoft Connect",
            directory,
            executable: None,
            launch: Some(format!("uplay://launch/{app_id}/0")),
            updated: None,
        });
    }
}

/// EA app e Battle.net não têm um catálogo público em disco; os jogos são encontrados
/// pelas entradas de desinstalação do Windows, filtradas pela editora.
fn uninstall_games(results: &mut Vec<InstalledGame>) {
    const ROOT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const LAUNCHERS: &[&str] = &["battle.net", "ea app", "origin", "launcher", "uninstall"];
    let mut seen = HashSet::new();
    for (hive, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
    ] {
        for key in registry_subkeys(hive, ROOT, view) {
            let subkey = format!(r"{ROOT}\{key}");
            let read = |name| registry_text(hive, &subkey, name, value_view(view));
            let Some(publisher) = read("Publisher") else {
                continue;
            };
            let (prefix, source) = if publisher.contains("Electronic Arts") {
                ("ea", "EA app")
            } else if publisher.contains("Blizzard") {
                ("battlenet", "Battle.net")
            } else {
                continue;
            };
            let (Some(title), Some(directory)) = (
                read("DisplayName"),
                read("InstallLocation").and_then(|path| existing_directory(&path)),
            ) else {
                continue;
            };
            let lower = title.to_lowercase();
            if LAUNCHERS.iter().any(|name| lower.contains(name)) || !seen.insert(lower) {
                continue;
            }
            let executable = read("DisplayIcon")
                .map(|icon| {
                    let icon = icon.trim_matches('"');
                    PathBuf::from(icon.rsplit_once(',').map_or(icon, |(path, _)| path).trim_matches('"'))
                })
                .and_then(|exe| canonical_executable(&exe, &directory));
            results.push(InstalledGame {
                id: format!("{prefix}:{}", key.to_lowercase()),
                title,
                source,
                directory,
                executable,
                launch: None,
                updated: None,
            });
        }
    }
}

const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

/// Valor de um atributo no primeiro elemento `tag` de um XML simples.
fn xml_attribute(text: &str, tag: &str, name: &str) -> Option<String> {
    // O espaço depois do nome evita que "<Executable" case com "<ExecutableList>".
    let start = text
        .match_indices(&format!("<{tag}"))
        .map(|(at, found)| (at, at + found.len()))
        .find(|&(_, end)| text[end..].starts_with(char::is_whitespace))?
        .0;
    let element = &text[start..start + text[start..].find('>')?];
    let value = element.find(&format!(" {name}=\""))
        .or_else(|| element.find(&format!("\n{name}=\"")))
        .or_else(|| element.find(&format!("\t{name}=\"")))?
        + name.len() + 3;
    let end = element[value..].find('"')?;
    Some(element[value..value + end].to_owned())
}

/// Caminho real, sem o prefixo `\\?\`: as pastas em `WindowsApps` são atalhos para onde o
/// jogo foi instalado (`XboxGames`, por exemplo).
pub fn real_path(path: &Path) -> PathBuf {
    let Ok(resolved) = path.canonicalize() else {
        return path.to_owned();
    };
    let text = resolved.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}

/// O launcher do Minecraft abre o jogo, mas não é o jogo.
pub fn is_launcher_path(path: &str) -> bool {
    let path = path.to_lowercase().replace('/', "\\");
    path.contains(r"\minecraft launcher\") || path.contains("microsoft.4297127d64ec6_")
}

/// Jogos do app Xbox e da Microsoft Store: os pacotes instalados que trazem a configuração de
/// jogo da Microsoft, em qualquer disco ou pasta.
fn xbox_games(results: &mut Vec<InstalledGame>) {
    for package in registry_subkeys(HKEY_CURRENT_USER, PACKAGES, KEY_WOW64_64KEY) {
        let subkey = format!(r"{PACKAGES}\{package}");
        let Some(root) = registry_path(HKEY_CURRENT_USER, &subkey, "PackageRootFolder", 0) else {
            continue;
        };
        let Some(config) = text_file(&root.join("MicrosoftGame.config")) else {
            continue;
        };
        let directory = real_path(&root);
        if is_launcher_path(&format!(r"{}\", directory.display())) {
            continue;
        }
        let (Some(name), Some(publisher)) = (package.split('_').next(), package.rsplit('_').next())
        else {
            continue;
        };
        // Numa instalação do app Xbox, a pasta do jogo é a que está acima de `Content`.
        let folder = if directory.ends_with("Content") { directory.parent() } else { None }
            .and_then(Path::file_name)
            .map_or_else(|| name.to_owned(), |folder| folder.to_string_lossy().into_owned());
        let title = xml_attribute(&config, "ShellVisuals", "DefaultDisplayName")
            .filter(|title| !title.starts_with("ms-resource:"))
            .unwrap_or_else(|| folder.clone());
        let executable = xml_attribute(&config, "Executable", "Name")
            .and_then(|file| canonical_executable(&directory.join(file), &directory));
        let launch = text_file(&root.join("AppxManifest.xml"))
            .and_then(|manifest| xml_attribute(&manifest, "Application", "Id"))
            .map(|app| format!(r"shell:AppsFolder\{name}_{publisher}!{app}"));
        results.push(InstalledGame {
            id: format!("xbox:{}", folder.to_lowercase()),
            title,
            source: "Xbox",
            directory,
            executable,
            launch,
            updated: None,
        });
    }
}

/// Executável que representa o Minecraft Java instalado pelo app Xbox, se houver: as janelas
/// do jogo, que são do Java, passam a contar como ele.
pub fn minecraft_java() -> Option<&'static Path> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut games = Vec::new();
            xbox_games(&mut games);
            games
                .into_iter()
                .find(|game| {
                    game.launch.as_deref().is_some_and(|link| link.contains("MinecraftJavaEdition_"))
                })
                .and_then(|game| game.executable)
        })
        .as_deref()
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicManifest {
    #[serde(default)]
    app_name: String,
    display_name: String,
    install_location: PathBuf,
    #[serde(default)]
    launch_executable: PathBuf,
    #[serde(default, rename = "bIsIncompleteInstall")]
    b_is_incomplete_install: bool,
}

fn registry_path(hive: HKEY, subkey: &str, name: &str, flags: u32) -> Option<PathBuf> {
    let subkey: Vec<_> = subkey.encode_utf16().chain([0]).collect();
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 32768];
    let mut bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            hive,
            subkey.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ | flags,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end])))
}

/// Cópias de um arquivo na pasta da Nuvem Steam, uma por conta usada neste computador.
pub fn steam_cloud_files(app_id: u32, name: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for root in steam_roots() {
        let Ok(accounts) = std::fs::read_dir(root.join("userdata")) else {
            continue;
        };
        for account in accounts.flatten() {
            let file = account
                .path()
                .join(app_id.to_string())
                .join("remote")
                .join(name);
            // A mesma pasta pode vir do registro e do caminho padrão, com outra grafia.
            let same = |known: &PathBuf| {
                known.to_string_lossy().replace('/', "\\").eq_ignore_ascii_case(
                    &file.to_string_lossy().replace('/', "\\"),
                )
            };
            if file.is_file() && !found.iter().any(same) {
                found.push(file);
            }
        }
    }
    found
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.extend(registry_path(
        HKEY_CURRENT_USER,
        r"Software\Valve\Steam",
        "SteamPath",
        0,
    ));
    for flags in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
        roots.extend(registry_path(
            HKEY_LOCAL_MACHINE,
            r"Software\Valve\Steam",
            "InstallPath",
            flags,
        ));
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(root) = std::env::var_os(variable) {
            roots.push(PathBuf::from(root).join("Steam"));
        }
    }
    roots
}

// Valve KeyValues files use quoted UTF-8 tokens and nested objects.
fn valve_pairs(input: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut key = None;
    let mut characters = input.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '{' | '}' => key = None,
            '/' if characters.peek() == Some(&'/') => {
                for next in characters.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut token = String::new();
                while let Some(next) = characters.next() {
                    if next == '"' {
                        break;
                    }
                    if next == '\\' && matches!(characters.peek(), Some('\\' | '"')) {
                        if let Some(escaped) = characters.next() {
                            token.push(escaped);
                        }
                    } else {
                        token.push(next);
                    }
                }
                if let Some(name) = key.take() {
                    pairs.push((name, token));
                } else {
                    key = Some(token);
                }
            }
            _ => {}
        }
    }
    pairs
}

fn files(path: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(path).into_iter().flatten().flatten()
}

fn text_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

fn canonical_executable(executable: &Path, directory: &Path) -> Option<PathBuf> {
    if !is_exe(executable) || !executable.is_file() {
        return None;
    }
    let resolved = executable.canonicalize().ok()?;
    if resolved.starts_with(directory.canonicalize().ok()?) {
        Some(executable.to_owned())
    } else {
        None
    }
}

fn stem(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn steam_executable(directory: &Path, title: &str) -> Option<PathBuf> {
    let mut pending = vec![(directory.to_owned(), 0)];
    let mut candidates = Vec::new();
    let mut budget = 2500;
    while let Some((path, depth)) = pending.pop() {
        for entry in files(&path) {
            if budget == 0 {
                return None;
            }
            budget -= 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir()
                && depth < 4
                && !["redist", "directx", "support", "install", "tool", "plugin"]
                    .iter()
                    .any(|part| name.contains(part))
            {
                pending.push((entry.path(), depth + 1));
            } else if kind.is_file()
                && is_exe(&entry.path())
                && ![
                    "crash",
                    "unins",
                    "setup",
                    "redist",
                    "anticheat",
                    "launcher",
                    "report",
                    "config",
                    "server",
                ]
                .iter()
                .any(|part| name.contains(part))
            {
                let base = name
                    .trim_end_matches(".exe")
                    .trim_end_matches("-win64-shipping")
                    .trim_end_matches("-win32-shipping");
                let name = stem(base);
                let folder = directory
                    .file_name()
                    .map(|name| stem(&name.to_string_lossy()));
                let exact = name == stem(title) || folder.is_some_and(|folder| folder == name);
                candidates.push((entry.path(), exact));
            }
        }
    }
    let mut exact = candidates.iter().filter(|(_, exact)| *exact);
    let preferred = exact.next().filter(|_| exact.next().is_none());
    preferred
        .or_else(|| (candidates.len() == 1).then(|| &candidates[0]))
        .and_then(|(file, _)| canonical_executable(file, directory))
}

fn steam_games(results: &mut Vec<InstalledGame>) {
    let mut libraries = HashSet::new();
    for root in steam_roots().into_iter().filter(|root| root.is_dir()) {
        let apps = root.join("steamapps");
        libraries.insert(apps.clone());
        if let Some(text) = text_file(&apps.join("libraryfolders.vdf")) {
            for (key, value) in valve_pairs(&text) {
                if (key.eq_ignore_ascii_case("path") || key.parse::<u32>().is_ok())
                    && Path::new(&value).is_absolute()
                {
                    libraries.insert(Path::new(&value).join("steamapps"));
                }
            }
        }
    }
    for apps in libraries {
        let common = apps.join("common");
        for file in files(&apps) {
            let filename = file.file_name();
            let name = filename.to_string_lossy();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Some(text) = text_file(&file.path()) else {
                continue;
            };
            let fields: HashMap<_, _> = valve_pairs(&text)
                .into_iter()
                .map(|(key, value)| (key.to_lowercase(), value))
                .collect();
            let (Some(id), Some(title), Some(folder)) = (
                fields.get("appid"),
                fields.get("name"),
                fields.get("installdir"),
            ) else {
                continue;
            };
            let Ok(app_id) = id.parse::<u32>() else {
                continue;
            };
            if app_id == 228980
                || title.eq_ignore_ascii_case("Ubisoft Connect Services")
                || Path::new(folder)
                    .file_name()
                    .is_none_or(|name| name != std::ffi::OsStr::new(folder))
            {
                continue;
            }
            if fields
                .get("stateflags")
                .and_then(|value| value.parse::<u32>().ok())
                .is_some_and(|flags| flags & 4 == 0)
            {
                continue;
            }
            let directory = common.join(folder);
            if !directory.is_dir() {
                continue;
            }
            results.push(InstalledGame {
                id: format!("steam:{app_id}"),
                title: title.clone(),
                source: "Steam",
                directory,
                executable: None,
                launch: Some(format!("steam://rungameid/{app_id}")),
                updated: file.metadata().and_then(|meta| meta.modified()).ok(),
            });
        }
    }
}

fn epic_games(results: &mut Vec<InstalledGame>) {
    let Some(data) = std::env::var_os("PROGRAMDATA") else {
        return;
    };
    for file in files(&PathBuf::from(data).join(r"Epic\EpicGamesLauncher\Data\Manifests")) {
        let path = file.path();
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("item"))
        {
            continue;
        }
        let Some(text) = text_file(&path) else {
            continue;
        };
        let Ok(manifest) =
            serde_json::from_str::<EpicManifest>(text.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if manifest.b_is_incomplete_install
            || !manifest.install_location.is_absolute()
            || !manifest.install_location.is_dir()
        {
            continue;
        }
        let exe = manifest.install_location.join(&manifest.launch_executable);
        let executable = canonical_executable(&exe, &manifest.install_location);
        let launch = (!manifest.app_name.is_empty()
            && manifest
                .app_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .then(|| {
            format!(
                "com.epicgames.launcher://apps/{}?action=launch&silent=true",
                manifest.app_name
            )
        });
        results.push(InstalledGame {
            id: format!(
                "epic:{}",
                if manifest.app_name.is_empty() {
                    path_key(&manifest.install_location)
                } else {
                    manifest.app_name.to_lowercase()
                }
            ),
            title: manifest.display_name,
            source: "Epic Games",
            directory: manifest.install_location,
            executable,
            launch,
            updated: file.metadata().and_then(|meta| meta.modified()).ok(),
        });
    }
}

/// Jogos do Hydra com executável definido. Os que já vieram de uma loja instalada (mesmo
/// executável dentro da pasta) não entram de novo.
fn hydra_games(results: &mut Vec<InstalledGame>) {
    let known: Vec<String> = results.iter().map(|game| path_key(&game.directory)).collect();
    for game in crate::hydra::games() {
        let Some(directory) = game.executable.parent().map(Path::to_path_buf) else {
            continue;
        };
        let executable = path_key(&game.executable);
        if known.iter().any(|folder| executable.starts_with(&format!("{folder}\\"))) {
            continue;
        }
        results.push(InstalledGame {
            id: format!("hydra:{}:{}", game.shop, game.object_id),
            launch: Some(game.link()),
            executable: canonical_executable(&game.executable, &directory),
            title: game.title,
            source: "Hydra",
            directory,
            updated: None,
        });
    }
}

pub fn scan() -> Vec<InstalledGame> {
    let mut results = Vec::new();
    steam_games(&mut results);
    epic_games(&mut results);
    gog_games(&mut results);
    ubisoft_games(&mut results);
    uninstall_games(&mut results);
    xbox_games(&mut results);
    hydra_games(&mut results);
    unique_games(results)
}

fn path_key(path: &Path) -> String {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn unique_games(mut games: Vec<InstalledGame>) -> Vec<InstalledGame> {
    games.sort_by(|a, b| {
        b.executable
            .is_some()
            .cmp(&a.executable.is_some())
            .then_with(|| b.updated.cmp(&a.updated))
            .then_with(|| a.directory.cmp(&b.directory))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut ids = HashSet::new();
    let mut directories = HashSet::new();
    games.retain(|game| {
        let location = (game.source, path_key(&game.directory));
        if ids.contains(&game.id) || directories.contains(&location) {
            return false;
        }
        ids.insert(game.id.clone());
        directories.insert(location);
        true
    });
    games.sort_by_cached_key(|game| (game.title.to_lowercase(), game.id.clone()));
    games
}

pub fn steam_cover(app_id: u32) -> Option<String> {
    let app_id = app_id.to_string();
    let names = [
        "library_600x900.jpg",
        "library_600x900_2x.jpg",
        "library_capsule.jpg",
        "library_capsule.png",
    ];
    for root in steam_roots() {
        let cache = root.join(r"appcache\librarycache");
        let app = cache.join(&app_id);
        let mut folders = vec![app.clone()];
        folders.extend(
            files(&app)
                .take(48)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.path()),
        );
        for folder in folders {
            for name in names {
                if let Ok(cover) = crate::cover::data_url(&folder.join(name)) {
                    return Some(cover);
                }
            }
        }
        for name in names {
            if let Ok(cover) = crate::cover::data_url(&cache.join(format!("{app_id}_{name}"))) {
                return Some(cover);
            }
        }
    }
    None
}

pub fn locate_executable(game: &InstalledGame) -> Option<PathBuf> {
    game.executable
        .clone()
        .or_else(|| steam_executable(&game.directory, &game.title))
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalogue_scan_completes_with_unique_ids() {
        let games = super::scan();
        let mut sources = std::collections::BTreeMap::new();
        for game in &games {
            *sources.entry(game.source).or_insert(0) += 1;
        }
        println!("catálogo: {sources:?}");
        let ids: std::collections::HashSet<_> = games.iter().map(|game| &game.id).collect();
        assert_eq!(ids.len(), games.len());
    }
}

pub fn verify_executable(executable: &Path, directory: &Path) -> io::Result<PathBuf> {
    canonical_executable(executable, directory)
        .ok_or_else(|| io::Error::other("Selecione um executável na pasta deste jogo."))
}
