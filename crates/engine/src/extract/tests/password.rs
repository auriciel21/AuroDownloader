//! Archives protégées par mot de passe (SPEC §7.28, lot 2) : ZIP chiffrés ici (ZipCrypto, AES
//! de WinZip), puis archives faites par 7-Zip 26.02 (`chiffrees/`, mot de passe
//! `secret-auro`, sauf `accent.7z` : `mot dé passe`), comparées aux fichiers d'origine.

use super::*;
use crate::archive::crypto::{self, WinZipAes, ZipCrypto};

const PASSWORD: &str = "secret-auro";

fn with_password(password: &str) -> Options {
    Options {
        password: Some(Password::from(password)),
        ..Options::default()
    }
}

impl ZipFile {
    /// Fichier chiffré par ZipCrypto, stocké ou compressé par Deflate.
    fn zipcrypto(name: &str, content: &[u8], password: &str, deflated: bool) -> Self {
        let mut f = if deflated {
            ZipFile::packed(name, 8, deflate(content), content)
        } else {
            ZipFile::stored(name, content)
        };
        let mut data = vec![0x5A; 11];
        data.push((f.crc >> 24) as u8);
        data.extend_from_slice(&f.data);
        ZipCrypto::new(&Password::from(password)).encrypt(&mut data);
        f.data = data;
        f.flags |= 1;
        f
    }

    /// Fichier chiffré par AES de WinZip (`version` 1 : CRC gardé ; 2 : CRC nul).
    fn winzip(
        name: &str,
        content: &[u8],
        password: &str,
        strength: u8,
        version: u16,
        deflated: bool,
    ) -> Self {
        let (method, plain) = if deflated {
            (8u16, deflate(content))
        } else {
            (0, content.to_vec())
        };
        let aes = WinZipAes {
            version,
            strength,
            method,
        };
        let salt: Vec<u8> = (1..=aes.salt_len().unwrap() as u8).collect();
        let mut f = ZipFile::stored(name, content);
        f.method = crypto::WINZIP_AES_METHOD;
        f.data = crypto::winzip_encrypt(&Password::from(password), aes, &salt, &plain);
        f.flags |= 1;
        if version == 2 {
            f.crc = 0;
        }
        f.extra = vec![0x01, 0x99, 7, 0];
        f.extra.extend_from_slice(&version.to_le_bytes());
        f.extra.extend_from_slice(b"AE");
        f.extra.push(strength);
        f.extra.extend_from_slice(&method.to_le_bytes());
        f
    }
}

fn texte() -> Vec<u8> {
    b"Un texte assez long pour que Deflate le compresse vraiment.\n".repeat(80)
}

/// Chaque chiffrement, stocké ou compressé, s'ouvre avec le mot de passe ; le CRC d'AE-1
/// et le code d'authentification sont contrôlés.
#[test]
fn encrypted_zip_files_open_with_the_password() {
    let t = texte();
    let files = [
        ZipFile::zipcrypto("zc-stocke.txt", b"ZipCrypto stocke", PASSWORD, false),
        ZipFile::zipcrypto("zc-deflate.txt", &t, PASSWORD, true),
        ZipFile::winzip("aes128.txt", &t, PASSWORD, 1, 2, true),
        ZipFile::winzip("aes192.bin", b"AES-192 stocke", PASSWORD, 2, 2, false),
        ZipFile::winzip("aes256-ae1.txt", &t, PASSWORD, 3, 1, true),
        ZipFile::winzip("aes256.txt", b"", PASSWORD, 3, 2, false),
        ZipFile::stored("clair.txt", b"en clair"),
    ];
    let case = Case::new(&zip_raw(&[], &files), "chiffre.zip");
    let (dest, report) = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(
        tree(&dest),
        [
            ("aes128.txt".to_owned(), t.clone()),
            ("aes192.bin".to_owned(), b"AES-192 stocke".to_vec()),
            ("aes256-ae1.txt".to_owned(), t.clone()),
            ("aes256.txt".to_owned(), Vec::new()),
            ("clair.txt".to_owned(), b"en clair".to_vec()),
            ("zc-deflate.txt".to_owned(), t.clone()),
            ("zc-stocke.txt".to_owned(), b"ZipCrypto stocke".to_vec()),
        ]
    );
    assert_eq!(report.files, 7);
    assert_eq!(report.skipped_encrypted, 0);
}

/// Sans mot de passe : les fichiers chiffrés sont sautés et comptés ; tous chiffrés,
/// l'extraction est refusée avant d'écrire.
#[test]
fn without_a_password_encrypted_files_are_skipped_or_refused() {
    let files = [
        ZipFile::winzip("secret.txt", b"secret", PASSWORD, 3, 2, false),
        ZipFile::stored("clair.txt", b"en clair"),
    ];
    let case = Case::new(&zip_raw(&[], &files), "melange.zip");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(files_of(&dest), ["clair.txt"]);
    assert_eq!(report.skipped_encrypted, 1);

    let files = [
        ZipFile::dir("dossier/"),
        ZipFile::zipcrypto("dossier/a.txt", b"a", PASSWORD, false),
        ZipFile::winzip("b.txt", b"b", PASSWORD, 1, 2, false),
    ];
    let case = Case::new(&zip_raw(&[], &files), "tout.zip");
    let err = case.extract().unwrap_err();
    assert!(matches!(err, ExtractError::PasswordNeeded), "{err}");
    assert_eq!(err.code().0, "EXTRACT_PASSWORD_NEEDED");
    assert!(case.names().is_empty());
}

/// Mot de passe faux : refusé avant d'écrire, que le premier fichier chiffré soit
/// ZipCrypto ou AES ; rien ne reste.
#[test]
fn a_wrong_password_is_refused_before_writing() {
    for first in [
        ZipFile::zipcrypto("a.txt", b"contenu a", PASSWORD, false),
        ZipFile::winzip("a.txt", b"contenu a", PASSWORD, 3, 2, false),
    ] {
        let files = [ZipFile::stored("clair.txt", b"x"), first];
        let case = Case::new(&zip_raw(&[], &files), "faux.zip");
        let err = case
            .extract_with(&with_password("pas-le-bon"), &AtomicBool::new(false))
            .unwrap_err();
        assert!(
            matches!(err, ExtractError::Archive(ArchiveError::BadPassword)),
            "{err}"
        );
        assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD");
        assert!(case.names().is_empty());
        // Le message ne cite jamais le mot de passe.
        assert!(!err.to_string().contains("pas-le-bon"));
    }
}

/// Un fichier chiffré par un autre mot de passe que le premier est sauté et compté.
#[test]
fn a_file_under_another_password_is_skipped() {
    let files = [
        ZipFile::winzip("a.txt", b"a", PASSWORD, 3, 2, false),
        ZipFile::winzip("b.txt", b"b", "un-autre", 3, 2, false),
        ZipFile::zipcrypto("c.txt", b"c", "encore-un-autre", false),
        ZipFile::zipcrypto("d.txt", b"d", PASSWORD, false),
    ];
    let case = Case::new(&zip_raw(&[], &files), "deux.zip");
    let (dest, report) = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(files_of(&dest), ["a.txt", "d.txt"]);
    assert_eq!(report.skipped_encrypted, 2);
}

/// Données chiffrées abîmées : AES le voit à son code d'authentification (archive
/// abîmée) ; ZipCrypto, sans code, ne le distingue pas d'un mot de passe faux. Rien ne
/// reste.
#[test]
fn damaged_encrypted_data_leaves_nothing() {
    let t = texte();
    let mut aes = ZipFile::winzip("a.txt", &t, PASSWORD, 3, 2, true);
    let n = aes.data.len();
    aes.data[n / 2] ^= 0x10;
    let case = Case::new(&zip_raw(&[], &[aes]), "aes.zip");
    let err = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code(), ("EXTRACT_FAILED", Some("damaged")), "{err}");
    assert!(case.names().is_empty());

    let mut zc = ZipFile::zipcrypto("a.txt", &t, PASSWORD, true);
    let n = zc.data.len();
    zc.data[n / 2] ^= 0x10;
    let case = Case::new(&zip_raw(&[], &[zc]), "zc.zip");
    let err = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD", "{err}");
    assert!(case.names().is_empty());
}

// --- Archives de 7-Zip ------------------------------------------------------------------

fn lisez_moi() -> Vec<u8> {
    (1..=60)
        .map(|i| format!("Ligne {i} : AuroDownloader extrait les archives protégées.\n"))
        .collect::<String>()
        .into_bytes()
}

fn petit() -> Vec<u8> {
    b"binaire\x00\x01\x02\xff".to_vec()
}

/// Archive de 7-Zip, copiée dans un dossier d'essai.
fn by_7zip(name: &str) -> Case {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/extract/tests/chiffrees")
        .join(name);
    Case::new(&fs::read(&path).unwrap(), name)
}

/// Contenu attendu des archives de 7-Zip : `lisez-moi.txt`, `docs/petit.bin`,
/// `docs/vide.txt`.
fn expected_tree() -> Vec<(String, Vec<u8>)> {
    vec![
        ("docs/".to_owned(), Vec::new()),
        ("docs/petit.bin".to_owned(), petit()),
        ("docs/vide.txt".to_owned(), Vec::new()),
        ("lisez-moi.txt".to_owned(), lisez_moi()),
    ]
}

/// ZIP de 7-Zip : ZipCrypto (Deflate et stocké), AES-256, AES-128 stocké ; faux mot de
/// passe refusé ; sans mot de passe, tout est chiffré : refusé.
#[test]
fn zips_made_by_7zip_open_with_their_password() {
    for name in ["zipcrypto.zip", "aes256.zip", "aes128-stored.zip"] {
        let case = by_7zip(name);
        let (dest, report) = case
            .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
            .unwrap_or_else(|e| panic!("{name} : {e}"));
        assert_eq!(tree(&dest), expected_tree(), "{name}");
        assert_eq!(report.skipped_encrypted, 0, "{name}");
        assert_eq!(report.files, 3, "{name}");

        let case = by_7zip(name);
        let err = case
            .extract_with(&with_password("secret-aurO"), &AtomicBool::new(false))
            .unwrap_err();
        assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD", "{name} : {err}");
        let err = case.extract().unwrap_err();
        assert!(
            matches!(err, ExtractError::PasswordNeeded),
            "{name} : {err}"
        );
        assert!(case.names().is_empty(), "{name}");
    }

    // Un fichier en clair et un chiffré.
    let case = by_7zip("mixed.zip");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(files_of(&dest), ["clair.txt"]);
    assert_eq!(report.skipped_encrypted, 1);
    let case = by_7zip("mixed.zip");
    let (dest, _) = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(
        tree(&dest),
        [
            ("clair.txt".to_owned(), b"en clair\n".to_vec()),
            ("lisez-moi.txt".to_owned(), lisez_moi()),
        ]
    );
}

/// 7z de 7-Zip : données chiffrées (liste en clair), liste chiffrée (LZMA, ou Copy), mot de
/// passe hors de l'ASCII.
#[test]
fn sevenz_made_by_7zip_open_with_their_password() {
    for (name, password) in [
        ("data.7z", PASSWORD),
        ("header.7z", PASSWORD),
        ("header-stored.7z", PASSWORD),
    ] {
        let case = by_7zip(name);
        let (dest, report) = case
            .extract_with(&with_password(password), &AtomicBool::new(false))
            .unwrap_or_else(|e| panic!("{name} : {e}"));
        assert_eq!(tree(&dest), expected_tree(), "{name}");
        assert_eq!(report.skipped_encrypted, 0, "{name}");

        let case = by_7zip(name);
        let err = case
            .extract_with(&with_password("secret-aurO"), &AtomicBool::new(false))
            .unwrap_err();
        assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD", "{name} : {err}");
        assert!(case.names().is_empty(), "{name}");
    }
    let case = by_7zip("accent.7z");
    let (dest, _) = case
        .extract_with(&with_password("mot dé passe"), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(tree(&dest), [("lisez-moi.txt".to_owned(), lisez_moi())]);
    let err = by_7zip("accent.7z")
        .extract_with(&with_password("mot de passe"), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD");

    // Sans mot de passe : liste chiffrée refusée ; données chiffrées, liste en clair :
    // les fichiers chiffrés sautés (le fichier vide, sans données, ne l'est pas) ; seul
    // reste `docs/`, qui devient le dossier neuf.
    let err = by_7zip("header.7z").extract().unwrap_err();
    assert!(matches!(err, ExtractError::PasswordNeeded), "{err}");
    let case = by_7zip("data.7z");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(report.skipped_encrypted, 2);
    assert_eq!(dest, case.dir.join("docs"));
    assert_eq!(tree(&dest), [("vide.txt".to_owned(), Vec::new())]);
}

/// La liste chiffrée d'un 7z se lit avec le mot de passe ; faux : refusé.
#[test]
fn an_encrypted_7z_list_is_read_with_the_password() {
    let case = by_7zip("header.7z");
    let locked = archive::list_file(&case.archive, None).unwrap();
    assert!(locked.list_encrypted);
    assert!(locked.entries.is_empty());
    let password = Password::from(PASSWORD);
    let open = archive::list_file_with(&case.archive, None, Some(&password)).unwrap();
    assert!(!open.list_encrypted);
    let mut names: Vec<&str> = open.entries.iter().map(|e| e.path.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["docs", "docs/petit.bin", "docs/vide.txt", "lisez-moi.txt"]
    );
    assert_eq!(open.alerts.encrypted, 2);
    assert_eq!(open.files, 3);
    let wrong = Password::from("secret-aurO");
    assert!(matches!(
        archive::list_file_with(&case.archive, None, Some(&wrong)),
        Err(ArchiveError::BadPassword)
    ));
    // Le mot de passe se vérifie aussi sur les fichiers d'une liste en clair.
    let data = by_7zip("data.7z");
    verify_password(&data.archive, Format::SevenZ, &password).unwrap();
    assert!(matches!(
        verify_password(&data.archive, Format::SevenZ, &wrong),
        Err(ExtractError::Archive(ArchiveError::BadPassword))
    ));
    let zip = by_7zip("aes256.zip");
    verify_password(&zip.archive, Format::Zip, &password).unwrap();
    assert!(verify_password(&zip.archive, Format::Zip, &wrong).is_err());
}
