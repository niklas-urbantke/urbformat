// SPDX-License-Identifier: GPL-3.0-or-later
//! Checksums of images. All selected algorithms run in a single pass over the
//! data, so a large ISO only has to be read once.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use digest::DynDigest;
use serde::Serialize;

use crate::progress::{CancelToken, Progress};
use crate::{Error, Result};

const CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum HashAlgorithm {
    #[serde(rename = "MD5")]
    Md5,
    #[serde(rename = "SHA-1")]
    Sha1,
    #[serde(rename = "SHA-256")]
    Sha256,
    #[serde(rename = "SHA-512")]
    Sha512,
}

impl HashAlgorithm {
    pub const ALL: [HashAlgorithm; 4] = [Self::Md5, Self::Sha1, Self::Sha256, Self::Sha512];

    pub fn name(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    fn hasher(self) -> Box<dyn DynDigest> {
        match self {
            Self::Md5 => Box::new(md5::Md5::default()),
            Self::Sha1 => Box::new(sha1::Sha1::default()),
            Self::Sha256 => Box::new(sha2::Sha256::default()),
            Self::Sha512 => Box::new(sha2::Sha512::default()),
        }
    }
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for HashAlgorithm {
    type Err = Error;

    /// Accepts the usual spellings, e.g. "sha256", "SHA-256" or "sha_256".
    fn from_str(value: &str) -> Result<Self> {
        let normalized: String = value
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        match normalized.as_str() {
            "md5" => Ok(Self::Md5),
            "sha1" => Ok(Self::Sha1),
            "sha256" => Ok(Self::Sha256),
            "sha512" => Ok(Self::Sha512),
            _ => Err(Error::UnknownHashAlgorithm(value.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HashResult {
    pub algorithm: HashAlgorithm,
    pub hex: String,
}

/// Hashes everything `reader` delivers with all given algorithms at once.
pub fn hash_reader(
    reader: &mut dyn Read,
    algorithms: &[HashAlgorithm],
    total: Option<u64>,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Vec<HashResult>> {
    let mut hashers: Vec<_> = algorithms.iter().map(|a| (*a, a.hasher())).collect();
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut done = 0u64;

    loop {
        cancel.check()?;
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        for (_, hasher) in hashers.iter_mut() {
            hasher.update(&buffer[..read]);
        }
        done += read as u64;
        on_progress(Progress { done, total });
    }

    Ok(hashers
        .into_iter()
        .map(|(algorithm, hasher)| HashResult { algorithm, hex: hex::encode(hasher.finalize()) })
        .collect())
}

/// Hashes a file with all given algorithms.
pub fn hash_file(
    path: &Path,
    algorithms: &[HashAlgorithm],
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Vec<HashResult>> {
    let mut file = File::open(path)?;
    let total = file.metadata()?.len();
    hash_reader(&mut file, algorithms, Some(total), cancel, on_progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_bytes(data: &[u8]) -> Vec<HashResult> {
        let mut reader = data;
        hash_reader(&mut reader, &HashAlgorithm::ALL, None, &CancelToken::new(), &mut |_| {}).unwrap()
    }

    #[test]
    fn known_test_vectors_for_abc() {
        let results = hash_bytes(b"abc");
        let hex: Vec<&str> = results.iter().map(|r| r.hex.as_str()).collect();
        assert_eq!(hex[0], "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex[1], "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex[2], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(hex[3].starts_with("ddaf35a193617aba"));
    }

    #[test]
    fn parses_common_spellings() {
        assert_eq!("sha256".parse::<HashAlgorithm>().unwrap(), HashAlgorithm::Sha256);
        assert_eq!("SHA-512".parse::<HashAlgorithm>().unwrap(), HashAlgorithm::Sha512);
        assert_eq!("Md5".parse::<HashAlgorithm>().unwrap(), HashAlgorithm::Md5);
        assert!("crc32".parse::<HashAlgorithm>().is_err());
    }

    #[test]
    fn reports_progress_and_stops_when_cancelled() {
        let data = vec![7u8; CHUNK_SIZE * 3];
        let cancel = CancelToken::new();
        let mut reports = 0;
        let mut reader = data.as_slice();
        let result = hash_reader(&mut reader, &[HashAlgorithm::Sha1], None, &cancel, &mut |_| {
            reports += 1;
            cancel.cancel();
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        assert_eq!(reports, 1);
    }
}
