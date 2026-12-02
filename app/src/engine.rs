use crate::windows::{self, Snapshot, Window, WindowLayout};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
struct Game {
    key: String,
    title: String,
    path: Option<String>,
    preset: u8,
    activations: u32,
    seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_session: Option<String>,
    favorite: bool,
    auto_apply: bool,
    category: u8,
    cover_revision: u64,
    /// Monitor fixo (nome do dispositivo, ex.: `\\.\DISPLAY2`); vazio segue a janela.
    #[serde(skip_serializing_if = "Option::is_none")]
    monitor: Option<String>,
    /// Resolução do preset 3 (personalizada, centralizada no monitor).
    width: u32,
    height: u32,
    lock_cursor: bool,
    hidden: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Profile {
    games: Vec<Game>,
    pub minimize_to_tray: bool,
    pub disable_auto_apply: bool,
    auto_fullscreen_all: bool,
    pub startup_tray: bool,
    hide_store_covers: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    shortcut: Option<String>,
    quiet_notifications: bool,
    /// Jogos do catálogo das lojas (ids como `steam:570`) ocultados pelo usuário.
    hidden_installed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// "light", "dark" ou "auto"; ausente até o painel enviar a escolha.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Buscar capas na loja Steam e na SteamGridDB pelo nome do jogo (desligado por padrão).
    online_covers: bool,
    #[serde(rename = "SteamGridDbKey", skip_serializing_if = "Option::is_none")]
    steamgriddb_key: Option<String>,
}

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+B";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenGame {
    id: String,
    title: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStats {
    title: String,
    seconds: u64,
    activations: u32,
    last_session: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    path: Option<String>,
    custom_cover: Option<(usize, u64)>,
    id: String,
    title: String,
    key: String,
    open: bool,
    managed: bool,
    applied: bool,
    favorite: bool,
    auto_apply: bool,
    preset: u8,
    activations: u32,
    seconds: u64,
    last_session: Option<String>,
    compat: bool,
    monitor: Option<String>,
    width: u32,
    height: u32,
    lock_cursor: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    live: Vec<Card>,
    library: Vec<Card>,
    active: usize,
    pub(crate) minimize_to_tray: bool,
    disable_auto_apply: bool,
    auto_fullscreen_all: bool,
    startup_enabled: bool,
    startup_tray: bool,
    hide_store_covers: bool,
    hotkey: bool,
    shortcut: String,
    notifications: bool,
    language: Option<String>,
    theme: Option<String>,
    system_theme: &'static str,
    displays: Vec<windows::Display>,
    hidden: Vec<HiddenGame>,
    hidden_installed: Vec<String>,
    stats: Vec<GameStats>,
    online_covers: bool,
    steamgriddb_key: bool,
    version: &'static str,
    error: Option<String>,
}

impl Dashboard {
    pub(crate) fn english(&self) -> bool {
        self.language.as_deref() == Some("en")
    }

    /// Jogos abertos para o menu da bandeja: (id, título, em tela cheia).
    pub(crate) fn tray_entries(&self) -> Vec<(String, String, bool)> {
        self.live
            .iter()
            .map(|card| (card.id.clone(), card.title.clone(), card.managed))
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Change {
    Toggle { id: String },
    Favorite { id: String },
    Preset { id: String, value: u8 },
    Setting { name: String, value: bool },
    Automation { value: u8 },
    GameAutomation { id: String, value: bool },
    Compat { id: String, value: bool },
    Monitor { id: String, value: Option<String> },
    Resolution { id: String, width: u32, height: u32 },
    CursorLock { id: String, value: bool },
    Hide { id: String, value: bool },
    HideInstalled { id: String, value: bool },
    Language { value: String },
    Theme { value: String },
}

pub struct Engine {
    pub profile: Profile,
    path: PathBuf,
    windows: Vec<Window>,
    installed_directories: Vec<String>,
    active: HashMap<String, Snapshot>,
    attempted: HashMap<String, Window>,
    pending_auto: HashMap<String, (WindowLayout, Instant)>,
    /// Mod de compatibilidade instalado, por caminho normalizado do executável.
    compat: HashMap<String, bool>,
    accounted: Instant,
    saved: Instant,
    dirty: bool,
    pub hotkey: bool,
    startup_enabled: bool,
    error: Option<String>,
    /// Títulos dos jogos que a automação colocou em tela cheia, para os avisos do Windows.
    notices: Vec<String>,
}

impl Engine {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let profile = match fs::read(&path) {
            Ok(bytes) => {
                serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Profile::default(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            profile,
            path,
            windows: Vec::new(),
            installed_directories: Vec::new(),
            active: HashMap::new(),
            attempted: HashMap::new(),
            pending_auto: HashMap::new(),
            compat: HashMap::new(),
            accounted: Instant::now(),
            saved: Instant::now(),
            dirty: false,
            hotkey: false,
            startup_enabled: crate::startup::enabled(),
            error: None,
            notices: Vec::new(),
        })
    }

    pub fn shortcut(&self) -> String {
        self.profile
            .shortcut
            .clone()
            .unwrap_or_else(|| DEFAULT_SHORTCUT.into())
    }

    pub fn set_shortcut(&mut self, value: &str) -> io::Result<()> {
        self.profile.shortcut = (value != DEFAULT_SHORTCUT).then(|| value.into());
        self.dirty = true;
        self.save()
    }

    pub fn online_cover_folder(&self) -> PathBuf {
        self.path.with_file_name("online-covers")
    }

    /// Pasta de cache e chave da SteamGridDB, ou `None` se as capas online estão desligadas.
    pub fn online_covers(&self) -> Option<(PathBuf, Option<String>)> {
        self.profile
            .online_covers
            .then(|| (self.online_cover_folder(), self.profile.steamgriddb_key.clone()))
    }

    pub fn set_steamgriddb_key(&mut self, key: Option<String>) -> io::Result<()> {
        self.profile.steamgriddb_key = key;
        self.dirty = true;
        crate::online::forget_misses(&self.online_cover_folder());
        self.save()
    }

    pub fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }

    /// Janelas em tela cheia cujo jogo pede o cursor preso.
    pub fn cursor_targets(&self) -> Vec<usize> {
        self.active
            .values()
            .filter(|snapshot| {
                self.game_index(&snapshot.window)
                    .is_some_and(|index| self.profile.games[index].lock_cursor)
            })
            .map(|snapshot| snapshot.window.handle)
            .collect()
    }

    fn hidden(&self, window: &Window) -> bool {
        self.game_index(window)
            .is_some_and(|index| self.profile.games[index].hidden)
    }

    /// Perfil completo com as capas personalizadas, para backup ou troca de PC.
    pub fn export(&mut self) -> io::Result<Vec<u8>> {
        self.save()?;
        let covers: HashMap<String, String> = self
            .profile
            .games
            .iter()
            .enumerate()
            .filter(|(_, game)| game.cover_revision > 0)
            .filter_map(|(index, _)| {
                use base64::{engine::general_purpose::STANDARD, Engine as _};
                let bytes = fs::read(self.cover_file(index)).ok()?;
                Some((index.to_string(), STANDARD.encode(bytes)))
            })
            .collect();
        // A chave da SteamGridDB é pessoal e não vai para o arquivo de backup.
        let mut profile = serde_json::to_value(&self.profile)?;
        if let Some(profile) = profile.as_object_mut() {
            profile.remove("SteamGridDbKey");
        }
        let bundle = serde_json::json!({
            "LigaBorderless": 1,
            "Profile": profile,
            "Covers": covers,
        });
        Ok(serde_json::to_vec_pretty(&bundle)?)
    }

    /// Aceita um arquivo de `export` ou um `perfil.json` puro.
    pub fn import(&mut self, bytes: &[u8]) -> io::Result<()> {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        let value: serde_json::Value = serde_json::from_slice(bytes)
            .map_err(|_| io::Error::other("O arquivo não é um perfil do Liga Borderless."))?;
        let (profile, covers) = match value.get("Profile") {
            Some(profile) => (profile.clone(), value.get("Covers").cloned()),
            None => (value, None),
        };
        if !profile.is_object() || profile.get("Games").is_some_and(|games| !games.is_array()) {
            return Err(io::Error::other("O arquivo não é um perfil do Liga Borderless."));
        }
        let profile: Profile = serde_json::from_value(profile)
            .map_err(|error| io::Error::other(format!("Perfil inválido: {error}")))?;
        let mut images = Vec::new();
        if let Some(serde_json::Value::Object(covers)) = covers {
            // As capas antigas são indexadas pela posição no perfil anterior.
            let _ = fs::remove_dir_all(self.path.with_file_name("covers"));
            for (index, data) in covers {
                let (Ok(index), Some(data)) = (index.parse::<usize>(), data.as_str()) else {
                    continue;
                };
                if index < profile.games.len() {
                    if let Ok(image) = STANDARD.decode(data) {
                        if image.len() <= 4 * 1024 * 1024 {
                            images.push((index, image));
                        }
                    }
                }
            }
        }
        let key = self.profile.steamgriddb_key.take();
        self.profile = profile;
        if self.profile.steamgriddb_key.is_none() {
            self.profile.steamgriddb_key = key;
        }
        for (index, image) in images {
            let destination = self.cover_file(index);
            if let Some(folder) = destination.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(destination, image)?;
        }
        self.attempted.clear();
        self.dirty = true;
        self.save()?;
        self.scan();
        Ok(())
    }

    fn save(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let directory = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("Pasta do perfil indisponível."))?;
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(file.as_file_mut(), &self.profile)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error| error.error)?;
        self.dirty = false;
        self.saved = Instant::now();
        Ok(())
    }

    fn game_index(&self, window: &Window) -> Option<usize> {
        self.profile.games.iter().position(|game| {
            game.key.to_lowercase() == window.key.to_lowercase()
                && match (&game.path, &window.path) {
                    (Some(left), Some(right)) if !left.is_empty() && !right.is_empty() => {
                        window_path(left) == window_path(right)
                    }
                    _ => true,
                }
        })
    }

    pub fn update_installed(&mut self, games: &[crate::installed::InstalledGame]) {
        self.installed_directories = games
            .iter()
            .map(|game| {
                let mut path = window_path(&game.directory.to_string_lossy());
                if !path.ends_with('\\') {
                    path.push('\\');
                }
                path
            })
            .collect();
    }

    fn is_game_window(&self, window: &Window) -> bool {
        let profile = self
            .game_index(window)
            .map(|index| &self.profile.games[index]);
        let path = window
            .path
            .as_deref()
            .or_else(|| profile.and_then(|entry| entry.path.as_deref()));
        let category = profile.map_or(0, |entry| entry.category);
        if is_game(&window.key, path, category) {
            return true;
        }
        if category != 0 {
            return false;
        }

        let key = window.key.to_lowercase();
        if PROGRAMS.contains(&key.as_str())
            || key.contains("launcher")
            || key.contains("crashreport")
        {
            return false;
        }
        path.map(window_path).is_some_and(|path| {
            self.installed_directories
                .iter()
                .any(|directory| path.starts_with(directory))
        })
    }

    fn ensure_game(&mut self, window: &Window) -> usize {
        if let Some(index) = self.game_index(window) {
            return index;
        }
        self.profile.games.push(Game {
            key: window.key.clone(),
            title: window.title.clone(),
            path: window.path.clone(),
            ..Game::default()
        });
        self.profile.games.len() - 1
    }

    fn account(&mut self) {
        let elapsed = self.accounted.elapsed().as_secs_f64().min(5.0);
        self.accounted = Instant::now();
        let games: HashSet<_> = self
            .active
            .values()
            .filter(|snapshot| snapshot.window.exists() && !snapshot.window.minimized())
            .filter_map(|snapshot| self.game_index(&snapshot.window))
            .collect();
        for index in games {
            self.profile.games[index].seconds += elapsed;
            self.dirty = true;
        }
    }

    pub fn scan(&mut self) {
        self.account();
        match windows::find() {
            Ok(mut windows) => {
                windows.retain(|window| self.is_game_window(window) && !self.hidden(window));
                self.windows = windows;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        }
        self.refresh_compat();
        self.active.retain(|_, snapshot| snapshot.window.exists());
        for snapshot in self.active.values_mut() {
            if let Err(error) = snapshot.maintain() {
                self.error = Some(format!("Falha ao manter o modo sem bordas: {error}"));
            }
        }
        self.attempted.retain(|_, window| window.exists());
        let mut previous_layouts = std::mem::take(&mut self.pending_auto);
        for window in self.windows.clone() {
            let game = self
                .game_index(&window)
                .map(|index| &self.profile.games[index]);
            let personal = game.is_some_and(|game| game.auto_apply);
            let all_games = !self.profile.disable_auto_apply && self.profile.auto_fullscreen_all;
            let favorite =
                !self.profile.disable_auto_apply && game.is_some_and(|game| game.favorite);
            let id = window.id();
            if (personal || all_games || favorite)
                && !window.minimized()
                && !self.active.contains_key(&id)
                && !self.attempted.contains_key(&id)
            {
                let Ok(layout) = window.layout() else {
                    continue;
                };
                let now = Instant::now();
                let since = previous_layouts
                    .remove(&id)
                    .filter(|(previous, _)| *previous == layout)
                    .map_or(now, |(_, since)| since);
                if now.duration_since(since) < Duration::from_secs(2) {
                    self.pending_auto.insert(id, (layout, since));
                    continue;
                }
                let preset = (all_games && !personal).then_some(0);
                match self.toggle_with_preset(&window, preset, false) {
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        self.pending_auto.insert(id, (layout, now));
                    }
                    Err(error) => self.error = Some(error.to_string()),
                    Ok(()) => {
                        if !self.profile.quiet_notifications {
                            let title = self
                                .game_index(&window)
                                .map_or(window.title.clone(), |index| {
                                    self.profile.games[index].title.clone()
                                });
                            self.notices.push(title);
                        }
                    }
                }
            }
        }
        if self.saved.elapsed().as_secs() >= 30 {
            if let Err(error) = self.save() {
                self.error = Some(format!("Falha ao salvar o perfil: {error}"));
            }
        }
    }

    fn refresh_compat(&mut self) {
        let paths: HashSet<String> = self
            .profile
            .games
            .iter()
            .filter_map(|game| game.path.as_deref())
            .chain(self.windows.iter().filter_map(|window| window.path.as_deref()))
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect();
        self.compat = paths
            .into_iter()
            .map(|path| {
                let installed = crate::compat::installed(std::path::Path::new(&path));
                (window_path(&path), installed)
            })
            .collect();
    }

    fn toggle(&mut self, window: &Window) -> io::Result<()> {
        self.toggle_with_preset(window, None, true)
    }

    fn toggle_with_preset(
        &mut self,
        window: &Window,
        override_preset: Option<u8>,
        activate: bool,
    ) -> io::Result<()> {
        self.account();
        let id = window.id();
        self.attempted.insert(id.clone(), window.clone());
        if let Some(snapshot) = self.active.get(&id) {
            snapshot.restore()?;
            self.active.remove(&id);
            return Ok(());
        }
        let game = self
            .game_index(window)
            .map(|index| &self.profile.games[index]);
        let layout = windows::Placement {
            preset: override_preset.unwrap_or_else(|| game.map_or(0, |game| game.preset)),
            monitor: game.and_then(|game| game.monitor.as_deref()),
            size: game
                .filter(|game| game.width > 0 && game.height > 0)
                .map(|game| (game.width, game.height)),
        };
        let snapshot = match windows::apply(window, &layout, activate) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                self.attempted.remove(&id);
                return Err(error);
            }
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                return Err(io::Error::new(
                    error.kind(),
                    "O Windows negou o ajuste da janela. Verifique se o jogo e o Liga Borderless foram abertos com o mesmo nível de privilégio.",
                ));
            }
            result => result?,
        };
        self.active.insert(id, snapshot);
        let index = self.ensure_game(window);
        let game = &mut self.profile.games[index];
        game.activations = game.activations.saturating_add(1);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        game.last_session = Some(format!("/Date({timestamp})/"));
        self.dirty = true;
        Ok(())
    }

    fn resolve(&mut self, id: &str) -> io::Result<(usize, Option<Window>)> {
        if let Some(index) = id
            .strip_prefix("g:")
            .and_then(|value| value.parse::<usize>().ok())
        {
            if index < self.profile.games.len() {
                let current = self
                    .windows
                    .iter()
                    .find(|window| self.game_index(window) == Some(index))
                    .cloned();
                return Ok((index, current));
            }
        }
        if let Some(window) = self
            .windows
            .iter()
            .find(|window| window.id() == id && window.exists())
            .cloned()
        {
            return Ok((self.ensure_game(&window), Some(window)));
        }
        Err(io::Error::other(
            "A janela ou o perfil não está mais disponível.",
        ))
    }

    pub fn change(&mut self, change: Change) -> io::Result<()> {
        match change {
            Change::Toggle { id } => {
                let window = self.resolve(&id)?.1.ok_or_else(|| {
                    io::Error::other("Abra a janela antes de ativar o modo sem borda.")
                })?;
                self.toggle(&window)?;
            }
            Change::Favorite { id } => {
                let (index, _) = self.resolve(&id)?;
                let game = &mut self.profile.games[index];
                game.favorite = !game.favorite;
                self.dirty = true;
            }
            Change::Preset { id, value } if value <= 3 => {
                let (index, _) = self.resolve(&id)?;
                self.profile.games[index].preset = value;
                self.dirty = true;
            }
            Change::Monitor { id, value } => {
                let (index, _) = self.resolve(&id)?;
                self.profile.games[index].monitor = value.filter(|name| !name.is_empty());
                self.dirty = true;
            }
            Change::Resolution { id, width, height } => {
                if !(320..=16384).contains(&width) || !(200..=16384).contains(&height) {
                    return Err(io::Error::other(
                        "Use uma resolução entre 320×200 e 16384×16384.",
                    ));
                }
                let (index, _) = self.resolve(&id)?;
                let game = &mut self.profile.games[index];
                game.width = width;
                game.height = height;
                game.preset = 3;
                self.dirty = true;
            }
            Change::CursorLock { id, value } => {
                let (index, _) = self.resolve(&id)?;
                self.profile.games[index].lock_cursor = value;
                self.dirty = true;
            }
            Change::Hide { id, value } => {
                let (index, _) = self.resolve(&id)?;
                self.profile.games[index].hidden = value;
                self.dirty = true;
                self.save()?;
                self.scan();
                return Ok(());
            }
            Change::HideInstalled { id, value } => {
                self.profile.hidden_installed.retain(|hidden| *hidden != id);
                if value {
                    self.profile.hidden_installed.push(id);
                }
                self.dirty = true;
            }
            Change::Theme { value } => {
                if !matches!(value.as_str(), "light" | "dark" | "auto") {
                    return Err(io::Error::other("Tema inválido."));
                }
                self.profile.theme = Some(value);
                self.dirty = true;
            }
            Change::Language { value } => {
                self.profile.language = matches!(value.as_str(), "pt" | "en").then_some(value);
                self.dirty = true;
            }
            Change::Automation { value } if value <= 2 => {
                self.profile.disable_auto_apply = value == 0;
                self.profile.auto_fullscreen_all = value == 2;
                self.dirty = true;
            }
            Change::GameAutomation { id, value } => {
                let (index, window) = self.resolve(&id)?;
                let previous = self.profile.games[index].auto_apply;
                let was_dirty = self.dirty;
                self.profile.games[index].auto_apply = value;
                self.dirty = true;
                if let Err(error) = self.save() {
                    self.profile.games[index].auto_apply = previous;
                    self.dirty = was_dirty;
                    return Err(error);
                }
                if value {
                    let follows_global = !self.profile.disable_auto_apply
                        && (self.profile.auto_fullscreen_all || self.profile.games[index].favorite);
                    if let Some(window) = window.filter(|_| !follows_global) {
                        self.attempted.insert(window.id(), window);
                    }
                }
                return Ok(());
            }
            Change::Compat { id, value } => {
                let (index, window) = self.resolve(&id)?;
                let path = window
                    .and_then(|window| window.path)
                    .or_else(|| self.profile.games[index].path.clone())
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| {
                        io::Error::other("O executável deste jogo não foi identificado. Use Adicionar jogo para localizá-lo.")
                    })?;
                let executable = std::path::Path::new(&path);
                if value {
                    crate::compat::install(executable)?;
                } else {
                    crate::compat::remove(executable)?;
                }
                self.compat
                    .insert(window_path(&path), crate::compat::installed(executable));
                return Ok(());
            }
            Change::Setting { name, value } => {
                match name.as_str() {
                    "startup" => {
                        crate::startup::set_enabled(value)?;
                        self.startup_enabled = value;
                        return Ok(());
                    }
                    "storeCovers" => self.profile.hide_store_covers = !value,
                    "startupTray" => self.profile.startup_tray = value,
                    "tray" => self.profile.minimize_to_tray = value,
                    "notifications" => self.profile.quiet_notifications = !value,
                    "onlineCovers" => {
                        self.profile.online_covers = value;
                        if value {
                            crate::online::forget_misses(&self.online_cover_folder());
                        }
                    }
                    _ => return Err(io::Error::other("Configuração inválida.")),
                }
                self.dirty = true;
            }
            _ => return Err(io::Error::other("Opção inválida.")),
        }
        self.save()
    }

    pub fn toggle_foreground(&mut self, handle: usize) -> io::Result<()> {
        // O atalho é um pedido explícito sobre a janela em foco: vale para qualquer
        // jogo em janela, mesmo fora das pastas e da lista de jogos conhecidos.
        let Some(window) = windows::find()?
            .into_iter()
            .find(|window| window.handle == handle)
        else {
            return Ok(());
        };
        if SHELL.contains(&window.key.to_lowercase().as_str()) {
            return Ok(());
        }
        let detected = self.is_game_window(&window);
        self.toggle(&window)?;
        if !detected && self.active.contains_key(&window.id()) {
            let index = self.ensure_game(&window);
            self.profile.games[index].category = 1;
            self.dirty = true;
            self.windows.push(window);
        }
        self.save()
    }

    pub fn add_executables(
        &mut self,
        paths: Vec<PathBuf>,
        title: Option<&str>,
        configure_automation: bool,
    ) -> io::Result<()> {
        let mut added = false;
        for path in paths {
            if !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
                || !path.is_file()
            {
                continue;
            }
            let Some(key) = path.file_stem().and_then(|key| key.to_str()) else {
                continue;
            };
            let window = Window {
                handle: 0,
                pid: 0,
                thread: 0,
                title: title.unwrap_or(key).into(),
                key: key.into(),
                path: Some(path.to_string_lossy().into_owned()),
            };
            let index = self.ensure_game(&window);
            let game = &mut self.profile.games[index];
            if configure_automation {
                game.auto_apply = true;
            } else {
                game.favorite = true;
            }
            game.category = 1;
            game.path = window.path;
            if let Some(title) = title {
                game.title = title.into();
            }
            added = true;
        }
        if added {
            self.dirty = true;
            self.save()?;
            self.scan();
        }
        Ok(())
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        self.account();
        let mut failure = None;
        self.active.retain(|_, snapshot| match snapshot.restore() {
            Ok(()) => false,
            Err(error) => {
                failure = Some(error);
                true
            }
        });
        self.save()?;
        failure.map_or(Ok(()), Err)
    }

    fn cover_file(&self, index: usize) -> PathBuf {
        self.path
            .with_file_name("covers")
            .join(format!("{index}.cover"))
    }

    pub fn custom_cover(&self, index: usize) -> Option<PathBuf> {
        self.profile
            .games
            .get(index)
            .filter(|game| game.cover_revision > 0)?;
        Some(self.cover_file(index))
    }

    pub fn set_cover(&mut self, id: &str, image: &[u8]) -> io::Result<()> {
        let (index, _) = self.resolve(id)?;
        let destination = self.cover_file(index);
        let folder = destination
            .parent()
            .ok_or_else(|| io::Error::other("Pasta de capas indisponível."))?;
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(image)?;
        file.persist(destination).map_err(|error| error.error)?;
        let game = &mut self.profile.games[index];
        game.cover_revision = game.cover_revision.saturating_add(1);
        self.dirty = true;
        self.save()
    }

    fn card(&self, id: String, window: Option<&Window>, game: Option<&Game>) -> Card {
        let key = window
            .map(|window| window.key.as_str())
            .or_else(|| game.map(|game| game.key.as_str()))
            .unwrap_or("");
        let title = window
            .map(|window| window.title.as_str())
            .or_else(|| game.map(|game| game.title.as_str()))
            .unwrap_or(key);
        let profile_index = id
            .strip_prefix("g:")
            .and_then(|index| index.parse::<usize>().ok())
            .or_else(|| window.and_then(|window| self.game_index(window)));
        let snapshot = window
            .filter(|window| window.exists())
            .and_then(|window| self.active.get(&window.id()));
        let path = window
            .and_then(|window| window.path.clone())
            .or_else(|| game.and_then(|game| game.path.clone()));
        Card {
            compat: path
                .as_deref()
                .is_some_and(|path| self.compat.get(&window_path(path)) == Some(&true)),
            path,
            custom_cover: profile_index.and_then(|index| {
                game.filter(|game| game.cover_revision > 0)
                    .map(|game| (index, game.cover_revision))
            }),
            id,
            title: title.into(),
            key: key.into(),
            open: window.is_some(),
            managed: snapshot.is_some(),
            applied: snapshot.is_some_and(|snapshot| snapshot.confirmed),
            favorite: game.is_some_and(|game| game.favorite),
            auto_apply: game.is_some_and(|game| game.auto_apply),
            preset: game.map_or(0, |game| game.preset),
            activations: game.map_or(0, |game| game.activations),
            seconds: game.map_or(0, |game| game.seconds as u64),
            last_session: game.and_then(|game| game.last_session.clone()),
            monitor: game.and_then(|game| game.monitor.clone()),
            width: game.map_or(0, |game| game.width),
            height: game.map_or(0, |game| game.height),
            lock_cursor: game.is_some_and(|game| game.lock_cursor),
        }
    }

    pub fn executable_path(&self, id: &str) -> Option<&str> {
        if let Some(index) = id
            .strip_prefix("g:")
            .and_then(|value| value.parse::<usize>().ok())
        {
            return self.profile.games.get(index)?.path.as_deref();
        }
        self.windows
            .iter()
            .find(|window| window.id() == id && window.exists())?
            .path
            .as_deref()
    }

    pub fn dashboard(&self) -> Dashboard {
        let mut live: Vec<_> = self
            .windows
            .iter()
            .map(|window| {
                self.card(
                    window.id(),
                    Some(window),
                    self.game_index(window)
                        .map(|index| &self.profile.games[index]),
                )
            })
            .collect();
        let mut library: Vec<_> = self
            .profile
            .games
            .iter()
            .enumerate()
            .filter(|(_, game)| {
                !game.hidden
                    && (game.auto_apply
                        || (game.favorite || game.category == 1)
                            && is_game(&game.key, game.path.as_deref(), game.category))
            })
            .map(|(index, game)| {
                let window = self
                    .windows
                    .iter()
                    .find(|window| self.game_index(window) == Some(index));
                let mut card = self.card(format!("g:{index}"), window, Some(game));
                card.title.clone_from(&game.title);
                card
            })
            .collect();
        for cards in [&mut live, &mut library] {
            cards.sort_by_cached_key(|card| card.title.to_lowercase());
        }
        Dashboard {
            live,
            library,
            active: self
                .active
                .values()
                .filter(|snapshot| snapshot.window.exists())
                .count(),
            minimize_to_tray: self.profile.minimize_to_tray,
            disable_auto_apply: self.profile.disable_auto_apply,
            auto_fullscreen_all: self.profile.auto_fullscreen_all,
            startup_enabled: self.startup_enabled,
            startup_tray: self.profile.startup_tray,
            hide_store_covers: self.profile.hide_store_covers,
            hotkey: self.hotkey,
            shortcut: self.shortcut(),
            notifications: !self.profile.quiet_notifications,
            language: self.profile.language.clone(),
            theme: self.profile.theme.clone(),
            system_theme: if windows::system_light_theme() { "light" } else { "dark" },
            displays: windows::displays(),
            hidden: self
                .profile
                .games
                .iter()
                .enumerate()
                .filter(|(_, game)| game.hidden)
                .map(|(index, game)| HiddenGame {
                    id: format!("g:{index}"),
                    title: game.title.clone(),
                })
                .collect(),
            hidden_installed: self.profile.hidden_installed.clone(),
            stats: self
                .profile
                .games
                .iter()
                .filter(|game| game.activations > 0 || game.seconds >= 60.0)
                .map(|game| GameStats {
                    title: game.title.clone(),
                    seconds: game.seconds as u64,
                    activations: game.activations,
                    last_session: game.last_session.clone(),
                })
                .collect(),
            online_covers: self.profile.online_covers,
            steamgriddb_key: self.profile.steamgriddb_key.is_some(),
            version: env!("CARGO_PKG_VERSION"),
            error: self.error.clone(),
        }
    }
}

fn window_path(path: &str) -> String {
    let normalized = path.replace('/', "\\");
    normalized
        .strip_prefix(r"\\?\")
        .unwrap_or(&normalized)
        .to_lowercase()
}

fn is_game(key: &str, path: Option<&str>, category: u8) -> bool {
    if category != 0 {
        return category == 1;
    }
    let key = key.to_lowercase();
    if PROGRAMS.contains(&key.as_str()) {
        return false;
    }
    if GAMES.contains(&key.as_str())
        || key.ends_with("-win64-shipping")
        || key.ends_with("-win32-shipping")
    {
        return true;
    }
    let path = path.unwrap_or("").to_lowercase().replace('/', "\\");
    !path.contains("\\launcher\\")
        && !path.contains("\\redist\\")
        && !key.contains("launcher")
        && !key.contains("crashreport")
        && GAME_DIRECTORIES
            .iter()
            .any(|directory| path.contains(directory))
}

const PROGRAMS: &[&str] = &[
    "explorer",
    "chrome",
    "msedge",
    "firefox",
    "opera",
    "brave",
    "discord",
    "chatgpt",
    "claude",
    "code",
    "code - insiders",
    "steam",
    "epicgameslauncher",
    "galaxyclient",
    "battle.net",
    "riotclientservices",
    "robloxstudiobeta",
    "minecraftlauncher",
    "winword",
    "excel",
    "powerpnt",
    "notepad",
    "taskmgr",
    "windowsterminal",
    "obs64",
    "spotify",
];
/// Processos do próprio Windows (área de trabalho, barra de tarefas) que nunca são ajustados.
const SHELL: &[&str] = &["explorer", "shellexperiencehost", "startmenuexperiencehost"];
const GAMES: &[&str] = &[
    "cs2",
    "csgo",
    "dota2",
    "hl2",
    "gta5",
    "gta5_enhanced",
    "rdr2",
    "minecraft.windows",
    "robloxplayerbeta",
    "valorant-win64-shipping",
    "league of legends",
    "overwatch",
    "rocketleague",
    "eldenring",
    "stardew valley",
    "terraria",
    "ffxiv_dx11",
    "ts4_x64",
    "fortniteclient-win64-shipping",
    "cyberpunk2077",
    "witcher3",
    "warframe.x64",
];
const GAME_DIRECTORIES: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\gog games\",
    r"\xboxgames\",
    r"\ubisoft game launcher\games\",
    r"\ea games\",
    r"\origin games\",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_in(folder: &std::path::Path) -> Engine {
        Engine::open(folder.join("perfil.json")).expect("open")
    }

    #[test]
    fn export_and_import_round_trip_keeps_games_settings_and_covers() {
        let source = tempfile::tempdir().unwrap();
        let mut engine = engine_in(source.path());
        engine.profile.games.push(Game {
            key: "game".into(),
            title: "Jogo de Teste".into(),
            favorite: true,
            monitor: Some(r"\\.\DISPLAY2".into()),
            width: 1280,
            height: 720,
            preset: 3,
            lock_cursor: true,
            cover_revision: 1,
            ..Game::default()
        });
        engine.profile.shortcut = Some("Ctrl+Shift+F9".into());
        engine.dirty = true;
        fs::create_dir_all(engine.cover_file(0).parent().unwrap()).unwrap();
        fs::write(engine.cover_file(0), b"cover-bytes").unwrap();
        let exported = engine.export().expect("export");

        let target = tempfile::tempdir().unwrap();
        let mut restored = engine_in(target.path());
        restored.import(&exported).expect("import");
        let game = &restored.profile.games[0];
        assert_eq!(game.title, "Jogo de Teste");
        assert_eq!((game.width, game.height, game.preset), (1280, 720, 3));
        assert_eq!(game.monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        assert!(game.favorite && game.lock_cursor);
        assert_eq!(restored.shortcut(), "Ctrl+Shift+F9");
        assert_eq!(fs::read(restored.cover_file(0)).unwrap(), b"cover-bytes");
        assert!(target.path().join("perfil.json").is_file());
    }

    #[test]
    fn import_rejects_files_that_are_not_profiles() {
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());
        assert!(engine.import(b"not json").is_err());
        assert!(engine.import(br#"{"Games": 5}"#).is_err());
        assert!(engine.import(br#"[1, 2]"#).is_err());
    }

    #[test]
    fn hidden_games_leave_the_library() {
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());
        engine.profile.games.push(Game {
            key: "game".into(),
            title: "Oculto".into(),
            favorite: true,
            category: 1,
            ..Game::default()
        });
        assert_eq!(engine.dashboard().library.len(), 1);
        engine
            .change(Change::Hide { id: "g:0".into(), value: true })
            .unwrap();
        let dashboard = engine.dashboard();
        assert!(dashboard.library.is_empty());
        assert_eq!(dashboard.hidden.len(), 1);
    }
}
