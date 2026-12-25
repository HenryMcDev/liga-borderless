//! Modo janela do Liga Borderless: faz o jogo criar a tela em modo janela e deixa a janela sem
//! bordas cobrindo o monitor. O mesmo arquivo serve a dois casos, conforme o nome instalado:
//!
//! - `d3d9.dll` (DirectX 9): repassa tudo ao Windows, mas cria e redefine o dispositivo em janela;
//! - `dinput8.dll` (DirectX 10 e outros via DXGI): repassa o DirectInput e troca, só na tabela de
//!   importações do executável, `CreateDXGIFactory`, para a troca de imagens nascer em janela.
//!   Substituir o `dxgi.dll` não serve, porque o próprio Windows usa funções internas dele.
#![no_std]
#![no_builtins]
#![allow(non_snake_case, clippy::missing_safety_doc)]

use core::{
    ffi::c_void,
    mem::{size_of, transmute},
    ptr::{null, null_mut},
    sync::atomic::{AtomicIsize, AtomicUsize, Ordering},
};
use windows_sys::Win32::{
    Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    System::{
        LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW},
        Memory::{VirtualProtect, PAGE_PROTECTION_FLAGS, PAGE_READWRITE},
        SystemInformation::GetSystemDirectoryW,
    },
    UI::WindowsAndMessaging::*,
};

#[used]
#[no_mangle]
pub static LIGA_BORDERLESS_WINDOW_MARKER: [u8; 26] = *b"LIGA-BORDERLESS-WINDOW-V1\0";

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

// Proxy de d3d9.dll
// ---------------------------------------------------------------------------------------

static REAL_D3D9: AtomicIsize = AtomicIsize::new(0);
static REAL_DINPUT8: AtomicIsize = AtomicIsize::new(0);
static REAL_DXGI: AtomicIsize = AtomicIsize::new(0);

/// Função exportada pela DLL original, carregada da pasta do sistema.
unsafe fn system(cache: &AtomicIsize, file: &[u8], name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    let mut module = cache.load(Ordering::Acquire);
    if module == 0 {
        let mut path = [0u16; 320];
        let length = GetSystemDirectoryW(path.as_mut_ptr(), 260) as usize;
        if length == 0 || length >= 260 {
            return None;
        }
        for (i, byte) in file.iter().enumerate() {
            path[length + i] = u16::from(*byte);
        }
        module = LoadLibraryW(path.as_ptr()) as isize;
        if module == 0 {
            return None;
        }
        cache.store(module, Ordering::Release);
    }
    GetProcAddress(module as HINSTANCE, name.as_ptr())
}

unsafe fn real(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    system(&REAL_D3D9, b"\\d3d9.dll\0", name)
}

unsafe fn real_input(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    system(&REAL_DINPUT8, b"\\dinput8.dll\0", name)
}

macro_rules! forward {
    ($name:ident ( $($arg:ident : $kind:ty),* ) -> $ret:ty, $fail:expr) => {
        #[no_mangle]
        pub unsafe extern "system" fn $name($($arg: $kind),*) -> $ret {
            type F = unsafe extern "system" fn($($kind),*) -> $ret;
            match real(concat!(stringify!($name), "\0").as_bytes()) {
                Some(f) => transmute::<_, F>(f)($($arg),*),
                None => $fail,
            }
        }
    };
}

forward!(D3DPERF_BeginEvent(color: u32, name: *const u16) -> i32, -1);
forward!(D3DPERF_EndEvent() -> i32, -1);
forward!(D3DPERF_GetStatus() -> u32, 0);
forward!(D3DPERF_QueryRepeatFrame() -> BOOL, 0);
forward!(D3DPERF_SetMarker(color: u32, name: *const u16) -> (), ());
forward!(D3DPERF_SetRegion(color: u32, name: *const u16) -> (), ());
forward!(D3DPERF_SetOptions(options: u32) -> (), ());
forward!(Direct3DCreate9Ex(version: u32, out: *mut *mut c_void) -> i32, E_FAIL);

const E_FAIL: i32 = 0x8000_4005_u32 as i32;
// Posições nas vtables de IDirect3D9 e IDirect3DDevice9.
const CREATE_DEVICE: usize = 16;
const RESET: usize = 16;

static CREATE_DEVICE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static RESET_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static DEVICE_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Troca um método na vtable do objeto COM, guardando o original.
unsafe fn patch(object: *mut c_void, index: usize, replacement: usize, original: &AtomicUsize) {
    let slot = (*(object as *const *mut usize)).add(index);
    if *slot == replacement {
        return;
    }
    let mut previous: PAGE_PROTECTION_FLAGS = 0;
    if VirtualProtect(slot.cast(), size_of::<usize>(), PAGE_READWRITE, &mut previous) != 0 {
        original.store(*slot, Ordering::Release);
        core::ptr::write_volatile(slot, replacement);
        VirtualProtect(slot.cast(), size_of::<usize>(), previous, &mut previous);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PresentParameters {
    width: u32,
    height: u32,
    format: u32,
    count: u32,
    multisample: u32,
    quality: u32,
    swap_effect: u32,
    window: HWND,
    windowed: BOOL,
    auto_depth: BOOL,
    depth_format: u32,
    flags: u32,
    refresh_rate: u32,
    interval: u32,
}

fn windowed(mut parameters: PresentParameters) -> PresentParameters {
    const INTERVAL_ONE: u32 = 1;
    const INTERVAL_IMMEDIATE: u32 = 0x8000_0000;
    parameters.windowed = 1;
    parameters.refresh_rate = 0;
    // Em janela só existem os intervalos padrão, um e imediato.
    if !matches!(parameters.interval, 0 | INTERVAL_ONE | INTERVAL_IMMEDIATE) {
        parameters.interval = INTERVAL_ONE;
    }
    parameters
}

/// Devolve ao jogo o que o DirectX preencheu, sem revelar a troca do modo de tela.
fn write_back(target: &mut PresentParameters, used: PresentParameters) {
    target.width = used.width;
    target.height = used.height;
    target.format = used.format;
    target.count = used.count;
}

/// Deixa na janela a resolução que o jogo pediu ao DirectX (largura nos 16 bits altos), para o
/// app avisar quando ela for diferente da do monitor.
unsafe fn publish_resolution(window: HWND, width: u32, height: u32) {
    const NAME: &[u8] = b"LigaBorderless.Resolution\0";
    let mut name = [0u16; NAME.len()];
    let mut i = 0;
    while i < NAME.len() {
        name[i] = u16::from(NAME[i]);
        i += 1;
    }
    if window.is_null() || width == 0 || height == 0 || width > 0xffff || height > 0xffff {
        return;
    }
    SetPropW(window, name.as_ptr(), (width << 16 | height) as usize as *mut c_void);
}

/// Na DXGI, zero significa o tamanho atual da área interna da janela.
unsafe fn publish_swap_chain(window: HWND, mut width: u32, mut height: u32) {
    if width == 0 || height == 0 {
        let mut area = core::mem::zeroed();
        if GetClientRect(window, &mut area) != 0 {
            width = area.right as u32;
            height = area.bottom as u32;
        }
    }
    publish_resolution(window, width, height);
}

// Ícone e Alt+Tab
// ---------------------------------------------------------------------------------------
// O jogo continua achando que está em tela cheia: ao perder o foco ele se minimiza, e no
// Alt+Tab aparece uma tela escura. O foco não é escondido dele (isso prenderia o mouse): só
// a janela volta, atrás das outras, com a última imagem.

const RESTORE: u32 = WM_APP + 0x3c42;
const RESTORE_DONE: u32 = RESTORE + 1;
/// Entre a volta da janela e a devolução do foco, o jogo não fica sabendo que o recebeu; senão
/// acharia que voltou e se minimizaria outra vez.
static RESTORING: AtomicUsize = AtomicUsize::new(0);
static HOOKED: AtomicIsize = AtomicIsize::new(0);
static ORIGINAL_PROC: AtomicIsize = AtomicIsize::new(0);
/// A pessoa mandou minimizar (e não o jogo por conta própria).
static ASKED: AtomicUsize = AtomicUsize::new(0);
/// Já trouxemos a janela de volta desde que ela perdeu o foco: não insiste.
static RESTORED: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_pointer_width = "64")]
unsafe fn replace_proc(window: HWND, proc_: isize) -> isize {
    if IsWindowUnicode(window) != 0 {
        SetWindowLongPtrW(window, GWLP_WNDPROC, proc_)
    } else {
        SetWindowLongPtrA(window, GWLP_WNDPROC, proc_)
    }
}

#[cfg(target_pointer_width = "32")]
unsafe fn replace_proc(window: HWND, proc_: isize) -> isize {
    if IsWindowUnicode(window) != 0 {
        SetWindowLongW(window, GWLP_WNDPROC, proc_ as i32) as isize
    } else {
        SetWindowLongA(window, GWLP_WNDPROC, proc_ as i32) as isize
    }
}

#[cfg(target_pointer_width = "64")]
unsafe fn class_icon(window: HWND) -> usize {
    GetClassLongPtrW(window, GCLP_HICON)
}

#[cfg(target_pointer_width = "32")]
unsafe fn class_icon(window: HWND) -> usize {
    GetClassLongW(window, GCLP_HICON) as usize
}

/// Janela sem ícone nenhum recebe o do executável, para a barra de tarefas e o Alt+Tab.
unsafe fn give_icon(window: HWND) {
    if class_icon(window) != 0 || SendMessageW(window, WM_GETICON, ICON_BIG as usize, 0) != 0 {
        return;
    }
    let mut path = [0u16; 520];
    let length = GetModuleFileNameW(null_mut(), path.as_mut_ptr(), 519);
    if length == 0 || length >= 519 {
        return;
    }
    for (kind, side) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
        let mut icon: HICON = null_mut();
        if PrivateExtractIconsW(path.as_ptr(), 0, side, side, &mut icon, null_mut(), 1, 0) == 1
            && !icon.is_null()
        {
            SendMessageW(window, WM_SETICON, kind as usize, icon as isize);
        }
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_ACTIVATE | WM_ACTIVATEAPP | WM_NCACTIVATE | WM_SETFOCUS | WM_KILLFOCUS
            if RESTORING.load(Ordering::Acquire) != 0 =>
        {
            return if IsWindowUnicode(window) != 0 {
                DefWindowProcW(window, message, wparam, lparam)
            } else {
                DefWindowProcA(window, message, wparam, lparam)
            };
        }
        RESTORE_DONE => {
            RESTORING.store(0, Ordering::Release);
            return 0;
        }
        WM_SYSCOMMAND if wparam & 0xfff0 == SC_MINIMIZE as usize => ASKED.store(1, Ordering::Release),
        WM_ACTIVATEAPP if wparam != 0 => {
            ASKED.store(0, Ordering::Release);
            RESTORED.store(0, Ordering::Release);
        }
        WM_SIZE if wparam == SIZE_MINIMIZED as usize => {
            if ASKED.load(Ordering::Acquire) == 0 && RESTORED.load(Ordering::Acquire) == 0 {
                PostMessageW(window, RESTORE, 0, 0);
            }
        }
        RESTORE => {
            let front = GetForegroundWindow();
            if IsIconic(window) != 0 && front != window {
                RESTORED.store(1, Ordering::Release);
                RESTORING.store(1, Ordering::Release);
                ShowWindow(window, SW_SHOWNOACTIVATE);
                // No fundo da pilha: deixa de ficar "sempre no topo" e não cobre nada.
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
                SetWindowPos(window, HWND_BOTTOM, 0, 0, 0, 0, flags);
                // O Windows às vezes entrega o foco a quem é restaurado: devolve.
                if !front.is_null() && GetForegroundWindow() == window {
                    SetForegroundWindow(front);
                }
                // Lida depois das mensagens de foco que a troca acima ainda vai entregar.
                PostMessageW(window, RESTORE_DONE, 0, 0);
            }
            return 0;
        }
        _ => {}
    }
    let original: WNDPROC = transmute(ORIGINAL_PROC.load(Ordering::Acquire));
    if IsWindowUnicode(window) != 0 {
        CallWindowProcW(original, window, message, wparam, lparam)
    } else {
        CallWindowProcA(original, window, message, wparam, lparam)
    }
}

unsafe fn hook(window: HWND) {
    if HOOKED.load(Ordering::Acquire) == window as isize {
        return;
    }
    let proc_ = window_proc as *const () as isize;
    // O original é guardado antes da troca: a primeira mensagem pode chegar de outra thread.
    let current = current_proc(window);
    if current == 0 || current == proc_ {
        return;
    }
    ORIGINAL_PROC.store(current, Ordering::Release);
    replace_proc(window, proc_);
    HOOKED.store(window as isize, Ordering::Release);
    give_icon(window);
}

#[cfg(target_pointer_width = "64")]
unsafe fn current_proc(window: HWND) -> isize {
    if IsWindowUnicode(window) != 0 {
        GetWindowLongPtrW(window, GWLP_WNDPROC)
    } else {
        GetWindowLongPtrA(window, GWLP_WNDPROC)
    }
}

#[cfg(target_pointer_width = "32")]
unsafe fn current_proc(window: HWND) -> isize {
    if IsWindowUnicode(window) != 0 {
        GetWindowLongW(window, GWLP_WNDPROC) as isize
    } else {
        GetWindowLongA(window, GWLP_WNDPROC) as isize
    }
}

unsafe fn borderless(window: HWND) {
    // Minimizada, a janela fica onde está: o ajuste vem na volta.
    if window.is_null() || IsIconic(window) != 0 {
        return;
    }
    // Redefinição do dispositivo com o jogo em segundo plano não pode puxar o foco.
    let background = HOOKED.load(Ordering::Acquire) == window as isize && GetForegroundWindow() != window;
    hook(window);
    let mut info: MONITORINFO = core::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return;
    }
    let style = GetWindowLongW(window, GWL_STYLE) as u32;
    let frame = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    SetWindowLongW(window, GWL_STYLE, ((style & !frame) | WS_POPUP | WS_VISIBLE) as i32);
    let area = info.rcMonitor;
    SetWindowPos(
        window,
        HWND_NOTOPMOST,
        area.left,
        area.top,
        area.right - area.left,
        area.bottom - area.top,
        SWP_FRAMECHANGED
            | SWP_SHOWWINDOW
            | if background { SWP_NOACTIVATE | SWP_NOZORDER } else { 0 },
    );
}

unsafe extern "system" fn create_device(
    this: *mut c_void,
    adapter: u32,
    kind: u32,
    focus: HWND,
    behavior: u32,
    parameters: *mut PresentParameters,
    out: *mut *mut c_void,
) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, u32, u32, HWND, u32, *mut PresentParameters, *mut *mut c_void) -> i32;
    let original: F = transmute(CREATE_DEVICE_ORIGINAL.load(Ordering::Acquire));
    if parameters.is_null() {
        return original(this, adapter, kind, focus, behavior, parameters, out);
    }
    let mut used = windowed(*parameters);
    let result = original(this, adapter, kind, focus, behavior, &mut used, out);
    if result >= 0 && !out.is_null() && !(*out).is_null() {
        write_back(&mut *parameters, used);
        let window = if used.window.is_null() { focus } else { used.window };
        DEVICE_WINDOW.store(window as isize, Ordering::Release);
        patch(*out, RESET, reset as *const () as usize, &RESET_ORIGINAL);
        publish_resolution(window, used.width, used.height);
        borderless(window);
    }
    result
}

unsafe extern "system" fn reset(this: *mut c_void, parameters: *mut PresentParameters) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, *mut PresentParameters) -> i32;
    let original: F = transmute(RESET_ORIGINAL.load(Ordering::Acquire));
    if parameters.is_null() {
        return original(this, parameters);
    }
    let mut used = windowed(*parameters);
    let result = original(this, &mut used);
    if result >= 0 {
        write_back(&mut *parameters, used);
        let window = if used.window.is_null() {
            DEVICE_WINDOW.load(Ordering::Acquire) as HWND
        } else {
            used.window
        };
        publish_resolution(window, used.width, used.height);
        borderless(window);
    }
    result
}

#[no_mangle]
pub unsafe extern "system" fn Direct3DCreate9(version: u32) -> *mut c_void {
    type F = unsafe extern "system" fn(u32) -> *mut c_void;
    let Some(f) = real(b"Direct3DCreate9\0") else {
        return null_mut();
    };
    let direct3d = transmute::<_, F>(f)(version);
    if !direct3d.is_null() {
        patch(direct3d, CREATE_DEVICE, create_device as *const () as usize, &CREATE_DEVICE_ORIGINAL);
    }
    direct3d
}

// ---------------------------------------------------------------------------------------
// DirectInput (quando o mod está instalado como dinput8.dll)
// ---------------------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "system" fn DirectInput8Create(
    instance: HINSTANCE,
    version: u32,
    riid: *const c_void,
    out: *mut *mut c_void,
    outer: *mut c_void,
) -> i32 {
    type F = unsafe extern "system" fn(HINSTANCE, u32, *const c_void, *mut *mut c_void, *mut c_void) -> i32;
    match real_input(b"DirectInput8Create\0") {
        Some(f) => transmute::<_, F>(f)(instance, version, riid, out, outer),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    match real_input(b"DllCanUnloadNow\0") {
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
    match real_input(b"DllGetClassObject\0") {
        Some(f) => transmute::<_, F>(f)(clsid, riid, out),
        None => E_FAIL,
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllRegisterServer() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    real_input(b"DllRegisterServer\0").map_or(E_FAIL, |f| transmute::<_, F>(f)())
}

#[no_mangle]
pub unsafe extern "system" fn DllUnregisterServer() -> i32 {
    type F = unsafe extern "system" fn() -> i32;
    real_input(b"DllUnregisterServer\0").map_or(E_FAIL, |f| transmute::<_, F>(f)())
}

#[no_mangle]
pub unsafe extern "system" fn GetdfDIJoystick() -> *const c_void {
    type F = unsafe extern "system" fn() -> *const c_void;
    real_input(b"GetdfDIJoystick\0").map_or(null(), |f| transmute::<_, F>(f)())
}

// ---------------------------------------------------------------------------------------
// DXGI
// ---------------------------------------------------------------------------------------

// Posições nas vtables de IDXGIFactory e IDXGISwapChain.
const CREATE_SWAP_CHAIN: usize = 10;
const SET_FULLSCREEN_STATE: usize = 10;
const RESIZE_BUFFERS: usize = 13;
const RESIZE_TARGET: usize = 14;

static CREATE_SWAP_CHAIN_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SET_FULLSCREEN_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static RESIZE_TARGET_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static RESIZE_BUFFERS_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SWAP_WINDOW: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwapChainDescription {
    width: u32,
    height: u32,
    refresh: [u32; 2],
    format: u32,
    scanline: u32,
    scaling: u32,
    sample: [u32; 2],
    usage: u32,
    count: u32,
    window: HWND,
    windowed: BOOL,
    swap_effect: u32,
    flags: u32,
}

unsafe extern "system" fn create_swap_chain(
    this: *mut c_void,
    device: *mut c_void,
    description: *mut SwapChainDescription,
    out: *mut *mut c_void,
) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut SwapChainDescription, *mut *mut c_void) -> i32;
    let original: F = transmute(CREATE_SWAP_CHAIN_ORIGINAL.load(Ordering::Acquire));
    if description.is_null() {
        return original(this, device, description, out);
    }
    let mut used = *description;
    used.windowed = 1;
    let result = original(this, device, &mut used, out);
    if result >= 0 && !out.is_null() && !(*out).is_null() {
        SWAP_WINDOW.store(used.window as isize, Ordering::Release);
        patch(*out, SET_FULLSCREEN_STATE, set_fullscreen_state as *const () as usize, &SET_FULLSCREEN_ORIGINAL);
        patch(*out, RESIZE_TARGET, resize_target as *const () as usize, &RESIZE_TARGET_ORIGINAL);
        patch(*out, RESIZE_BUFFERS, resize_buffers as *const () as usize, &RESIZE_BUFFERS_ORIGINAL);
        publish_swap_chain(used.window, used.width, used.height);
        borderless(used.window);
    }
    result
}

/// O jogo pede tela cheia exclusiva depois de criar a imagem: continua em janela.
unsafe extern "system" fn set_fullscreen_state(this: *mut c_void, _: BOOL, _: *mut c_void) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, BOOL, *mut c_void) -> i32;
    let original: F = transmute(SET_FULLSCREEN_ORIGINAL.load(Ordering::Acquire));
    let result = original(this, 0, null_mut());
    borderless(SWAP_WINDOW.load(Ordering::Acquire) as HWND);
    result
}

/// Em janela, o DirectX redimensiona a janela para a resolução pedida: ela volta ao monitor.
unsafe extern "system" fn resize_target(this: *mut c_void, mode: *const c_void) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, *const c_void) -> i32;
    let original: F = transmute(RESIZE_TARGET_ORIGINAL.load(Ordering::Acquire));
    let result = original(this, mode);
    borderless(SWAP_WINDOW.load(Ordering::Acquire) as HWND);
    result
}

/// Troca de resolução nas opções do jogo.
unsafe extern "system" fn resize_buffers(
    this: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: u32,
    flags: u32,
) -> i32 {
    type F = unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> i32;
    let original: F = transmute(RESIZE_BUFFERS_ORIGINAL.load(Ordering::Acquire));
    let result = original(this, count, width, height, format, flags);
    if result >= 0 {
        publish_swap_chain(SWAP_WINDOW.load(Ordering::Acquire) as HWND, width, height);
    }
    result
}

unsafe fn factory(name: &[u8], riid: *const c_void, out: *mut *mut c_void) -> i32 {
    type F = unsafe extern "system" fn(*const c_void, *mut *mut c_void) -> i32;
    let Some(f) = system(&REAL_DXGI, b"\\dxgi.dll\0", name) else {
        return E_FAIL;
    };
    let result = transmute::<_, F>(f)(riid, out);
    if result >= 0 && !out.is_null() && !(*out).is_null() {
        patch(*out, CREATE_SWAP_CHAIN, create_swap_chain as *const () as usize, &CREATE_SWAP_CHAIN_ORIGINAL);
    }
    result
}

#[no_mangle]
pub unsafe extern "system" fn CreateDXGIFactory(riid: *const c_void, out: *mut *mut c_void) -> i32 {
    factory(b"CreateDXGIFactory\0", riid, out)
}

#[no_mangle]
pub unsafe extern "system" fn CreateDXGIFactory1(riid: *const c_void, out: *mut *mut c_void) -> i32 {
    factory(b"CreateDXGIFactory1\0", riid, out)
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

/// Redireciona, só no executável do jogo, a criação da fábrica DXGI para as funções acima.
unsafe fn redirect_dxgi() {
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
        if lookup != 0 && addresses != 0 && same_ascii((base + name) as *const u8, b"dxgi.dll") {
            let mut index = 0;
            loop {
                let entry = *((base + lookup + index * size_of::<usize>()) as *const usize);
                if entry == 0 {
                    break;
                }
                if entry & by_ordinal == 0 {
                    let function = (base + (entry & 0x7fff_ffff) + 2) as *const u8;
                    let replacement = if same_ascii(function, b"CreateDXGIFactory") {
                        CreateDXGIFactory as *const () as usize
                    } else if same_ascii(function, b"CreateDXGIFactory1") {
                        CreateDXGIFactory1 as *const () as usize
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

#[no_mangle]
pub unsafe extern "system" fn DllMain(instance: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == 1 {
        core::ptr::read_volatile(&LIGA_BORDERLESS_WINDOW_MARKER[0]);
        DisableThreadLibraryCalls(instance);
        redirect_dxgi();
    }
    1
}
