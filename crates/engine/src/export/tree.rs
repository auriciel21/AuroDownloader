//! Copie du résultat d'une extraction dans une arborescence de documents (SPEC §7.28,
//! lot 5) : l'archive enregistrée dans un document s'extrait dans le dossier d'attente de
//! l'application, puis son résultat se copie ici, à côté d'elle.
//!
//! Tout ou rien, comme l'extraction sur disque : la copie se fait dans un dossier caché de
//! l'arborescence (ou un document caché, pour un fichier compressé seul) au nom du dossier
//! temporaire de l'extraction, chaque fichier relu par SHA-256 sur le stockage de
//! l'appareil ; puis il prend son nom final, numéroté s'il est pris, noté avant le
//! renommage ([`Copy::note`]) : après un arrêt, nom final présent et dossier caché absent,
//! le renommage était fait. Une erreur ou une annulation efface le dossier caché ; celui
//! qu'un arrêt a laissé se retrouve par son nom ([`forget`]). Bloquant : hors de la boucle.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use super::{Created, DocumentHost, Named, copy, hash};

/// Noms essayés au plus pour le nom final.
const MAX_CANDIDATES: usize = 10_000;

/// Une copie à faire.
pub struct Copy<'a> {
    pub host: &'a dyn DocumentHost,
    /// L'arborescence (ou le dossier) où va le résultat.
    pub tree: &'a str,
    /// Nom du dossier caché, celui du dossier temporaire de l'extraction.
    pub hidden: &'a str,
    /// Le résultat extrait : un dossier, ou un fichier (`is_file`).
    pub source: &'a Path,
    pub is_file: bool,
    /// Nom final voulu, avant numérotation.
    pub wanted: &'a str,
    pub cancel: &'a AtomicBool,
    /// Octets copiés depuis le début.
    pub copied: &'a AtomicU64,
    /// Essais : pause après chaque morceau.
    pub pace: Option<Duration>,
    /// Note le nom final avant chaque essai de renommage (journal des extractions).
    pub note: &'a (dyn Fn(&str) -> io::Result<()> + Sync),
}

/// Copie le résultat dans le dossier caché, puis lui donne son nom final. Annulée : erreur
/// `Interrupted`, rien ne reste.
pub fn copy_into(c: &Copy<'_>) -> io::Result<Named> {
    let top = if c.is_file {
        let created = c.host.create(c.tree, c.hidden)?;
        let uri = created.uri.clone();
        let copied = check_hidden(c, &created.name, &uri)
            .and_then(|()| copy_one(c, c.source, created, 0).map(|_| ()));
        if let Err(e) = copied {
            drop_quietly(c.host, &uri);
            return Err(e);
        }
        uri
    } else {
        let dir = c.host.create_dir(c.tree, c.hidden)?;
        let copied = check_hidden(c, &dir.name, &dir.uri)
            .and_then(|()| copy_dir(c, c.source, &dir.uri, &mut 0));
        if let Err(e) = copied {
            drop_quietly(c.host, &dir.uri);
            return Err(e);
        }
        dir.uri
    };
    let named = match stopped(c).and_then(|()| name(c, &top)) {
        Ok(named) => named,
        Err(e) => {
            drop_quietly(c.host, &top);
            return Err(e);
        }
    };
    // Annulée pendant le renommage : rien n'est gardé, comme pendant la copie.
    if let Err(e) = stopped(c) {
        drop_quietly(c.host, &named.uri);
        return Err(e);
    }
    Ok(named)
}

/// Efface le dossier caché `hidden` de `tree` qu'un arrêt a laissé, s'il existe.
pub fn forget(host: &dyn DocumentHost, tree: &str, hidden: &str) -> io::Result<()> {
    match host.find(tree, hidden)? {
        Some(uri) => host.delete(&uri),
        None => Ok(()),
    }
}

/// Le fournisseur a gardé le nom caché : sinon, le dossier ne se retrouverait pas après
/// un arrêt.
fn check_hidden(c: &Copy<'_>, name: &str, uri: &str) -> io::Result<()> {
    if name == c.hidden {
        return Ok(());
    }
    drop_quietly(c.host, uri);
    Err(io::Error::other(
        "nom du dossier caché changé par le fournisseur",
    ))
}

/// Donne au dossier caché `top` le premier nom libre de l'arborescence.
fn name(c: &Copy<'_>, top: &str) -> io::Result<Named> {
    for candidate in crate::io::name_candidates(c.wanted, c.is_file).take(MAX_CANDIDATES) {
        if c.host.find(c.tree, &candidate)?.is_some() {
            continue;
        }
        (c.note)(&candidate)?;
        match c.host.rename(top, &candidate) {
            Ok(named) => return Ok(named),
            // Pris entre-temps par une autre application : le suivant.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "aucun nom libre dans le dossier",
    ))
}

/// Copie le contenu du dossier `dir` dans le dossier `parent` de l'arborescence, dans
/// l'ordre des noms ; `base` : octets déjà copiés.
fn copy_dir(c: &Copy<'_>, dir: &Path, parent: &str, base: &mut u64) -> io::Result<()> {
    let mut entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        stopped(c)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let sub = c.host.create_dir(parent, &name)?;
            copy_dir(c, &entry.path(), &sub.uri, base)?;
        } else if kind.is_file() {
            let created = c.host.create(parent, &name)?;
            *base += copy_one(c, &entry.path(), created, *base)?;
        }
        // L'extraction n'écrit ni lien ni fichier spécial.
    }
    Ok(())
}

/// Copie le fichier `path` dans le document créé, puis le relit (stockage de l'appareil) :
/// rend ses octets.
fn copy_one(c: &Copy<'_>, path: &Path, created: Created, base: u64) -> io::Result<u64> {
    let Created { uri, file, .. } = created;
    let (len, digest) = copy(path, file, base, c.copied, c.cancel, c.pace)?;
    if let Some(document) = c.host.open_read(&uri)? {
        let (read, again) = hash(document, c.cancel)?;
        if read != len || again != digest {
            return Err(io::Error::other(
                "copie relue différente du fichier extrait",
            ));
        }
    }
    Ok(len)
}

fn stopped(c: &Copy<'_>) -> io::Result<()> {
    if c.cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "copie arrêtée"));
    }
    Ok(())
}

/// Efface un document ou un dossier caché ; un échec est seulement noté (il sera retrouvé
/// au prochain démarrage par son nom).
fn drop_quietly(host: &dyn DocumentHost, uri: &str) {
    if let Err(e) = host.delete(uri) {
        tracing::warn!(erreur = %e.kind(), "dossier caché de l'extraction laissé");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Faults, FolderHost};

    struct Fixture {
        _dir: tempfile::TempDir,
        root: std::path::PathBuf,
        source: std::path::PathBuf,
        host: FolderHost,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("racine");
        std::fs::create_dir_all(root.join("arbre")).unwrap();
        let source = dir.path().join("extrait");
        std::fs::create_dir_all(source.join("sous/vide")).unwrap();
        std::fs::write(source.join("a.txt"), b"alpha").unwrap();
        std::fs::write(source.join("sous/b.txt"), b"beta").unwrap();
        Fixture {
            host: FolderHost::new(&root),
            root,
            source,
            _dir: dir,
        }
    }

    fn run(f: &Fixture, wanted: &str, cancel: &AtomicBool) -> io::Result<Named> {
        let copied = AtomicU64::new(0);
        let tree = FolderHost::tree("arbre");
        let result = copy_into(&Copy {
            host: &f.host,
            tree: &tree,
            hidden: ".auro-extract-x",
            source: &f.source,
            is_file: false,
            wanted,
            cancel,
            copied: &copied,
            pace: None,
            note: &|_| Ok(()),
        });
        if result.is_ok() {
            assert_eq!(copied.load(Ordering::Relaxed), 9);
        }
        result
    }

    /// Le dossier copié prend son nom, numéroté s'il est pris ; contenu identique, dossiers
    /// vides compris ; aucun dossier caché ne reste.
    #[test]
    fn a_folder_is_copied_then_named() {
        let f = fixture();
        let never = AtomicBool::new(false);
        let first = run(&f, "photos", &never).unwrap();
        assert_eq!(first.name, "photos");
        assert_eq!(first.uri, format!("{}/photos", FolderHost::tree("arbre")));
        let second = run(&f, "photos", &never).unwrap();
        assert_eq!(second.name, "photos (1)");
        let out = f.root.join("arbre/photos");
        assert_eq!(std::fs::read(out.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(out.join("sous/b.txt")).unwrap(), b"beta");
        assert!(out.join("sous/vide").is_dir());
        assert!(!f.root.join("arbre/.auro-extract-x").exists());
    }

    /// Un fichier compressé seul : un document caché, renommé ; numéroté avant
    /// l'extension.
    #[test]
    fn a_single_file_is_copied_then_named() {
        let f = fixture();
        std::fs::write(f.root.join("arbre/image.iso"), b"ancienne").unwrap();
        let copied = AtomicU64::new(0);
        let tree = FolderHost::tree("arbre");
        let named = copy_into(&Copy {
            host: &f.host,
            tree: &tree,
            hidden: ".auro-extract-y",
            source: &f.source.join("a.txt"),
            is_file: true,
            wanted: "image.iso",
            cancel: &AtomicBool::new(false),
            copied: &copied,
            pace: None,
            note: &|name| {
                assert_eq!(name, "image (1).iso");
                Ok(())
            },
        })
        .unwrap();
        assert_eq!(named.name, "image (1).iso");
        assert_eq!(
            std::fs::read(f.root.join("arbre/image (1).iso")).unwrap(),
            b"alpha"
        );
        assert_eq!(
            std::fs::read(f.root.join("arbre/image.iso")).unwrap(),
            b"ancienne"
        );
    }

    /// Annulée, refusée au renommage, ou relue différente : rien ne reste, ni dossier caché
    /// ni nom final.
    #[test]
    fn a_failed_copy_leaves_nothing() {
        let f = fixture();
        let arbre = f.root.join("arbre");
        let empty = || std::fs::read_dir(&arbre).unwrap().next().is_none();

        let canceled = AtomicBool::new(true);
        assert_eq!(
            run(&f, "photos", &canceled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert!(empty());

        *f.host.faults.lock().unwrap() = Faults {
            rename: true,
            ..Faults::default()
        };
        assert!(run(&f, "photos", &AtomicBool::new(false)).is_err());
        assert!(empty());

        *f.host.faults.lock().unwrap() = Faults {
            damage: true,
            ..Faults::default()
        };
        let error = run(&f, "photos", &AtomicBool::new(false)).unwrap_err();
        assert!(error.to_string().contains("relue"), "{error}");
        assert!(empty());
    }

    /// Le dossier caché qu'un arrêt a laissé se retrouve par son nom et s'efface.
    #[test]
    fn a_hidden_folder_left_by_a_stop_is_forgotten() {
        let f = fixture();
        let tree = FolderHost::tree("arbre");
        std::fs::create_dir_all(f.root.join("arbre/.auro-extract-z/sous")).unwrap();
        forget(&f.host, &tree, ".auro-extract-z").unwrap();
        assert!(!f.root.join("arbre/.auro-extract-z").exists());
        forget(&f.host, &tree, ".auro-extract-z").unwrap();
    }
}
