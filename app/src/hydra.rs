//! Biblioteca do Hydra. O atalho que ele cria só traz `loja + número`
//! (`hydralauncher://run?shop=steam&objectId=13530`); o executável está no banco LevelDB dele.
//! A leitura é própria e somente leitura: abrir o banco por uma biblioteca disputaria a trava
//! com o Hydra aberto.

use std::{collections::HashMap, fs, path::PathBuf};

/// Pastas em `%APPDATA%`: o Hydra Neo e o Hydra Launcher original.
const FOLDERS: &[&str] = &["hydralauncher-native", "hydralauncher"];
/// Prefixo das chaves de jogos no banco: `!games!loja:número`.
const GAMES: &[u8] = b"!games!";

pub struct HydraGame {
    pub shop: String,
    pub object_id: String,
    pub title: String,
    pub executable: PathBuf,
}

impl HydraGame {
    pub fn link(&self) -> String {
        format!("hydralauncher://run?shop={}&objectId={}", self.shop, self.object_id)
    }
}

/// `(loja, número)` de um link do Hydra, esteja ele no `.url` ou nos argumentos do `.lnk`.
pub fn link_target(text: &str) -> Option<(String, String)> {
    let at = text.find("hydralauncher://run?")?;
    let query = text[at..].split(['"', ' ']).next()?.split_once('?')?.1;
    let value = |name: &str| {
        query
            .split('&')
            .find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name))
            .map(|(_, value)| value.to_owned())
            .filter(|value| !value.is_empty())
    };
    Some((value("shop")?, value("objectId")?))
}

/// Jogos do Hydra que têm um executável existente.
pub fn games() -> Vec<HydraGame> {
    let Some(data) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    FOLDERS
        .iter()
        .flat_map(|folder| parse(records(&data.join(folder).join("hydra-db"))))
        .filter(|game| game.executable.is_file())
        .collect()
}

pub fn find(shop: &str, object_id: &str) -> Option<HydraGame> {
    games().into_iter().find(|game| game.shop == shop && game.object_id == object_id)
}

fn parse(records: Records) -> Vec<HydraGame> {
    records
        .into_values()
        .filter_map(|(_, value)| {
            let value: serde_json::Value = serde_json::from_slice(&value?).ok()?;
            let text = |name: &str| value.get(name)?.as_str().filter(|text| !text.is_empty());
            if value.get("isDeleted").and_then(serde_json::Value::as_bool) == Some(true) {
                return None;
            }
            Some(HydraGame {
                shop: text("shop")?.to_owned(),
                object_id: text("objectId")?.to_owned(),
                title: text("title")?.to_owned(),
                executable: PathBuf::from(text("executablePath")?),
            })
        })
        .collect()
}

/// Última versão de cada chave: número de sequência e valor (`None` se foi apagada).
type Records = HashMap<Vec<u8>, (u64, Option<Vec<u8>>)>;

fn keep(records: &mut Records, key: &[u8], sequence: u64, value: Option<&[u8]>) {
    if !key.starts_with(GAMES) || records.get(key).is_some_and(|(seen, _)| *seen > sequence) {
        return;
    }
    records.insert(key.to_vec(), (sequence, value.map(<[u8]>::to_vec)));
}

/// Lê as tabelas (`.ldb`) e o registro de escrita (`.log`), onde ficam as mudanças recentes.
/// Um arquivo pela metade (o Hydra pode estar gravando) só é lido até onde fizer sentido.
fn records(folder: &std::path::Path) -> Records {
    let mut records = Records::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let extension = path.extension().map(|value| value.to_string_lossy().to_lowercase());
        let table = matches!(extension.as_deref(), Some("ldb" | "sst"));
        if !table && extension.as_deref() != Some("log") {
            continue;
        }
        if entry.metadata().map_or(true, |meta| meta.len() > 256 * 1024 * 1024) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if table {
            read_table(&bytes, &mut records);
        } else {
            read_log(&bytes, &mut records);
        }
    }
    records
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return usize::try_from(value).ok();
        }
    }
    None
}

fn take<'a>(bytes: &'a [u8], at: &mut usize, length: usize) -> Option<&'a [u8]> {
    let end = at.checked_add(length)?;
    let slice = bytes.get(*at..end)?;
    *at = end;
    Some(slice)
}

/// Descompressão Snappy, o formato padrão dos blocos do LevelDB.
fn unsnappy(input: &[u8]) -> Option<Vec<u8>> {
    let mut at = 0;
    let size = varint(input, &mut at)?;
    if size > 64 * 1024 * 1024 {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let number = |bytes: &[u8]| bytes.iter().rev().fold(0, |sum, &byte| sum << 8 | usize::from(byte));
    while at < input.len() && out.len() <= size {
        let tag = usize::from(*input.get(at)?);
        at += 1;
        let (length, offset) = match tag & 3 {
            0 => {
                let mut length = tag >> 2;
                if length >= 60 {
                    length = number(take(input, &mut at, length - 59)?);
                }
                out.extend_from_slice(take(input, &mut at, length.checked_add(1)?)?);
                continue;
            }
            1 => (((tag >> 2) & 7) + 4, (tag >> 5) << 8 | number(take(input, &mut at, 1)?)),
            2 => ((tag >> 2) + 1, number(take(input, &mut at, 2)?)),
            _ => ((tag >> 2) + 1, number(take(input, &mut at, 4)?)),
        };
        if offset == 0 || offset > out.len() {
            return None;
        }
        for _ in 0..length {
            out.push(out[out.len() - offset]);
        }
    }
    (out.len() == size).then_some(out)
}

/// Bloco de uma tabela: o byte depois dele diz se está comprimido.
fn block(table: &[u8], offset: usize, size: usize) -> Option<Vec<u8>> {
    let end = offset.checked_add(size)?;
    let data = table.get(offset..end)?;
    match table.get(end)? {
        0 => Some(data.to_vec()),
        1 => unsnappy(data),
        _ => None,
    }
}

/// Percorre as entradas de um bloco, que guardam só o que difere da chave anterior.
fn entries(block: &[u8], mut entry: impl FnMut(&[u8], &[u8])) -> Option<()> {
    let restarts = u32::from_le_bytes(block.get(block.len().checked_sub(4)?..)?.try_into().ok()?);
    let end = block.len().checked_sub(4 + 4 * restarts as usize)?;
    let data = &block[..end];
    let mut at = 0;
    let mut key = Vec::new();
    while at < data.len() {
        let shared = varint(data, &mut at)?;
        let added = varint(data, &mut at)?;
        let length = varint(data, &mut at)?;
        if shared > key.len() {
            return None;
        }
        key.truncate(shared);
        key.extend_from_slice(take(data, &mut at, added)?);
        entry(&key, take(data, &mut at, length)?);
    }
    Some(())
}

fn read_table(table: &[u8], records: &mut Records) -> Option<()> {
    // Rodapé: posições do índice de metadados e do índice, seguidas do número mágico.
    let footer = table.get(table.len().checked_sub(48)?..)?;
    let mut at = 0;
    varint(footer, &mut at)?;
    varint(footer, &mut at)?;
    let offset = varint(footer, &mut at)?;
    let size = varint(footer, &mut at)?;
    entries(&block(table, offset, size)?, |_, handle| {
        let mut at = 0;
        let Some(data) = varint(handle, &mut at)
            .zip(varint(handle, &mut at))
            .and_then(|(offset, size)| block(table, offset, size))
        else {
            return;
        };
        entries(&data, |key, value| {
            // A chave termina em 8 bytes: sequência e tipo (1 gravação, 0 exclusão).
            let Some(split) = key.len().checked_sub(8) else {
                return;
            };
            let trailer = u64::from_le_bytes(key[split..].try_into().unwrap_or_default());
            let value = (trailer & 0xff == 1).then_some(value);
            keep(records, &key[..split], trailer >> 8, value);
        });
    })
}

/// O registro é dividido em blocos de 32 KiB; cada gravação pode ocupar vários pedaços.
fn read_log(log: &[u8], records: &mut Records) {
    const BLOCK: usize = 32 * 1024;
    let mut at = 0;
    let mut batch = Vec::new();
    while at + 7 <= log.len() {
        let left = BLOCK - at % BLOCK;
        if left < 7 {
            at += left;
            continue;
        }
        let length = usize::from(u16::from_le_bytes([log[at + 4], log[at + 5]]));
        let kind = log[at + 6];
        at += 7;
        let Some(piece) = take(log, &mut at, length) else {
            return;
        };
        // 1 inteiro, 2 começo, 3 meio, 4 fim.
        if matches!(kind, 1 | 2) {
            batch.clear();
        }
        batch.extend_from_slice(piece);
        if matches!(kind, 1 | 4) {
            read_batch(&batch, records);
        }
    }
}

fn read_batch(batch: &[u8], records: &mut Records) -> Option<()> {
    let first = u64::from_le_bytes(batch.get(..8)?.try_into().ok()?);
    let count = u32::from_le_bytes(batch.get(8..12)?.try_into().ok()?);
    let mut at = 12;
    for index in 0..u64::from(count) {
        let kind = take(batch, &mut at, 1)?[0];
        let length = varint(batch, &mut at)?;
        let key = take(batch, &mut at, length)?;
        let value = if kind == 1 {
            let length = varint(batch, &mut at)?;
            Some(take(batch, &mut at, length)?)
        } else {
            None
        };
        keep(records, key, first + index, value);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hydra_links() {
        let expected = Some(("steam".to_owned(), "13530".to_owned()));
        assert_eq!(link_target("hydralauncher://run?shop=steam&objectId=13530"), expected);
        assert_eq!(link_target("\"hydralauncher://run?shop=steam&objectId=13530\" -x"), expected);
        assert_eq!(link_target("steam://rungameid/7"), None);
    }

    #[test]
    fn keeps_the_latest_write_of_each_game() {
        let mut log = Vec::new();
        let mut write = |sequence: u64, value: &str| {
            let key = b"!games!steam:1";
            let mut batch = sequence.to_le_bytes().to_vec();
            batch.extend_from_slice(&1u32.to_le_bytes());
            batch.extend_from_slice(&[1, key.len() as u8]);
            batch.extend_from_slice(key);
            batch.push(value.len() as u8);
            batch.extend_from_slice(value.as_bytes());
            log.extend_from_slice(&[0; 4]);
            log.extend_from_slice(&(batch.len() as u16).to_le_bytes());
            log.push(1);
            log.extend_from_slice(&batch);
        };
        write(1, r#"{"shop":"steam","objectId":"1","title":"Antigo","executablePath":"C:\\a.exe"}"#);
        write(2, r#"{"shop":"steam","objectId":"1","title":"Novo","executablePath":"C:\\b.exe"}"#);
        // Gravação cortada no meio: ignorada.
        log.extend_from_slice(&[0, 0, 0, 0, 90, 0, 1, 2]);
        let mut records = Records::new();
        read_log(&log, &mut records);
        let games = parse(records);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Novo");
        assert_eq!(games[0].link(), "hydralauncher://run?shop=steam&objectId=1");
    }

    #[test]
    fn decompresses_snappy_copies() {
        // "abcabcabc": três letras literais e uma cópia de seis bytes, três atrás.
        assert_eq!(unsnappy(&[9, 8, b'a', b'b', b'c', 9, 3]).as_deref(), Some(&b"abcabcabc"[..]));
        assert_eq!(unsnappy(&[9, 9, 3]), None);
    }
}
