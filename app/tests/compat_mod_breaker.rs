//! Disjuntor do mod de compatibilidade: diante de um jogo que insiste para sempre na própria
//! janela, o mod precisa desistir e devolver o controle, em vez de prender o jogo num ciclo.
//! Fica num arquivo próprio porque o disjuntor é global ao processo.
#![cfg(windows)]

use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    System::LibraryLoader::{GetModuleHandleW, LoadLibraryW},
    UI::WindowsAndMessaging::*,
};

const INSIST: u32 = WM_APP + 1;
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Jogo hipotético que, a cada 30 ms, exige 800×600 com moldura em (100, 100).
unsafe extern "system" fn relentless(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => {
            PostMessageW(hwnd, INSIST, 0, 0);
        }
        INSIST => {
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let mut rect: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut rect);
            if style & WS_CAPTION != WS_CAPTION || (rect.left, rect.top, rect.right, rect.bottom) != (100, 100, 900, 700) {
                ATTEMPTS.fetch_add(1, Ordering::Relaxed);
                SetWindowLongW(hwnd, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW) as i32);
                SetWindowPos(hwnd, null_mut(), 100, 100, 800, 600, SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
            }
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
            while Instant::now() < deadline && PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn compat_mod_gives_up_instead_of_fighting_forever() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "\\compat-mod\\dist\\dinput8-x64.dll");
    assert!(!unsafe { LoadLibraryW(wide(path).as_ptr()) }.is_null());

    let class = wide("LigaBorderlessRelentlessGame");
    let mut info: WNDCLASSW = unsafe { std::mem::zeroed() };
    info.lpfnWndProc = Some(relentless);
    info.hInstance = unsafe { GetModuleHandleW(null()) };
    info.lpszClassName = class.as_ptr();
    assert_ne!(unsafe { RegisterClassW(&info) }, 0);
    let hwnd = unsafe {
        CreateWindowExW(0, class.as_ptr(), wide("Jogo insistente").as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100, 100, 800, 600, null_mut(), null_mut(), info.hInstance, null())
    };
    assert!(!hwnd.is_null());
    unsafe { SetTimer(hwnd, 1, 30, None) };

    pump(Duration::from_millis(5000));
    ATTEMPTS.store(0, Ordering::Relaxed);
    pump(Duration::from_millis(1500));
    let attempts_after_trip = ATTEMPTS.load(Ordering::Relaxed);
    let (rect, framed) = unsafe {
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut rect);
        ((rect.left, rect.top, rect.right, rect.bottom), GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)
    };
    unsafe { DestroyWindow(hwnd) };

    // Depois que o mod desiste, a janela já está como o jogo quer e ele para de insistir.
    assert!(attempts_after_trip < 3, "o mod continuou disputando a janela: {attempts_after_trip} tentativas do jogo");
    assert_eq!((rect, framed), ((100, 100, 900, 700), true), "o jogo deveria ter recuperado a própria janela");
}
