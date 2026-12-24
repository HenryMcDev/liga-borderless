//! Resolução interna de jogos que guardam essa escolha em um arquivo próprio. O app só
//! consegue ajustar jogos com formato conhecido, e apenas com o jogo fechado.
//!
//! O "modo" é o valor gravado no perfil para devolver a resolução anterior: o índice da
//! lista do jogo (Metal Gear) ou `largura << 16 | altura` (Darksiders II).

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    /// METAL GEAR RISING: `GraphicOption` com 12 inteiros; o primeiro é o índice da
    /// resolução. Só entram os índices conferidos no próprio jogo.
    MetalGearRising,
    /// Darksiders II Deathinitive Edition: `options.dopt` guarda altura e largura em pixels.
    Darksiders2,
}

const MGR_LENGTH: usize = 48;
const MGR_MODES: &[((i32, i32), u32)] = &[((1280, 720), 2), ((1920, 1080), 5)];
const DS2_LENGTH: usize = 53;
const DS2_HEADER: &[u8] = b"DOPT\0\x0d";
const DS2_HEIGHT: usize = 37;
const DS2_WIDTH: usize = 41;

pub fn format(key: &str) -> Option<Format> {
    match key.to_lowercase().as_str() {
        "metal gear rising revengeance" => Some(Format::MetalGearRising),
        "darksiders2" => Some(Format::Darksiders2),
        _ => None,
    }
}

/// O jogo pode usar a pasta Documentos local mesmo quando o Windows a redireciona para o
/// OneDrive, então todos os arquivos existentes são ajustados.
pub fn files(format: Format) -> Vec<PathBuf> {
    let candidates: &[(&str, &str)] = match format {
        Format::MetalGearRising => &[
            ("USERPROFILE", r"Documents\MGR\SaveData\GraphicOption"),
            ("OneDrive", r"Documents\MGR\SaveData\GraphicOption"),
            ("OneDrive", r"Documentos\MGR\SaveData\GraphicOption"),
        ],
        Format::Darksiders2 => &[("LOCALAPPDATA", r"Darksiders2\options.dopt")],
    };
    // O Darksiders II lê as opções da Nuvem Steam e sobrescreve o arquivo local com elas,
    // por isso a cópia da nuvem vem primeiro.
    let cloud = match format {
        Format::Darksiders2 => crate::installed::steam_cloud_files(388410, "options.dopt"),
        Format::MetalGearRising => Vec::new(),
    };
    let local = candidates
        .iter()
        .filter_map(|(variable, file)| {
            let path = PathBuf::from(env::var_os(variable)?).join(file);
            path.is_file().then_some(path)
        });
    cloud.into_iter().chain(local).collect()
}

pub fn mode_for(format: Format, width: i32, height: i32) -> Option<u32> {
    match format {
        Format::MetalGearRising => MGR_MODES
            .iter()
            .find(|(size, _)| *size == (width, height))
            .map(|(_, mode)| *mode),
        Format::Darksiders2 => {
            let (width, height) = (u16::try_from(width).ok()?, u16::try_from(height).ok()?);
            Some(u32::from(width) << 16 | u32::from(height))
        }
    }
}

fn read(format: Format, path: &Path) -> io::Result<Vec<u8>> {
    let bytes = fs::read(path)?;
    let known = match format {
        Format::MetalGearRising => bytes.len() == MGR_LENGTH,
        Format::Darksiders2 => bytes.len() == DS2_LENGTH && bytes.starts_with(DS2_HEADER),
    };
    if !known {
        return Err(io::Error::other(
            "O arquivo de vídeo do jogo está em um formato desconhecido e não foi alterado.",
        ));
    }
    Ok(bytes)
}

fn number(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

pub fn current(format: Format, path: &Path) -> io::Result<u32> {
    let bytes = read(format, path)?;
    Ok(match format {
        Format::MetalGearRising => number(&bytes, 0),
        Format::Darksiders2 => number(&bytes, DS2_WIDTH) << 16 | number(&bytes, DS2_HEIGHT),
    })
}

/// Troca só a resolução, mantendo as demais opções. Não grava se já estiver certa. Antes da
/// primeira troca, guarda uma cópia do arquivo ao lado dele.
pub fn set(format: Format, path: &Path, mode: u32) -> io::Result<()> {
    let original = read(format, path)?;
    let mut bytes = original.clone();
    match format {
        Format::MetalGearRising => bytes[..4].copy_from_slice(&mode.to_le_bytes()),
        Format::Darksiders2 => {
            bytes[DS2_HEIGHT..DS2_HEIGHT + 4].copy_from_slice(&(mode & 0xffff).to_le_bytes());
            bytes[DS2_WIDTH..DS2_WIDTH + 4].copy_from_slice(&(mode >> 16).to_le_bytes());
        }
    }
    if bytes == original {
        return Ok(());
    }
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Pasta do jogo indisponível."))?;
    let mut backup = path.as_os_str().to_owned();
    backup.push(".liga-backup");
    // Nada de arquivos extras na pasta sincronizada pelo Steam.
    let synced = path.components().any(|part| part.as_os_str() == "userdata");
    if !synced && !Path::new(&backup).exists() {
        fs::write(&backup, &original)?;
    }
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&bytes)?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_the_resolution_and_refuses_unknown_formats() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("GraphicOption");
        let format = Format::MetalGearRising;
        let mut original = vec![0; MGR_LENGTH];
        original[0] = 2;
        original[4] = 2;
        fs::write(&path, &original).unwrap();

        assert_eq!(current(format, &path).unwrap(), 2);
        set(format, &path, mode_for(format, 1920, 1080).unwrap()).unwrap();
        let changed = fs::read(&path).unwrap();
        assert_eq!(changed[0], 5);
        assert_eq!(changed[1..], original[1..]);

        fs::write(&path, b"outro formato").unwrap();
        assert!(set(format, &path, 5).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"outro formato");
        assert_eq!(mode_for(format, 2560, 1440), None);
    }

    #[test]
    fn darksiders_stores_pixels_so_any_monitor_works() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("options.dopt");
        let format = Format::Darksiders2;
        let mut original = vec![7; DS2_LENGTH];
        original[..6].copy_from_slice(DS2_HEADER);
        original[DS2_HEIGHT..DS2_HEIGHT + 4].copy_from_slice(&720u32.to_le_bytes());
        original[DS2_WIDTH..DS2_WIDTH + 4].copy_from_slice(&1280u32.to_le_bytes());
        fs::write(&path, &original).unwrap();

        assert_eq!(current(format, &path).unwrap(), mode_for(format, 1280, 720).unwrap());
        set(format, &path, mode_for(format, 2560, 1440).unwrap()).unwrap();
        let changed = fs::read(&path).unwrap();
        assert_eq!(number(&changed, DS2_WIDTH), 2560);
        assert_eq!(number(&changed, DS2_HEIGHT), 1440);
        assert_eq!(changed[..DS2_HEIGHT], original[..DS2_HEIGHT]);
        assert_eq!(changed[DS2_WIDTH + 4..], original[DS2_WIDTH + 4..]);
        assert_eq!(fs::read(folder.path().join("options.dopt.liga-backup")).unwrap(), original);
    }
}
