//! Capas online para jogos fora da Steam.
//!
//! 1. Busca o nome na loja Steam (sem chave). Muitos jogos da Epic, GOG, EA e Ubisoft
//!    também estão lá, e a capa vertical oficial fica no CDN da Steam.
//! 2. Se não achar e o usuário tiver colado uma chave, tenta a SteamGridDB.
//!
//! As imagens ficam salvas na pasta do perfil. Uma busca sem resultado também fica
//! registrada por 7 dias, para não repetir a consulta a cada abertura do app.

use std::{
    fs, io,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::Mutex,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::Networking::WinHttp::*;

const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_JSON: usize = 1024 * 1024;
const MISS_RETRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Uma consulta por vez: evita disparar dezenas de requisições quando a lista carrega.
static NETWORK: Mutex<()> = Mutex::new(());

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn checked(handle: *mut core::ffi::c_void) -> io::Result<Handle> {
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(Handle(handle))
    }
}

/// GET em HTTPS. Devolve o status e o corpo, limitado a `limit` bytes.
pub(crate) fn get(url: &str, headers: &[(&str, &str)], limit: usize) -> io::Result<(u32, Vec<u8>)> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| io::Error::other("Só HTTPS é aceito."))?;
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_owned()), |(host, path)| {
        (host, format!("/{path}"))
    });
    if host.is_empty() || host.contains(['@', ':']) {
        return Err(io::Error::other("Endereço inválido."));
    }
    let agent = wide("LigaBorderless/1.0");
    let session = checked(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    })?;
    unsafe { WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 15000) };
    let host = wide(host);
    let connection =
        checked(unsafe { WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) })?;
    let verb = wide("GET");
    let object = wide(&path);
    let request = checked(unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            object.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    })?;
    let header_text: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let header_text = wide(&header_text);
    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            if headers.is_empty() { std::ptr::null() } else { header_text.as_ptr() },
            if headers.is_empty() { 0 } else { u32::MAX },
            std::ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 || unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut status = 0u32;
    let mut length = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            null_mut(),
        )
    };
    let mut body = Vec::new();
    let mut buffer = [0u8; 16384];
    loop {
        let mut read = 0u32;
        if unsafe {
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read as usize]);
        if body.len() > limit {
            return Err(io::Error::other("Resposta grande demais."));
        }
    }
    Ok((status, body))
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Nome reduzido a letras e números, sem sufixos de edição, para comparar títulos de lojas diferentes.
pub fn normalize(title: &str) -> String {
    let mut name: String = title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    for suffix in [
        "gameoftheyearedition",
        "definitiveedition",
        "completeedition",
        "deluxeedition",
        "standardedition",
        "goty",
    ] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            name = stripped.to_owned();
        }
    }
    name
}

fn image(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let valid = bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"\xff\xd8\xff");
    (valid && bytes.len() <= MAX_IMAGE).then_some(bytes)
}

fn json(url: &str, headers: &[(&str, &str)]) -> Option<serde_json::Value> {
    let (status, body) = get(url, headers, MAX_JSON).ok()?;
    (status == 200).then(|| serde_json::from_slice(&body).ok()).flatten()
}

fn steam_cover(title: &str) -> Option<Vec<u8>> {
    let wanted = normalize(title);
    if wanted.is_empty() {
        return None;
    }
    let found = json(
        &format!(
            "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
            encode(title)
        ),
        &[],
    )?;
    let app_id = found["items"].as_array()?.iter().find_map(|item| {
        let name = item["name"].as_str()?;
        (normalize(name) == wanted).then(|| item["id"].as_u64())?
    })?;
    for name in ["library_600x900.jpg", "library_600x900_2x.jpg"] {
        let url = format!("https://shared.steamstatic.com/store_item_assets/steam/apps/{app_id}/{name}");
        if let Ok((200, bytes)) = get(&url, &[], MAX_IMAGE) {
            if let Some(bytes) = image(bytes) {
                return Some(bytes);
            }
        }
    }
    None
}

fn steamgriddb_cover(title: &str, key: &str) -> Option<Vec<u8>> {
    let authorization = format!("Bearer {key}");
    let headers = [("Authorization", authorization.as_str())];
    let found = json(
        &format!(
            "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
            encode(title)
        ),
        &headers,
    )?;
    let games = found["data"].as_array()?;
    let wanted = normalize(title);
    let names = |game: &&serde_json::Value| game["name"].as_str().map(normalize);
    // Nome igual; senão, um nome que começa com o outro ("Hades" e "Hades II" não
    // se confundem porque o igual tem prioridade). Nunca um resultado qualquer.
    let game = games
        .iter()
        .find(|game| names(game).is_some_and(|name| name == wanted))
        .or_else(|| {
            games.iter().find(|game| {
                names(game).is_some_and(|name| {
                    name.len() >= 4
                        && wanted.len() >= 4
                        && (name.starts_with(&wanted) || wanted.starts_with(&name))
                })
            })
        })?;
    let id = game["id"].as_u64()?;
    let grids = json(
        &format!(
            "https://www.steamgriddb.com/api/v2/grids/game/{id}?dimensions=600x900&types=static&mimes=image/png,image/jpeg&nsfw=false"
        ),
        &headers,
    )?;
    let url = grids["data"].as_array()?.first()?["url"].as_str()?.to_owned();
    let (status, bytes) = get(&url, &[], MAX_IMAGE).ok()?;
    (status == 200).then(|| image(bytes)).flatten()
}

/// Valida a chave da SteamGridDB com uma busca simples.
pub fn check_steamgriddb_key(key: &str) -> io::Result<bool> {
    let _guard = NETWORK.lock().unwrap_or_else(|error| error.into_inner());
    let authorization = format!("Bearer {key}");
    let (status, _) = get(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/portal",
        &[("Authorization", authorization.as_str())],
        MAX_JSON,
    )?;
    Ok(status == 200)
}

fn file_name(key: &str) -> String {
    // FNV-1a: nome de arquivo estável e seguro para qualquer identificador de jogo.
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Capa em cache ou baixada agora. `None` quando nenhuma fonte tem o jogo.
pub fn cover(folder: &Path, key: &str, title: &str, grid_key: Option<&str>) -> Option<PathBuf> {
    let name = file_name(key);
    let saved = folder.join(format!("{name}.cover"));
    if saved.is_file() {
        return Some(saved);
    }
    let miss = folder.join(format!("{name}.miss"));
    let recent_miss = fs::metadata(&miss)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| SystemTime::now().duration_since(time).ok())
        .is_some_and(|age| age < MISS_RETRY);
    if recent_miss {
        return None;
    }
    let _guard = NETWORK.lock().unwrap_or_else(|error| error.into_inner());
    if saved.is_file() {
        return Some(saved);
    }
    let bytes = steam_cover(title).or_else(|| grid_key.and_then(|key| steamgriddb_cover(title, key)));
    fs::create_dir_all(folder).ok()?;
    match bytes {
        Some(bytes) => {
            fs::write(&saved, bytes).ok()?;
            let _ = fs::remove_file(&miss);
            Some(saved)
        }
        None => {
            let _ = fs::write(&miss, b"");
            None
        }
    }
}

/// Apaga os registros de "sem resultado", para tentar de novo (ex.: depois de colar uma chave).
pub fn forget_misses(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|ext| ext == "miss") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_titles_across_stores() {
        assert_eq!(normalize("The Witcher® 3: Wild Hunt"), "thewitcher3wildhunt");
        assert_eq!(normalize("DOOM Eternal - Deluxe Edition"), "doometernal");
        assert_eq!(normalize("Hades™"), "hades");
    }

    #[test]
    fn encodes_titles_for_urls() {
        assert_eq!(encode("Hades II: Á"), "Hades%20II%3A%20%C3%81");
    }

    /// Usa a internet: `cargo test -- --ignored online`.
    #[test]
    #[ignore]
    fn downloads_a_cover_through_the_steam_store_search() {
        let folder = tempfile::tempdir().unwrap();
        let file = cover(folder.path(), "epic:hades", "Hades", None).expect("capa");
        let bytes = fs::read(file).unwrap();
        assert!(bytes.starts_with(b"\xff\xd8\xff"), "esperava um JPEG");
        assert!(cover(folder.path(), "epic:zzz", "Zzqx Jogo Que Nao Existe 9123", None).is_none());
        assert!(folder.path().join(format!("{}.miss", file_name("epic:zzz"))).is_file());
    }

    #[test]
    fn cache_names_are_safe_and_stable() {
        let name = file_name(r"process:..\..\evil");
        assert_eq!(name.len(), 16);
        assert!(name.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(name, file_name(r"process:..\..\evil"));
    }
}
