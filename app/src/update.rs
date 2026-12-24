//! Atualização pelo GitHub: lê o `latest.json` anexado à última release (download direto,
//! sem o limite de consultas da API), baixa o instalador, confere o SHA-256 e o abre
//! no modo `--update`.

use std::{fs, io, path::PathBuf, process::Command};
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

const LATEST: &str =
    "https://github.com/HenryMcDev/liga-borderless/releases/latest/download/latest.json";
/// O instalador só é aceito se vier das releases deste repositório.
const DOWNLOADS: &str = "https://github.com/HenryMcDev/liga-borderless/releases/download/";
const MAX_JSON: usize = 1024 * 1024;
const MAX_INSTALLER: usize = 128 * 1024 * 1024;

pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
}

/// A release mais nova que esta versão, se houver. Sem nenhuma publicada, `Ok(None)`.
pub fn check() -> io::Result<Option<Release>> {
    let (status, body) = crate::online::get(LATEST, &[], MAX_JSON)?;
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
    let manifest: serde_json::Value = serde_json::from_slice(body).map_err(io::Error::other)?;
    let version = manifest["version"].as_str().unwrap_or_default();
    let sha256 = manifest["sha256"].as_str().unwrap_or_default().to_lowercase();
    // Só números e pontos: a versão vira parte do endereço e do nome do arquivo.
    let (Some(latest), Some(current)) = (numbers(version), numbers(current)) else {
        return Ok(None);
    };
    if latest <= current || sha256.len() != 64 {
        return Ok(None);
    }
    Ok(Some(Release {
        version: version.to_owned(),
        url: format!("{DOWNLOADS}v{version}/Liga-Borderless-Setup-{version}.exe"),
        sha256,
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

/// Baixa o instalador para a pasta temporária e o abre. Quem fecha o app é o instalador,
/// depois que o usuário clica em Atualizar nele.
pub fn install(release: &Release) -> io::Result<()> {
    let (status, bytes) = crate::online::get(&release.url, &[], MAX_INSTALLER)?;
    if status != 200 {
        return Err(io::Error::other(format!("HTTP {status}")));
    }
    if sha256(&bytes)? != release.sha256 {
        return Err(io::Error::other("O download veio corrompido. Tente de novo."));
    }
    let file: PathBuf =
        std::env::temp_dir().join(format!("Liga-Borderless-Setup-{}.exe", release.version));
    fs::write(&file, bytes)?;
    Command::new(file)
        .arg("--update")
        .current_dir(std::env::temp_dir())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str, sha256: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "version": version, "sha256": sha256 })).unwrap()
    }

    #[test]
    fn offers_only_newer_and_verifiable_versions() {
        let hash = "AB".repeat(32);
        let found = parse(&manifest("0.10.0", &hash), "0.9.1").unwrap().unwrap();
        assert_eq!(found.version, "0.10.0");
        assert_eq!(found.sha256, "ab".repeat(32));
        assert_eq!(found.url, format!("{DOWNLOADS}v0.10.0/Liga-Borderless-Setup-0.10.0.exe"));
        assert!(parse(&manifest("0.10.0", &hash), "0.10.0").unwrap().is_none());
        assert!(parse(&manifest("9.0.0", ""), "0.1.0").unwrap().is_none());
        assert!(parse(&manifest(r"9..\evil", &hash), "0.1.0").unwrap().is_none());
    }
    #[test]
    fn hashes_with_sha256() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
