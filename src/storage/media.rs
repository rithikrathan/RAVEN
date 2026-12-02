//! Content-addressed media storage under `.raven/media/`.
//!
//! Files are stored at `.raven/media/<sha256>.<ext>` using atomic `.tmp`
//! writes + rename, deduplicated by SHA-256 digest.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::config::MediaConfig;

/// Errors returned by media storage operations.
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("file exceeds max size of {max_bytes} bytes (got {actual_bytes})")]
    TooLarge { max_bytes: u64, actual_bytes: u64 },

    #[error("file extension `{extension}` is not allowed")]
    DisallowedExtension { extension: String },

    #[error("empty media payload")]
    EmptyPayload,

    #[error("io error at `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Metadata produced when storing a media file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMedia {
    pub attachment_id: String,
    pub sha256: String,
    pub extension: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub rel_path: String,
    pub abs_path: PathBuf,
}

/// Store bytes in `<raven_dir>/media/<sha256>.<ext>` atomically.
pub fn store_media(
    raven_dir: &Path,
    config: &MediaConfig,
    bytes: &[u8],
    original_filename: Option<&str>,
    mime_type: Option<&str>,
) -> Result<StoredMedia, MediaError> {
    if bytes.is_empty() {
        return Err(MediaError::EmptyPayload);
    }

    let size_bytes = bytes.len() as u64;
    if size_bytes > config.max_file_bytes {
        return Err(MediaError::TooLarge {
            max_bytes: config.max_file_bytes,
            actual_bytes: size_bytes,
        });
    }

    let ext = resolve_extension(original_filename, mime_type);
    if !config
        .allowed_extensions
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
    {
        return Err(MediaError::DisallowedExtension { extension: ext });
    }

    let resolved_mime = mime_type
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| mime_for_extension(&ext).to_string());

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let sha256 = hex::encode(hasher.finalize());

    let media_dir = raven_dir.join("media");
    fs::create_dir_all(&media_dir).map_err(|source| MediaError::Io {
        path: media_dir.clone(),
        source,
    })?;

    let filename = format!("{sha256}.{ext}");
    let abs_path = media_dir.join(&filename);
    if !abs_path.exists() {
        let tmp_path = media_dir.join(format!(".{filename}.{}.tmp", std::process::id()));
        let mut file = fs::File::create(&tmp_path).map_err(|source| MediaError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.write_all(bytes).map_err(|source| MediaError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.sync_all().map_err(|source| MediaError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        fs::rename(&tmp_path, &abs_path).map_err(|source| MediaError::Io {
            path: abs_path.clone(),
            source,
        })?;
    }

    Ok(StoredMedia {
        attachment_id: format!("sha256:{sha256}"),
        sha256,
        extension: ext,
        mime_type: resolved_mime,
        size_bytes,
        rel_path: format!("media/{filename}"),
        abs_path,
    })
}

/// Resolve an existing attachment's relative path under `<raven_dir>`.
pub fn resolve_media_path(raven_dir: &Path, storage_rel_path: &str) -> PathBuf {
    raven_dir.join(storage_rel_path)
}

fn resolve_extension(original_filename: Option<&str>, mime_type: Option<&str>) -> String {
    if let Some(name) = original_filename
        && let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str())
    {
        let clean = ext.trim().to_ascii_lowercase();
        if !clean.is_empty() {
            return clean;
        }
    }

    match mime_type.map(|m| m.trim().to_ascii_lowercase()).as_deref() {
        Some("image/png") => "png",
        Some("image/jpeg") | Some("image/jpg") => "jpg",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/svg+xml") => "svg",
        Some("text/plain") => "txt",
        Some("application/json") => "json",
        _ => "bin",
    }
    .to_string()
}

fn mime_for_extension(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "txt" | "log" => "text/plain; charset=utf-8",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn stores_and_deduplicates_media_by_sha256() {
        let dir = tempdir().unwrap();
        let cfg = MediaConfig::default();
        let bytes = b"hello raven png";
        let first =
            store_media(dir.path(), &cfg, bytes, Some("shot.png"), Some("image/png")).unwrap();
        let second = store_media(
            dir.path(),
            &cfg,
            bytes,
            Some("other.png"),
            Some("image/png"),
        )
        .unwrap();
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.abs_path, second.abs_path);
        assert!(first.abs_path.is_file());
    }
}
