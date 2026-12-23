//! Extraction des archives (SPEC §7.28) : archives fabriquées ici (ZIP écrits à la main pour
//! chaque méthode, TAR octet par octet, compressés par les crates du moteur), extraites
//! de bout en bout (jugement, dossier temporaire, nom final), et passées au fuzzing.

use std::fs;
use std::io::Write;
use std::sync::atomic::AtomicBool;

use proptest::prelude::*;

use super::*;

mod password;
mod sevenz;

// --- Fabrication ------------------------------------------------------------------------

/// Une entrée d'un ZIP écrit à la main : données déjà compressées par `method`.
pub(crate) struct ZipFile {
    name: String,
    method: u16,
    data: Vec<u8>,
    pub(crate) size: u64,
    pub(crate) crc: u32,
    pub(crate) flags: u16,
    made_by: u16,
    external: u32,
    /// Champs d'extension (AES de WinZip).
    extra: Vec<u8>,
}

impl ZipFile {
    pub(crate) fn stored(name: &str, content: &[u8]) -> Self {
        ZipFile::packed(name, 0, content.to_vec(), content)
    }

    fn packed(name: &str, method: u16, data: Vec<u8>, content: &[u8]) -> Self {
        ZipFile {
            name: name.into(),
            method,
            data,
            size: content.len() as u64,
            crc: {
                let mut c = flate2::Crc::new();
                c.update(content);
                c.sum()
            },
            flags: 0x0800,
            made_by: 20,
            external: 0,
            extra: Vec::new(),
        }
    }

    fn dir(name: &str) -> Self {
        ZipFile::stored(name, b"")
    }
}

/// ZIP complet : en-têtes locaux, données, répertoire central, fin ; `prefix` devant (un
/// programme d'auto-extractible), les positions comptées depuis la fin du préfixe.
pub(crate) fn zip_raw(prefix: &[u8], files: &[ZipFile]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    for f in files {
        offsets.push(body.len() as u32);
        body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&f.flags.to_le_bytes());
        body.extend_from_slice(&f.method.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0x5b8fu16.to_le_bytes());
        body.extend_from_slice(&f.crc.to_le_bytes());
        body.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
        body.extend_from_slice(&(f.size as u32).to_le_bytes());
        body.extend_from_slice(&(f.name.len() as u16).to_le_bytes());
        body.extend_from_slice(&(f.extra.len() as u16).to_le_bytes());
        body.extend_from_slice(f.name.as_bytes());
        body.extend_from_slice(&f.extra);
        body.extend_from_slice(&f.data);
    }
    let cd_at = body.len() as u32;
    for (f, at) in files.iter().zip(&offsets) {
        body.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        body.extend_from_slice(&f.made_by.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&f.flags.to_le_bytes());
        body.extend_from_slice(&f.method.to_le_bytes());
        // 2026-12-15 12:30:00, heure locale
        body.extend_from_slice(&((12u16 << 11) | (30 << 5)).to_le_bytes());
        body.extend_from_slice(&(((2026u16 - 1980) << 9) | (12 << 5) | 15).to_le_bytes());
        body.extend_from_slice(&f.crc.to_le_bytes());
        body.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
        body.extend_from_slice(&(f.size as u32).to_le_bytes());
        body.extend_from_slice(&(f.name.len() as u16).to_le_bytes());
        body.extend_from_slice(&(f.extra.len() as u16).to_le_bytes());
        body.extend_from_slice(&[0; 6]);
        body.extend_from_slice(&f.external.to_le_bytes());
        body.extend_from_slice(&at.to_le_bytes());
        body.extend_from_slice(f.name.as_bytes());
        body.extend_from_slice(&f.extra);
    }
    let cd_len = body.len() as u32 - cd_at;
    body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    body.extend_from_slice(&[0; 4]);
    body.extend_from_slice(&(files.len() as u16).to_le_bytes());
    body.extend_from_slice(&(files.len() as u16).to_le_bytes());
    body.extend_from_slice(&cd_len.to_le_bytes());
    body.extend_from_slice(&cd_at.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    let mut out = prefix.to_vec();
    out.extend(body);
    out
}

fn deflate(content: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(content).unwrap();
    e.finish().unwrap()
}

fn bzip(content: &[u8]) -> Vec<u8> {
    let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    e.write_all(content).unwrap();
    e.finish().unwrap()
}

fn xz(content: &[u8]) -> Vec<u8> {
    let mut w = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::default()).unwrap();
    w.write_all(content).unwrap();
    w.finish().unwrap()
}

fn zstd(content: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(content, ruzstd::encoding::CompressionLevel::Fastest)
}

/// Données LZMA d'un ZIP : version, taille des propriétés, propriétés, flux brut.
fn zip_lzma(content: &[u8]) -> Vec<u8> {
    let options = lzma_rust2::LzmaOptions::with_preset(6);
    let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, true).unwrap();
    let props = w.props();
    w.write_all(content).unwrap();
    let stream = w.finish().unwrap();
    let mut out = vec![9, 20, 5, 0, props];
    out.extend_from_slice(&options.dict_size.to_le_bytes());
    out.extend(stream);
    out
}

/// En-tête TAR ustar.
fn tar_header(name: &str, kind: u8, size: u64, link: &str) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..107].copy_from_slice(b"0000755");
    h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    h[136..147].copy_from_slice(format!("{:011o}", 1_765_800_000u64).as_bytes());
    h[156] = kind;
    h[157..157 + link.len()].copy_from_slice(link.as_bytes());
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    h
}

fn tar_entry(out: &mut Vec<u8>, name: &str, kind: u8, data: &[u8], link: &str) {
    out.extend(tar_header(name, kind, data.len() as u64, link));
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

/// TAR d'un projet : un seul dossier de tête, nom long GNU, pax, lien, tube, fichier caché.
fn make_tar() -> Vec<u8> {
    let mut t = Vec::new();
    tar_entry(&mut t, "projet/", b'5', b"", "");
    tar_entry(&mut t, "projet/lisez-moi.txt", b'0', b"bonjour\n", "");
    tar_entry(&mut t, "projet/.gitignore", b'0', b"target\n", "");
    let long = format!("projet/{}/fin.txt", "d".repeat(120));
    tar_entry(
        &mut t,
        "././@LongLink",
        b'L',
        format!("{long}\0").as_bytes(),
        "",
    );
    tar_entry(&mut t, "court", b'0', b"long", "");
    let record = "path=projet/pax/é.txt\n";
    let pax = format!("{} {record}", record.len() + 3);
    tar_entry(&mut t, "PaxHeaders/x", b'x', pax.as_bytes(), "");
    tar_entry(&mut t, "ignoré", b'0', b"pax", "");
    tar_entry(&mut t, "projet/lien", b'2', b"", "../../etc/passwd");
    tar_entry(&mut t, "projet/tube", b'6', b"", "");
    tar_entry(&mut t, "projet/outil.sh", b'0', b"#!/bin/sh\n", "");
    t.extend(vec![0u8; 1024]);
    t
}

// --- Exécution --------------------------------------------------------------------------

/// Dossier des téléchargements d'essai, l'archive dedans.
struct Case {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    archive: PathBuf,
}

impl Case {
    fn new(bytes: &[u8], name: &str) -> Case {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("dl");
        fs::create_dir(&dir).unwrap();
        let archive = dir.join(name);
        fs::write(&archive, bytes).unwrap();
        Case {
            _tmp: tmp,
            dir,
            archive,
        }
    }

    fn extract(&self) -> Result<(PathBuf, Report), ExtractError> {
        self.extract_with(&Options::default(), &AtomicBool::new(false))
    }

    fn extract_with(
        &self,
        opts: &Options,
        cancel: &AtomicBool,
    ) -> Result<(PathBuf, Report), ExtractError> {
        let listing = check(&self.archive, opts)?;
        let staging = staging_dir(&self.dir, "essai");
        fs::create_dir(&staging).unwrap();
        let progress = |_: u64| {};
        let ctl = Control {
            cancel,
            progress: &progress,
        };
        let staged = match stage(&self.archive, &listing, &staging, opts, &ctl) {
            Ok(s) => s,
            Err(e) => {
                discard(&staging).unwrap();
                return Err(e);
            }
        };
        let name = self.archive.file_name().unwrap().to_string_lossy();
        let dest = place(&staging, &staged, &self.dir, &name)?;
        assert!(!staging.exists(), "dossier temporaire effacé");
        Ok((dest, staged.report))
    }

    /// Noms du dossier des téléchargements, l'archive exceptée.
    fn names(&self) -> Vec<String> {
        let archive = self
            .archive
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut names: Vec<String> = fs::read_dir(&self.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| *n != archive)
            .collect();
        names.sort();
        names
    }
}

/// Fichiers sous `root`, chemins relatifs avec `/`, et leur contenu.
fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                out.push((format!("{rel}/"), Vec::new()));
                walk(root, &path, out);
            } else {
                out.push((rel, fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn files_of(root: &Path) -> Vec<String> {
    tree(root).into_iter().map(|(p, _)| p).collect()
}

// --- ZIP --------------------------------------------------------------------------------

/// Chaque méthode prise en charge s'extrait à l'identique ; plusieurs éléments de tête :
/// dossier au nom de l'archive ; le CRC et la taille sont contrôlés.
#[test]
fn every_zip_method_is_extracted() {
    let text = b"Une ligne de texte assez longue pour se compresser.\n".repeat(300);
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::dir("docs/"),
            ZipFile::stored("docs/stocké.txt", &text),
            ZipFile::packed("docs/deflate.txt", 8, deflate(&text), &text),
            ZipFile::packed("bzip2.txt", 12, bzip(&text), &text),
            ZipFile::packed("lzma.txt", 14, zip_lzma(&text), &text),
            ZipFile::packed("zstd.txt", 93, zstd(&text), &text),
            ZipFile::packed("xz.txt", 95, xz(&text), &text),
            ZipFile::stored("vide.txt", b""),
        ],
    );
    let case = Case::new(&bytes, "photos.zip");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("photos"));
    assert_eq!(
        files_of(&dest),
        [
            "bzip2.txt",
            "docs/",
            "docs/deflate.txt",
            "docs/stocké.txt",
            "lzma.txt",
            "vide.txt",
            "xz.txt",
            "zstd.txt"
        ]
    );
    for (path, content) in tree(&dest) {
        if !path.ends_with('/') && path != "vide.txt" {
            assert_eq!(content, text, "{path}");
        }
    }
    assert_eq!(report.files, 7);
    assert_eq!(report.bytes, 6 * text.len() as u64);
    assert_eq!(report.renamed, 0);
    // L'archive reste.
    assert!(case.archive.exists());
}

/// Un seul dossier de tête devient le dossier neuf ; le nom pris se numérote, l'existant
/// n'est jamais touché.
#[test]
fn a_single_top_folder_becomes_the_new_folder_and_names_are_never_reused() {
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::stored("projet/a.txt", b"a"),
            ZipFile::stored("projet/sous/b.txt", b"b"),
        ],
    );
    let case = Case::new(&bytes, "projet-1.0.zip");
    fs::create_dir(case.dir.join("projet")).unwrap();
    fs::write(case.dir.join("projet").join("à moi.txt"), b"x").unwrap();
    let (dest, _) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("projet (1)"));
    assert_eq!(files_of(&dest), ["a.txt", "sous/", "sous/b.txt"]);
    assert_eq!(files_of(&case.dir.join("projet")), ["à moi.txt"]);
    // Une deuxième fois : encore un nom neuf.
    let (again, _) = case.extract().unwrap();
    assert_eq!(again, case.dir.join("projet (2)"));
    assert_eq!(case.names(), ["projet", "projet (1)", "projet (2)"]);
}

/// Une archive d'un seul fichier, sans dossier : dossier au nom de l'archive.
#[test]
fn a_single_file_archive_goes_into_a_folder() {
    let bytes = zip_raw(&[], &[ZipFile::stored("rapport.pdf", b"%PDF")]);
    let case = Case::new(&bytes, "rapport.zip");
    let (dest, _) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("rapport"));
    assert_eq!(files_of(&dest), ["rapport.pdf"]);
}

/// Chemins dangereux et liens jamais écrits ; rien ne sort du dossier temporaire.
#[test]
fn hostile_paths_and_links_are_never_written() {
    let mut link = ZipFile::stored("lien", b"../../etc/passwd");
    link.made_by = 3 << 8;
    link.external = 0o120_777 << 16;
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::stored("../dehors.txt", b"x"),
            ZipFile::stored("a/../../dehors2.txt", b"x"),
            ZipFile::stored("/absolu.txt", b"x"),
            ZipFile::stored("C:\\windows.txt", b"x"),
            ZipFile::stored("\\\\serveur\\partage\\x.txt", b"x"),
            link,
            ZipFile::stored("bon.txt", b"ok"),
        ],
    );
    let case = Case::new(&bytes, "piège.zip");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(files_of(&dest), ["bon.txt"]);
    assert_eq!(report.skipped_unsafe, 6);
    assert_eq!(report.files, 1);
    assert_eq!(case.names(), ["piège"]);
    assert!(!case.dir.parent().unwrap().join("dehors.txt").exists());
}

/// Noms nettoyés (points de tête gardés), doublons et casse numérotés, programmes comptés.
#[test]
fn names_are_cleaned_and_duplicates_numbered() {
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::stored(".gitignore", b"1"),
            ZipFile::stored("a.txt", b"2"),
            ZipFile::stored("a.txt", b"3"),
            ZipFile::stored("dossier/x", b"4"),
            ZipFile::stored("installe.exe", b"MZ"),
            ZipFile::stored("bi\u{202E}txt.exe", b"MZ"),
        ],
    );
    let case = Case::new(&bytes, "noms.zip");
    let (dest, report) = case.extract().unwrap();
    let files = files_of(&dest);
    assert!(files.contains(&".gitignore".to_owned()), "{files:?}");
    assert!(files.contains(&"a.txt".to_owned()), "{files:?}");
    assert!(files.contains(&"a (1).txt".to_owned()), "{files:?}");
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"2");
    assert_eq!(fs::read(dest.join("a (1).txt")).unwrap(), b"3");
    assert!(files.contains(&"bitxt.exe".to_owned()), "{files:?}");
    assert_eq!(report.executables, 2);
    assert_eq!(report.renamed, 2);
}

/// Noms réservés et caractères interdits de Windows, casse confondue.
#[cfg(windows)]
#[test]
fn windows_names_are_made_valid() {
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::stored("CON.txt", b"1"),
            ZipFile::stored("note:b?.txt", b"2"),
            ZipFile::stored("Lisez.txt", b"3"),
            ZipFile::stored("lisez.TXT", b"4"),
            ZipFile::stored("Dossier/x", b"5"),
            ZipFile::stored("dossier/y", b"6"),
        ],
    );
    let case = Case::new(&bytes, "w.zip");
    let (dest, report) = case.extract().unwrap();
    let files = files_of(&dest);
    assert!(files.contains(&"_CON.txt".to_owned()), "{files:?}");
    assert!(files.contains(&"note_b_.txt".to_owned()), "{files:?}");
    assert!(files.contains(&"Lisez.txt".to_owned()), "{files:?}");
    assert!(files.contains(&"lisez (1).TXT".to_owned()), "{files:?}");
    // Le même dossier à la casse près : un seul dossier.
    assert!(files.contains(&"Dossier/x".to_owned()), "{files:?}");
    assert!(files.contains(&"Dossier/y".to_owned()), "{files:?}");
    assert_eq!(report.renamed, 3);
}

/// Fichiers chiffrés et méthodes inconnues sautés et comptés, le reste extrait.
#[test]
fn encrypted_files_and_unknown_methods_are_skipped() {
    let mut secret = ZipFile::stored("secret.txt", b"chiffre");
    secret.flags |= 1;
    let deflate64 = ZipFile::packed("vieux.bin", 9, b"??".to_vec(), b"??");
    let bytes = zip_raw(
        &[],
        &[secret, deflate64, ZipFile::stored("clair.txt", b"ok")],
    );
    let case = Case::new(&bytes, "mélange.zip");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(files_of(&dest), ["clair.txt"]);
    assert_eq!(report.skipped_encrypted, 1);
    assert_eq!(report.skipped_method, 1);
}

/// Un auto-extractible (programme devant le ZIP) s'extrait.
#[test]
fn a_self_extracting_zip_is_extracted() {
    let bytes = zip_raw(&vec![0x4D; 5000], &[ZipFile::stored("dedans.txt", b"ok")]);
    let case = Case::new(&bytes, "installe.exe");
    let (dest, _) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("installe"));
    assert_eq!(tree(&dest), [("dedans.txt".to_owned(), b"ok".to_vec())]);
}

/// Tout ou rien : un CRC faux ou des données plus longues qu'annoncé ne laissent rien.
#[test]
fn damaged_data_leaves_nothing() {
    let mut bad_crc = ZipFile::stored("z.txt", b"contenu");
    bad_crc.crc ^= 1;
    let bytes = zip_raw(&[], &[ZipFile::stored("a.txt", b"bon"), bad_crc]);
    let case = Case::new(&bytes, "abîmé.zip");
    let err = case.extract().unwrap_err();
    assert!(
        matches!(
            err,
            ExtractError::Failed {
                cause: Cause::Damaged,
                ..
            }
        ),
        "{err}"
    );
    assert!(case.names().is_empty(), "{:?}", case.names());

    // Stockée : 7 octets de données pour 3 annoncés.
    let mut longer = ZipFile::stored("l.txt", b"contenu");
    longer.size = 3;
    let bytes = zip_raw(&[], &[longer]);
    let case = Case::new(&bytes, "long.zip");
    let err = case.extract().unwrap_err();
    assert!(
        matches!(
            err,
            ExtractError::Failed {
                cause: Cause::Size,
                ..
            }
        ),
        "{err}"
    );
    assert!(case.names().is_empty());
}

/// La bombe signalée par la liste demande une confirmation ; RAR et volumes refusés.
#[test]
fn bombs_need_a_confirmation_and_rar_is_refused() {
    let mut huge = ZipFile::packed("énorme.bin", 8, deflate(b""), b"");
    huge.size = 3 << 30;
    let bytes = zip_raw(&[], &[huge]);
    let case = Case::new(&bytes, "bombe.zip");
    let err = check(&case.archive, &Options::default()).unwrap_err();
    assert!(matches!(err, ExtractError::Confirm(_)), "{err}");
    let opts = Options {
        confirm: true,
        ..Options::default()
    };
    check(&case.archive, &opts).unwrap();

    let mut rar = b"Rar!\x1A\x07\x01\x00".to_vec();
    rar.extend(vec![0; 64]);
    let case = Case::new(&rar, "x.rar");
    assert!(matches!(
        check(&case.archive, &Options::default()),
        Err(ExtractError::Archive(_))
    ));
}

/// Pas la place : refusé avant d'écrire ; annulé : rien ne reste.
#[test]
fn no_space_and_cancel_leave_nothing() {
    let bytes = zip_raw(&[], &[ZipFile::stored("a.txt", b"abc")]);
    let case = Case::new(&bytes, "a.zip");
    let opts = Options {
        min_free: u64::MAX / 2,
        ..Options::default()
    };
    let err = case
        .extract_with(&opts, &AtomicBool::new(false))
        .unwrap_err();
    assert!(
        matches!(
            err,
            ExtractError::Failed {
                cause: Cause::DiskFull,
                ..
            }
        ),
        "{err}"
    );
    let err = case
        .extract_with(&Options::default(), &AtomicBool::new(true))
        .unwrap_err();
    assert!(matches!(err, ExtractError::Canceled), "{err}");
    assert!(case.names().is_empty());
}

// --- TAR et fichiers compressés ---------------------------------------------------------

/// Un TAR en clair et ses formes compressées donnent le même dossier ; liens et tubes
/// sautés ; la date est posée.
#[test]
fn tars_are_extracted_in_every_compression() {
    let tar = make_tar();
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let mut reference = None;
    for (bytes, name) in [
        (tar.clone(), "sources.tar"),
        (gz, "sources.tar.gz"),
        (xz(&tar), "sources.tar.xz"),
        (bzip(&tar), "sources.tbz2"),
        (zstd(&tar), "sources.tar.zst"),
    ] {
        let case = Case::new(&bytes, name);
        let (dest, report) = case.extract().unwrap();
        // Un seul dossier de tête, `projet` : il devient le dossier neuf.
        assert_eq!(dest, case.dir.join("projet"), "{name}");
        assert_eq!(report.skipped_unsafe, 2, "{name}");
        let got = tree(&dest);
        let paths: Vec<&str> = got.iter().map(|(p, _)| p.as_str()).collect();
        assert!(paths.contains(&".gitignore"), "{name} {paths:?}");
        assert!(paths.contains(&"pax/é.txt"), "{name} {paths:?}");
        assert!(paths.contains(&"outil.sh"), "{name} {paths:?}");
        assert!(
            paths.contains(&format!("{}/fin.txt", "d".repeat(120)).as_str()),
            "{name}"
        );
        assert!(
            !paths
                .iter()
                .any(|p| p.contains("lien") || p.contains("tube"))
        );
        let modified = fs::metadata(dest.join("lisez-moi.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(
            modified
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            1_765_800_000
        );
        match &reference {
            None => reference = Some(got),
            Some(r) => assert_eq!(&got, r, "{name}"),
        }
    }
}

/// Données après le flux gzip (image d'OpenWrt, essai réel du lot 6) : le fichier s'extrait,
/// identique, sans elles ; un TAR compressé suivi de zéros aussi.
#[test]
fn data_after_a_gzip_stream_is_ignored() {
    let text = b"une ligne\n".repeat(1000);
    let gzip = |data: &[u8]| {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    };
    let mut padded = gzip(&text);
    padded.extend_from_slice(b"# fake certificate\n");
    let case = Case::new(&padded, "image.img.gz");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("image.img"));
    assert_eq!(fs::read(&dest).unwrap(), text);
    assert_eq!(report.files, 1);
    let mut tgz = gzip(&make_tar());
    tgz.extend_from_slice(&[0u8; 1024]);
    let case = Case::new(&tgz, "sources.tar.gz");
    let (dest, _) = case.extract().unwrap();
    assert!(dest.join("lisez-moi.txt").is_file());
}

/// Un fichier compressé seul devient un fichier à côté : nom d'origine du gzip, sinon le
/// nom sans l'extension ; numéroté si le nom est pris.
#[test]
fn a_single_compressed_file_becomes_a_file() {
    let text = b"une ligne\n".repeat(1000);
    let gz = {
        let mut e = flate2::GzBuilder::new()
            .filename("notes.txt")
            .write(Vec::new(), flate2::Compression::default());
        e.write_all(&text).unwrap();
        e.finish().unwrap()
    };
    let case = Case::new(&gz, "téléchargé.gz");
    fs::write(case.dir.join("notes.txt"), b"existant").unwrap();
    let (dest, report) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("notes (1).txt"));
    assert_eq!(fs::read(&dest).unwrap(), text);
    assert_eq!(fs::read(case.dir.join("notes.txt")).unwrap(), b"existant");
    assert_eq!(report.files, 1);

    let case = Case::new(&xz(&text), "image.iso.xz");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("image.iso"));
    assert_eq!(fs::read(&dest).unwrap(), text);
    assert_eq!(report.executables, 1);
    assert_eq!(case.names(), ["image.iso"]);
}

/// Sous Windows, chaque fichier extrait porte la marque du Web.
#[cfg(windows)]
#[test]
fn extracted_files_carry_the_mark_of_the_web() {
    let bytes = zip_raw(&[], &[ZipFile::stored("doc/a.txt", b"a")]);
    let case = Case::new(&bytes, "m.zip");
    let (dest, _) = case.extract().unwrap();
    let mut stream = dest.join("a.txt").into_os_string();
    stream.push(":Zone.Identifier");
    let mark = fs::read_to_string(stream).unwrap();
    assert!(mark.contains("ZoneId=3"), "{mark}");
}

#[test]
fn folder_names_drop_the_archive_extension() {
    assert_eq!(folder_name("linux-6.8.tar.xz"), "linux-6.8");
    assert_eq!(folder_name("Projet.TGZ"), "Projet");
    assert_eq!(folder_name("photos.zip"), "photos");
    assert_eq!(folder_name("sans-extension"), "sans-extension");
    assert_eq!(folder_name(".zip"), ".zip");
    assert_eq!(clean_component(".config"), ".config");
    assert_eq!(clean_component(".."), crate::net::filename::FALLBACK_NAME);
}

// --- Fuzzing ----------------------------------------------------------------------------

fn samples() -> Vec<(Vec<u8>, &'static str)> {
    let text = b"abcabcabc".repeat(50);
    let mut samples = vec![
        (
            zip_raw(
                &[],
                &[
                    ZipFile::dir("d/"),
                    ZipFile::packed("d/a", 8, deflate(&text), &text),
                    ZipFile::packed("b", 95, xz(&text), &text),
                    ZipFile::packed("c", 14, zip_lzma(&text), &text),
                ],
            ),
            "f.zip",
        ),
        (make_tar(), "f.tar"),
        (bzip(&make_tar()), "f.tar.bz2"),
        (zstd(&text), "f.zst"),
    ];
    samples.extend(sevenz::samples().into_iter().map(|b| (b, "f.7z")));
    samples
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Archives valides abîmées octet par octet : jamais de panique, et rien d'écrit hors
    /// du dossier des téléchargements ni à moitié sous un nom final.
    #[test]
    fn damaged_archives_never_escape(
        sample in 0usize..6,
        changes in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..12),
        cut in any::<usize>(),
    ) {
        let (mut bytes, name) = samples().swap_remove(sample);
        for (at, value) in changes {
            let n = bytes.len();
            bytes[at % n] = value;
        }
        if cut % 4 == 0 {
            let n = bytes.len();
            bytes.truncate(cut % n);
        }
        let case = Case::new(&bytes, name);
        let opts = Options { confirm: true, min_free: 0, ..Options::default() };
        let result = case.extract_with(&opts, &AtomicBool::new(false));
        let outside: Vec<_> = fs::read_dir(case.dir.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        prop_assert_eq!(outside.len(), 1, "{:?}", outside);
        match result {
            Ok(_) => prop_assert_eq!(case.names().len(), 1),
            Err(_) => prop_assert!(case.names().is_empty(), "{:?}", case.names()),
        }
    }
}
