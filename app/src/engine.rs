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
    /// Manter a resolução interna do jogo igual à do monitor.
    native_resolution: bool,
    /// Valor que o jogo tinha antes, para devolver ao desligar a opção.
    #[serde(skip_serializing_if = "Option::is_none")]
    previous_mode: Option<u32>,
    /// O usuário desligou o ajuste; ativar a tela cheia não o religa.
    native_declined: bool,
    /// Método aprendido: este jogo só cobre o monitor se for maximizado.
    learned_maximize: bool,
    /// Aprendido: o jogo desfez a tela cheia por fora.
    refused: bool,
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

/// Programa aberto que parece um jogo e ainda não está na lista.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    id: String,
    title: String,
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
    /// Versão do DirectX, para distinguir versões do mesmo jogo.
    graphics: Option<&'static str>,
    /// Modo janela: `None` quando não se aplica ao jogo; senão, se está instalado.
    window_mode: Option<bool>,
    monitor: Option<String>,
    width: u32,
    height: u32,
    lock_cursor: bool,
    /// O jogo desfez a tela cheia todas as vezes.
    stuck: bool,
    needs_compat: bool,
    /// Nome do emulador, quando o executável é um emulador conhecido.
    emulator: Option<&'static str>,
    /// Jogo aberto dentro do emulador.
    playing: Option<String>,
    /// `None` quando o app não sabe ajustar a resolução deste jogo.
    native_resolution: Option<bool>,
    resolution_pending: bool,
    /// Jogo aberto numa resolução diferente da do monitor.
    mismatch: Option<windows::Mismatch>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    live: Vec<Card>,
    library: Vec<Card>,
    suggestions: Vec<Suggestion>,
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
    WindowMode { id: String, value: bool },
    Monitor { id: String, value: Option<String> },
    Resolution { id: String, width: u32, height: u32 },
    CursorLock { id: String, value: bool },
    NativeResolution { id: String, value: bool },
    Retry { id: String },
    Suggestion { id: String, accept: bool },
    Hide { id: String, value: bool },
    HideInstalled { id: String, value: bool },
    Language { value: String },
    Theme { value: String },
}

pub struct Engine {
    pub profile: Profile,
    path: PathBuf,
    windows: Vec<Window>,
    suggested: Vec<Window>,
    game_like: HashMap<String, bool>,
    installed_directories: Vec<String>,
    active: HashMap<String, Snapshot>,
    attempted: HashMap<String, Window>,
    pending_auto: HashMap<String, (WindowLayout, Instant)>,
    /// Mod de compatibilidade instalado, por caminho normalizado do executável.
    compat: HashMap<String, bool>,
    /// Jogos que só ficam sem bordas com o mod, por caminho (calculado uma vez).
    needs_mod: HashMap<String, bool>,
    /// DirectX e Modo janela por caminho normalizado (o executável é lido uma vez).
    graphics: HashMap<String, (Option<&'static str>, Option<Vec<PathBuf>>)>,
    accounted: Instant,
    saved: Instant,
    dirty: bool,
    pub hotkey: bool,
    startup_enabled: bool,
    error: Option<String>,
    /// Títulos dos jogos que a automação colocou em tela cheia, para os avisos do Windows.
    notices: Vec<String>,
    /// Janelas que já geraram o aviso de tela cheia recusada.
    warned: HashSet<String>,
    refusals: Vec<String>,
    /// Resolução errada por janela: desde quando e se o aviso já saiu.
    mismatches: HashMap<String, (windows::Mismatch, Instant, bool)>,
    mismatch_notices: Vec<(String, windows::Mismatch)>,
    /// Janelas de emulador colocadas em tela cheia com um jogo aberto.
    emulated: HashSet<String>,
    /// Janelas principais minimizadas enquanto o emulador roda um jogo, por processo.
    tucked: HashMap<u32, Vec<Window>>,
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
            suggested: Vec::new(),
            game_like: HashMap::new(),
            installed_directories: Vec::new(),
            active: HashMap::new(),
            attempted: HashMap::new(),
            pending_auto: HashMap::new(),
            compat: HashMap::new(),
            needs_mod: HashMap::new(),
            graphics: HashMap::new(),
            accounted: Instant::now(),
            saved: Instant::now(),
            dirty: false,
            hotkey: false,
            startup_enabled: crate::startup::enabled(),
            error: None,
            notices: Vec::new(),
            warned: HashSet::new(),
            refusals: Vec::new(),
            mismatches: HashMap::new(),
            mismatch_notices: Vec::new(),
            emulated: HashSet::new(),
            tucked: HashMap::new(),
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

    /// Separa, entre as janelas abertas, as que parecem jogos ainda desconhecidos.
    fn suggest(&mut self, windows: &[Window]) {
        let mut seen = HashSet::new();
        let mut suggested = Vec::new();
        for window in windows {
            let Some(path) = window.path.as_deref() else {
                continue;
            };
            let key = window.key.to_lowercase();
            if self.game_index(window).is_some()
                || self.is_game_window(window)
                || PROGRAMS.contains(&key.as_str())
                || SHELL.contains(&key.as_str())
                || key.contains("launcher")
                || crate::installed::is_launcher_path(path)
                || !seen.insert(window_path(path))
            {
                continue;
            }
            let likely = *self
                .game_like
                .entry(window_path(path))
                .or_insert_with(|| crate::compat::looks_like_game(std::path::Path::new(path)));
            if likely {
                suggested.push(window.clone());
            }
        }
        self.suggested = suggested;
    }

    /// Guarda o executável do emulador na primeira vez que ele é visto aberto, para o card
    /// continuar na lista (com o botão Abrir) depois que ele fechar.
    fn remember_emulators(&mut self, windows: &[Window]) {
        for window in windows {
            if window.path.is_none() || crate::emulators::find(&window.key).is_none() {
                continue;
            }
            let index = self.ensure_game(window);
            let game = &mut self.profile.games[index];
            // O emulador pode ter sido movido ou atualizado para outra pasta.
            if game.category != 1 || game.path != window.path {
                game.category = 1;
                game.path.clone_from(&window.path);
                self.dirty = true;
            }
        }
        if let Err(error) = self.save() {
            self.error = Some(format!("Falha ao salvar o perfil: {error}"));
        }
    }

    /// Ao começar um jogo, a janela principal do emulador vai para a barra de tarefas; ao
    /// terminar, volta. Só age na mudança: se a pessoa a restaurar, ela fica.
    fn tuck_emulators(&mut self, windows: &[Window]) {
        let running: HashSet<u32> = windows
            .iter()
            .filter(|window| {
                playing_in_emulator(window)
                    && crate::emulators::find(&window.key)
                        .is_some_and(|emulator| emulator.separate_window)
            })
            .map(|window| window.pid)
            .collect();
        for &pid in &running {
            self.tucked.entry(pid).or_insert_with(|| {
                let main: Vec<Window> = windows
                    .iter()
                    .filter(|window| {
                        window.pid == pid && !playing_in_emulator(window) && !window.minimized()
                    })
                    .cloned()
                    .collect();
                main.iter().for_each(Window::minimize);
                main
            });
        }
        self.tucked.retain(|pid, main| {
            let playing = running.contains(pid);
            if !playing {
                main.iter().for_each(Window::unminimize);
            }
            playing
        });
    }

    /// O jogo do emulador terminou: a janela volta ao normal (senão o menu do emulador fica
    /// sem barra de título, sem como fechar) e o próximo jogo pode entrar em tela cheia.
    fn release_finished_games(&mut self) {
        self.emulated.retain(|id| self.active.contains_key(id));
        let finished: Vec<String> = self
            .emulated
            .iter()
            .filter(|id| {
                !self
                    .windows
                    .iter()
                    .any(|window| window.id() == **id && playing_in_emulator(window))
            })
            .cloned()
            .collect();
        for id in finished {
            let Some(snapshot) = self.active.get(&id) else {
                continue;
            };
            // Janela ocupada: tenta de novo na próxima varredura.
            if snapshot.restore().is_ok() {
                self.active.remove(&id);
                self.attempted.remove(&id);
                self.emulated.remove(&id);
            }
        }
    }

    /// Guarda o que funcionou (ou não) em cada jogo, para acertar de primeira na próxima vez.
    fn learn(&mut self) {
        let results: Vec<_> = self
            .active
            .values()
            .filter(|snapshot| snapshot.gave_up || snapshot.confirmed && snapshot.used_maximize)
            .map(|snapshot| (snapshot.window.clone(), snapshot.gave_up))
            .collect();
        for (window, refused) in results {
            let Some(index) = self.game_index(&window) else {
                continue;
            };
            let game = &mut self.profile.games[index];
            if refused && !game.refused {
                game.refused = true;
                if let Some(path) = window.path.as_deref() {
                    self.needs_mod.remove(&window_path(path));
                }
                self.dirty = true;
            } else if !refused && !game.learned_maximize {
                game.learned_maximize = true;
                self.dirty = true;
            }
        }
    }

    /// Há um ajuste em andamento, que merece ser conferido logo.
    pub fn preparing(&self) -> bool {
        self.active.values().any(|snapshot| {
            !snapshot.confirmed && !snapshot.gave_up && !snapshot.window.minimized()
        })
    }

    /// Jogos que recusaram a tela cheia desde a última consulta.
    pub fn take_refusals(&mut self) -> Vec<String> {
        std::mem::take(&mut self.refusals)
    }

    pub fn take_mismatches(&mut self) -> Vec<(String, windows::Mismatch)> {
        std::mem::take(&mut self.mismatch_notices)
    }

    /// Emuladores têm resolução interna própria e ficam de fora.
    fn mismatch(&self, window: &Window) -> Option<windows::Mismatch> {
        if window.minimized() || crate::emulators::find(&window.key).is_some() {
            return None;
        }
        let snapshot = self.active.get(&window.id());
        let found = windows::mismatch(window, snapshot.and_then(|snapshot| snapshot.game_size))?;
        (found.exact || snapshot.is_some()).then_some(found)
    }

    /// Avisa uma vez por janela e resolução, depois de ela se manter (aberturas mudam rápido).
    fn report_mismatches(&mut self) {
        let mut previous = std::mem::take(&mut self.mismatches);
        for window in &self.windows {
            let id = window.id();
            if window.minimized() {
                if let Some(entry) = previous.remove(&id) {
                    self.mismatches.insert(id, entry);
                }
                continue;
            }
            let Some(found) = self.mismatch(window) else {
                continue;
            };
            let (since, mut warned) = previous
                .remove(&id)
                .filter(|(before, ..)| *before == found)
                .map_or((Instant::now(), false), |(_, since, warned)| (since, warned));
            if !warned && since.elapsed() >= Duration::from_secs(5) {
                warned = true;
                if !self.profile.quiet_notifications {
                    let title = self
                        .game_index(window)
                        .map_or(window.title.clone(), |index| {
                            self.profile.games[index].title.clone()
                        });
                    self.mismatch_notices.push((title, found));
                }
            }
            self.mismatches.insert(id, (found, since, warned));
        }
    }

    fn report_refusals(&mut self) {
        let refused: Vec<_> = self
            .active
            .iter()
            .filter(|(id, snapshot)| snapshot.gave_up && !self.warned.contains(*id))
            .map(|(id, snapshot)| (id.clone(), snapshot.window.clone()))
            .collect();
        for (id, window) in refused {
            self.warned.insert(id);
            // Com o mod instalado, quem cuida da janela é ele.
            let handled = window.path.as_deref().is_some_and(|path| {
                self.compat.get(&window_path(path)) == Some(&true)
            });
            if !handled && !self.profile.quiet_notifications {
                let title = self
                    .game_index(&window)
                    .map_or(window.title.clone(), |index| self.profile.games[index].title.clone());
                self.refusals.push(title);
            }
        }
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
        if window.path.as_deref().is_some_and(crate::installed::is_launcher_path) {
            return false;
        }
        let profile = self
            .game_index(window)
            .map(|index| &self.profile.games[index]);
        let path = window
            .path
            .as_deref()
            .or_else(|| profile.and_then(|entry| entry.path.as_deref()));
        let category = profile.map_or(0, |entry| entry.category);
        if category != 2 && crate::emulators::find(&window.key).is_some() {
            return true;
        }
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

    /// Identificador de um jogo oculto com este executável, para um arquivo arrastado.
    pub fn hidden_game(&self, executable: &std::path::Path) -> Option<String> {
        let window = Window {
            handle: 0,
            pid: 0,
            thread: 0,
            title: String::new(),
            key: executable.file_stem()?.to_str()?.into(),
            path: Some(executable.to_string_lossy().into_owned()),
        };
        self.game_index(&window)
            .filter(|&index| self.profile.games[index].hidden)
            .map(|index| format!("g:{index}"))
    }

    fn ensure_game(&mut self, window: &Window) -> usize {
        if let Some(index) = self.game_index(window) {
            return index;
        }
        self.profile.games.push(Game {
            key: window.key.clone(),
            title: crate::emulators::find(&window.key)
                .map_or_else(|| window.title.clone(), |emulator| emulator.name.into()),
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
                self.suggest(&windows);
                windows.retain(|window| self.is_game_window(window) && !self.hidden(window));
                self.remember_emulators(&windows);
                self.tuck_emulators(&windows);
                prefer_game_windows(&mut windows);
                self.windows = windows;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        }
        self.refresh_compat();
        self.keep_native_resolution();
        self.active.retain(|_, snapshot| snapshot.window.exists());
        self.release_finished_games();
        for snapshot in self.active.values_mut() {
            if let Err(error) = snapshot.maintain() {
                self.error = Some(format!("Falha ao manter o modo sem bordas: {error}"));
            }
        }
        self.learn();
        self.report_refusals();
        self.report_mismatches();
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
                // Sem jogo, a janela principal do emulador fica como está.
                && !crate::emulators::find(&window.key).is_some_and(|emulator| {
                    emulator.separate_window
                        && crate::emulators::playing(emulator, &window.title).is_none()
                })
            {
                if window.path.as_deref().is_some_and(|path| self.missing_mod(path)) {
                    // Nem tenta: só avisa uma vez.
                    self.attempted.insert(id, window.clone());
                    if !self.profile.quiet_notifications {
                        self.refusals.push(window.title.clone());
                    }
                    continue;
                }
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
                match self.toggle_window(&window, false) {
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

    /// Valor de resolução que o jogo usa para o monitor onde ele fica em tela cheia.
    fn monitor_mode(&self, index: usize) -> Option<u32> {
        let game = &self.profile.games[index];
        let format = crate::gameres::format(&game.key)?;
        let displays = windows::displays();
        let display = displays.iter().find(|display| display.primary)?;
        crate::gameres::mode_for(format, display.width, display.height)
    }

    /// Passa a manter a resolução do jogo igual à do monitor, guardando a anterior.
    fn use_native_resolution(&mut self, index: usize) -> io::Result<()> {
        let Some(format) = crate::gameres::format(&self.profile.games[index].key) else {
            return Ok(());
        };
        let files = crate::gameres::files(format);
        let Some(first) = files.first() else {
            return Err(io::Error::other(
                "Abra o jogo uma vez e salve as opções de vídeo antes de ativar.",
            ));
        };
        if self.monitor_mode(index).is_none() {
            return Err(io::Error::other(
                "Neste jogo, o ajuste automático só funciona em monitores 1920×1080 ou 1280×720.",
            ));
        }
        let previous = crate::gameres::current(format, first)?;
        let game = &mut self.profile.games[index];
        game.previous_mode.get_or_insert(previous);
        game.native_resolution = true;
        self.dirty = true;
        Ok(())
    }

    /// Ao ativar a tela cheia, a resolução vai junto, a não ser que o usuário tenha desligado.
    fn adopt_native_resolution(&mut self, index: usize) {
        let game = &self.profile.games[index];
        if !game.native_resolution && !game.native_declined {
            // Sem arquivo de vídeo ou monitor sem suporte: a tela cheia funciona do mesmo jeito.
            let _ = self.use_native_resolution(index);
        }
    }

    /// O jogo está aberto numa resolução diferente: a nova só vale depois de reabrir.
    fn resolution_pending(&self, index: usize) -> bool {
        let game = &self.profile.games[index];
        let Some(format) = crate::gameres::format(&game.key) else {
            return false;
        };
        game.native_resolution
            && self.monitor_mode(index).is_some_and(|mode| {
                crate::gameres::files(format).first().is_some_and(|file| {
                    crate::gameres::current(format, file).is_ok_and(|current| current != mode)
                })
            })
    }

    /// Reaplica a resolução nos jogos fechados, que leem o arquivo só ao abrir.
    fn keep_native_resolution(&mut self) {
        for index in 0..self.profile.games.len() {
            let game = &self.profile.games[index];
            let Some(format) = crate::gameres::format(&game.key) else {
                continue;
            };
            if !game.native_resolution
                || self
                    .windows
                    .iter()
                    .any(|window| self.game_index(window) == Some(index))
            {
                continue;
            }
            let Some(mode) = self.monitor_mode(index) else {
                continue;
            };
            for file in crate::gameres::files(format) {
                if let Err(error) = crate::gameres::set(format, &file, mode) {
                    self.error = Some(format!("Falha ao ajustar a resolução do jogo: {error}"));
                }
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
        let refused: HashSet<String> = self
            .profile
            .games
            .iter()
            .filter(|game| game.refused)
            .filter_map(|game| game.path.as_deref().map(window_path))
            .collect();
        for path in &paths {
            let normalized = window_path(path);
            let learned = refused.contains(&normalized);
            self.needs_mod.entry(normalized).or_insert_with(|| {
                let executable = std::path::Path::new(path);
                crate::compat::needed(executable)
                    || learned && crate::compat::available(executable)
            });
        }
        for path in &paths {
            let executable = std::path::Path::new(path);
            self.graphics.entry(window_path(path)).or_insert_with(|| {
                let emulator = executable
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| crate::emulators::find(stem).is_some());
                if emulator {
                    return (None, None);
                }
                (crate::compat::graphics(executable), crate::compat::window_targets(executable))
            });
        }
        self.compat = paths
            .into_iter()
            .map(|path| {
                let installed = crate::compat::installed(std::path::Path::new(&path));
                (window_path(&path), installed)
            })
            .collect();
    }

    /// O jogo precisa do mod e ele ainda não foi instalado.
    fn missing_mod(&self, path: &str) -> bool {
        let path = window_path(path);
        self.needs_mod.get(&path) == Some(&true) && self.compat.get(&path) != Some(&true)
    }

    fn toggle(&mut self, window: &Window) -> io::Result<()> {
        self.toggle_window(window, true)
    }

    fn toggle_window(&mut self, window: &Window, activate: bool) -> io::Result<()> {
        self.account();
        let id = window.id();
        self.attempted.insert(id.clone(), window.clone());
        if let Some(snapshot) = self.active.get(&id) {
            snapshot.restore()?;
            self.active.remove(&id);
            return Ok(());
        }
        if window.path.as_deref().is_some_and(|path| self.missing_mod(path)) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Este jogo precisa do Modo compatibilidade. Abra o Liga Borderless e clique em Resolver.",
            ));
        }
        let game = self
            .game_index(window)
            .map(|index| &self.profile.games[index]);
        // Sempre sem bordas na resolução do monitor onde a janela está. Escolhas de tamanho e
        // monitor salvas por versões anteriores são ignoradas.
        let layout = windows::Placement {
            preset: 0,
            monitor: None,
            size: None,
            maximize: game.is_some_and(|game| game.learned_maximize),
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
        if playing_in_emulator(window) {
            self.emulated.insert(id.clone());
        }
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
        self.adopt_native_resolution(index);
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
            Change::NativeResolution { id, value } => {
                let (index, window) = self.resolve(&id)?;
                let Some(format) = crate::gameres::format(&self.profile.games[index].key) else {
                    return Err(io::Error::other(
                        "Ainda não é possível ajustar a resolução deste jogo.",
                    ));
                };
                if value {
                    self.profile.games[index].native_declined = false;
                    self.use_native_resolution(index)?;
                    // Com o jogo aberto, a troca fica para quando ele for fechado.
                    if window.is_none() {
                        self.keep_native_resolution();
                    }
                } else {
                    if window.is_some() {
                        return Err(io::Error::other(
                            "Feche o jogo para voltar à resolução anterior.",
                        ));
                    }
                    if let Some(previous) = self.profile.games[index].previous_mode {
                        for file in crate::gameres::files(format) {
                            crate::gameres::set(format, &file, previous)?;
                        }
                    }
                    let game = &mut self.profile.games[index];
                    game.previous_mode = None;
                    game.native_resolution = false;
                    game.native_declined = true;
                }
                self.dirty = true;
            }
            Change::Suggestion { id, accept } => {
                let window = self
                    .suggested
                    .iter()
                    .find(|window| window.id() == id)
                    .cloned()
                    .ok_or_else(|| io::Error::other("Este programa não está mais aberto."))?;
                let index = self.ensure_game(&window);
                let game = &mut self.profile.games[index];
                // 1: é um jogo. 2: não é, e não sugerir de novo.
                game.category = if accept { 1 } else { 2 };
                game.path.clone_from(&window.path);
                self.dirty = true;
                self.save()?;
                self.scan();
                return Ok(());
            }
            Change::Retry { id } => {
                let (index, _) = self.resolve(&id)?;
                self.profile.games[index].refused = false;
                if let Some(path) = self.profile.games[index].path.as_deref() {
                    self.needs_mod.remove(&window_path(path));
                }
                self.dirty = true;
                self.save()?;
                self.scan();
                return Ok(());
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
                if value {
                    self.adopt_native_resolution(index);
                }
                if let Err(error) = self.save() {
                    self.profile.games[index].auto_apply = previous;
                    self.dirty = was_dirty;
                    return Err(error);
                }
                if value {
                    let follows_global = !self.profile.disable_auto_apply
                        && (self.profile.auto_fullscreen_all || self.profile.games[index].favorite);
                    // Emulador sem jogo: a regra vale já para o próximo, mesmo na mesma janela.
                    let waiting = |window: &Window| {
                        crate::emulators::find(&window.key).is_some() && !playing_in_emulator(window)
                    };
                    if let Some(window) =
                        window.filter(|window| !follows_global && !waiting(window))
                    {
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
                // O jogo já aberto não carregou o mod: nada a ajustar até ele reabrir.
                if let Some(window) = self.windows.iter().find(|window| {
                    window.path.as_deref().map(window_path) == Some(window_path(&path))
                }) {
                    self.attempted.insert(window.id(), window.clone());
                }
                if value {
                    crate::compat::install(executable)?;
                } else {
                    crate::compat::remove(executable)?;
                }
                self.compat
                    .insert(window_path(&path), crate::compat::installed(executable));
                return Ok(());
            }
            Change::WindowMode { id, value } => {
                let (index, window) = self.resolve(&id)?;
                let path = window
                    .and_then(|window| window.path)
                    .or_else(|| self.profile.games[index].path.clone())
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| {
                        io::Error::other("O executável deste jogo não foi identificado. Use Adicionar jogo para localizá-lo.")
                    })?;
                let executable = std::path::Path::new(&path);
                // As duas versões de um jogo dividem a pasta: nenhuma pode estar aberta.
                let running = self.windows.iter().any(|window| {
                    window
                        .path
                        .as_deref()
                        .is_some_and(|open| std::path::Path::new(open).parent() == executable.parent())
                });
                if running {
                    return Err(io::Error::other("Feche o jogo e tente novamente."));
                }
                crate::compat::window_set(executable, value)?;
                self.graphics.remove(&window_path(&path));
                self.refresh_compat();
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
        // `None` só registra o jogo, para abrir as opções dele.
        configure_automation: Option<bool>,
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
            match configure_automation {
                Some(true) => game.auto_apply = true,
                Some(false) => game.favorite = true,
                None => {}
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
        let emulator = crate::emulators::find(key);
        let playing = emulator
            .zip(window)
            .and_then(|(emulator, window)| crate::emulators::playing(emulator, &window.title));
        let title = emulator.map_or(title, |emulator| emulator.name);
        let (graphics, window_mode) = path
            .as_deref()
            .and_then(|path| self.graphics.get(&window_path(path)))
            .map(|(graphics, targets)| {
                (*graphics, targets.as_deref().map(crate::compat::window_installed))
            })
            .unwrap_or_default();
        Card {
            graphics,
            window_mode,
            emulator: emulator.map(|emulator| emulator.name),
            playing,
            needs_compat: path.as_deref().is_some_and(|path| self.missing_mod(path)),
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
            stuck: snapshot.is_some_and(|snapshot| snapshot.gave_up),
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
            native_resolution: crate::gameres::format(key)
                .map(|_| game.is_some_and(|game| game.native_resolution)),
            resolution_pending: window.is_some()
                && profile_index.is_some_and(|index| self.resolution_pending(index)),
            mismatch: window.and_then(|window| self.mismatch(window)),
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
            .chain(&self.suggested)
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
                // Desinstalado (o executável sumiu) sai da lista. O perfil guarda as opções,
                // que voltam se o jogo for reinstalado.
                !game.hidden
                    && !game.path.as_deref().is_some_and(crate::installed::is_launcher_path)
                    && game
                        .path
                        .as_deref()
                        .is_none_or(|path| std::path::Path::new(path).is_file())
                    && (game.auto_apply
                        // Fechado, o jogo ainda precisa das opções no menu (resolução,
                        // compatibilidade, monitor), então os já usados continuam aqui.
                        || crate::gameres::format(&game.key).is_some()
                        || game.activations > 0 && game.path.is_some()
                        || (game.favorite || game.category == 1)
                            && is_game(&game.key, game.path.as_deref(), game.category))
            })
            .map(|(index, game)| {
                let window = self
                    .windows
                    .iter()
                    .find(|window| self.game_index(window) == Some(index));
                let mut card = self.card(format!("g:{index}"), window, Some(game));
                if card.emulator.is_none() {
                    card.title.clone_from(&game.title);
                }
                card
            })
            .collect();
        for cards in [&mut live, &mut library] {
            cards.sort_by_cached_key(|card| card.title.to_lowercase());
        }
        Dashboard {
            live,
            library,
            suggestions: self
                .suggested
                .iter()
                .map(|window| Suggestion {
                    id: window.id(),
                    title: window.title.clone(),
                })
                .collect(),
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

fn playing_in_emulator(window: &Window) -> bool {
    crate::emulators::find(&window.key)
        .is_some_and(|emulator| crate::emulators::playing(emulator, &window.title).is_some())
}

/// Um emulador pode ter a janela principal e a do jogo; só a do jogo interessa.
fn prefer_game_windows(windows: &mut Vec<Window>) {
    let with_game: HashSet<u32> = windows
        .iter()
        .filter(|window| playing_in_emulator(window))
        .map(|window| window.pid)
        .collect();
    windows.retain(|window| !with_game.contains(&window.pid) || playing_in_emulator(window));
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
    "minecraftjava",
    "mcplaceholderstub",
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

    /// A varredura vê as janelas reais do computador; emuladores abertos não contam.
    fn games(engine: &Engine) -> Vec<Card> {
        let mut library = engine.dashboard().library;
        library.retain(|card| card.emulator.is_none());
        library
    }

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
    fn closed_game_with_resolution_support_keeps_its_options() {
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());
        engine.profile.games.push(Game {
            key: "METAL GEAR RISING REVENGEANCE".into(),
            title: "METAL GEAR RISING: REVENGEANCE".into(),
            ..Game::default()
        });
        let dashboard = engine.dashboard();
        assert_eq!(dashboard.library.len(), 1);
        assert_eq!(dashboard.library[0].native_resolution, Some(false));
    }

    #[test]
    fn closed_games_keep_their_options_without_favorite_or_automation() {
        let folder = tempfile::tempdir().unwrap();
        let executable = folder.path().join("Dishonored.exe");
        fs::write(&executable, b"").unwrap();
        let mut engine = engine_in(folder.path());
        engine.profile.games.push(Game {
            key: "Dishonored".into(),
            path: Some(executable.to_string_lossy().into_owned()),
            activations: 1,
            ..Game::default()
        });
        assert_eq!(games(&engine).len(), 1);

        let other = folder.path().join("novo.exe");
        fs::write(&other, b"").unwrap();
        engine.add_executables(vec![other], None, None).unwrap();
        let game = engine.profile.games.last().unwrap();
        assert!(!game.favorite && !game.auto_apply);
        assert_eq!(games(&engine).len(), 2);
    }

    #[test]
    fn emulator_window_is_given_back_when_the_game_ends() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (class, title) = (wide("STATIC"), wide("LigaGame emulator"));
        let hwnd = unsafe {
            CreateWindowExW(
                0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                30, 30, 500, 400,
                std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
            )
        };
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let window = Window {
            handle: hwnd as usize,
            pid,
            thread,
            title: "Crash Twinsanity".into(),
            key: "pcsx2-qt".into(),
            path: None,
        };
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());
        engine.windows = vec![window.clone()];
        engine.toggle(&window).unwrap();
        engine.release_finished_games();
        assert_eq!(engine.active.len(), 1, "com o jogo aberto, nada muda");

        engine.windows[0].title = "PCSX2 v2.8.2".into();
        engine.release_finished_games();
        let caption = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_CAPTION;
        unsafe { DestroyWindow(hwnd) };
        assert!(engine.active.is_empty() && engine.attempted.is_empty());
        assert_eq!(caption, WS_CAPTION);
    }

    #[test]
    fn emulator_main_window_is_minimized_while_a_game_runs() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (class, title) = (wide("STATIC"), wide("LigaGame emulator main"));
        let hwnd = unsafe {
            CreateWindowExW(
                0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                30, 30, 500, 400,
                std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
            )
        };
        let pump = || {
            std::thread::sleep(Duration::from_millis(100));
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
        };
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let main = Window {
            handle: hwnd as usize,
            pid,
            thread,
            title: "PCSX2 v2.8.2".into(),
            key: "pcsx2-qt".into(),
            path: None,
        };
        let game = Window { handle: 0, title: "Crash Twinsanity".into(), ..main.clone() };
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());

        engine.tuck_emulators(&[main.clone(), game.clone()]);
        pump();
        assert!(main.minimized());
        // A pessoa restaurou: o app não briga com ela.
        unsafe { ShowWindow(hwnd, SW_RESTORE) };
        engine.tuck_emulators(&[main.clone(), game.clone()]);
        pump();
        assert!(!main.minimized());

        unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
        engine.tuck_emulators(std::slice::from_ref(&main));
        pump();
        let back = !main.minimized();
        unsafe { DestroyWindow(hwnd) };
        assert!(back);
    }

    #[test]
    fn an_emulator_seen_open_stays_in_the_library() {
        let folder = tempfile::tempdir().unwrap();
        let mut engine = engine_in(folder.path());
        let window = Window {
            handle: 0,
            pid: 0,
            thread: 0,
            title: "PCSX2 v2.8.2".into(),
            key: "pcsx2-qt".into(),
            path: Some(folder.path().join("pcsx2-qt.exe").to_string_lossy().into_owned()),
        };
        fs::write(folder.path().join("pcsx2-qt.exe"), b"").unwrap();
        engine.remember_emulators(std::slice::from_ref(&window));
        engine.remember_emulators(std::slice::from_ref(&window));
        let dashboard = engine.dashboard();
        assert_eq!(dashboard.library.len(), 1);
        let card = &dashboard.library[0];
        assert_eq!((card.title.as_str(), card.open, card.auto_apply), ("PCSX2", false, false));
        assert_eq!(engine.executable_path("g:0"), window.path.as_deref());
    }

    #[test]
    fn uninstalled_games_leave_the_library_until_they_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let executable = folder.path().join("jogo.exe");
        let mut engine = engine_in(folder.path());
        engine.profile.games.push(Game {
            key: "jogo".into(),
            path: Some(executable.to_string_lossy().into_owned()),
            auto_apply: true,
            favorite: true,
            ..Game::default()
        });
        assert!(games(&engine).is_empty());
        fs::write(&executable, b"").unwrap();
        assert_eq!(games(&engine).len(), 1);
        assert_eq!(engine.profile.games.len(), 1);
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
        assert_eq!(games(&engine).len(), 1);
        engine
            .change(Change::Hide { id: "g:0".into(), value: true })
            .unwrap();
        let dashboard = engine.dashboard();
        assert!(games(&engine).is_empty());
        assert_eq!(dashboard.hidden.len(), 1);
    }
}
