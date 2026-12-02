use std::{
    collections::HashMap,
    ffi::c_void,
    io,
    mem::size_of,
    path::Path,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, SetLastError, BOOL, ERROR_TIMEOUT, HWND, LPARAM, RECT,
    },
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Gdi::{
            ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC,
            HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
        },
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        HiDpi::{
            SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        },
        WindowsAndMessaging::*,
    },
};

/// Mede e posiciona janelas em pixels físicos. Sem isso, com escala de 125%/150%
/// o Windows devolve limites de monitor virtualizados e o jogo cobre só parte da tela.
struct DpiScope(DPI_AWARENESS_CONTEXT);

impl DpiScope {
    fn physical() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

const FRAME: i32 = 0x00cf0000;
const EXTENDED_FRAME: i32 = 0x00020301;
const FIRST_RETRY: Duration = Duration::from_secs(3);
const MAX_RETRY: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Window {
    pub handle: usize,
    pub pid: u32,
    pub thread: u32,
    pub title: String,
    pub key: String,
    pub path: Option<String>,
}

impl Window {
    fn hwnd(&self) -> HWND {
        self.handle as HWND
    }

    pub fn exists(&self) -> bool {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd(), &mut pid) };
        thread != 0 && thread == self.thread && pid == self.pid
    }

    pub fn minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd()) != 0 }
    }

    pub fn layout(&self) -> io::Result<WindowLayout> {
        let hwnd = self.hwnd();
        Ok(WindowLayout {
            bounds: rect_coordinates(window_rect(hwnd)?),
            style: style(hwnd, GWL_STYLE)?,
            ex_style: style(hwnd, GWL_EXSTYLE)?,
        })
    }

    pub fn id(&self) -> String {
        format!("w:{}:{}:{}", self.handle, self.pid, self.thread)
    }
}

#[derive(PartialEq, Eq)]
pub struct WindowLayout {
    bounds: (i32, i32, i32, i32),
    style: i32,
    ex_style: i32,
}

/// Como a janela deve ficar: preset (0 preencher, 1 manter tamanho, 2 preencher no topo,
/// 3 resolução personalizada centralizada), monitor escolhido e tamanho personalizado.
pub struct Placement<'a> {
    pub preset: u8,
    pub monitor: Option<&'a str>,
    pub size: Option<(u32, u32)>,
}

pub struct Snapshot {
    pub window: Window,
    style: i32,
    ex_style: i32,
    placement: WINDOWPLACEMENT,
    preset: u8,
    monitor: usize,
    size: Option<(i32, i32)>,
    refresh_frame: bool,
    pub confirmed: bool,
    next_adjustment: Instant,
    retry_delay: Duration,
}

impl Snapshot {
    pub fn maintain(&mut self) -> io::Result<()> {
        if !self.window.exists() || self.window.minimized() {
            return Ok(());
        }
        let _dpi = DpiScope::physical();
        let result = self.enforce(false);
        if matches!(result, Ok(true) | Err(_)) {
            self.next_adjustment = Instant::now() + self.retry_delay;
            self.retry_delay = (self.retry_delay * 2).min(MAX_RETRY);
        }
        match result {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            result => result.map(|_| ()),
        }
    }

    fn enforce(&mut self, initial: bool) -> io::Result<bool> {
        self.confirmed = false;
        let hwnd = self.window.hwnd();
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if self.preset != 1 {
            bounds = match monitor_bounds(self.monitor as HMONITOR) {
                Ok(bounds) => bounds,
                Err(_) => {
                    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    let bounds = monitor_bounds(monitor)?;
                    self.monitor = monitor as usize;
                    bounds
                }
            };
            if let (3, Some((width, height))) = (self.preset, self.size) {
                // Resolução personalizada: centraliza no monitor, sem passar dos limites dele.
                let width = width.min(bounds.right - bounds.left);
                let height = height.min(bounds.bottom - bounds.top);
                bounds.left += (bounds.right - bounds.left - width) / 2;
                bounds.top += (bounds.bottom - bounds.top - height) / 2;
                bounds.right = bounds.left + width;
                bounds.bottom = bounds.top + height;
            }
        }

        let style_flags = style(hwnd, GWL_STYLE)?;
        let extended_flags = style(hwnd, GWL_EXSTYLE)?;
        let frame_changed = style_flags & FRAME != 0 || extended_flags & EXTENDED_FRAME != 0;
        let needs_topmost = self.preset == 2 && extended_flags & WS_EX_TOPMOST as i32 == 0;
        // Uma janela maximizada fica presa à área de trabalho (acima da barra de tarefas)
        // e o Windows a reencaixa ao trocar o quadro; ela precisa voltar ao estado normal.
        let zoomed = self.preset != 1 && unsafe { IsZoomed(hwnd) } != 0;
        let mut flags =
            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING;
        if self.refresh_frame || frame_changed {
            flags |= SWP_FRAMECHANGED;
        }
        if !needs_topmost {
            flags |= SWP_NOZORDER;
        }
        if self.preset == 1 {
            flags |= SWP_NOMOVE | SWP_NOSIZE;
        }

        let resize =
            self.preset != 1 && rect_coordinates(window_rect(hwnd)?) != rect_coordinates(bounds);
        if !self.refresh_frame && !frame_changed && !needs_topmost && !resize && !zoomed {
            self.confirmed = true;
            if Instant::now() >= self.next_adjustment {
                self.retry_delay = FIRST_RETRY;
            }
            return Ok(false);
        }
        if !initial && Instant::now() < self.next_adjustment {
            return Ok(false);
        }
        ensure_responsive(hwnd)?;
        self.refresh_frame |= frame_changed;
        // Limpar WS_MAXIMIZE junto com a moldura tira o estado maximizado na mesma escrita,
        // sem depender da ordem em que o jogo processa mensagens; restore() devolve o
        // estado original pelo WINDOWPLACEMENT salvo.
        let removed = if zoomed { FRAME | WS_MAXIMIZE as i32 } else { FRAME };
        if style_flags & removed != 0 {
            write_style(hwnd, GWL_STYLE, style_flags & !removed)?;
            flags |= SWP_FRAMECHANGED;
        }
        if extended_flags & EXTENDED_FRAME != 0 {
            write_style(hwnd, GWL_EXSTYLE, extended_flags & !EXTENDED_FRAME)?;
        }
        check(unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                flags,
            )
        })?;
        self.refresh_frame = false;
        Ok(true)
    }

    pub fn restore(&self) -> io::Result<()> {
        if !self.window.exists() {
            return Ok(());
        }
        let _dpi = DpiScope::physical();
        let hwnd = self.window.hwnd();
        ensure_responsive(hwnd)?;
        write_style(hwnd, GWL_STYLE, self.style)?;
        write_style(hwnd, GWL_EXSTYLE, self.ex_style)?;
        let z_order = if self.ex_style & WS_EX_TOPMOST as i32 == 0 {
            HWND_NOTOPMOST
        } else {
            HWND_TOPMOST
        };
        check(unsafe {
            SetWindowPos(
                hwnd,
                z_order,
                0,
                0,
                0,
                0,
                SWP_ASYNCWINDOWPOS
                    | SWP_FRAMECHANGED
                    | SWP_NOACTIVATE
                    | SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOOWNERZORDER,
            )
        })?;
        let mut placement = self.placement;
        placement.flags |= WPF_ASYNCWINDOWPLACEMENT;
        check(unsafe { SetWindowPlacement(hwnd, &placement) })
    }
}

fn ensure_responsive(hwnd: HWND) -> io::Result<()> {
    let mut result = 0;
    let delivered = unsafe {
        SetLastError(0);
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            0,
            0,
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            100,
            &mut result,
        )
    };
    if delivered == 0 {
        let error = unsafe { GetLastError() };
        if error != 0 && error != ERROR_TIMEOUT {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "A janela do jogo está ocupada. Aguarde o carregamento e tente novamente.",
        ))
    } else {
        Ok(())
    }
}

fn window_rect(hwnd: HWND) -> io::Result<RECT> {
    let mut rect = unsafe { std::mem::zeroed() };
    check(unsafe { GetWindowRect(hwnd, &mut rect) })?;
    Ok(rect)
}

fn rect_coordinates(rect: RECT) -> (i32, i32, i32, i32) {
    (rect.left, rect.top, rect.right, rect.bottom)
}

fn check(result: BOOL) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn style(hwnd: HWND, index: i32) -> io::Result<i32> {
    unsafe {
        SetLastError(0);
        let value = GetWindowLongW(hwnd, index);
        if value == 0 && GetLastError() != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(value)
        }
    }
}

fn write_style(hwnd: HWND, index: i32, value: i32) -> io::Result<()> {
    unsafe {
        SetLastError(0);
        let previous = SetWindowLongW(hwnd, index, value);
        if previous == 0 && GetLastError() != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

fn monitor_bounds(monitor: HMONITOR) -> io::Result<RECT> {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    check(unsafe { GetMonitorInfoW(monitor, &mut info) })?;
    Ok(info.rcMonitor)
}

pub fn apply(window: &Window, layout: &Placement, activate: bool) -> io::Result<Snapshot> {
    if !window.exists() {
        return Err(io::Error::other("A janela foi fechada."));
    }
    let _dpi = DpiScope::physical();
    let hwnd = window.hwnd();
    let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    check(unsafe { GetWindowPlacement(hwnd, &mut placement) })?;
    let size = layout
        .size
        .filter(|(width, height)| *width >= 320 && *height >= 200)
        .map(|(width, height)| (width.min(16384) as i32, height.min(16384) as i32));
    let preset = if layout.preset == 3 && size.is_none() { 0 } else { layout.preset.min(3) };
    let monitor = layout
        .monitor
        .and_then(monitor_by_name)
        .unwrap_or_else(|| unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } as usize);
    let mut snapshot = Snapshot {
        window: window.clone(),
        style: style(hwnd, GWL_STYLE)?,
        ex_style: style(hwnd, GWL_EXSTYLE)?,
        placement,
        preset,
        monitor,
        size,
        refresh_frame: true,
        confirmed: false,
        next_adjustment: Instant::now() + FIRST_RETRY,
        retry_delay: FIRST_RETRY * 2,
    };
    if window.minimized() {
        return Ok(snapshot);
    }
    if let Err(error) = snapshot.enforce(true) {
        if error.kind() == io::ErrorKind::WouldBlock {
            return Err(error);
        }
        return match snapshot.restore() {
            Ok(()) => Err(error),
            Err(rollback) => Err(io::Error::other(format!(
                "{error} Falha ao restaurar: {rollback}"
            ))),
        };
    }
    if activate && unsafe { GetForegroundWindow() } != hwnd {
        // O Windows só recolhe a barra de tarefas quando a janela em tela cheia está em
        // primeiro plano; sem isso, ela continua por cima do jogo.
        unsafe { SetForegroundWindow(hwnd) };
    }
    Ok(snapshot)
}

/// Tema dos aplicativos escolhido no Windows (Configurações > Personalização > Cores).
pub fn system_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && value != 0
}

pub fn foreground() -> usize {
    unsafe { GetForegroundWindow() as usize }
}

/// Um monitor conectado. `name` (ex.: `\\.\DISPLAY2`) é estável entre sessões e é o que
/// fica salvo no perfil; o identificador HMONITOR muda a cada reconexão.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub name: String,
    pub number: u32,
    pub primary: bool,
    pub width: i32,
    pub height: i32,
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data as *mut Vec<(usize, MONITORINFOEXW)>);
    let mut info: MONITORINFOEXW = std::mem::zeroed();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()) != 0 {
        list.push((monitor as usize, info));
    }
    1
}

fn monitors() -> Vec<(usize, MONITORINFOEXW)> {
    let _dpi = DpiScope::physical();
    let mut list: Vec<(usize, MONITORINFOEXW)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(collect_monitor),
            (&mut list as *mut Vec<(usize, MONITORINFOEXW)>) as LPARAM,
        );
    }
    list
}

fn device_name(info: &MONITORINFOEXW) -> String {
    let end = info.szDevice.iter().position(|&unit| unit == 0).unwrap_or(32);
    String::from_utf16_lossy(&info.szDevice[..end])
}

pub fn displays() -> Vec<Display> {
    let mut list: Vec<Display> = monitors()
        .iter()
        .map(|(_, info)| {
            let name = device_name(info);
            let digits: String = name.chars().filter(char::is_ascii_digit).collect();
            let bounds = info.monitorInfo.rcMonitor;
            Display {
                number: digits.parse().unwrap_or(0),
                name,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                width: bounds.right - bounds.left,
                height: bounds.bottom - bounds.top,
            }
        })
        .collect();
    list.sort_by_key(|display| display.number);
    list
}

fn monitor_by_name(name: &str) -> Option<usize> {
    monitors()
        .into_iter()
        .find(|(_, info)| device_name(info).eq_ignore_ascii_case(name))
        .map(|(monitor, _)| monitor)
}

/// Prende o cursor na janela do jogo enquanto ela está em primeiro plano. Se o próprio
/// jogo já restringiu o cursor a uma área dentro da janela (mira em jogos de tiro), a
/// restrição dele é mantida.
#[derive(Default)]
pub struct CursorLock {
    clipped: bool,
}

impl CursorLock {
    pub fn update(&mut self, targets: &[usize]) {
        let _dpi = DpiScope::physical();
        let foreground = unsafe { GetForegroundWindow() };
        let target = targets.contains(&(foreground as usize))
            && unsafe { IsIconic(foreground) } == 0;
        if !target {
            self.release();
            return;
        }
        let Some(area) = client_area(foreground) else {
            return;
        };
        let mut current: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClipCursor(&mut current) };
        let inside = current.left >= area.left
            && current.top >= area.top
            && current.right <= area.right
            && current.bottom <= area.bottom;
        if !inside && unsafe { ClipCursor(&area) } != 0 {
            self.clipped = true;
        }
    }

    pub fn release(&mut self) {
        if self.clipped {
            unsafe { ClipCursor(std::ptr::null()) };
            self.clipped = false;
        }
    }
}

pub fn release_cursor() {
    unsafe { ClipCursor(std::ptr::null()) };
}

fn client_area(hwnd: HWND) -> Option<RECT> {
    let mut area: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetClientRect(hwnd, &mut area) } == 0 || area.right <= 0 || area.bottom <= 0 {
        return None;
    }
    let mut origin = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { ClientToScreen(hwnd, &mut origin) } == 0 {
        return None;
    }
    Some(RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + area.right,
        bottom: origin.y + area.bottom,
    })
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Abre um executável ou um link de loja (`steam://`, `com.epicgames.launcher://`, ...).
pub fn launch(target: &str, directory: Option<&Path>) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let operation = wide("open");
    let file = wide(target);
    let folder = directory.map(|folder| wide(&folder.to_string_lossy()));
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            folder.as_ref().map_or(std::ptr::null(), |folder| folder.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "O Windows não conseguiu abrir o jogo (código {result})."
        )))
    }
}

/// Mostra um aviso do Windows. Usa um ícone de notificação temporário ligado à janela
/// do painel; o aviso some sozinho e o ícone é removido depois de alguns segundos.
pub fn notify(owner: usize, title: &str, message: &str) {
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
            NIM_MODIFY, NOTIFYICONDATAW,
        },
    };
    fn copy(target: &mut [u16], value: &str) {
        let units: Vec<u16> = value.encode_utf16().take(target.len() - 1).collect();
        target[..units.len()].copy_from_slice(&units);
        target[units.len()] = 0;
    }
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = owner as HWND;
    data.uID = 0x4c42;
    data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
    data.dwInfoFlags = NIIF_INFO;
    data.hIcon = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        // O tauri-build embute o ícone do aplicativo com o identificador 32512.
        let icon = LoadImageW(
            module,
            32512usize as *const u16,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE,
        );
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    };
    copy(&mut data.szTip, "Liga Borderless");
    copy(&mut data.szInfoTitle, title);
    copy(&mut data.szInfo, message);
    // Um aviso anterior ainda pode estar com o ícone ativo; nesse caso, só troca o texto.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0
        && unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0
    {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = owner as HWND;
        data.uID = 0x4c42;
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
    });
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut text = vec![0; 32768];
        let mut length = text.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, text.as_mut_ptr(), &mut length);
        CloseHandle(process);
        (ok != 0).then(|| String::from_utf16_lossy(&text[..length as usize]))
    }
}

struct Scan {
    windows: Vec<Window>,
    identities: HashMap<u32, (String, Option<String>)>,
    names: HashMap<u32, String>,
}

fn process_names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut available = Process32FirstW(snapshot, &mut entry);
        while available != 0 {
            let length = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
            if let Some(stem) = Path::new(&name).file_stem() {
                names.insert(entry.th32ProcessID, stem.to_string_lossy().into_owned());
            }
            available = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    names
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    // GetWindowTextW sends WM_GETTEXT synchronously to windows in this process.
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(hwnd, &mut pid);
    if thread == 0 || pid == std::process::id() {
        return 1;
    }
    if IsWindowVisible(hwnd) == 0
        || !GetWindow(hwnd, GW_OWNER).is_null()
        || GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as i32 != 0
    {
        return 1;
    }
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast::<c_void>(),
        4,
    ) >= 0
        && cloaked != 0
    {
        return 1;
    }
    let mut title = [0u16; 512];
    let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
    if length == 0 {
        return 1;
    }
    let scan = &mut *(data as *mut Scan);
    let (key, path) = scan.identities.entry(pid).or_insert_with(|| {
        let path = process_path(pid);
        let key = path
            .as_deref()
            .and_then(|path| Path::new(path).file_stem())
            .map(|key| key.to_string_lossy().into_owned())
            .or_else(|| scan.names.get(&pid).cloned())
            .unwrap_or_else(|| format!("PID {pid}"));
        (key, path)
    });
    scan.windows.push(Window {
        handle: hwnd as usize,
        pid,
        thread,
        title: String::from_utf16_lossy(&title[..length as usize]),
        key: key.clone(),
        path: path.clone(),
    });
    1
}

pub fn find() -> io::Result<Vec<Window>> {
    let mut scan = Scan {
        windows: Vec::new(),
        identities: HashMap::new(),
        names: process_names(),
    };
    check(unsafe { EnumWindows(Some(collect), (&mut scan as *mut Scan) as LPARAM) })?;
    Ok(scan.windows)
}

pub fn executable_icon(path: &str) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use windows_sys::Win32::{
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
            BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        },
        UI::Shell::ExtractIconExW,
    };

    const SIDE: i32 = 32;
    if !Path::new(path)
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    let path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut pixels = [0u8; (SIDE * SIDE * 4) as usize];
    unsafe {
        let mut icon = null_mut();
        ExtractIconExW(path.as_ptr(), 0, &mut icon, null_mut(), 1);
        if icon.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            DestroyIcon(icon);
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = SIDE;
        info.bmiHeader.biHeight = -SIDE;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut drawn = false;
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                std::ptr::write_bytes(bits.cast::<u8>(), 0, pixels.len());
                drawn = DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, null_mut(), DI_NORMAL) != 0;
                if drawn {
                    GdiFlush();
                    std::ptr::copy_nonoverlapping(
                        bits.cast::<u8>(),
                        pixels.as_mut_ptr(),
                        pixels.len(),
                    );
                }
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        DestroyIcon(icon);
        if !drawn {
            return None;
        }
    }

    let has_alpha = pixels.chunks_exact(4).any(|pixel| pixel[3] != 0);
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if !has_alpha && pixel[..3] != [0, 0, 0] {
            pixel[3] = 255;
        }
        if has_alpha && pixel[3] > 0 && pixel[3] < 255 {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255) / alpha).min(255) as u8;
            }
        }
    }
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, SIDE as u32, SIDE as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&pixels)
            .ok()?;
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(output)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    fn pump_messages() {
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn maximized_window_covers_the_whole_monitor_and_restores() {
        let _dpi = DpiScope::physical();
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "LigaGame fullscreen regression\0".encode_utf16().collect();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_WINDOWEDGE,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null(), "{}", io::Error::last_os_error());
        unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
        pump_messages();
        assert_ne!(unsafe { IsZoomed(hwnd) }, 0);

        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let window = Window {
            handle: hwnd as usize,
            pid,
            thread,
            title: String::new(),
            key: String::new(),
            path: None,
        };
        let layout = Placement {
            preset: 0,
            monitor: None,
            size: None,
        };
        let snapshot = apply(&window, &layout, false).expect("apply");
        pump_messages();

        let monitor = monitor_bounds(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
            .unwrap();
        let applied = (
            rect_coordinates(window_rect(hwnd).unwrap()),
            style(hwnd, GWL_STYLE).unwrap() & FRAME,
            unsafe { IsZoomed(hwnd) },
        );

        snapshot.restore().expect("restore");
        pump_messages();
        let restored = (
            style(hwnd, GWL_STYLE).unwrap() & FRAME,
            unsafe { IsZoomed(hwnd) },
        );
        unsafe { DestroyWindow(hwnd) };

        assert_eq!(applied, (rect_coordinates(monitor), 0, 0));
        assert_eq!(restored.0, FRAME);
        assert_ne!(restored.1, 0, "a janela deveria voltar maximizada");
    }

    #[test]
    fn custom_resolution_is_centered_on_the_monitor() {
        let _dpi = DpiScope::physical();
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "LigaGame custom resolution\0".encode_utf16().collect();
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                50,
                50,
                400,
                300,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null(), "{}", io::Error::last_os_error());
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let window = Window {
            handle: hwnd as usize,
            pid,
            thread,
            title: String::new(),
            key: String::new(),
            path: None,
        };
        let layout = Placement {
            preset: 3,
            monitor: None,
            size: Some((640, 480)),
        };
        let snapshot = apply(&window, &layout, false).expect("apply");
        pump_messages();
        let monitor = monitor_bounds(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
            .unwrap();
        let applied = rect_coordinates(window_rect(hwnd).unwrap());
        snapshot.restore().expect("restore");
        unsafe { DestroyWindow(hwnd) };

        let left = monitor.left + (monitor.right - monitor.left - 640) / 2;
        let top = monitor.top + (monitor.bottom - monitor.top - 480) / 2;
        assert_eq!(applied, (left, top, left + 640, top + 480));
    }

    #[test]
    fn lists_connected_displays_with_a_primary() {
        let displays = displays();
        assert!(!displays.is_empty());
        assert_eq!(displays.iter().filter(|display| display.primary).count(), 1);
        let first = &displays[0];
        assert!(monitor_by_name(&first.name).is_some());
    }

    #[test]
    fn scan_and_readiness_probe_do_not_wait_for_a_stalled_window() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "LigaGame scan regression\0".encode_utf16().collect();
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                120,
                80,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!window.is_null(), "{}", io::Error::last_os_error());

        let handle = window as usize;
        let (completed, result) = mpsc::channel();
        let scan = thread::spawn(move || {
            let readiness = ensure_responsive(handle as HWND);
            let _ = completed.send((readiness, find()));
        });
        // This owning thread deliberately runs no Windows message loop during the scan.
        let result = result.recv_timeout(Duration::from_secs(3));
        unsafe {
            DestroyWindow(window);
        }

        let (readiness, windows) = result.expect("window probe or scan blocked");
        scan.join().unwrap();
        assert_eq!(readiness.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(!windows.unwrap().iter().any(|item| item.handle == handle));
    }
}
