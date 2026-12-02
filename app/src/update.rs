//! Atualização pelo GitHub: consulta a última release, baixa o instalador, confere o
//! SHA-256 informado pelo GitHub e abre o instalador no modo `--update`.

use std::{fs, io, path::PathBuf, process::Command};
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

const LATEST: &str = "https://api.github.com/repos/HenryMcDev/liga-borderless/releases/latest";
/// O instalador só é aceito se vier das releases deste repositório.
const DOWNLOADS: &str = "https://github.com/HenryMcDev/liga-borderless/releases/download/";
const MAX_JSON: usize = 1024 * 1024;
const MAX_INSTALLER: usize = 128 * 1024 * 1024;

pub struct Release {
    pub version: String,
    url: String,
    sha256: Option<String>,
}

/// A release mais nova que esta versão, se houver. Sem nenhuma publicada, `Ok(None)`.
pub fn check() -> io::Result<Option<Release>> {
    let (status, body) = crate::online::get(
        LATEST,
        &[("Accept", "application/vnd.github+json")],
        MAX_JSON,
    )?;
    match status {
        200 => parse(&body, env!("CARGO_PKG_VERSION")),
        404 => Ok(None),
        _ => Err(io::Error::other(format!("HTTP {status}"))),
    }
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = [0u32; 3];
    for (index, part) in version.split('.').enumerate() {
        *parts.get_mut(index)? = part.parse().ok()?;
    }
    Some(parts)
}

fn parse(body: &[u8], current: &str) -> io::Result<Option<Release>> {
    let release: serde_json::Value = serde_json::from_slice(body).map_err(io::Error::other)?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let version = tag.trim_start_matches(['v', 'V']);
    // Só números e pontos: a versão também vira nome de arquivo.
    let (Some(latest), Some(current)) = (numbers(version), numbers(current)) else {
        return Ok(None);
    };
    if latest <= current {
        return Ok(None);
    }
    let name = format!("Liga-Borderless-Setup-{version}.exe");
    let asset = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|asset| asset["name"].as_str() == Some(name.as_str()));
    // Release ainda sem o instalador anexado: não avisa até ele aparecer.
    let Some(url) = asset
        .and_then(|asset| asset["browser_download_url"].as_str())
        .filter(|url| url.starts_with(DOWNLOADS))
    else {
        return Ok(None);
    };
    Ok(Some(Release {
        version: version.to_owned(),
        url: url.to_owned(),
        sha256: asset
            .and_then(|asset| asset["digest"].as_str())
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .map(str::to_lowercase),
    }))
}

fn sha256(bytes: &[u8]) -> io::Result<String> {
    let length = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    let mut hash = [0u8; 32];
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            length,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    if status < 0 {
        return Err(io::Error::other("Não foi possível conferir o instalador."));
    }
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Baixa o instalador para a pasta temporária e o abre. Quem fecha o app é o instalador.
pub fn install(release: &Release) -> io::Result<()> {
    let expected = release.sha256.as_deref().ok_or_else(|| {
        io::Error::other("Não foi possível conferir o instalador. Baixe pela página de releases.")
    })?;
    let (status, bytes) = crate::online::get(&release.url, &[], MAX_INSTALLER)?;
    if status != 200 {
        return Err(io::Error::other(format!("HTTP {status}")));
    }
    if sha256(&bytes)? != expected {
        return Err(io::Error::other("O download veio corrompido. Tente de novo."));
    }
    let file: PathBuf =
        std::env::temp_dir().join(format!("Liga-Borderless-Setup-{}.exe", release.version));
    fs::write(&file, bytes)?;
    Command::new(file).arg("--update").spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, url: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag,
            "assets": [{
                "name": format!("Liga-Borderless-Setup-{}.exe", tag.trim_start_matches('v')),
                "browser_download_url": url,
                "digest": "sha256:ABCDEF",
            }],
        }))
        .unwrap()
    }

    #[test]
    fn offers_only_newer_releases_from_the_repository() {
        let url = format!("{DOWNLOADS}v0.10.0/setup.exe");
        let found = parse(&release("v0.10.0", &url), "0.9.1").unwrap().unwrap();
        assert_eq!(found.version, "0.10.0");
        assert_eq!(found.sha256.as_deref(), Some("abcdef"));
        assert!(parse(&release("v0.10.0", &url), "0.10.0").unwrap().is_none());
        let foreign = release("v9.0.0", "https://example.com/setup.exe");
        assert!(parse(&foreign, "0.1.0").unwrap().is_none());
        assert!(parse(&release(r"v..\evil", &url), "0.1.0").unwrap().is_none());
    }

    #[test]
    fn hashes_with_sha256() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
