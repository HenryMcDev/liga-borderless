//! Instalador e desinstalador do Liga Borderless, com interface própria (`setup/ui/`).
//!
//! Os arquivos do app vão anexados ao final deste executável pelo `build.ps1`:
//! `[executável][arquivos...][índice JSON][início dos dados: u64][tamanho do índice: u64]["LBSETUP1"]`.
//! Sem esse anexo (a cópia que fica na pasta do app), o mesmo executável funciona como
//! desinstalador. A instalação é só para o usuário atual e não pede administrador.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::{
    ffi::c_void,
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS},
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            Registry::*,
            Threading::{OpenEventW, OpenMutexW, SetEvent, EVENT_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE},
        },
        UI::Shell::{SHGetKnownFolderPath, FOLDERID_Desktop, FOLDERID_Programs},
    },
};

const APP_NAME: &str = "Liga Borderless";
const APP_EXE: &str = "Liga Borderless.exe";
const UNINSTALLER: &str = "Desinstalar Liga Borderless.exe";
const SHORTCUT: &str = "Liga Borderless.lnk";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LigaBorderless";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Liga Borderless";
const MAGIC: &[u8; 8] = b"LBSETUP1";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = "https://github.com/HenryMcDev/liga-borderless";
/// Arquivos que o instalador pode criar; a desinstalação apaga só estes.
const KNOWN_FILES: &[&str] = &[APP_EXE, "WebView2Loader.dll", "LICENSE.txt", UNINSTALLER];

// ---------------------------------------------------------------------------------------
// Pacote anexado

#[derive(Clone, Deserialize)]
struct Entry {
    name: String,
    size: u64,
}

struct Payload {
    file: PathBuf,
    data_start: u64,
    entries: Vec<Entry>,
}

impl Payload {
    fn read() -> io::Result<Self> {
        Self::read_from(std::env::current_exe()?)
    }

    fn read_from(file: PathBuf) -> io::Result<Self> {
        let mut handle = fs::File::open(&file)?;
        let length = handle.metadata()?.len();
        if length < 24 {
            return Err(io::Error::other("Pacote ausente."));
        }
        handle.seek(SeekFrom::End(-24))?;
        let mut trailer = [0u8; 24];
        handle.read_exact(&mut trailer)?;
        if &trailer[16..] != MAGIC {
            return Err(io::Error::other("Pacote ausente."));
        }
        let data_start = u64::from_le_bytes(trailer[..8].try_into().unwrap());
        let index_size = u64::from_le_bytes(trailer[8..16].try_into().unwrap());
        let index_start = length
            .checked_sub(24 + index_size)
            .filter(|start| *start >= data_start && index_size <= 64 * 1024)
            .ok_or_else(|| io::Error::other("Pacote corrompido."))?;
        handle.seek(SeekFrom::Start(index_start))?;
        let mut index = vec![0u8; index_size as usize];
        handle.read_exact(&mut index)?;
        let entries: Vec<Entry> = serde_json::from_slice(&index)
            .map_err(|_| io::Error::other("Pacote corrompido."))?;
        let total: u64 = entries.iter().map(|entry| entry.size).sum();
        let valid_names = entries.iter().all(|entry| KNOWN_FILES.contains(&entry.name.as_str()));
        if total != index_start - data_start || !valid_names || !entries.iter().any(|e| e.name == APP_EXE) {
            return Err(io::Error::other("Pacote corrompido. Baixe o instalador de novo."));
        }
        Ok(Self { file, data_start, entries })
    }
}

/// Tamanho do executável sem o pacote: é a parte copiada como desinstalador.
fn program_size() -> io::Result<u64> {
    match Payload::read() {
        Ok(payload) => Ok(payload.data_start),
        Err(_) => Ok(fs::metadata(std::env::current_exe()?)?.len()),
    }
}

// ---------------------------------------------------------------------------------------
// Windows: registro, pastas, atalhos

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_path(path: &Path) -> Vec<u16> {
    wide(&path.to_string_lossy())
}

fn read_value(key: &str, name: &str) -> Option<String> {
    let mut buffer = vec![0u16; 4096];
    let mut bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&buffer[..end]))
}

struct Key(HKEY);

impl Key {
    fn create(path: &str) -> io::Result<Self> {
        let mut key = std::ptr::null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_SUCCESS {
            Ok(Self(key))
        } else {
            Err(io::Error::from_raw_os_error(status as i32))
        }
    }

    fn text(&self, name: &str, value: &str) -> io::Result<()> {
        let data = wide(value);
        let status = unsafe {
            RegSetValueExW(self.0, wide(name).as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
        };
        if status == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(status as i32)) }
    }

    fn number(&self, name: &str, value: u32) -> io::Result<()> {
        let status = unsafe {
            RegSetValueExW(self.0, wide(name).as_ptr(), 0, REG_DWORD, (&value as *const u32).cast(), 4)
        };
        if status == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(status as i32)) }
    }

    fn delete(&self, name: &str) {
        unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) };
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut path = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) } < 0 {
        return None;
    }
    let length = (0..).take_while(|&index| unsafe { *path.add(index) } != 0).count();
    let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, length) });
    unsafe { CoTaskMemFree(path.cast()) };
    Some(PathBuf::from(value))
}

#[repr(C)]
struct UnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// IShellLinkW, na ordem exata da interface; só os métodos usados têm tipo.
#[repr(C)]
struct ShellLinkVtbl {
    base: UnknownVtbl,
    get_path: usize,
    get_id_list: usize,
    set_id_list: usize,
    get_description: usize,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_working_directory: usize,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_arguments: usize,
    set_arguments: usize,
    get_hotkey: usize,
    set_hotkey: usize,
    get_show_cmd: usize,
    set_show_cmd: usize,
    get_icon_location: usize,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    set_relative_path: usize,
    resolve: usize,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
}

/// IPersistFile (IUnknown, IPersist::GetClassID, IsDirty, Load, Save, ...).
#[repr(C)]
struct PersistFileVtbl {
    base: UnknownVtbl,
    get_class_id: usize,
    is_dirty: usize,
    load: usize,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
}

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_SHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

fn create_shortcut(link: &Path, target: &Path) -> io::Result<()> {
    let check = |result: i32| {
        if result < 0 {
            Err(io::Error::other(format!("Falha ao criar o atalho (0x{result:08x}).")))
        } else {
            Ok(())
        }
    };
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut object = std::ptr::null_mut();
        check(CoCreateInstance(&CLSID_SHELL_LINK, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_SHELL_LINK_W, &mut object))?;
        let vtbl = &**(object as *mut *const ShellLinkVtbl);
        let folder = target.parent().unwrap_or(target);
        let result = (|| {
            check((vtbl.set_path)(object, wide_path(target).as_ptr()))?;
            check((vtbl.set_working_directory)(object, wide_path(folder).as_ptr()))?;
            check((vtbl.set_icon_location)(object, wide_path(target).as_ptr(), 0))?;
            check((vtbl.set_description)(object, wide("Tela cheia sem bordas em um clique.").as_ptr()))?;
            let mut persist = std::ptr::null_mut();
            check((vtbl.base.query_interface)(object, &IID_PERSIST_FILE, &mut persist))?;
            let persist_vtbl = &**(persist as *mut *const PersistFileVtbl);
            let saved = check((persist_vtbl.save)(persist, wide_path(link).as_ptr(), 1));
            (persist_vtbl.base.release)(persist);
            saved
        })();
        (vtbl.base.release)(object);
        result
    }
}

fn app_running() -> bool {
    let name = wide(r"Local\LigaGame.Dashboard");
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    unsafe { CloseHandle(handle) };
    true
}

const STILL_OPEN: &str = "Não consegui fechar o Liga Borderless. Feche pelo menu Sair da bandeja e tente de novo.";

/// Pede para o app aberto sair (ele restaura as janelas dos jogos antes) e espera o
/// executável ser liberado. Versões antigas não atendem o pedido: aí o usuário fecha.
fn close_app(directory: &Path) -> io::Result<()> {
    if !app_running() {
        return Ok(());
    }
    let name = wide(r"Local\LigaGame.Quit");
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if event.is_null() {
        return Err(io::Error::other(STILL_OPEN));
    }
    unsafe {
        SetEvent(event);
        CloseHandle(event);
    }
    let executable = directory.join(APP_EXE);
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        // O Windows só deixa abrir para escrita depois que o processo saiu de vez.
        let released = !executable.is_file() || fs::OpenOptions::new().write(true).open(&executable).is_ok();
        if !app_running() && released {
            return Ok(());
        }
    }
    Err(io::Error::other(STILL_OPEN))
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn default_directory() -> PathBuf {
    read_value(UNINSTALL_KEY, "InstallLocation")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| local_app_data().join("Programs").join(APP_NAME))
}

fn startup_command(directory: &Path) -> String {
    format!("\"{}\" --startup", directory.join(APP_EXE).display())
}

// ---------------------------------------------------------------------------------------
// Estado compartilhado com a interface

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    percent: f64,
    step: u8,
    done: bool,
    error: Option<String>,
}

struct Setup {
    mode: Mode,
    /// Aberto pelo próprio app (`--update`): mantém os atalhos, mas espera o clique do usuário.
    update: bool,
    directory: Mutex<PathBuf>,
    progress: Mutex<Progress>,
}

impl Setup {
    fn report(&self, step: u8, percent: f64) {
        if let Ok(mut progress) = self.progress.lock() {
            progress.step = step;
            progress.percent = percent.clamp(0.0, 100.0);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    mode: &'static str,
    version: &'static str,
    installed_version: Option<String>,
    directory: String,
    startup: bool,
    desktop: bool,
    update: bool,
    size_mb: f64,
    package_error: Option<String>,
}

#[tauri::command]
fn info(setup: State<'_, Setup>) -> Info {
    let payload = Payload::read();
    let size: u64 = payload.as_ref().map_or(0, |payload| payload.entries.iter().map(|e| e.size).sum());
    let directory = setup.directory.lock().map(|path| path.clone()).unwrap_or_default();
    Info {
        mode: if setup.mode == Mode::Install { "install" } else { "uninstall" },
        version: VERSION,
        installed_version: read_value(UNINSTALL_KEY, "DisplayVersion"),
        directory: directory.display().to_string(),
        startup: read_value(RUN_KEY, RUN_VALUE).is_some(),
        desktop: known_folder(&FOLDERID_Desktop).is_some_and(|folder| folder.join(SHORTCUT).is_file()),
        update: setup.update,
        size_mb: (size as f64 / 1_048_576.0 * 10.0).round() / 10.0,
        package_error: match (setup.mode, payload) {
            (Mode::Install, Err(error)) => Some(error.to_string()),
            _ => None,
        },
    }
}

#[tauri::command]
fn running() -> bool {
    app_running()
}

#[tauri::command]
fn progress(setup: State<'_, Setup>) -> Progress {
    setup.progress.lock().map(|progress| progress.clone()).unwrap_or_default()
}

#[tauri::command]
fn license() -> String {
    let Ok(payload) = Payload::read() else {
        return String::new();
    };
    let mut offset = payload.data_start;
    for entry in &payload.entries {
        if entry.name == "LICENSE.txt" && entry.size <= 256 * 1024 {
            let mut text = vec![0u8; entry.size as usize];
            let read = fs::File::open(&payload.file).and_then(|mut file| {
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(&mut text)
            });
            return read.map(|_| String::from_utf8_lossy(&text).into_owned()).unwrap_or_default();
        }
        offset += entry.size;
    }
    String::new()
}

#[tauri::command]
async fn choose_directory(app: AppHandle) -> Option<String> {
    let (reply, selected) = std::sync::mpsc::channel();
    let mut picker = app.dialog().file();
    if let Some(window) = app.get_webview_window("main") {
        picker = picker.set_parent(&window);
    }
    picker.pick_folder(move |path| {
        let _ = reply.send(path);
    });
    let path = tauri::async_runtime::spawn_blocking(move || selected.recv().ok().flatten())
        .await
        .ok()??
        .into_path()
        .ok()?;
    // Quem escolhe "D:\Jogos" recebe "D:\Jogos\Liga Borderless", como nos instaladores comuns.
    let path = if path.file_name().is_some_and(|name| name == APP_NAME) { path } else { path.join(APP_NAME) };
    let setup = app.state::<Setup>();
    if let Ok(mut directory) = setup.directory.lock() {
        directory.clone_from(&path);
    }
    Some(path.display().to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    desktop: bool,
    startup: bool,
}

fn validate_directory(directory: &Path) -> io::Result<()> {
    let components = directory.components().count();
    if !directory.is_absolute() || components < 3 {
        return Err(io::Error::other("Escolha uma pasta dentro de um disco, não a raiz dele."));
    }
    // Caminhos no Windows não diferenciam maiúsculas: WINDIR costuma ser "C:\WINDOWS".
    let lower = |path: &Path| path.to_string_lossy().to_lowercase().trim_end_matches('\\').to_owned();
    let windows = std::env::var_os("WINDIR").map(|path| lower(Path::new(&path)));
    let target = lower(directory);
    if windows.is_some_and(|windows| target == windows || target.starts_with(&format!("{windows}\\"))) {
        return Err(io::Error::other("Escolha uma pasta fora da pasta do Windows."));
    }
    Ok(())
}

/// Troca `target` por `temporary`. Arquivo igual fica como está; um diferente que esteja em
/// uso (DLL carregada) não deixa sobrescrever, mas deixa renomear.
fn replace_file(temporary: &Path, target: &Path) -> io::Result<()> {
    if fs::read(target).is_ok_and(|current| fs::read(temporary).is_ok_and(|new| new == current)) {
        return fs::remove_file(temporary);
    }
    if fs::rename(temporary, target).is_ok() {
        return Ok(());
    }
    let old = old_name(target);
    let _ = fs::remove_file(&old);
    fs::rename(target, &old)?;
    fs::rename(temporary, target).inspect_err(|_| {
        let _ = fs::rename(&old, target);
    })
}

fn old_name(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

fn copy_with_progress(
    payload: &Payload,
    directory: &Path,
    setup: &Setup,
) -> io::Result<u64> {
    let total: u64 = payload.entries.iter().map(|entry| entry.size).sum::<u64>().max(1);
    let mut source = fs::File::open(&payload.file)?;
    source.seek(SeekFrom::Start(payload.data_start))?;
    let mut copied = 0u64;
    let mut buffer = vec![0u8; 256 * 1024];
    for entry in &payload.entries {
        let target = directory.join(&entry.name);
        let temporary = directory.join(format!("{}.tmp", entry.name));
        let mut output = fs::File::create(&temporary)?;
        let mut remaining = entry.size;
        while remaining > 0 {
            let chunk = remaining.min(buffer.len() as u64) as usize;
            source.read_exact(&mut buffer[..chunk])?;
            output.write_all(&buffer[..chunk])?;
            remaining -= chunk as u64;
            copied += chunk as u64;
            setup.report(1, 5.0 + 75.0 * copied as f64 / total as f64);
        }
        output.sync_all()?;
        drop(output);
        replace_file(&temporary, &target).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            io::Error::other(format!("Não foi possível substituir {}: {error}", entry.name))
        })?;
    }
    Ok(copied)
}

/// Dá a cada etapa um tempo mínimo na tela: sem isso, a instalação inteira leva menos de
/// um segundo e a animação de progresso nem aparece.
struct Pacer {
    started: std::time::Instant,
}

impl Pacer {
    const MINIMUM: std::time::Duration = std::time::Duration::from_millis(750);

    fn new(setup: &Setup) -> Self {
        setup.report(0, 3.0);
        Self { started: std::time::Instant::now() }
    }

    fn next(&mut self, setup: &Setup, step: u8, percent: f64) {
        if let Some(rest) = Self::MINIMUM.checked_sub(self.started.elapsed()) {
            std::thread::sleep(rest);
        }
        setup.report(step, percent);
        self.started = std::time::Instant::now();
    }
}

const MOD_FILE: &str = "dinput8.dll";
const MOD_MARKER: &[u8] = b"LIGA-BORDERLESS-COMPAT-MOD-V1";
const WINDOW_FILE: &str = "d3d9.dll";
const WINDOW_MARKER: &[u8] = b"LIGA-BORDERLESS-WINDOW-V1";

fn profile_folder() -> PathBuf {
    local_app_data().join("LigaGame")
}

/// Mods de compatibilidade instalados pelo app nas pastas dos jogos do perfil.
/// Só conta arquivos com a marca do Liga Borderless: um dinput8.dll de outro programa fica.
fn installed_mods() -> Vec<PathBuf> {
    mods_in_profile(&profile_folder().join("perfil.json"))
}

fn mods_in_profile(profile: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = fs::read(profile) else {
        return Vec::new();
    };
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let Ok(profile) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = profile["Games"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|game| game["Path"].as_str())
        .filter_map(|path| Path::new(path.trim_start_matches(r"\\?\")).parent())
        .flat_map(|folder| [folder.join(MOD_FILE), folder.join(WINDOW_FILE)])
        .filter(|file| {
            fs::read(file).is_ok_and(|content| {
                [MOD_MARKER, WINDOW_MARKER]
                    .iter()
                    .any(|marker| content.windows(marker.len()).any(|window| window == *marker))
            })
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

fn folder_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![path.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => pending.push(entry.path()),
                Ok(meta) => total += meta.len(),
                Err(_) => {}
            }
        }
    }
    total
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    mods: usize,
    data_mb: f64,
}

/// O que a desinstalação vai encontrar, para a tela de confirmação.
#[tauri::command]
fn uninstall_summary() -> Summary {
    let data = folder_size(&profile_folder()) + folder_size(&local_app_data().join("com.ligagame.desktop"));
    Summary {
        mods: installed_mods().len(),
        data_mb: (data as f64 / 1_048_576.0 * 10.0).round() / 10.0,
    }
}

fn run_install(setup: &Setup, options: &Options) -> io::Result<()> {
    let mut pacer = Pacer::new(setup);
    let payload = Payload::read()?;
    let directory = setup.directory.lock().map(|path| path.clone()).unwrap_or_default();
    validate_directory(&directory)?;
    close_app(&directory)?;
    fs::create_dir_all(&directory)?;

    pacer.next(setup, 1, 5.0);
    let copied = copy_with_progress(&payload, &directory, setup)?;

    for name in KNOWN_FILES {
        let _ = fs::remove_file(old_name(&directory.join(name)));
    }

    pacer.next(setup, 2, 82.0);
    let size = program_size()?;
    let mut source = fs::File::open(&payload.file)?.take(size);
    let uninstaller = directory.join(UNINSTALLER);
    let temporary = directory.join(format!("{UNINSTALLER}.tmp"));
    io::copy(&mut source, &mut fs::File::create(&temporary)?)?;
    fs::rename(&temporary, &uninstaller)?;

    pacer.next(setup, 3, 88.0);
    let app = directory.join(APP_EXE);
    if let Some(programs) = known_folder(&FOLDERID_Programs) {
        create_shortcut(&programs.join(SHORTCUT), &app)?;
    }
    if let Some(desktop) = known_folder(&FOLDERID_Desktop) {
        let link = desktop.join(SHORTCUT);
        if options.desktop {
            create_shortcut(&link, &app)?;
        } else {
            let _ = fs::remove_file(link);
        }
    }

    pacer.next(setup, 4, 94.0);
    let key = Key::create(UNINSTALL_KEY)?;
    key.text("DisplayName", APP_NAME)?;
    key.text("DisplayVersion", VERSION)?;
    key.text("DisplayIcon", &format!("{},0", app.display()))?;
    key.text("Publisher", APP_NAME)?;
    key.text("InstallLocation", &directory.display().to_string())?;
    key.text("UninstallString", &format!("\"{}\"", uninstaller.display()))?;
    key.text("URLInfoAbout", REPOSITORY)?;
    key.number("EstimatedSize", ((copied + size) / 1024) as u32)?;
    key.number("NoModify", 1)?;
    key.number("NoRepair", 1)?;
    let run = Key::create(RUN_KEY)?;
    if options.startup {
        run.text(RUN_VALUE, &startup_command(&directory))?;
    } else {
        run.delete(RUN_VALUE);
    }
    pacer.next(setup, 5, 100.0);
    Ok(())
}

fn run_uninstall(setup: &Setup, remove_data: bool) -> io::Result<()> {
    let mut pacer = Pacer::new(setup);
    let directory = setup.directory.lock().map(|path| path.clone()).unwrap_or_default();
    if !directory.join(APP_EXE).is_file() && !directory.join(UNINSTALLER).is_file() {
        return Err(io::Error::other("Não encontrei o Liga Borderless instalado nesta pasta."));
    }
    close_app(&directory)?;
    // Lido antes de apagar qualquer coisa: o perfil diz onde estão os jogos com o mod.
    let mods = installed_mods();

    pacer.next(setup, 1, 18.0);
    for name in KNOWN_FILES {
        for file in [directory.join(name), directory.join(format!("{name}.tmp")), old_name(&directory.join(name))] {
            match fs::remove_file(&file) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(io::Error::other(format!("Não foi possível apagar {name}: {error}"))),
            }
        }
    }
    // Só apaga a pasta se ficou vazia: nada do usuário é removido por engano.
    let _ = fs::remove_dir(&directory);

    // O mod deixaria o jogo sempre sem bordas mesmo sem o app; ele sai junto.
    pacer.next(setup, 2, 36.0);
    let mut locked = Vec::new();
    for file in &mods {
        if fs::remove_file(file).is_err() {
            locked.push(file.parent().map_or_else(String::new, |folder| folder.display().to_string()));
        }
    }

    pacer.next(setup, 3, 54.0);
    for folder in [known_folder(&FOLDERID_Programs), known_folder(&FOLDERID_Desktop)].into_iter().flatten() {
        let _ = fs::remove_file(folder.join(SHORTCUT));
    }

    pacer.next(setup, 4, 70.0);
    // O valor "Liga Borderless" do Run é só do app, mesmo se apontar para outra pasta.
    if read_value(RUN_KEY, RUN_VALUE).is_some() {
        Key::create(RUN_KEY)?.delete(RUN_VALUE);
    }
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr()) };

    pacer.next(setup, 5, 86.0);
    let local = local_app_data();
    // Caches do painel e do instalador sempre saem; o perfil, só se pedido.
    let mut folders = vec![
        local.join("com.ligagame.desktop"),
        local.join("com.ligagame.setup"),
        std::env::temp_dir().join("liga-borderless-setup-webview"),
    ];
    if remove_data {
        folders.push(profile_folder());
    }
    for folder in folders {
        let _ = fs::remove_dir_all(folder);
    }

    pacer.next(setup, 6, 100.0);
    if !locked.is_empty() {
        return Err(io::Error::other(format!(
            "O app foi removido, mas o modo compatibilidade não pôde ser apagado destas pastas (o jogo está aberto?): {}",
            locked.join("; ")
        )));
    }
    Ok(())
}

fn start(app: &AppHandle, work: impl FnOnce(&Setup) -> io::Result<()> + Send + 'static) -> Result<(), String> {
    let setup = app.state::<Setup>();
    {
        let mut progress = setup.progress.lock().map_err(|_| "Estado indisponível.")?;
        if progress.percent > 0.0 && !progress.done && progress.error.is_none() {
            return Err("Já existe uma operação em andamento.".into());
        }
        *progress = Progress::default();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let setup = app.state::<Setup>();
        let result = work(&setup);
        if let Ok(mut progress) = setup.progress.lock() {
            progress.done = true;
            progress.error = result.err().map(|error| error.to_string());
        };
    });
    Ok(())
}

#[tauri::command]
fn install(app: AppHandle, options: Options) -> Result<(), String> {
    start(&app, move |setup| run_install(setup, &options))
}

#[tauri::command]
fn uninstall(app: AppHandle, remove_data: bool) -> Result<(), String> {
    start(&app, move |setup| run_uninstall(setup, remove_data))
}

#[tauri::command]
fn open_app(setup: State<'_, Setup>) -> Result<(), String> {
    let directory = setup.directory.lock().map(|path| path.clone()).map_err(|_| "Estado indisponível.")?;
    std::process::Command::new(directory.join(APP_EXE))
        .current_dir(&directory)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn open_repository() {
    let _ = std::process::Command::new("explorer.exe").arg(REPOSITORY).spawn();
}

#[tauri::command]
fn window_drag(window: WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
fn window_minimize(window: WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
fn window_close(app: AppHandle) {
    if app.state::<Setup>().mode == Mode::Uninstall {
        schedule_self_cleanup();
    }
    app.exit(0);
}

fn uninstall_webview_folder() -> PathBuf {
    std::env::temp_dir().join(format!("liga-borderless-uninstall-webview-{}", std::process::id()))
}

/// A cópia temporária do desinstalador e o cache do WebView dela só podem ser apagados
/// depois que este processo sai: um `cmd` oculto espera dois segundos e remove os dois.
fn schedule_self_cleanup() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let Some(folder) = current.parent().filter(|folder| is_temporary_copy(folder)) else {
        return;
    };
    let script = format!(
        "ping -n 3 127.0.0.1 >nul & rd /s /q \"{}\" & rd /s /q \"{}\"",
        uninstall_webview_folder().display(),
        folder.display()
    );
    let _ = std::process::Command::new("cmd.exe")
        .args(["/d", "/c"])
        .raw_arg(&script)
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn();
}

fn is_temporary_copy(folder: &Path) -> bool {
    folder.parent() == Some(std::env::temp_dir().as_path())
        && folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("liga-borderless-uninstall-"))
}
// ---------------------------------------------------------------------------------------
// Início

/// A cópia em "Arquivos de programas" não consegue apagar a si mesma; ela se copia para
/// a pasta temporária e reabre de lá, apontando para a pasta instalada.
fn relaunch_from_temp(directory: &Path) -> io::Result<()> {
    let current = std::env::current_exe()?;
    // Pasta própria, com a DLL que o desinstalador precisa para abrir.
    let folder = std::env::temp_dir().join(format!("liga-borderless-uninstall-{}", std::process::id()));
    fs::create_dir_all(&folder)?;
    let temporary = folder.join("uninstall.exe");
    let size = program_size()?;
    io::copy(&mut fs::File::open(&current)?.take(size), &mut fs::File::create(&temporary)?)?;
    let loader = current.with_file_name("WebView2Loader.dll");
    if loader.is_file() {
        fs::copy(loader, folder.join("WebView2Loader.dll"))?;
    }
    std::process::Command::new(&temporary)
        .arg("--uninstall")
        .arg("--dir")
        .arg(directory)
        .current_dir(&folder)
        .creation_flags(0x0000_0008) // DETACHED_PROCESS
        .spawn()?;
    Ok(())
}

/// Moldura escura e cantos arredondados do Windows 11 para a janela sem barra de título.
/// No Windows 10 esses atributos não existem e a janela fica com cantos retos.
fn dark_frame(hwnd: usize) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    let dark: i32 = 1;
    let corners = DWMWCP_ROUND;
    // COLORREF é 0x00BBGGRR: RGB(38, 42, 51).
    let border: u32 = 0x0033_2A26;
    let set = |attribute: i32, value: *const c_void| unsafe {
        DwmSetWindowAttribute(hwnd as _, attribute as u32, value, 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast());
    set(DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as *const c_void);
    set(DWMWA_BORDER_COLOR, (&border as *const u32).cast());
}

fn clean_old_uninstallers() {
    let current = std::env::current_exe().ok();
    for entry in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("liga-borderless-uninstall-") && Some(entry.path().as_path()) != current.as_deref().and_then(Path::parent) {
            let _ = fs::remove_dir_all(entry.path());
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monta um pacote igual ao que o build.ps1 anexa ao instalador.
    fn package(program: &[u8], files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = program.to_vec();
        let data_start = bytes.len() as u64;
        let mut index = Vec::new();
        for (name, content) in files {
            bytes.extend_from_slice(content);
            index.push(serde_json::json!({ "name": name, "size": content.len() }));
        }
        let index = serde_json::to_vec(&index).unwrap();
        bytes.extend_from_slice(&index);
        bytes.extend_from_slice(&data_start.to_le_bytes());
        bytes.extend_from_slice(&(index.len() as u64).to_le_bytes());
        bytes.extend_from_slice(MAGIC);
        bytes
    }

    fn write(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("setup.exe");
        fs::write(&file, bytes).unwrap();
        (folder, file)
    }

    #[test]
    fn reads_the_appended_package() {
        let (_folder, file) = write(&package(b"MZprogram", &[(APP_EXE, b"app-bytes"), ("LICENSE.txt", b"GPL")]));
        let payload = Payload::read_from(file).unwrap();
        assert_eq!(payload.data_start, 9);
        assert_eq!(payload.entries.len(), 2);
        assert_eq!(payload.entries[0].size, 9);
    }

    #[test]
    fn refuses_missing_corrupted_or_unexpected_packages() {
        let (_a, plain) = write(b"MZ just a program, no package");
        assert!(Payload::read_from(plain).is_err());

        let mut truncated = package(b"MZ", &[(APP_EXE, b"app-bytes")]);
        truncated.remove(5);
        let (_b, truncated) = write(&truncated);
        assert!(Payload::read_from(truncated).is_err());

        let (_c, foreign) = write(&package(b"MZ", &[(APP_EXE, b"x"), (r"..\evil.dll", b"x")]));
        assert!(Payload::read_from(foreign).is_err());

        let (_d, without_app) = write(&package(b"MZ", &[("LICENSE.txt", b"x")]));
        assert!(Payload::read_from(without_app).is_err());
    }

    #[test]
    fn refuses_unsafe_install_folders() {
        assert!(validate_directory(Path::new(r"C:\")).is_err());
        assert!(validate_directory(Path::new("relative\\folder")).is_err());
        assert!(validate_directory(Path::new(r"C:\Windows\System32\Liga")).is_err());
        assert!(validate_directory(Path::new(r"C:\Users\Someone\AppData\Local\Programs\Liga Borderless")).is_ok());
    }

    #[test]
    fn finds_only_mods_installed_by_the_app() {
        let root = tempfile::tempdir().unwrap();
        let ours = root.path().join("Jogo A");
        let foreign = root.path().join("Jogo B");
        let without = root.path().join("Jogo C");
        for folder in [&ours, &foreign, &without] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(ours.join(MOD_FILE), [b"MZ...".as_slice(), MOD_MARKER, b"..."].concat()).unwrap();
        fs::write(foreign.join(MOD_FILE), b"MZ dinput8 de outro programa").unwrap();
        let profile = root.path().join("perfil.json");
        let games: Vec<_> = [&ours, &foreign, &without, &ours]
            .iter()
            .map(|folder| serde_json::json!({ "Path": folder.join("game.exe").display().to_string() }))
            .collect();
        fs::write(&profile, serde_json::to_vec(&serde_json::json!({ "Games": games })).unwrap()).unwrap();

        assert_eq!(mods_in_profile(&profile), vec![ours.join(MOD_FILE)]);
        assert!(mods_in_profile(&root.path().join("ausente.json")).is_empty());
    }

    #[test]
    fn replaces_a_file_that_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("loader.dll");
        let temporary = folder.path().join("loader.dll.tmp");
        fs::write(&target, b"old").unwrap();
        fs::write(&temporary, b"new").unwrap();
        // Compartilha leitura e renomear/apagar, mas não escrita, como uma DLL carregada.
        let _open = fs::OpenOptions::new().read(true).share_mode(0x1 | 0x4).open(&target).unwrap();
        replace_file(&temporary, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }
    #[test]
    fn startup_command_matches_the_app_format() {
        assert_eq!(
            startup_command(Path::new(r"C:\Apps\Liga Borderless")),
            "\"C:\\Apps\\Liga Borderless\\Liga Borderless.exe\" --startup"
        );
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let given_directory = arguments
        .iter()
        .position(|argument| argument == "--dir")
        .and_then(|index| arguments.get(index + 1))
        .map(PathBuf::from);
    let uninstalling = arguments.iter().any(|argument| argument == "--uninstall") || Payload::read().is_err();
    let mode = if uninstalling { Mode::Uninstall } else { Mode::Install };
    let update = mode == Mode::Install && arguments.iter().any(|argument| argument == "--update");

    let directory = match (mode, given_directory) {
        (Mode::Uninstall, Some(directory)) => directory,
        (Mode::Uninstall, None) => {
            let installed = default_directory();
            let inside = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
                .is_some_and(|parent| parent == installed);
            if inside && relaunch_from_temp(&installed).is_ok() {
                return;
            }
            installed
        }
        (Mode::Install, _) => {
            clean_old_uninstallers();
            default_directory()
        }
    };

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Setup {
            mode,
            update,
            directory: Mutex::new(directory),
            progress: Mutex::new(Progress::default()),
        })
        .invoke_handler(tauri::generate_handler![
            info,
            running,
            progress,
            license,
            uninstall_summary,
            choose_directory,
            install,
            uninstall,
            open_app,
            open_repository,
            window_drag,
            window_minimize,
            window_close
        ])
        .setup(|app| {
            let installing = app.state::<Setup>().mode == Mode::Install;
            let title = if installing { "Instalar Liga Borderless" } else { "Desinstalar Liga Borderless" };
            // O desinstalador usa uma pasta só dele, que ele mesmo agenda para apagar ao fechar.
            let webview_data = if installing {
                std::env::temp_dir().join("liga-borderless-setup-webview")
            } else {
                uninstall_webview_folder()
            };
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(title)
                .inner_size(820.0, 520.0)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                // Com a sombra do Tauri, a área de redimensionamento em volta aparece branca.
                .shadow(false)
                .theme(Some(tauri::Theme::Dark))
                // Fundo escuro desde o primeiro quadro: sem clarão branco antes da página carregar.
                .background_color(tauri::window::Color(11, 12, 16, 255))
                .center()
                // Os dados do WebView ficam na pasta temporária, sem deixar sobras no perfil.
                .data_directory(webview_data)
                .build()?;
            if let Ok(hwnd) = window.hwnd() {
                dark_frame(hwnd.0 as usize);
            }
            Ok(())
        })
        // A macro lê o tauri.conf.json da pasta informada: o instalador tem a sua, `setup/`.
        .run(tauri::generate_context!("setup/tauri.conf.json"));
    if let Err(error) = result {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let message = wide(&format!("Não foi possível abrir o instalador.\n{error}"));
        unsafe { MessageBoxW(std::ptr::null_mut(), message.as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONERROR) };
    }
}
