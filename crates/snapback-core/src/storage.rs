//! Content-addressable blob storage (blake3 + zstd + atomic writes).
//!
//! Layout: `<project_dir>/blobs/<hash[0..2]>/<hash>`.

use crate::CoreError;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct BlobStore {
    root: PathBuf,
    level: i32,
}

impl BlobStore {
    /// Create a blob store rooted at `root` (the project's `blobs` directory).
    pub fn new(root: PathBuf, level: i32) -> Result<Self, CoreError> {
        fs::create_dir_all(&root)?;
        Ok(Self { root, level })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns true when `hash` is a well-formed blake3 hex digest.
    pub fn is_valid_hash(hash: &str) -> bool {
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
    }

    pub fn blob_path(&self, hash: &str) -> Result<PathBuf, CoreError> {
        if !Self::is_valid_hash(hash) {
            return Err(CoreError::Storage(format!("hash blob tidak valid: {hash}")));
        }
        Ok(self.root.join(&hash[..2]).join(hash))
    }

    pub fn has(&self, hash: &str) -> bool {
        self.blob_path(hash).map(|p| p.is_file()).unwrap_or(false)
    }

    /// Store `data`, returning its blake3 hex hash. Deduplicates existing blobs.
    pub fn put(&self, data: &[u8]) -> Result<String, CoreError> {
        let hash = blake3::hash(data).to_hex().to_string();
        let dest = self.blob_path(&hash)?;
        if dest.is_file() {
            return Ok(hash);
        }
        let parent = dest
            .parent()
            .ok_or_else(|| CoreError::Storage("path blob tanpa parent".into()))?;
        fs::create_dir_all(parent)?;

        let compressed = zstd::stream::encode_all(data, self.level)?;
        let tmp = parent.join(format!(".{hash}.{}.tmp", Uuid::new_v4()));

        let write_result = (|| -> io::Result<()> {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            file.write_all(&compressed)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }

        // Content-addressed: if another writer won the race, the destination
        // already holds identical content and we can safely discard our temp.
        match fs::rename(&tmp, &dest) {
            Ok(()) => {
                sync_dir_best_effort(parent);
                Ok(hash)
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                if dest.is_file() {
                    Ok(hash)
                } else {
                    Err(err.into())
                }
            }
        }
    }

    pub fn put_file(&self, path: &Path) -> Result<(String, u64), CoreError> {
        let data = fs::read(path)?;
        let len = data.len() as u64;
        let hash = self.put(&data)?;
        Ok((hash, len))
    }

    /// Read and decompress the blob for `hash`.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>, CoreError> {
        let path = self.blob_path(hash)?;
        let file = File::open(&path).map_err(|err| {
            CoreError::Storage(format!("blob {hash} tidak dapat dibuka: {err}"))
        })?;
        let mut decoder = zstd::stream::read::Decoder::new(file)?;
        let mut out = Vec::new();
        decoder.read_to_end(&mut out)?;
        Ok(out)
    }

    /// Remove a blob, returning the number of bytes reclaimed (file size on disk).
    pub fn remove(&self, hash: &str) -> Result<u64, CoreError> {
        let path = self.blob_path(hash)?;
        let size = match fs::metadata(&path) {
            Ok(meta) => meta.len(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        match fs::remove_file(&path) {
            Ok(()) => {
                if let Some(parent) = path.parent() {
                    let _ = fs::remove_dir(parent); // only succeeds when empty
                }
                Ok(size)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(err) => Err(err.into()),
        }
    }

    /// Iterate every blob file currently on disk, yielding (hash, path, size).
    pub fn list_blobs(&self) -> Result<Vec<(String, PathBuf, u64)>, CoreError> {
        let mut out = Vec::new();
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(err) => return Err(err.into()),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Ok(inner) = fs::read_dir(&path) else {
                continue;
            };
            for blob in inner.flatten() {
                let blob_path = blob.path();
                if !blob_path.is_file() {
                    continue;
                }
                let Some(name) = blob_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !Self::is_valid_hash(name) {
                    // Leftover temp file from a crash; clean it if it is a temp file.
                    if name.starts_with('.') && name.ends_with(".tmp") {
                        let _ = fs::remove_file(&blob_path);
                    }
                    continue;
                }
                let size = blob.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((name.to_string(), blob_path, size));
            }
        }
        Ok(out)
    }
}

fn sync_dir_best_effort(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(handle) = File::open(dir) {
            let _ = handle.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

/// Atomic write used for blob files (no rename-over-existing retry needed).
pub fn write_temp_and_rename(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "dest without parent"))?;
    fs::create_dir_all(parent)?;
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp = parent.join(format!(".{name}.{}.tmp", Uuid::new_v4()));
    let result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    match fs::rename(&tmp, dest) {
        Ok(()) => {
            sync_dir_best_effort(parent);
            Ok(())
        }
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(err)
        }
    }
}
