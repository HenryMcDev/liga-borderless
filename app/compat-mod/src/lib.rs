//! Modo compatibilidade do Liga Borderless.
//!
//! Alguns jogos (por exemplo, Unreal Engine 3) reconstroem a própria janela com barra de
//! título a cada mudança de tamanho, mantendo a proporção e limitando-a à área de trabalho
//! (acima da barra de tarefas). Este mod é carregado pelo próprio jogo no lugar de
//! `dinput8.dll`, repassa todas as chamadas de DirectInput para a DLL original do Windows e:
//!
//! 1. informa ao jogo uma área de trabalho do tamanho do monitor (com folga para a moldura),
//!    trocando na tabela de importações do executável apenas `SystemParametersInfoW` e
//!    `GetMonitorInfoW`; assim o cálculo do próprio jogo chega à resolução configurada e o
//!    pedido de tamanho fica estável;
//! 2. converte, na janela do jogo, o pedido "janela com moldura" em "sem moldura cobrindo o
//!    monitor";
//! 3. se ainda assim detectar uma disputa com o jogo, desliga-se sozinho e o jogo volta ao
//!    modo janela normal.
//!
//! O código do jogo não é alterado.
#![no_std]
#![no_builtins]
#![allow(non_snake_case, clippy::missing_safety_doc)]

use core::{
    ffi::c_void,
    mem::{size_of, transmute},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
    },
    System::{
        LibraryLoader::{DisableThreadLibraryCalls, GetModuleHandleW, GetProcAddress, LoadLibraryW},
        Memory::{VirtualProtect, PAGE_PROTECTION_FLAGS, PAGE_READWRITE},
        SystemInformation::{GetSystemDirectoryW, GetTickCount},
        Threading::{CreateThread, GetCurrentProcessId, Sleep},
    },
    UI::WindowsAndMessaging::*,
};

/// Identifica o arquivo como o mod do Liga Borderless; o aplicativo só remove arquivos com ela.
#[used]
#[no_mangle]
pub static LIGA_BORDERLESS_COMPAT_MARKER: [u8; 32] = *b"LIGA-BORDERLESS-COMPAT-MOD-V1\0v2";

const FRAME: u32 = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
const EXTENDED_FRAME: u32 =
    WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE;
const E_FAIL: i32 = 0x8000_4005_u32 as i32;
const SLOTS: usize = 8;

/// Correções em uma janela de 3 s acima das quais o mod desiste e devolve o controle ao jogo.
const TRIP_LIMIT: u32 = 40;
const TRIP_WINDOW_MS: u32 = 3000;

static REAL_DINPUT8: AtomicIsize = AtomicIsize::new(0);
static HOOKED: [AtomicIsize; SLOTS] = [const { AtomicIsize::new(0) }; SLOTS];
static ORIGINAL: [AtomicIsize; SLOTS] = [const { AtomicIsize::new(0) }; SLOTS];
static TRIPPED: AtomicBool = AtomicBool::new(false);
static CORRECTIONS: AtomicU32 = AtomicU32::new(0);
static CORRECTIONS_SINCE: AtomicU32 = AtomicU32::new(0);

/// Registra uma correção feita sobre o jogo; muitas em pouco tempo indicam disputa.
fn note_correction() {
    let now = unsafe { GetTickCount() };
    let since = CORRECTIONS_SINCE.load(Ordering::Relaxed);
    if now.wrapping_sub(since) > TRIP_WINDOW_MS {
        CORRECTIONS_SINCE.store(now, Ordering::Relaxed);
        CORRECTIONS.store(1, Ordering::Relaxed);
    } else if CORRECTIONS.fetch_add(1, Ordering::Relaxed) + 1 > TRIP_LIMIT {
        TRIPPED.store(true, Ordering::Release);
    }
}

fn active() -> bool {
    !TRIPPED.load(Ordering::Acquire)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

// Sem CRT: implementações mínimas para as cópias que o compilador possa emitir.
#[no_mangle]
pub unsafe extern "C" fn memcpy(dest: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    let (to, from) = (dest.cast::<u8>(), src.cast::<u8>());
    let mut i = 0;
    while i < n {
        *to.add(i) = *from.add(i);
        i += 1;
    }
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memmove(dest: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    if (dest as usize) < (src as usize) {
        return memcpy(dest, src, n);
    }
    let (to, from) = (dest.cast::<u8>(), src.cast::<u8>());
    let mut i = n;
    while i > 0 {
        i -= 1;
        *to.add(i) = *from.add(i);
    }
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memset(dest: *mut c_void, value: i32, n: usize) -> *mut c_void {
    let to = dest.cast::<u8>();
    let mut i = 0;
    while i < n {
        *to.add(i) = value as u8;
        i += 1;
    }
    dest
}

#[no_mangle]
pub unsafe extern "C" fn memcmp(left: *const c_void, right: *const c_void, n: usize) -> i32 {
    let (left, right) = (left.cast::<u8>(), right.cast::<u8>());
    let mut i = 0;
    while i < n {
        let (a, b) = (*left.add(i), *right.add(i));
        if a != b {
            return i32::from(a) - i32::from(b);
        }
        i += 1;
    }
    0
}

// O rsbegin.o do i686 registra tabelas de desempilhamento DWARF via libgcc. Com panic=abort
// nada é desempilhado, então o registro pode ser vazio.
#[cfg(target_arch = "x86")]
#[no_mangle]
pub extern "C" fn __register_frame_info(_: *const c_void, _: *mut c_void) {}

#[cfg(target_arch = "x86")]
#[no_mangle]
pub extern "C" fn __deregister_frame_info(_: *const c_void) -> *mut c_void {
    null_mut()
}

// ---------------------------------------------------------------------------------------
// Proxy de dinput8.dll
// ---------------------------------------------------------------------------------------

unsafe fn real(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    let mut module = REAL_DINPUT8.load(Ordering::Acquire);
    if module == 0 {
        let mut path = [0u16; 320];
        let length = GetSystemDirectoryW(path.as_mut_ptr(), 260) as usize;
        if length == 0 || length >= 260 {
            return None;
        }
        let file: &[u16] = &[
            b'\\' as u16, b'd' as u16, b'i' as u16, b'n' as u16, b'p' as u16, b'u' as u16,
            b't' as u16, b'8' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
        ];
        let mut i = 0;
        while i < file.len() {
            path[length + i] = file[i];
            i += 1;
        }
        module = LoadLibraryW(path.as_ptr()) as isize;
        if module == 0 {
            return None;
        }
        REAL_DINPUT8.store(module, Ordering::Release);
    }
    GetProcAddress(module as HINSTANCE, name.as_ptr())
}

#[no_mangle]
pub unsafe extern "system" fn DirectInput8Create(
    instance: HINSTANCE,
    version: u32,
    riid: *const c_void,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> i32 {
    type F = unsafe extern "system" fn(HINSTANCE, u32, *const c_void, *mut *mut c_void, *mut c_void) -> i32;
    match real(b"DirectInput8Create\0") {
        Some(f) => transmute::<_, F>(f)(instance, version, riid, out, outer),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    match real(b"DllCanUnloadNow\0") {
        Some(f) => transmute::<_, F>(f)(),
        None => 1,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const c_void,
    riid: *const c_void,
    out: *mut *mut c_void,
) -> i32 {
    type F = unsafe extern "system" fn(*const c_void, *const c_void, *mut *mut c_void) -> i32;
    match real(b"DllGetClassObject\0") {
        Some(f) => transmute::<_, F>(f)(clsid, riid, out),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllRegisterServer() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    real(b"DllRegisterServer\0").map_or(E_FAIL, |f| transmute::<_, F>(f)())
}

#[no_mangle]
pub unsafe extern "system" fn DllUnregisterServer() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    real(b"DllUnregisterServer\0").map_or(E_FAIL, |f| transmute::<_, F>(f)())
}

#[no_mangle]
pub unsafe extern "system" fn GetdfDIJoystick() -> *const c_void {
    type F = unsafe extern "system" fn() -> *const c_void;
    real(b"GetdfDIJoystick\0").map_or(null(), |f| transmute::<_, F>(f)())
}

// ---------------------------------------------------------------------------------------
// Janela sem bordas
// ---------------------------------------------------------------------------------------

#[cfg(target_pointer_width = "64")]
unsafe fn window_proc_of(hwnd: HWND) -> isize {
    GetWindowLongPtrW(hwnd, GWLP_WNDPROC)
}
#[cfg(target_pointer_width = "64")]
unsafe fn replace_window_proc(hwnd: HWND, proc_: isize) -> isize {
    SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc_)
}
#[cfg(target_pointer_width = "32")]
unsafe fn window_proc_of(hwnd: HWND) -> isize {
    GetWindowLongW(hwnd, GWLP_WNDPROC) as isize
}
#[cfg(target_pointer_width = "32")]
unsafe fn replace_window_proc(hwnd: HWND, proc_: isize) -> isize {
    SetWindowLongW(hwnd, GWLP_WNDPROC, proc_ as i32) as isize
}

unsafe fn monitor_bounds(monitor: HMONITOR) -> Option<RECT> {
    let mut info: MONITORINFO = core::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcMonitor)
}

unsafe fn monitor_rect(hwnd: HWND) -> Option<RECT> {
    monitor_bounds(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))
}

/// Área de trabalho informada ao jogo: o monitor inteiro mais a moldura de uma janela comum,
/// para que o cálculo do jogo caiba sem encolher a resolução configurada.
unsafe fn generous_work_area(monitor: RECT) -> RECT {
    const SLACK: i32 = 16;
    let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    AdjustWindowRectEx(&mut frame, WS_OVERLAPPEDWINDOW, 0, WS_EX_WINDOWEDGE | WS_EX_APPWINDOW);
    RECT {
        left: monitor.left + frame.left - SLACK,
        top: monitor.top + frame.top - SLACK,
        right: monitor.right + frame.right + SLACK,
        bottom: monitor.bottom + frame.bottom + SLACK,
    }
}

// As chamadas abaixo usam as importações do próprio mod, que continuam apontando para o
// user32.dll original; só a tabela de importações do executável do jogo é redirecionada.
unsafe extern "system" fn system_parameters_info(
    action: u32,
    param: u32,
    data: *mut c_void,
    update: u32,
) -> BOOL {
    let result = SystemParametersInfoW(action, param, data, update);
    if result != 0 && action == SPI_GETWORKAREA && !data.is_null() && active() {
        let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if let Some(bounds) = monitor_bounds(primary) {
            *data.cast::<RECT>() = generous_work_area(bounds);
        }
    }
    result
}

unsafe extern "system" fn get_monitor_info(monitor: HMONITOR, info: *mut MONITORINFO) -> BOOL {
    let result = GetMonitorInfoW(monitor, info);
    if result != 0 && !info.is_null() && active() && (*info).cbSize as usize >= size_of::<MONITORINFO>() {
        (*info).rcWork = generous_work_area((*info).rcMonitor);
    }
    result
}

unsafe fn same_ascii(text: *const u8, expected: &[u8]) -> bool {
    let mut i = 0;
    while i < expected.len() {
        if !(*text.add(i)).eq_ignore_ascii_case(&expected[i]) {
            return false;
        }
        i += 1;
    }
    *text.add(expected.len()) == 0
}

/// Redireciona, só no executável do jogo, as consultas de área de trabalho para as funções acima.
unsafe fn redirect_work_area_queries() {
    let base = GetModuleHandleW(null()) as usize;
    if base == 0 || *(base as *const u16) != 0x5a4d {
        return;
    }
    let headers = base + *((base + 0x3c) as *const u32) as usize;
    if *(headers as *const u32) != 0x4550 {
        return;
    }
    let optional = headers + 24;
    let directories = optional + if size_of::<usize>() == 8 { 112 } else { 96 };
    let imports = *((directories + 8) as *const u32) as usize;
    if imports == 0 {
        return;
    }
    let by_ordinal = 1usize << (usize::BITS - 1);
    let mut descriptor = base + imports;
    loop {
        let name = *((descriptor + 12) as *const u32) as usize;
        if name == 0 {
            break;
        }
        let lookup = *(descriptor as *const u32) as usize;
        let addresses = *((descriptor + 16) as *const u32) as usize;
        if lookup != 0 && addresses != 0 && same_ascii((base + name) as *const u8, b"user32.dll") {
            let mut index = 0;
            loop {
                let entry = *((base + lookup + index * size_of::<usize>()) as *const usize);
                if entry == 0 {
                    break;
                }
                if entry & by_ordinal == 0 {
                    let function = (base + (entry & 0x7fff_ffff) + 2) as *const u8;
                    let replacement = if same_ascii(function, b"SystemParametersInfoW") {
                        system_parameters_info as *const () as usize
                    } else if same_ascii(function, b"GetMonitorInfoW") {
                        get_monitor_info as *const () as usize
                    } else {
                        0
                    };
                    if replacement != 0 {
                        let slot = (base + addresses + index * size_of::<usize>()) as *mut usize;
                        let mut previous: PAGE_PROTECTION_FLAGS = 0;
                        if VirtualProtect(slot.cast(), size_of::<usize>(), PAGE_READWRITE, &mut previous) != 0 {
                            core::ptr::write_volatile(slot, replacement);
                            VirtualProtect(slot.cast(), size_of::<usize>(), previous, &mut previous);
                        }
                    }
                }
                index += 1;
            }
        }
        descriptor += 20;
    }
}

fn original_for(hwnd: HWND) -> isize {
    let mut i = 0;
    while i < SLOTS {
        if HOOKED[i].load(Ordering::Acquire) == hwnd as isize {
            return ORIGINAL[i].load(Ordering::Acquire);
        }
        i += 1;
    }
    0
}

unsafe extern "system" fn borderless_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let original = original_for(hwnd);
    if !active() {
        // Disjuntor acionado: o jogo volta a controlar a própria janela.
    } else {
        intercept(hwnd, message, wparam, lparam);
        if message == WM_STYLECHANGED && lparam != 0 {
            // Se a tentativa do jogo foi anulada, o estilo não mudou de fato. Avisar o jogo
            // faria ele tentar de novo indefinidamente (o Unreal Engine 3 reage a este aviso).
            let style = &*(lparam as *const STYLESTRUCT);
            if style.styleOld == style.styleNew {
                return 0;
            }
        }
    }
    if original == 0 {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    CallWindowProcW(transmute::<isize, WNDPROC>(original), hwnd, message, wparam, lparam)
}

unsafe fn intercept(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    match message {
        // O jogo tenta recolocar a barra de título: o estilo novo sai sem moldura.
        WM_STYLECHANGING if lparam != 0 => {
            let style = &mut *(lparam as *mut STYLESTRUCT);
            let requested = style.styleNew;
            if wparam as i32 == GWL_STYLE {
                style.styleNew &= !FRAME;
            } else if wparam as i32 == GWL_EXSTYLE {
                style.styleNew &= !EXTENDED_FRAME;
            }
            if style.styleNew != requested {
                note_correction();
            }
        }
        // O jogo move ou redimensiona a janela: ela continua cobrindo o monitor inteiro.
        // Vale também com a janela oculta, porque o Unreal Engine 3 esconde a janela enquanto
        // a reconstrói.
        WM_WINDOWPOSCHANGING if lparam != 0 => {
            let position = &mut *(lparam as *mut WINDOWPOS);
            let resizing = position.flags & (SWP_NOMOVE | SWP_NOSIZE) != (SWP_NOMOVE | SWP_NOSIZE);
            let minimizing = IsIconic(hwnd) != 0 || position.x <= -32000 || position.y <= -32000;
            if resizing && !minimizing {
                if let Some(bounds) = monitor_rect(hwnd) {
                    let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
                    if (position.x, position.y, position.cx, position.cy) != (bounds.left, bounds.top, width, height) {
                        note_correction();
                    }
                    position.x = bounds.left;
                    position.y = bounds.top;
                    position.cx = width;
                    position.cy = height;
                    position.flags &= !(SWP_NOMOVE | SWP_NOSIZE);
                }
            }
        }
        _ => {}
    }
}

unsafe fn hook(hwnd: HWND) {
    let mine = borderless_proc as *const () as isize;
    let current = window_proc_of(hwnd);
    if current == mine || current == 0 {
        return;
    }
    // Reaproveita a vaga de uma janela já destruída.
    let mut slot = SLOTS;
    let mut i = 0;
    while i < SLOTS {
        let used = HOOKED[i].load(Ordering::Acquire);
        if used == 0 || IsWindow(used as HWND) == 0 {
            slot = i;
            break;
        }
        i += 1;
    }
    if slot == SLOTS {
        return;
    }
    ORIGINAL[slot].store(current, Ordering::Release);
    HOOKED[slot].store(hwnd as isize, Ordering::Release);
    let previous = replace_window_proc(hwnd, mine);
    if previous != 0 && previous != current {
        ORIGINAL[slot].store(previous, Ordering::Release);
    }
}

unsafe fn enforce(hwnd: HWND) {
    if !active() || IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
        return;
    }
    let Some(bounds) = monitor_rect(hwnd) else {
        return;
    };
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let mut current: RECT = core::mem::zeroed();
    GetWindowRect(hwnd, &mut current);
    let covered = current.left == bounds.left
        && current.top == bounds.top
        && current.right == bounds.right
        && current.bottom == bounds.bottom;
    let framed = style & (FRAME | WS_MAXIMIZE) != 0 || extended & EXTENDED_FRAME != 0;
    if covered && !framed {
        return;
    }
    note_correction();
    if style & (FRAME | WS_MAXIMIZE) != 0 {
        SetWindowLongW(hwnd, GWL_STYLE, (style & !(FRAME | WS_MAXIMIZE)) as i32);
    }
    if extended & EXTENDED_FRAME != 0 {
        SetWindowLongW(hwnd, GWL_EXSTYLE, (extended & !EXTENDED_FRAME) as i32);
    }
    SetWindowPos(
        hwnd,
        null_mut(),
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
    );
}

struct Search {
    process: u32,
    best: HWND,
    area: i64,
}

unsafe extern "system" fn candidate(hwnd: HWND, data: LPARAM) -> BOOL {
    let search = &mut *(data as *mut Search);
    let mut process = 0;
    GetWindowThreadProcessId(hwnd, &mut process);
    if process != search.process
        || IsWindowVisible(hwnd) == 0
        || !GetWindow(hwnd, GW_OWNER).is_null()
        || (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW != 0
        || (GetWindowLongW(hwnd, GWL_STYLE) as u32) & WS_CHILD != 0
    {
        return 1;
    }
    let mut rect: RECT = core::mem::zeroed();
    GetWindowRect(hwnd, &mut rect);
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let area = i64::from(width) * i64::from(height);
    if width >= 320 && height >= 200 && area > search.area {
        search.best = hwnd;
        search.area = area;
    }
    1
}

unsafe extern "system" fn watch(_: *mut c_void) -> u32 {
    let process = GetCurrentProcessId();
    loop {
        let mut search = Search { process, best: null_mut(), area: 0 };
        EnumWindows(Some(candidate), &mut search as *mut Search as LPARAM);
        if !search.best.is_null() {
            hook(search.best);
            enforce(search.best);
        }
        Sleep(250);
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(instance: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        // Mantém o marcador no binário final.
        core::ptr::read_volatile(&LIGA_BORDERLESS_COMPAT_MARKER[0]);
        DisableThreadLibraryCalls(instance);
        // Antes do código do jogo rodar: a primeira janela já nasce com o tamanho certo.
        redirect_work_area_queries();
        let thread = CreateThread(null(), 0, Some(watch), null(), 0, null_mut());
        if !thread.is_null() {
            windows_sys::Win32::Foundation::CloseHandle(thread);
        }
    }
    1
}
