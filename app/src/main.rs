#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod compat;
mod cover;
mod dropped;
mod emulators;
mod engine;
mod gameres;
mod hydra;
mod installed;
mod online;
mod startup;
mod update;
mod windows;

use engine::{Change, Dashboard, Engine};
use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    },
    time::Duration,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, State, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

struct AppState {
    engine: Mutex<Engine>,
    dashboard: Mutex<Dashboard>,
    installed: Mutex<Option<Vec<installed::InstalledGame>>>,
    stopping: AtomicBool,
    exit_pending: AtomicBool,
    /// O aviso "continua na bandeja" aparece só na primeira vez em cada sessão.
    tray_notice_shown: AtomicBool,
    /// Versão mais nova encontrada no GitHub, para o aviso do painel.
    update: Mutex<Option<String>>,
}

fn lock(state: &AppState) -> Result<MutexGuard<'_, Engine>, String> {
    state
        .engine
        .lock()
        .map_err(|_| "O motor do Liga Borderless ficou indisponível.".into())
}

fn publish(state: &AppState, dashboard: Dashboard) {
    if let Ok(mut cached) = state.dashboard.lock() {
        *cached = dashboard;
    }
}

async fn engine_task<T, F>(app: AppHandle, task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&AppState, &mut Engine) -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut engine = lock(&state)?;
        if state.stopping.load(Ordering::Acquire) {
            return Err("O Liga Borderless está sendo encerrado.".into());
        }
        task(&state, &mut engine)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn window_icon(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let path = engine_task(app, move |_, engine| {
        Ok(engine.executable_path(&id).map(str::to_owned))
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || path.as_deref().and_then(windows::executable_icon))
        .await
        .map_err(|error| error.to_string())
}

/// Diz se dá para oferecer o Modo compatibilidade antes de ativar a tela cheia.
#[tauri::command]
async fn compat_available(app: AppHandle, id: String) -> Result<bool, String> {
    let path = engine_task(app, move |_, engine| {
        Ok(engine.executable_path(&id).map(str::to_owned))
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        path.is_some_and(|path| {
            let path = std::path::Path::new(&path);
            // O mod é para jogos; num emulador ele não ajuda.
            let emulator = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| emulators::find(stem).is_some());
            !emulator && compat::available(path)
        })
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn game_cover(
    app: AppHandle,
    custom_index: Option<usize>,
    steam_app_id: Option<u32>,
) -> Result<Option<String>, String> {
    let custom = if let Some(index) = custom_index {
        engine_task(app, move |_, engine| Ok(engine.custom_cover(index))).await?
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        custom
            .and_then(|file| cover::data_url(&file).ok())
            .or_else(|| steam_app_id.and_then(installed::steam_cover))
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn choose_cover(app: AppHandle, id: String) -> Result<Option<Dashboard>, String> {
    let (reply, selected) = std::sync::mpsc::channel();
    let mut picker = app
        .dialog()
        .file()
        .add_filter("Capas de jogos", &["png", "jpg", "jpeg"]);
    if let Some(parent) = app.get_webview_window("main") {
        picker = picker.set_parent(&parent);
    }
    picker.pick_file(move |path| {
        let _ = reply.send(path);
    });
    let path = tauri::async_runtime::spawn_blocking(move || selected.recv().ok().flatten())
        .await
        .map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    engine_task(app, move |state, engine| {
        let (image, _) = cover::read(&path).map_err(|error| error.to_string())?;
        engine
            .set_cover(&id, &image)
            .map_err(|error| error.to_string())?;
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        Ok(Some(dashboard))
    })
    .await
}

fn display_error(window: &AppHandle, error: impl ToString) {
    let _ = window.emit_to("main", "ligagame-error", error.to_string());
}

#[tauri::command]
fn dashboard(state: State<'_, AppState>) -> Result<Dashboard, String> {
    state
        .dashboard
        .lock()
        .map(|cached| cached.clone())
        .map_err(|_| "O painel do Liga Borderless ficou indisponível.".into())
}

#[tauri::command]
async fn change(app: AppHandle, action: Change) -> Result<Dashboard, String> {
    let theme = match &action {
        Change::Theme { value } => Some(value.clone()),
        _ => None,
    };
    let dashboard = engine_task(app.clone(), move |state, engine| {
        let result = engine.change(action);
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        result.map_err(|error| error.to_string())?;
        Ok(dashboard)
    })
    .await?;
    if let Some(theme) = theme {
        apply_window_theme(&app, &theme);
    }
    Ok(dashboard)
}

/// Barra de título da janela no tema escolhido; "auto" deixa o Windows decidir.
fn apply_window_theme(app: &AppHandle, mode: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(match mode {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None,
        });
    }
}

async fn register_games(
    app: AppHandle,
    paths: Vec<PathBuf>,
    title: Option<String>,
    configure_automation: Option<bool>,
) -> Result<Dashboard, String> {
    engine_task(app, move |state, engine| {
        let result = engine.add_executables(paths, title.as_deref(), configure_automation);
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        result.map_err(|error| error.to_string())?;
        Ok(dashboard)
    })
    .await
}

async fn pick_executables(
    app: &AppHandle,
    directory: Option<&std::path::Path>,
) -> Result<Vec<PathBuf>, String> {
    let (reply, selected) = std::sync::mpsc::channel();
    let mut picker = app
        .dialog()
        .file()
        .add_filter("Executáveis de jogos", &["exe"]);
    if let Some(directory) = directory {
        picker = picker.set_directory(directory);
    }
    if directory.is_some() {
        picker.pick_file(move |path| {
            let _ = reply.send(path.into_iter().collect::<Vec<_>>());
        });
    } else {
        picker.pick_files(move |paths| {
            let _ = reply.send(paths.unwrap_or_default());
        });
    }
    Ok(
        tauri::async_runtime::spawn_blocking(move || selected.recv().unwrap_or_default())
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter_map(|path| path.into_path().ok())
            .collect(),
    )
}

#[tauri::command]
async fn choose_executables(app: AppHandle) -> Result<Dashboard, String> {
    let paths = pick_executables(&app, None).await?;
    register_games(app, paths, None, Some(false)).await
}

/// O que um arquivo arrastado representa, para a interface mostrar antes de adicionar.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Dropped {
    title: String,
    /// Jogo de loja instalado de onde o atalho veio.
    game_id: Option<String>,
    path: Option<PathBuf>,
    hidden_id: Option<String>,
    /// Capa da Steam ou, sem ela, o ícone do executável.
    art: Option<String>,
    cover: bool,
}

#[tauri::command]
async fn inspect_drop(app: AppHandle, paths: Vec<PathBuf>) -> Result<Vec<Dropped>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let catalogue = |refresh: bool| -> Result<Vec<installed::InstalledGame>, String> {
            let mut saved = state
                .installed
                .lock()
                .map_err(|_| "A busca de jogos ficou indisponível.")?;
            if refresh || saved.is_none() {
                let games = installed::scan();
                lock(&state)?.update_installed(&games);
                *saved = Some(games);
            }
            Ok(saved.clone().unwrap_or_default())
        };
        let mut games = catalogue(false)?;
        let mut rescanned = false;
        let mut found = Vec::new();
        for target in paths.iter().take(20).filter_map(|path| dropped::read(path)) {
            let mut game = target.installed_game(&games).cloned();
            // Pode ter sido instalado depois da última busca.
            if game.is_none() && !rescanned {
                rescanned = true;
                games = catalogue(true)?;
                game = target.installed_game(&games).cloned();
            }
            let executable = target.game_executable().map(std::path::Path::to_path_buf);
            if game.is_none() && executable.is_none() {
                continue;
            }
            let hidden_id = match &executable {
                Some(path) => lock(&state)?.hidden_game(path),
                None => None,
            };
            let steam = game
                .as_ref()
                .and_then(|game| game.id.strip_prefix("steam:")?.parse().ok())
                .and_then(installed::steam_cover);
            let cover = steam.is_some();
            let art = steam.or_else(|| {
                executable
                    .clone()
                    .or_else(|| game.as_ref().and_then(installed::locate_executable))
                    .and_then(|path| windows::large_icon(&path.to_string_lossy()))
            });
            found.push(Dropped {
                title: game.as_ref().map_or_else(|| target.name.clone(), |game| game.title.clone()),
                game_id: game.map(|game| game.id),
                path: executable,
                hidden_id,
                art,
                cover,
            });
        }
        Ok(found)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Jogo arrastado para a janela: entra na biblioteca sem ligar nada.
#[tauri::command]
async fn add_dropped(app: AppHandle, path: PathBuf, title: String) -> Result<Dashboard, String> {
    register_games(app, vec![path], Some(title), None).await
}

#[tauri::command]
async fn installed_games(
    app: AppHandle,
    refresh: bool,
) -> Result<Vec<installed::InstalledGame>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !refresh {
            let catalogue = state
                .installed
                .lock()
                .map_err(|_| "A busca de jogos ficou indisponível.")?;
            if let Some(cached) = catalogue.as_ref() {
                return Ok(cached.clone());
            }
        }
        let games = installed::scan();
        {
            let mut catalogue = state
                .installed
                .lock()
                .map_err(|_| "A busca de jogos ficou indisponível.")?;
            *catalogue = Some(games.clone());
        }
        let mut engine = lock(&state)?;
        engine.update_installed(&games);
        Ok(games)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn add_installed_game(
    app: AppHandle,
    id: String,
    configure_automation: Option<bool>,
    options_only: Option<bool>,
) -> Result<Option<Dashboard>, String> {
    let game = {
        let state = app.state::<AppState>();
        let catalogue = state
            .installed
            .lock()
            .map_err(|_| "A busca de jogos ficou indisponível.")?;
        catalogue
            .as_ref()
            .and_then(|list| list.iter().find(|game| game.id == id))
            .cloned()
            .ok_or("Atualize a lista para localizar este jogo.")?
    };
    let lookup = game.clone();
    let candidate =
        tauri::async_runtime::spawn_blocking(move || installed::locate_executable(&lookup))
            .await
            .map_err(|error| error.to_string())?;
    let executable = match candidate {
        Some(path) => Some(path),
        None => pick_executables(&app, Some(&game.directory))
            .await?
            .into_iter()
            .next(),
    };
    let Some(executable) = executable else {
        return Ok(None);
    };
    let path = installed::verify_executable(&executable, &game.directory)
        .map_err(|error| error.to_string())?;
    register_games(
        app,
        vec![path],
        Some(game.title),
        (!options_only.unwrap_or(false)).then(|| configure_automation.unwrap_or(false)),
    )
    .await
    .map(Some)
}

/// Abre o jogo pela loja (Steam, Epic, Ubisoft) ou pelo executável salvo no perfil.
/// Os destinos vêm só do catálogo e do perfil, nunca de texto enviado pela interface.
#[tauri::command]
async fn launch_game(
    app: AppHandle,
    game_id: Option<String>,
    item_id: Option<String>,
) -> Result<(), String> {
    let game = match game_id {
        Some(id) => {
            let state = app.state::<AppState>();
            let catalogue = state
                .installed
                .lock()
                .map_err(|_| "A busca de jogos ficou indisponível.")?;
            catalogue
                .as_ref()
                .and_then(|list| list.iter().find(|game| game.id == id))
                .cloned()
        }
        None => None,
    };
    let saved = match item_id {
        Some(id) => {
            engine_task(app.clone(), move |_, engine| {
                Ok(engine.executable_path(&id).map(str::to_owned))
            })
            .await?
        }
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(uri) = game.as_ref().and_then(|game| game.launch.as_deref()) {
            return windows::launch(uri, None);
        }
        let executable = saved
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .or_else(|| game.as_ref().and_then(installed::locate_executable))
            .ok_or_else(|| {
                io::Error::other("O executável deste jogo não foi encontrado. Use Adicionar jogo para localizá-lo.")
            })?;
        windows::launch(&executable.to_string_lossy(), executable.parent())
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

fn shortcut_pressed(app: &AppHandle, _: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let foreground = windows::foreground();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = engine_task(app.clone(), move |state, engine| {
            let result = engine.toggle_foreground(foreground);
            publish(state, engine.dashboard());
            result.map_err(|error| error.to_string())
        })
        .await;
        match result {
            Ok(()) => {
                let _ = app.emit_to("main", "ligagame-update", ());
            }
            Err(error) => display_error(&app, error),
        }
    });
}

/// Troca o atalho global. Se o novo não puder ser registrado (formato inválido ou já
/// usado por outro programa), o anterior volta a valer.
#[tauri::command]
async fn set_shortcut(app: AppHandle, value: String) -> Result<Dashboard, String> {
    let value = value.trim().to_owned();
    if value.parse::<Shortcut>().is_err() {
        return Err("Atalho inválido. Use ao menos Ctrl, Alt ou Shift com uma tecla.".into());
    }
    let previous = engine_task(app.clone(), |_, engine| Ok(engine.shortcut())).await?;
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    if shortcuts.on_shortcut(value.as_str(), shortcut_pressed).is_err() {
        let restored = shortcuts.on_shortcut(previous.as_str(), shortcut_pressed).is_ok();
        let _ = engine_task(app.clone(), move |state, engine| {
            engine.hotkey = restored;
            publish(state, engine.dashboard());
            Ok(())
        })
        .await;
        return Err("Esse atalho já está em uso por outro programa. Escolha outra combinação.".into());
    }
    engine_task(app, move |state, engine| {
        engine.hotkey = true;
        let result = engine.set_shortcut(&value);
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        result.map_err(|error| error.to_string())?;
        Ok(dashboard)
    })
    .await
}

/// Consulta o GitHub e guarda o resultado para o painel.
fn find_update(app: &AppHandle) -> io::Result<Option<String>> {
    let version = update::check()?.map(|release| release.version);
    if let Ok(mut saved) = app.state::<AppState>().update.lock() {
        saved.clone_from(&version);
    }
    Ok(version)
}

#[tauri::command]
fn available_update(state: State<'_, AppState>) -> Option<String> {
    state.update.lock().ok().and_then(|version| version.clone())
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || find_update(&app))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Só roda quando o usuário clica: nada é instalado sozinho no meio de um jogo.
#[tauri::command]
async fn install_update() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        let release = update::check()?
            .ok_or_else(|| io::Error::other("Você está na versão mais recente."))?;
        update::install(&release)
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

/// Verifica ao abrir e uma vez por dia; sem internet, tenta de novo em uma hora.
fn watch_updates(app: AppHandle) {
    std::thread::spawn(move || {
        let mut announced = None;
        std::thread::sleep(Duration::from_secs(5));
        loop {
            let result = find_update(&app);
            let wait = if result.is_ok() { 24 * 60 * 60 } else { 60 * 60 };
            if let Ok(Some(version)) = result {
                if announced.as_ref() != Some(&version) {
                    let _ = app.emit_to("main", "ligagame-available", &version);
                    notify_update(&app, &version);
                    announced = Some(version);
                }
            }
            std::thread::sleep(Duration::from_secs(wait));
        }
    });
}

/// Notificação do Windows, só quando a janela está oculta (aberta, o painel já avisa).
fn notify_update(app: &AppHandle, version: &str) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(true) {
        return;
    }
    let english = app
        .state::<AppState>()
        .dashboard
        .lock()
        .map(|cached| cached.english())
        .unwrap_or(false);
    let (title, message) = if english {
        ("Update available", format!("Open Liga Borderless to update to version {version}."))
    } else {
        ("Atualização disponível", format!("Abra o Liga Borderless para atualizar para a versão {version}."))
    };
    windows::notify(title, &message);
}

/// O instalador e o desinstalador sinalizam este evento para fechar o app com segurança,
/// pelo mesmo caminho do menu Sair (as janelas dos jogos voltam ao normal).
fn watch_quit_requests(app: AppHandle) -> io::Result<()> {
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{CreateEventW, WaitForSingleObject, INFINITE},
    };
    let name: Vec<u16> = "Local\\LigaGame.Quit\0".encode_utf16().collect();
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = event as usize;
    std::thread::spawn(move || {
        while unsafe { WaitForSingleObject(event as _, INFINITE) } == WAIT_OBJECT_0 {
            request_exit(app.clone());
        }
    });
    Ok(())
}

/// Só estes endereços podem ser abertos pela interface.
#[tauri::command]
fn open_link(target: String) -> Result<(), String> {
    let url = match target.as_str() {
        "releases" => "https://github.com/HenryMcDev/liga-borderless/releases/latest",
        "steamgriddb" => "https://www.steamgriddb.com/profile/preferences/api",
        _ => return Err("Link desconhecido.".into()),
    };
    windows::launch(url, None).map_err(|error| error.to_string())
}

/// Capa online (loja Steam ou SteamGridDB) para um jogo sem capa da Steam.
#[tauri::command]
async fn online_cover(app: AppHandle, key: String, title: String) -> Result<Option<String>, String> {
    if key.len() > 512 || title.trim().is_empty() || title.len() > 200 {
        return Ok(None);
    }
    let Some((folder, grid_key)) =
        engine_task(app, |_, engine| Ok(engine.online_covers())).await?
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        online::cover(&folder, &key, &title, grid_key.as_deref())
            .and_then(|file| cover::data_url(&file).ok())
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn set_steamgriddb_key(app: AppHandle, value: String) -> Result<Dashboard, String> {
    let value = value.trim().to_owned();
    let key = if value.is_empty() {
        None
    } else {
        if !(16..=64).contains(&value.len()) || !value.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Essa não parece uma chave da SteamGridDB. Copie a chave inteira da página de API.".into());
        }
        let check = value.clone();
        let valid = tauri::async_runtime::spawn_blocking(move || online::check_steamgriddb_key(&check))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| format!("Não foi possível falar com a SteamGridDB: {error}"))?;
        if !valid {
            return Err("A SteamGridDB recusou essa chave. Confira se copiou a chave inteira.".into());
        }
        Some(value)
    };
    engine_task(app, move |state, engine| {
        let result = engine.set_steamgriddb_key(key);
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        result.map_err(|error| error.to_string())?;
        Ok(dashboard)
    })
    .await
}

#[tauri::command]
async fn export_profile(app: AppHandle) -> Result<bool, String> {
    let (reply, selected) = std::sync::mpsc::channel();
    let mut picker = app
        .dialog()
        .file()
        .add_filter("Perfil do Liga Borderless", &["json"])
        .set_file_name("liga-borderless-perfil.json");
    if let Some(parent) = app.get_webview_window("main") {
        picker = picker.set_parent(&parent);
    }
    picker.save_file(move |path| {
        let _ = reply.send(path);
    });
    let path = tauri::async_runtime::spawn_blocking(move || selected.recv().ok().flatten())
        .await
        .map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let bytes = engine_task(app, |_, engine| engine.export().map_err(|error| error.to_string()))
        .await?;
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn import_profile(app: AppHandle) -> Result<Option<Dashboard>, String> {
    let (reply, selected) = std::sync::mpsc::channel();
    let mut picker = app
        .dialog()
        .file()
        .add_filter("Perfil do Liga Borderless", &["json"]);
    if let Some(parent) = app.get_webview_window("main") {
        picker = picker.set_parent(&parent);
    }
    picker.pick_file(move |path| {
        let _ = reply.send(path);
    });
    let path = tauri::async_runtime::spawn_blocking(move || selected.recv().ok().flatten())
        .await
        .map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let metadata = std::fs::metadata(&path).map_err(|error| error.to_string())?;
    if metadata.len() > 64 * 1024 * 1024 {
        return Err("O arquivo é grande demais para ser um perfil.".into());
    }
    let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
    engine_task(app, move |state, engine| {
        engine.import(&bytes).map_err(|error| error.to_string())?;
        let dashboard = engine.dashboard();
        publish(state, dashboard.clone());
        Ok(Some(dashboard))
    })
    .await
}

/// Recria o menu da bandeja com os jogos abertos; cada um liga ou desliga a tela cheia.
fn rebuild_tray(app: &AppHandle, games: &[(String, String, bool)], english: bool) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id("ligagame") else {
        return Ok(());
    };
    let mut checks = Vec::new();
    for (id, title, managed) in games.iter().take(12) {
        let label: String = title.chars().take(48).collect();
        checks.push(CheckMenuItem::with_id(
            app,
            format!("toggle:{id}"),
            label,
            true,
            *managed,
            None::<&str>,
        )?);
    }
    let heading = MenuItem::with_id(
        app,
        "heading",
        if games.is_empty() {
            if english { "No games open" } else { "Nenhum jogo aberto" }
        } else if english {
            "Fullscreen:"
        } else {
            "Tela cheia:"
        },
        false,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(
        app,
        "open",
        if english { "Open Liga Borderless" } else { "Abrir Liga Borderless" },
        true,
        None::<&str>,
    )?;
    let exit = MenuItem::with_id(app, "exit", if english { "Quit" } else { "Sair" }, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![&heading];
    for check in &checks {
        items.push(check);
    }
    items.push(&separator);
    items.push(&open);
    items.push(&exit);
    tray.set_menu(Some(Menu::with_items(app, &items)?))
}

fn reveal(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn request_exit(app: AppHandle) {
    if app
        .state::<AppState>()
        .exit_pending
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let result = engine_task(app.clone(), |state, engine| {
            engine
                .shutdown()
                .map_err(|error| format!("Falha ao finalizar o Liga Borderless. {error}"))?;
            state.stopping.store(true, Ordering::Release);
            Ok(())
        })
        .await;
        match result {
            Ok(()) => {
                windows::release_cursor();
                app.exit(0)
            }
            Err(error) => {
                app.state::<AppState>()
                    .exit_pending
                    .store(false, Ordering::Release);
                reveal(&app);
                display_error(&app, error);
            }
        }
    });
}

#[tauri::command]
fn quit(app: AppHandle) {
    request_exit(app);
}

struct Instance(windows_sys::Win32::Foundation::HANDLE);

impl Instance {
    fn acquire() -> io::Result<Self> {
        use windows_sys::Win32::{
            Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
            System::Threading::CreateMutexW,
        };
        let name: Vec<u16> = "Local\\LigaGame.Dashboard\0".encode_utf16().collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let instance = Self(handle);
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err(io::Error::other(
                "O Liga Borderless já está aberto. Confira também a bandeja do Windows.",
            ));
        }
        Ok(instance)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _instance = Instance::acquire()?;
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("LOCALAPPDATA indisponível."))?;
    let profile = PathBuf::from(local).join("LigaGame").join("perfil.json");
    let engine = Engine::open(profile)?;
    let startup_tray = engine.profile.startup_tray
        && std::env::args_os()
            .skip(1)
            .any(|value| value == startup::ARGUMENT);
    let initial_dashboard = engine.dashboard();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            engine: Mutex::new(engine),
            dashboard: Mutex::new(initial_dashboard),
            installed: Mutex::new(None),
            stopping: AtomicBool::new(false),
            exit_pending: AtomicBool::new(false),
            tray_notice_shown: AtomicBool::new(false),
            update: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            dashboard,
            change,
            choose_executables,
            inspect_drop,
            add_dropped,
            installed_games,
            add_installed_game,
            window_icon,
            compat_available,
            game_cover,
            choose_cover,
            launch_game,
            set_shortcut,
            export_profile,
            import_profile,
            open_link,
            online_cover,
            set_steamgriddb_key,
            available_update,
            check_update,
            install_update,
            quit
        ])
        .setup(move |app| {
            let open = MenuItem::with_id(app, "open", "Abrir Liga Borderless", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &exit])?;
            let mut tray = TrayIconBuilder::with_id("ligagame")
                .menu(&menu)
                .tooltip("Liga Borderless")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => reveal(app),
                    "exit" => request_exit(app.clone()),
                    id => {
                        if let Some(id) = id.strip_prefix("toggle:") {
                            let id = id.to_owned();
                            let app = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let result = engine_task(app.clone(), move |state, engine| {
                                    let result = engine.change(Change::Toggle { id });
                                    publish(state, engine.dashboard());
                                    result.map_err(|error| error.to_string())
                                })
                                .await;
                                match result {
                                    Ok(()) => {
                                        let _ = app.emit_to("main", "ligagame-update", ());
                                    }
                                    Err(error) => display_error(&app, error),
                                }
                            });
                        }
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        reveal(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let tray = tray.build(app)?;
            tray.with_inner_tray_icon(|icon| windows::set_tray_window(icon.window_handle() as usize))?;
            // Barra de título no tema salvo antes de mostrar a janela (sem trocar na frente do usuário).
            let theme = {
                let state = app.state::<AppState>();
                let engine = lock(&state).map_err(io::Error::other)?;
                engine.profile.theme.clone().unwrap_or_else(|| "dark".into())
            };
            apply_window_theme(app.handle(), &theme);
            if !startup_tray {
                reveal(app.handle());
            }

            let shortcut = {
                let state = app.state::<AppState>();
                let engine = lock(&state).map_err(io::Error::other)?;
                engine.shortcut()
            };
            let mut hotkey = app
                .global_shortcut()
                .on_shortcut(shortcut.as_str(), shortcut_pressed)
                .is_ok();
            if !hotkey && shortcut != engine::DEFAULT_SHORTCUT {
                hotkey = app
                    .global_shortcut()
                    .on_shortcut(engine::DEFAULT_SHORTCUT, shortcut_pressed)
                    .is_ok();
            }
            {
                let state = app.state::<AppState>();
                let mut engine = lock(&state).map_err(io::Error::other)?;
                engine.hotkey = hotkey;
                publish(&state, engine.dashboard());
            }

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut tray_state = None;
                loop {
                    let state = handle.state::<AppState>();
                    let Ok(mut engine) = lock(&state) else {
                        break;
                    };
                    if state.stopping.load(Ordering::Acquire) {
                        break;
                    }
                    engine.scan();
                    let dashboard = engine.dashboard();
                    let preparing = engine.preparing();
                    let notices = engine.take_notices();
                    let refusals = engine.take_refusals();
                    let mismatches = engine.take_mismatches();
                    let english = engine.profile.language.as_deref() == Some("en");
                    let entries = dashboard.tray_entries();
                    publish(&state, dashboard);
                    drop(engine);

                    let current = Some((entries.clone(), english));
                    if tray_state != current {
                        if rebuild_tray(&handle, &entries, english).is_ok() {
                            tray_state = current;
                        }
                    }
                    if !refusals.is_empty() {
                        for game in refusals {
                            let (title, message) = if english {
                                ("One more step needed", format!("{game} undoes fullscreen. Open Liga Borderless to fix it."))
                            } else {
                                ("Falta um passo", format!("{game} desfaz a tela cheia. Abra o Liga Borderless para resolver."))
                            };
                            windows::notify(title, &message);
                        }
                    }
                    if !mismatches.is_empty() {
                        for (game, found) in mismatches {
                            let size = format!("{}×{}", found.width, found.height);
                            let monitor = format!("{}×{}", found.monitor_width, found.monitor_height);
                            let (title, message) = match (english, found.exact) {
                                (true, true) => ("Wrong resolution", format!("{game} is at {size}. Change it to {monitor} in the game's video options.")),
                                (true, false) => ("Check the resolution", format!("{game} seems to be at {size}. Check that it is {monitor} in the game's video options.")),
                                (false, true) => ("Resolução incorreta", format!("{game} está em {size}. Mude para {monitor} nas opções de vídeo do jogo.")),
                                (false, false) => ("Confira a resolução", format!("{game} parece estar em {size}. Veja se está em {monitor} nas opções de vídeo do jogo.")),
                            };
                            windows::notify(title, &message);
                        }
                    }
                    if !notices.is_empty() {
                        let title = if english { "Fullscreen on" } else { "Tela cheia ativada" };
                        for game in notices {
                            let message = if english {
                                format!("{game} is now borderless fullscreen.")
                            } else {
                                format!("{game} está em tela cheia sem bordas.")
                            };
                            windows::notify(title, &message);
                        }
                    }
                    // Durante um ajuste, confere logo; parado, economiza.
                    std::thread::sleep(Duration::from_millis(if preparing { 350 } else { 1500 }));
                }
            });

            // Trava do mouse: precisa reagir rápido à troca de janela em foco, por isso roda
            // separada da varredura. Usa try_lock para nunca esperar pelo motor.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut cursor = windows::CursorLock::default();
                let mut targets = Vec::new();
                loop {
                    let state = handle.state::<AppState>();
                    if state.stopping.load(Ordering::Acquire) {
                        cursor.release();
                        break;
                    }
                    if let Ok(engine) = state.engine.try_lock() {
                        targets = engine.cursor_targets();
                    }
                    cursor.update(&targets);
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            watch_quit_requests(app.handle().clone())?;
            watch_updates(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let (minimize, english) = state
                    .dashboard
                    .lock()
                    .map(|cached| (cached.minimize_to_tray, cached.english()))
                    .unwrap_or((false, false));
                api.prevent_close();
                if minimize {
                    if !state.tray_notice_shown.swap(true, Ordering::AcqRel) {
                        let (title, message) = if english {
                            ("Liga Borderless is still running", "It's in the tray, near the clock, and keeps detecting your games. To quit, right-click the icon and choose Quit.")
                        } else {
                            ("O Liga Borderless continua aberto", "Ele está na bandeja, perto do relógio, e segue detectando seus jogos. Para fechar de vez, clique com o botão direito no ícone e escolha Sair.")
                        };
                        windows::notify(title, message);
                    }
                    let _ = window.hide();
                } else {
                    request_exit(window.app_handle().clone());
                }
            }
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if !app.state::<AppState>().stopping.load(Ordering::Acquire) {
                    api.prevent_exit();
                    request_exit(app.clone());
                }
            }
        });
    Ok(())
}

fn main() {
    // Reaberto como administrador só para o Modo janela: faz a troca e sai, sem interface.
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.first().is_some_and(|first| first == compat::ELEVATED_ARGUMENT) {
        std::process::exit(compat::run_elevated(&arguments[1..]));
    }
    if let Err(error) = run() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let title: Vec<u16> = "Liga Borderless\0".encode_utf16().collect();
        let message: Vec<u16> = format!("Falha ao iniciar o Liga Borderless.\n{error}\0")
            .encode_utf16()
            .collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}
