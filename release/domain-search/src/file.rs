//! Validated snapshots and atomic installation of freshly built indexes.
use crate::{compact::encode_index, input::read_source, invalid, Checksum, Packed, Result};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub struct Snapshot {
    data: Vec<u8>,
}
impl Snapshot {
    pub fn bytes(&self) -> usize {
        self.data.len()
    }
    pub fn compact(&self) -> Result<Packed<'_>> {
        Packed::open(&self.data[..self.bytes() - 4])
    }
    pub fn verify(&self, source: &Path) -> Result<usize> {
        let index = self.compact()?;
        let count = read_source(source, |name, rank| {
            if index.exact(name) != Some(rank) {
                return Err(invalid(format!("Domain mismatch at rank {rank}")));
            }
            Ok(())
        })?;
        if index.len() != count {
            return Err(invalid("Domain count mismatch"));
        }
        Ok(count)
    }
}

pub fn load(path: &Path) -> Result<Snapshot> {
    let mut data = Vec::new();
    read_index(path, &mut data)?;
    Ok(Snapshot { data })
}

fn read_index(path: &Path, data: &mut Vec<u8>) -> Result<()> {
    let mut f = File::open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || !(24..=7_740_000).contains(&meta.len()) {
        return Err(invalid("Invalid index size or file type"));
    }
    let size = meta.len() as usize;
    data.clear();
    data.reserve_exact(size);
    data.resize(size, 0);
    f.read_exact(data)?;
    if f.read(&mut [0; 1])? != 0 {
        return Err(invalid("The index changed while it was being read"));
    }
    verify_bytes(data)
}

impl<'a> Packed<'a> {
    /// Open a complete index already in memory, including the checksum.
    /// Browsers can use this path without a filesystem or a second copy.
    pub fn from_bytes(data: &'a [u8]) -> Result<Self> {
        verify_bytes(data)?;
        Self::open(&data[..data.len() - 4])
    }
}

fn verify_bytes(data: &[u8]) -> Result<()> {
    if !(24..=7_740_000).contains(&data.len()) {
        return Err(invalid("Invalid index size"));
    }
    let end = data.len() - 4;
    let mut crc = Checksum::new();
    crc.update(&data[..end]);
    if crc.finish() != data[end..] {
        return Err(invalid(
            "Index checksum mismatch. Rebuild from the original list.",
        ));
    }
    Ok(())
}

struct Workspace(PathBuf);
impl Workspace {
    fn create(parent: &Path) -> Result<Self> {
        let dir = DirBuilder::new();
        #[cfg(unix)]
        let dir = {
            use std::os::unix::fs::DirBuilderExt;
            let mut dir = dir;
            dir.mode(0o700);
            dir
        };
        for i in 0..100 {
            let path = parent.join(format!(".domains-build-{}-{i}", std::process::id()));
            match dir.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other(
            "Could not allocate a temporary build directory",
        ))
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Publish only after every domain and its rank pass an independent lookup.
pub fn build(source: &Path, dest: &Path, replace: bool) -> Result<(usize, usize)> {
    let parent = dest
        .parent()
        .ok_or_else(|| invalid("Expected a file path"))?;
    let replacing = match dest.symlink_metadata() {
        Ok(meta) => {
            if !replace {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Index exists. Choose a new --index path or use --replace.",
                ));
            }
            if !meta.is_file() {
                return Err(invalid("Refusing to replace a symlink or non-file"));
            }
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    let dir = Workspace::create(parent)?;
    let path = dir.0.join("new.idx");
    let count = encode_index(source, &dir.0, &path)?;
    let mut result = load(&path)?;
    let bytes = result.bytes();
    if result.verify(source)? != count {
        return Err(invalid("Verification failed"));
    }
    if replacing {
        // Check the previous file immediately before publication. Reuse the
        // output allocation so both snapshots never need to be resident.
        if !dest.symlink_metadata()?.is_file() {
            return Err(invalid("Refusing to replace a symlink or non-file"));
        }
        read_index(dest, &mut result.data)?;
        result
            .compact()
            .map_err(|_| invalid("Refusing to replace an invalid index"))?;
        fs::rename(&path, dest)?;
    } else {
        fs::hard_link(&path, dest)?;
    }
    Ok((count, bytes))
}
