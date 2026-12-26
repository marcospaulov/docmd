//! SHA-256 conversion cache manifest (`.docmd/manifest.json`).
//!
//! Tracks source document hashes, `DocMD` and extraction engine versions, output profiles,
//! conversion options, and generated output hashes so batch runs can safely skip unchanged
//! documents without introducing a database dependency.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{OcrMode, OutputProfile};
use crate::document::DocumentClassification;
use crate::error::{DocMdError, RenderError};

/// Current schema version for `.docmd/manifest.json`.
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// Directory name created inside an output root to hold the cache manifest.
pub const MANIFEST_DIR_NAME: &str = ".docmd";

/// Legacy directory name used by `DocuMD` prior to the rename to `DocMD`.
pub const LEGACY_MANIFEST_DIR_NAME: &str = ".documd";

/// Manifest filename inside [`MANIFEST_DIR_NAME`].
pub const MANIFEST_FILE_NAME: &str = "manifest.json";

const HASH_BUFFER_SIZE: usize = 16 * 1024;
const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Conversion parameters that invalidate a cached entry whenever any field changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheFingerprint {
    /// Lowercase SHA-256 hex digest of the source PDF bytes.
    pub source_sha256: String,
    /// Version of `DocMD` that generated the cached output.
    #[serde(alias = "documd_version")]
    pub docmd_version: String,
    /// PDF extraction engine identifier (e.g. `"pdf-inspector"`).
    pub engine: String,
    /// PDF extraction engine version.
    pub engine_version: String,
    /// Markdown output profile.
    pub profile: OutputProfile,
    /// OCR policy used for conversion.
    pub ocr: OcrMode,
    /// OCR backend identifier when OCR is active or enabled for this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_backend: Option<String>,
    /// OCR language code when OCR is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_lang: Option<String>,
    /// Whether YAML frontmatter metadata was emitted.
    pub include_frontmatter: bool,
    /// Whether `<!-- Page: N -->` markers were emitted.
    pub include_page_markers: bool,
}

/// Metadata recorded for a single converted PDF inside `.docmd/manifest.json`.
///
/// Intentionally stores no document body text so manifests remain compact and privacy-safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Normalized relative source PDF path using forward slashes.
    pub source_path: String,
    /// Normalized relative output Markdown path using forward slashes.
    pub output_path: String,
    /// Invalidation fingerprint capturing input content and conversion settings.
    pub fingerprint: CacheFingerprint,
    /// Lowercase SHA-256 hex digest of the written Markdown output file.
    pub output_sha256: String,
    /// Byte length of the written Markdown output file.
    pub output_bytes: usize,
    /// Total pages in the converted PDF document.
    pub pages: usize,
    /// Number of pages processed through OCR.
    pub ocr_pages: usize,
    /// Classification of the source PDF document.
    pub classification: DocumentClassification,
}

/// Local JSON conversion cache manifest stored at `<output_dir>/.docmd/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheManifest {
    /// Schema version (must match [`MANIFEST_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Entries keyed by normalized relative source path (`BTreeMap` ensures deterministic JSON).
    pub entries: BTreeMap<String, ManifestEntry>,
}

impl Default for CacheManifest {
    fn default() -> Self {
        Self::new()
    }
}

impl CacheManifest {
    /// Creates an empty manifest with the current schema version.
    pub const fn new() -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }

    /// Returns the canonical manifest path (`<output_dir>/.docmd/manifest.json`).
    pub fn default_path(output_dir: &Path) -> PathBuf {
        output_dir.join(MANIFEST_DIR_NAME).join(MANIFEST_FILE_NAME)
    }

    /// Loads an existing manifest from `path`, or falls back to an empty manifest.
    ///
    /// Returns `(manifest, Some(warning))` when the manifest exists but cannot be read,
    /// parsed, or has an incompatible schema version so callers can warn and rebuild safely.
    pub fn load_or_empty(path: &Path) -> (Self, Option<String>) {
        if !path.exists() {
            return (Self::new(), None);
        }

        let contents = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) => {
                return (
                    Self::new(),
                    Some(format!(
                        "ignoring unreadable cache manifest '{}': {err}",
                        path.display()
                    )),
                );
            }
        };

        let parsed: Self = match serde_json::from_str(&contents) {
            Ok(manifest) => manifest,
            Err(err) => {
                return (
                    Self::new(),
                    Some(format!(
                        "ignoring corrupted cache manifest '{}': {err}",
                        path.display()
                    )),
                );
            }
        };

        if parsed.schema_version != MANIFEST_SCHEMA_VERSION {
            return (
                Self::new(),
                Some(format!(
                    "ignoring cache manifest '{}' with unsupported schema version {} (expected {})",
                    path.display(),
                    parsed.schema_version,
                    MANIFEST_SCHEMA_VERSION
                )),
            );
        }

        (parsed, None)
    }

    /// Serializes this manifest into deterministic pretty-printed JSON with a trailing newline.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError::FormattingFailed`] if JSON serialization fails.
    pub fn to_json_pretty(&self) -> Result<String, RenderError> {
        let mut json =
            serde_json::to_string_pretty(self).map_err(|err| RenderError::FormattingFailed {
                message: format!("failed to serialize cache manifest as JSON: {err}"),
            })?;
        json.push('\n');
        Ok(json)
    }

    /// Checks whether `source_key` has an intact, up-to-date cached output on disk.
    ///
    /// Returns `Ok(Some(entry))` only when the recorded fingerprint matches `expected`,
    /// the output file still exists, and its on-disk SHA-256 hash matches `entry.output_sha256`.
    ///
    /// # Errors
    ///
    /// Returns [`DocMdError::Io`] if hashing the existing output file fails unexpectedly.
    pub fn validate_hit(
        &self,
        source_key: &str,
        expected: &CacheFingerprint,
        output_path: &Path,
    ) -> Result<Option<&ManifestEntry>, DocMdError> {
        let Some(entry) = self.entries.get(source_key) else {
            return Ok(None);
        };

        if entry.fingerprint != *expected {
            return Ok(None);
        }

        if !output_path.is_file() {
            return Ok(None);
        }

        let actual_output_hash = sha256_file(output_path)?;
        if actual_output_hash != entry.output_sha256 {
            return Ok(None);
        }

        Ok(Some(entry))
    }

    /// Inserts or replaces the manifest entry keyed by its normalized `source_path`.
    pub fn upsert(&mut self, entry: ManifestEntry) {
        self.entries.insert(entry.source_path.clone(), entry);
    }
}

/// Computes the lowercase hexadecimal SHA-256 digest of an in-memory byte slice.
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    encode_hex_lower(&hasher.finalize())
}

/// Computes the lowercase hexadecimal SHA-256 digest of a file using streaming 16 KiB reads.
///
/// # Errors
///
/// Returns [`DocMdError::Io`] if opening or reading `path` fails.
pub fn sha256_file(path: &Path) -> Result<String, DocMdError> {
    let mut file = File::open(path).map_err(|source| DocMdError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; HASH_BUFFER_SIZE];

    loop {
        let read = file.read(&mut buffer).map_err(|source| DocMdError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(encode_hex_lower(&hasher.finalize()))
}

/// Normalizes a relative path to forward-slash separators for portable manifest keys.
pub fn normalize_relative_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::Normal(segment) => Some(segment.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX_LOWER[usize::from(byte >> 4)]));
        out.push(char::from(HEX_LOWER[usize::from(byte & 0x0F)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "docmd_core_cache_{label}_{}_{seq}",
            std::process::id()
        ))
    }

    fn sample_fingerprint() -> CacheFingerprint {
        CacheFingerprint {
            source_sha256: sha256_bytes(b"%PDF-1.4 sample"),
            docmd_version: "0.1.0".to_owned(),
            engine: "pdf-inspector".to_owned(),
            engine_version: "1.27".to_owned(),
            profile: OutputProfile::Standard,
            ocr: OcrMode::Off,
            ocr_backend: None,
            ocr_lang: None,
            include_frontmatter: true,
            include_page_markers: true,
        }
    }

    #[test]
    fn sha256_bytes_matches_standard_test_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn validate_hit_succeeds_when_fingerprint_and_output_match()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = temp_dir("hit");
        fs::create_dir_all(&dir)?;
        let out_file = dir.join("edital.md");
        let md_bytes = b"# Edital\n";
        fs::write(&out_file, md_bytes)?;

        let fingerprint = sample_fingerprint();
        let mut manifest = CacheManifest::new();
        manifest.upsert(ManifestEntry {
            source_path: "edital.pdf".to_owned(),
            output_path: "edital.md".to_owned(),
            fingerprint: fingerprint.clone(),
            output_sha256: sha256_bytes(md_bytes),
            output_bytes: md_bytes.len(),
            pages: 2,
            ocr_pages: 0,
            classification: DocumentClassification::TextBased,
        });

        let hit = manifest.validate_hit("edital.pdf", &fingerprint, &out_file)?;
        assert!(hit.is_some());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn validate_hit_invalidates_on_any_fingerprint_or_output_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = temp_dir("invalidation");
        fs::create_dir_all(&dir)?;
        let out_file = dir.join("edital.md");
        let md_bytes = b"# Edital\n";
        fs::write(&out_file, md_bytes)?;

        let base = sample_fingerprint();
        let mut manifest = CacheManifest::new();
        manifest.upsert(ManifestEntry {
            source_path: "edital.pdf".to_owned(),
            output_path: "edital.md".to_owned(),
            fingerprint: base.clone(),
            output_sha256: sha256_bytes(md_bytes),
            output_bytes: md_bytes.len(),
            pages: 2,
            ocr_pages: 0,
            classification: DocumentClassification::TextBased,
        });

        let mutations = [
            CacheFingerprint {
                source_sha256: sha256_bytes(b"%PDF-1.4 modified"),
                ..base.clone()
            },
            CacheFingerprint {
                docmd_version: "0.2.0".to_owned(),
                ..base.clone()
            },
            CacheFingerprint {
                engine: "pdfmd".to_owned(),
                ..base.clone()
            },
            CacheFingerprint {
                engine_version: "1.28".to_owned(),
                ..base.clone()
            },
            CacheFingerprint {
                profile: OutputProfile::AiReady,
                ..base.clone()
            },
            CacheFingerprint {
                ocr: OcrMode::Auto,
                ..base.clone()
            },
            CacheFingerprint {
                ocr_lang: Some("por".to_owned()),
                ..base.clone()
            },
            CacheFingerprint {
                include_frontmatter: false,
                ..base.clone()
            },
            CacheFingerprint {
                include_page_markers: false,
                ..base.clone()
            },
        ];

        for changed in &mutations {
            assert!(
                manifest
                    .validate_hit("edital.pdf", changed, &out_file)?
                    .is_none()
            );
        }

        // Modifying the output Markdown on disk must also invalidate the hit.
        fs::write(&out_file, b"# Manually Edited\n")?;
        assert!(
            manifest
                .validate_hit("edital.pdf", &base, &out_file)?
                .is_none()
        );

        // Removing the output Markdown on disk must invalidate the hit.
        fs::remove_file(&out_file)?;
        assert!(
            manifest
                .validate_hit("edital.pdf", &base, &out_file)?
                .is_none()
        );

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn load_or_empty_recovers_with_warning_on_corrupted_or_future_manifest()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = temp_dir("recover");
        fs::create_dir_all(&dir)?;

        let missing = dir.join("missing.json");
        let (empty, warning) = CacheManifest::load_or_empty(&missing);
        assert!(empty.entries.is_empty());
        assert!(warning.is_none());

        let corrupt = dir.join("corrupt.json");
        fs::write(&corrupt, "{ not valid json")?;
        let (empty, warning) = CacheManifest::load_or_empty(&corrupt);
        assert!(empty.entries.is_empty());
        assert!(warning.as_deref().is_some_and(|w| w.contains("corrupted")));

        let future = dir.join("future.json");
        fs::write(&future, r#"{"schema_version": 99, "entries": {}}"#)?;
        let (empty, warning) = CacheManifest::load_or_empty(&future);
        assert!(empty.entries.is_empty());
        assert!(
            warning
                .as_deref()
                .is_some_and(|w| w.contains("unsupported schema version"))
        );

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn normalize_relative_path_uses_forward_slashes() {
        let nested = Path::new("direito")
            .join("constitucional")
            .join("aula 01.pdf");
        assert_eq!(
            normalize_relative_path(&nested),
            "direito/constitucional/aula 01.pdf"
        );
    }

    #[test]
    fn cache_fingerprint_deserializes_legacy_documd_version_alias()
    -> Result<(), Box<dyn std::error::Error>> {
        let legacy_json = r#"{
            "source_sha256": "abc123",
            "documd_version": "0.1.0",
            "engine": "pdf-inspector",
            "engine_version": "1.27",
            "profile": "standard",
            "ocr": "off",
            "include_frontmatter": true,
            "include_page_markers": true
        }"#;

        let parsed: CacheFingerprint = serde_json::from_str(legacy_json)?;
        assert_eq!(parsed.docmd_version, "0.1.0");

        let serialized = serde_json::to_string(&parsed)?;
        assert!(serialized.contains("\"docmd_version\":\"0.1.0\""));
        assert!(!serialized.contains("documd_version"));
        Ok(())
    }
}
