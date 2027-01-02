//! Ask AI multi-attachment model and validation.
//!
//! App-imposed limits (not claimed provider limits):
//! at most 10 attachments, 10 MB per image/PDF, 1 MB per
//! text file and 20 MB total. Types are sniffed from magic
//! bytes instead of trusting the extension alone.

use std::sync::Arc;

pub const MAX_ATTACHMENTS: usize = 10;
pub const MAX_IMAGE_PDF_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_TEXT_BYTES: u64 = 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_TEXT_CHARS_TOTAL: usize = 20_000;
pub const MAX_TEXT_CHARS_PER_FILE: usize = 6_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachKind {
    Image(&'static str),
    Pdf,
    Text,
    Unsupported,
}

impl AttachKind {
    pub fn label(self) -> &'static str {
        match self {
            AttachKind::Image("image/png") => "PNG",
            AttachKind::Image("image/jpeg") => "JPG",
            AttachKind::Image("image/webp") => "WEBP",
            AttachKind::Image("image/gif") => "GIF",
            AttachKind::Image(_) => "IMG",
            AttachKind::Pdf => "PDF",
            AttachKind::Text => "TEXT",
            AttachKind::Unsupported => "FILE",
        }
    }
    pub fn is_binary(self) -> bool {
        matches!(self, AttachKind::Image(_) | AttachKind::Pdf)
    }
}

#[derive(Clone)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA, row-major, no padding.
    pub px: Vec<u8>,
}

#[derive(Clone)]
pub struct AiAttachment {
    pub id: u64,
    pub name: String,
    pub path: Option<String>,
    pub bytes: Option<Arc<Vec<u8>>>,
    pub kind: AttachKind,
    pub size: u64,
    pub error: Option<String>,
    pub thumb: Option<Arc<Thumb>>,
}

impl AiAttachment {
    pub fn dedupe_key(&self) -> String {
        if let Some(path) = &self.path {
            format!("path:{}", normalize_path(path))
        } else if let Some(bytes) = &self.bytes {
            format!("bytes:{:016x}:{}", fnv1a(bytes), bytes.len())
        } else {
            format!("name:{}", self.name.to_lowercase())
        }
    }
}

pub fn normalize_path(path: &str) -> String {
    path.trim().trim_matches('"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn extension(name: &str) -> String {
    std::path::Path::new(name).extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn sniff(head: &[u8]) -> Option<AttachKind> {
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(AttachKind::Image("image/png"))
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(AttachKind::Image("image/jpeg"))
    } else if head.len() >= 12 && &head[0..4] == b"RIFF"
        && &head[8..12] == b"WEBP" {
        Some(AttachKind::Image("image/webp"))
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(AttachKind::Image("image/gif"))
    } else if head.starts_with(b"%PDF-") {
        Some(AttachKind::Pdf)
    } else {
        None
    }
}

fn expected_kind(ext: &str) -> Option<AttachKind> {
    match ext {
        "png" => Some(AttachKind::Image("image/png")),
        "jpg" | "jpeg" => Some(AttachKind::Image("image/jpeg")),
        "webp" => Some(AttachKind::Image("image/webp")),
        "gif" => Some(AttachKind::Image("image/gif")),
        "pdf" => Some(AttachKind::Pdf),
        "txt" | "md" | "markdown" | "csv" | "json" | "log" => {
            Some(AttachKind::Text)
        }
        _ => None,
    }
}

/// Classify one staged file from its name, size and first
/// bytes. `full_text` is supplied when the caller already has
/// the bytes (paste / small file read for validation); text
/// files are checked for UTF-8 and NUL bytes when available.
pub fn classify(name: &str, size: u64, head: &[u8],
                full_text: Option<&[u8]>, is_dir: bool)
    -> (AttachKind, Option<String>) {
    if is_dir {
        return (AttachKind::Unsupported,
                Some("Folders cannot be attached".into()));
    }
    if size == 0 {
        return (AttachKind::Unsupported, Some("File is empty".into()));
    }
    let ext = extension(name);
    let expected = expected_kind(&ext);
    let sniffed = sniff(head);
    let kind = sniffed.or(expected).unwrap_or(AttachKind::Unsupported);
    if let (Some(exp), Some(got)) = (expected, sniffed) {
        if exp != got {
            return (got, Some(format!(
                "File content does not match .{ext}")));
        }
    }
    match kind {
        AttachKind::Unsupported => (kind, Some(
            "Unsupported type. Use PNG, JPG, WebP, GIF, PDF or text".into())),
        AttachKind::Image(_) | AttachKind::Pdf => {
            if sniffed.is_none() {
                (kind, Some("Could not verify this file type".into()))
            } else if size > MAX_IMAGE_PDF_BYTES {
                (kind, Some(format!(
                    "Too large ({}). Limit is 10 MB", format_size(size))))
            } else {
                (kind, None)
            }
        }
        AttachKind::Text => {
            if size > MAX_TEXT_BYTES {
                return (kind, Some(format!(
                    "Text file too large ({}). Limit is 1 MB",
                    format_size(size))));
            }
            if let Some(bytes) = full_text {
                if bytes.contains(&0) {
                    return (kind, Some("Text file looks binary".into()));
                }
                let text = bytes.strip_prefix(&[0xef, 0xbb, 0xbf])
                    .unwrap_or(bytes);
                if std::str::from_utf8(text).is_err() {
                    return (kind, Some("Text file is not UTF-8".into()));
                }
            }
            (kind, None)
        }
    }
}

/// Provider support in the request paths implemented by this
/// app. Returning an error here marks only this attachment;
/// valid attachments can still be sent and this one stays in
/// the tray. Model-specific vision capability is not guessed
/// from the model name: a provider error keeps the tray.
pub fn provider_error(kind: AttachKind, provider: usize) -> Option<String> {
    match (provider, kind) {
        // Gemini inline_data: PNG/JPEG/WebP images and PDF.
        (0, AttachKind::Image("image/gif")) =>
            Some("Gemini path does not accept GIF here".into()),
        (0, AttachKind::Image(_) | AttachKind::Pdf | AttachKind::Text) => None,
        // OpenAI chat completions image_url: PNG/JPEG/WebP/GIF.
        // PDF is not sent through this path.
        (1, AttachKind::Pdf) =>
            Some("OpenAI path does not accept PDF here".into()),
        (1, AttachKind::Image(_) | AttachKind::Text) => None,
        // Claude base64 image/document: PNG/JPEG/WebP/GIF/PDF.
        (2, AttachKind::Image(_) | AttachKind::Pdf | AttachKind::Text) => None,
        // Ollama /api/generate as implemented is text-only.
        (3, AttachKind::Text) => None,
        (3, AttachKind::Image(_) | AttachKind::Pdf) =>
            Some("Ollama attachments are text-only here".into()),
        _ => Some("Unsupported attachment".into()),
    }
}

pub fn effective_error(att: &AiAttachment, provider: usize)
    -> Option<String> {
    att.error.clone().or_else(|| provider_error(att.kind, provider))
}

pub fn format_size(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{} KB", (size + 1023) / 1024)
    } else {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    }
}

/// Split staged attachments into sendable ids and retained
/// invalid ids for a provider, enforcing the total-size cap
/// in tray order. Pure helper used by send + tests.
pub fn sendable_ids(atts: &[AiAttachment], provider: usize)
    -> (Vec<u64>, Vec<u64>) {
    let mut total = 0u64;
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for att in atts {
        if effective_error(att, provider).is_some()
            || total.saturating_add(att.size) > MAX_TOTAL_BYTES {
            bad.push(att.id);
        } else {
            total += att.size;
            ok.push(att.id);
        }
    }
    (ok, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(id: u64, kind: AttachKind, size: u64) -> AiAttachment {
        AiAttachment {
            id, name: format!("f{id}"), path: Some(format!("C:\\f{id}")),
            bytes: None, kind, size, error: None, thumb: None,
        }
    }

    #[test]
    fn classify_sniffs_and_rejects_mismatch() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert_eq!(classify("a.png", 100, &png, None, false),
                   (AttachKind::Image("image/png"), None));
        assert!(classify("a.jpg", 100, &png, None, false).1.is_some());
        assert!(classify("a.exe", 100, b"MZ", None, false).1.is_some());
        assert!(classify("a.txt", 3, b"a\0b", Some(b"a\0b"), false)
            .1.is_some());
        assert_eq!(classify("a.md", 5, b"hello", Some(b"hello"), false).1,
                   None);
    }

    #[test]
    fn provider_matrix_marks_only_unsupported() {
        assert!(provider_error(AttachKind::Pdf, 0).is_none());
        assert!(provider_error(AttachKind::Pdf, 1).is_some());
        assert!(provider_error(AttachKind::Pdf, 2).is_none());
        assert!(provider_error(AttachKind::Image("image/png"), 3).is_some());
        assert!(provider_error(AttachKind::Text, 3).is_none());
        assert!(provider_error(AttachKind::Image("image/gif"), 0).is_some());
        assert!(provider_error(AttachKind::Image("image/gif"), 1).is_none());
    }

    #[test]
    fn sendable_enforces_total_and_keeps_bad() {
        let atts = vec![
            att(1, AttachKind::Image("image/png"), 12 * 1024 * 1024),
            att(2, AttachKind::Pdf, 1024),
            att(3, AttachKind::Text, 9 * 1024 * 1024),
        ];
        // OpenAI: PDF retained; text would exceed 20 MB total.
        assert_eq!(sendable_ids(&atts, 1), (vec![1], vec![2, 3]));
    }

    #[test]
    fn dedupe_path_normalizes_case_and_slashes() {
        let mut a = att(1, AttachKind::Text, 1);
        a.path = Some("C:/Users/Aru/File.TXT".into());
        let mut b = att(2, AttachKind::Text, 1);
        b.path = Some("c:\\users\\aru\\file.txt".into());
        assert_eq!(a.dedupe_key(), b.dedupe_key());
    }
}
