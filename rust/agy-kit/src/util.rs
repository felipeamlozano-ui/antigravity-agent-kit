use std::path::PathBuf;
use thiserror::Error;

pub const DEFAULT_HUD_PORT: u16 = 7432;

#[derive(Error, Debug)]
pub enum KitError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("db: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Msg(String),
}
pub type Res<T> = Result<T, KitError>;

/// Diretório temporário (override por AGY_TEMP para isolamento em testes).
pub fn temp_dir() -> PathBuf {
    std::env::var_os("AGY_TEMP").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Estimativa de tokens = ceil(chars / 4).
pub fn tokens(s: &str) -> usize {
    (s.chars().count() + 3) / 4
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Decodifica stdin removendo BOM UTF-8 / UTF-16 (PowerShell 5.1).
pub fn decode_input(b: &[u8]) -> String {
    let s = if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&b[3..]).into_owned()
    } else if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(b).into_owned()
    };
    s.trim_start_matches('\u{feff}').to_string()
}

/// Divide identificadores (snake/camel) em palavras minúsculas.
pub fn split_words(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && prev_lower {
                out.push(' ');
            }
            out.extend(ch.to_lowercase());
            prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        } else {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            prev_lower = false;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words() {
        assert_eq!(split_words("AiRouter_v2"), "ai router v2");
    }
    #[test]
    fn bom() {
        assert_eq!(decode_input(b"\xEF\xBB\xBF{}"), "{}");
    }
}
