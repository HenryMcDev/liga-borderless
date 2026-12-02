use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub fn read(path: &Path) -> io::Result<(Vec<u8>, &'static str)> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("A capa precisa ter até 4 MB."));
    }
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else {
        return Err(io::Error::other("Escolha uma imagem PNG ou JPEG."));
    };
    Ok((bytes, mime))
}

pub fn data_url(path: &Path) -> io::Result<String> {
    let (bytes, mime) = read(path)?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}
