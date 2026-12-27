//! L'archive à lire : un fichier désigné par son chemin, ou un fichier déjà ouvert par
//! l'hôte (document du stockage de l'appareil sous Android, SPEC §7.28, lot 5).
//!
//! Chaque accès ([`Input::open`]) a sa propre position, lue par des lectures positionnées :
//! un 7z lit plusieurs flux du même fichier à la fois (BCJ2), et un descripteur partagé
//! n'a qu'une position.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// L'archive d'une extraction.
#[derive(Debug, Clone)]
pub enum Input {
    /// Un fichier ordinaire, rouvert à chaque accès.
    Path(PathBuf),
    /// Un fichier ouvert par l'hôte (document), lu par position ; `name` : son nom affiché.
    Shared { file: Arc<File>, name: String },
}

impl Input {
    /// Un fichier ouvert par l'hôte.
    pub fn shared(file: File, name: impl Into<String>) -> Self {
        Input::Shared {
            file: Arc::new(file),
            name: name.into(),
        }
    }

    /// Nom de l'archive (format reconnu aussi à son extension).
    pub fn name(&self) -> String {
        match self {
            Input::Path(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Input::Shared { name, .. } => name.clone(),
        }
    }

    /// Chemin du fichier ordinaire, s'il en est un.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Input::Path(path) => Some(path),
            Input::Shared { .. } => None,
        }
    }

    /// Taille et date de l'archive, pour savoir ensuite si elle a changé.
    pub fn stamp(&self) -> Option<super::keep::Stamp> {
        match self {
            Input::Path(path) => super::keep::Stamp::of_path(path),
            Input::Shared { file, .. } => file.metadata().ok().map(|m| super::keep::Stamp::of(&m)),
        }
    }

    /// Un accès neuf, au début du fichier.
    pub fn open(&self) -> io::Result<At> {
        let file = match self {
            Input::Path(path) => Arc::new(File::open(path)?),
            Input::Shared { file, .. } => Arc::clone(file),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ce n'est pas un fichier",
            ));
        }
        Ok(At {
            file,
            pos: 0,
            len: meta.len(),
        })
    }
}

/// Un accès à l'archive, avec sa propre position.
#[derive(Debug)]
pub struct At {
    file: Arc<File>,
    pos: u64,
    len: u64,
}

impl At {
    /// Taille du fichier à l'ouverture de l'accès.
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Fichier vide.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Read for At {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = read_at(&self.file, buf, self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for At {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "position négative"))?;
        self.pos = pos;
        Ok(pos)
    }
}

#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.read_at(buf, at)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    // `seek_read` déplace aussi la position du descripteur : sans importance, chaque accès
    // lit par position.
    match file.seek_read(buf, at) {
        // Lecture au-delà de la fin : Windows rend « fin de fichier » en erreur.
        Err(e) if e.raw_os_error() == Some(38) => Ok(0),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux accès au même fichier partagé gardent chacun leur position.
    #[test]
    fn two_accesses_keep_their_own_position() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"0123456789").unwrap();
        let input = Input::shared(File::open(&path).unwrap(), "a.bin");
        let mut a = input.open().unwrap();
        let mut b = input.open().unwrap();
        let mut two = [0u8; 2];
        a.read_exact(&mut two).unwrap();
        assert_eq!(&two, b"01");
        b.seek(SeekFrom::Start(5)).unwrap();
        b.read_exact(&mut two).unwrap();
        assert_eq!(&two, b"56");
        a.read_exact(&mut two).unwrap();
        assert_eq!(&two, b"23");
        b.seek(SeekFrom::End(-1)).unwrap();
        let mut rest = Vec::new();
        b.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"9");
        assert_eq!(a.len(), 10);
        assert_eq!(input.name(), "a.bin");
        assert!(Input::Path(path).path().is_some());
    }
}
