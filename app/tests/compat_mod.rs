//! Carrega o mod de compatibilidade de 64 bits num processo de teste e verifica que ele:
//! 1. repassa DirectInput8Create para o dinput8.dll do Windows;
//! 2. mantém sem bordas e cobrindo o monitor uma janela que se comporta como a do Unreal
//!    Engine 3 no DmC: a cada WM_SIZE ela esconde a janela, recoloca a barra de título,
//!    mantém a proporção do cliente observado e se limita à área de trabalho;
//! 3. faz isso sem ciclo de mensagens.
#![cfg(windows)]

use std::{
    ffi::c_void,
    mem::{size_of, transmute},
    ptr::{null, null_mut},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
        UI::WindowsAndMessaging::*,
    },
};

const REBUILD: u32 = WM_APP + 1;
const GAME_STYLE: u32 = WS_OVERLAPPEDWINDOW & !WS_THICKFRAME;
const WANTED: (i32, i32) = (1920, 1080);
static REBUILDS: AtomicUsize = AtomicUsize::new(0);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Reconstrução da janela como no FWindowsViewport::Resize do Unreal Engine 3.
unsafe fn rebuild(hwnd: HWND, client_width: i32, client_height: i32) {
    REBUILDS.fetch_add(1, Ordering::Relaxed);
    let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    AdjustWindowRectEx(&mut frame, GAME_STYLE, 0, 0);
    let (frame_w, frame_h) = (frame.right - frame.left, frame.bottom - frame.top);
    let mut work: RECT = std::mem::zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
    let (mut width, mut height) = (client_width, client_height);
    if height + frame_h > work.bottom - work.top {
        height = work.bottom - work.top - frame_h;
        width = width * height / client_height.max(1);
    }
    if width + frame_w > work.right - work.left {
        let previous = width;
        width = work.right - work.left - frame_w;
        height = height * width / previous.max(1);
    }
    SetWindowLongW(hwnd, GWL_STYLE, (WS_CLIPSIBLINGS | GAME_STYLE) as i32);
    SetWindowPos(hwnd, null_mut(), work.left, work.top, width + frame_w, height + frame_h,
        SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
    SetWindowLongW(hwnd, GWL_STYLE, (WS_VISIBLE | WS_CLIPSIBLINGS | GAME_STYLE) as i32);
}

unsafe extern "system" fn unreal_like(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_SIZE if wparam as u32 != SIZE_MINIMIZED => {
            PostMessageW(hwnd, REBUILD, 0, lparam);
        }
        REBUILD => {
            let (width, height) = ((lparam & 0xffff) as i32, ((lparam >> 16) & 0xffff) as i32);
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);
            // Só reconstrói se o tamanho observado não for o que o jogo pediu por último.
            if (client.right, client.bottom) != (width, height) || width == 0 {
                return 0;
            }
            rebuild(hwnd, width, height);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn pump(duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            // O limite de tempo também vale aqui: um ciclo de mensagens sem fim reprova o teste
            // em vez de travá-lo.
            while Instant::now() < deadline && PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn state(hwnd: HWND) -> ((i32, i32, i32, i32), bool, bool) {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut rect);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        ((rect.left, rect.top, rect.right, rect.bottom), style & WS_CAPTION != 0, IsWindowVisible(hwnd) != 0)
    }
}

#[test]
fn compat_mod_forwards_directinput_and_keeps_an_unreal_like_window_borderless() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "\\compat-mod\\dist\\dinput8-x64.dll");
    let module = unsafe { LoadLibraryW(wide(path).as_ptr()) };
    assert!(!module.is_null(), "o mod não carregou: {}", std::io::Error::last_os_error());

    // 1. Proxy de DirectInput.
    type Create = unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void, *mut c_void) -> i32;
    let create: Create = unsafe {
        transmute(GetProcAddress(module, b"DirectInput8Create\0".as_ptr()).expect("export ausente"))
    };
    let iid_direct_input8w = GUID::from_u128(0xBF798031_483A_4DA2_AA99_5D64ED369700);
    let mut device: *mut c_void = null_mut();
    let result = unsafe { create(GetModuleHandleW(null()), 0x0800, &iid_direct_input8w, &mut device, null_mut()) };
    assert_eq!(result, 0, "DirectInput8Create falhou: 0x{result:08x}");
    assert!(!device.is_null());
    unsafe {
        let vtable = *(device as *const *const unsafe extern "system" fn(*mut c_void) -> u32);
        (*vtable.add(2))(device); // IUnknown::Release
    }

    // 2. Janela no estilo Unreal Engine 3, criada como o jogo faz: resolução configurada
    //    limitada à área de trabalho.
    let class = wide("LigaBorderlessUnrealLikeGame");
    let mut info: WNDCLASSW = unsafe { std::mem::zeroed() };
    info.lpfnWndProc = Some(unreal_like);
    info.hInstance = unsafe { GetModuleHandleW(null()) };
    info.lpszClassName = class.as_ptr();
    assert_ne!(unsafe { RegisterClassW(&info) }, 0);
    let hwnd = unsafe {
        CreateWindowExW(0, class.as_ptr(), wide("Jogo Unreal").as_ptr(), WS_CLIPSIBLINGS | GAME_STYLE,
            0, 0, 640, 480, null_mut(), null_mut(), info.hInstance, null())
    };
    assert!(!hwnd.is_null());
    unsafe {
        rebuild(hwnd, WANTED.0, WANTED.1);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }

    let monitor = unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
        info.rcMonitor
    };
    let expected = ((monitor.left, monitor.top, monitor.right, monitor.bottom), false, true);

    pump(Duration::from_millis(1500));
    let applied = state(hwnd);
    // O jogo volta a reconstruir a janela: o estado precisa continuar estável e sem ciclo.
    REBUILDS.store(0, Ordering::Relaxed);
    unsafe {
        let mut client: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut client);
        PostMessageW(hwnd, REBUILD, 0, (client.right | (client.bottom << 16)) as LPARAM);
    }
    pump(Duration::from_millis(1500));
    let stable = state(hwnd);
    let rebuilds = REBUILDS.load(Ordering::Relaxed);
    unsafe { DestroyWindow(hwnd) };

    assert_eq!(applied, expected, "a janela não ficou sem bordas, visível e cobrindo o monitor");
    assert_eq!(stable, expected, "o jogo conseguiu desfazer o modo sem bordas");
    assert!(rebuilds < 6, "ciclo entre o jogo e o mod: {rebuilds} reconstruções em 1,5 s");
}
