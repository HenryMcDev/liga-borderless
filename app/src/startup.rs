use std::{io, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
        HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
    },
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Liga Borderless";
pub const ARGUMENT: &str = "--startup";

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn command(executable: &Path) -> io::Result<Vec<u16>> {
    let command: Vec<u16> = ['"' as u16]
        .into_iter()
        .chain(executable.as_os_str().encode_wide())
        .chain(format!("\" {ARGUMENT}").encode_utf16())
        .chain([0])
        .collect();
    if command.len() > 261 {
        return Err(io::Error::other(
            "A pasta do LigaGame é longa demais para a inicialização do Windows.",
        ));
    }
    Ok(command)
}

pub fn enabled() -> bool {
    let mut bytes = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut bytes,
        ) == ERROR_SUCCESS
    }
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let encoded = if enabled {
        Some(command(&std::env::current_exe()?)?)
    } else {
        None
    };
    let mut key = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if !enabled && status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let name = wide(VALUE);
    let status = unsafe {
        let status = match encoded {
            Some(value) => RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            ),
            None => RegDeleteValueW(key, name.as_ptr()),
        };
        RegCloseKey(key);
        status
    };
    if status == ERROR_SUCCESS || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_quotes_executable_and_marks_logon_launch() {
        let value = command(Path::new(r"D:\Meus Jogos\LigaGame.exe")).unwrap();
        assert_eq!(
            String::from_utf16(&value[..value.len() - 1]).unwrap(),
            "\"D:\\Meus Jogos\\LigaGame.exe\" --startup"
        );
        assert_eq!(value.last(), Some(&0));
    }
}
