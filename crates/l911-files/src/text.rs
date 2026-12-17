//! File kinds and text decoding/encoding that round-trips byte-for-byte.
//!
//! Real files on the target machine (docs/findings/files.md): ASCII/UTF-8 without BOM, CRLF.
//! The editor keeps the original encoding, BOM and line endings: the UI receives the text with
//! its line endings untouched plus `eol`, and sends it back the same way.

use crate::error::{FilesError, Result};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// The editor opens text files up to this size (SYSTEM.md 2.2).
pub const MAX_TEXT_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Xml,
    Meta,
    Ini,
    Cfg,
    VisualSettings,
    Json,
    Lua,
    Js,
    Text,
    Rpf,
    /// GTA resource / binary formats handled by the sidecar (ytd, ydr, yft, ymap, ytyp, ymt…).
    GtaResource,
    Binary,
}

impl FileKind {
    pub fn of(path: &Path) -> FileKind {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name == "visualsettings.dat" {
            return FileKind::VisualSettings;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "xml" => FileKind::Xml,
            "meta" => FileKind::Meta,
            "ini" => FileKind::Ini,
            "cfg" => FileKind::Cfg,
            "json" => FileKind::Json,
            "lua" => FileKind::Lua,
            "js" | "ts" | "mjs" => FileKind::Js,
            "txt" | "log" | "md" | "po" | "gitignore" | "cmd" | "bat" | "html" | "css" | "fx" | "fxh" | "dat" | "csv" | "gamelog" => {
                FileKind::Text
            }
            "rpf" => FileKind::Rpf,
            "ytd" | "ydr" | "yft" | "ydd" | "ymap" | "ytyp" | "ymt" | "ybn" | "ynv" | "ycd" | "awc" | "gxt2" | "ypt" | "ynd" => {
                FileKind::GtaResource
            }
            _ => FileKind::Binary,
        }
    }

    /// Worth trying to open as text (content sniffing still decides).
    pub fn is_texty(self) -> bool {
        !matches!(self, FileKind::Rpf | FileKind::GtaResource | FileKind::Binary)
    }

    /// Monaco language id.
    pub fn language(self) -> &'static str {
        match self {
            FileKind::Xml | FileKind::Meta => "xml",
            FileKind::Ini => "ini",
            FileKind::Cfg => "cfg",
            FileKind::VisualSettings => "visualsettings",
            FileKind::Json => "json",
            FileKind::Lua => "lua",
            FileKind::Js => "javascript",
            _ => "plaintext",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Not valid UTF-8 and no BOM: bytes are mapped 1:1 to U+0000..U+00FF.
    Latin1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Eol {
    Crlf,
    Lf,
    Mixed,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub encoding: Encoding,
    pub eol: Eol,
}

/// `true` if the bytes look binary (NUL in the first 8 KiB, outside UTF-16).
pub fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    bytes.iter().take(8192).any(|&b| b == 0)
}

pub fn decode(bytes: &[u8]) -> Decoded {
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        (String::from_utf16_lossy(&units), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        (String::from_utf16_lossy(&units), Encoding::Utf16Be)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_string(), Encoding::Utf8),
            Err(_) => (bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1),
        }
    };
    let eol = detect_eol(&text);
    Decoded { text, encoding, eol }
}

pub fn detect_eol(text: &str) -> Eol {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count();
    match (crlf, lf) {
        (0, 0) => Eol::None,
        (c, l) if c == l => Eol::Crlf,
        (0, _) => Eol::Lf,
        _ => Eol::Mixed,
    }
}

pub fn encode(text: &str, encoding: Encoding) -> Result<Vec<u8>> {
    Ok(match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            v
        }
        Encoding::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            text.encode_utf16().for_each(|u| v.extend_from_slice(&u.to_le_bytes()));
            v
        }
        Encoding::Utf16Be => {
            let mut v = vec![0xFE, 0xFF];
            text.encode_utf16().for_each(|u| v.extend_from_slice(&u.to_be_bytes()));
            v
        }
        Encoding::Latin1 => {
            let mut v = Vec::with_capacity(text.len());
            for ch in text.chars() {
                let c = ch as u32;
                if c > 0xFF {
                    return Err(FilesError::Encoding("latin1".into()));
                }
                v.push(c as u8);
            }
            v
        }
    })
}

/// Reads a text file (size limit, binary check). Returns the decoded text and the raw bytes.
pub fn read_text(path: &Path) -> Result<(Decoded, Vec<u8>)> {
    let meta = std::fs::metadata(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            FilesError::NotFound(path.display().to_string())
        } else {
            FilesError::io(path)(e)
        }
    })?;
    if meta.len() > MAX_TEXT_BYTES {
        return Err(FilesError::TooLarge { path: path.display().to_string(), size: meta.len(), limit: MAX_TEXT_BYTES });
    }
    let bytes = std::fs::read(path).map_err(FilesError::io(path))?;
    if looks_binary(&bytes) {
        return Err(FilesError::Binary(path.display().to_string()));
    }
    Ok((decode(&bytes), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_encodings() {
        let samples: Vec<Vec<u8>> = vec![
            b"a=1\r\nb=2\r\n".to_vec(),
            b"\xEF\xBB\xBFkey value\n".to_vec(),
            {
                let mut v = vec![0xFF, 0xFE];
                "x\r\ny".encode_utf16().for_each(|u| v.extend_from_slice(&u.to_le_bytes()));
                v
            },
            b"caf\xE9\r\n".to_vec(),
        ];
        for s in samples {
            let d = decode(&s);
            assert_eq!(encode(&d.text, d.encoding).unwrap(), s, "{:?}", d.encoding);
        }
    }

    #[test]
    fn eol_and_binary() {
        assert_eq!(detect_eol("a\r\nb\r\n"), Eol::Crlf);
        assert_eq!(detect_eol("a\nb"), Eol::Lf);
        assert_eq!(detect_eol("a\r\nb\n"), Eol::Mixed);
        assert!(looks_binary(b"MZ\0\0"));
        assert!(!looks_binary(b"<?xml?>"));
        assert_eq!(FileKind::of(Path::new("x/visualsettings.dat")), FileKind::VisualSettings);
        assert_eq!(FileKind::of(Path::new("x/a.META")), FileKind::Meta);
        assert_eq!(FileKind::of(Path::new("x/update.rpf")), FileKind::Rpf);
    }

    #[test]
    fn latin1_rejects_wide_chars() {
        assert!(encode("ok é", Encoding::Latin1).is_ok());
        assert!(encode("€", Encoding::Latin1).is_err());
    }
}
