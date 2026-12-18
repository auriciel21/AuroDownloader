//! Coffre en fichier (SPEC §5.1, phase 8, étape 6a ; décisions de l'utilisateur du
//! 2026-12-04) : pour un serveur, un NAS ou un conteneur sans Secret Service, seulement si
//! l'administrateur donne un fichier de clé (`aurod --vault-key`, `AURO_VAULT_KEY_FILE`).
//!
//! - Clé : 32 octets écrits en base64 dans un fichier, créés par l'administrateur (par
//!   exemple `openssl rand -base64 32`), rangés hors des données (secret Docker,
//!   `LoadCredential` de systemd). Le moteur ne la fabrique jamais.
//! - Fichier : à côté de la base, même nom, extension `.vault`. Contenu : `MAGIC`, un nonce
//!   de 12 octets, puis tous les secrets chiffrés ensemble par AES-256-GCM (aws-lc), `MAGIC`
//!   en données authentifiées. Rien n'en est lisible sans la clé, pas même le nombre de
//!   secrets ni leurs références.
//! - Écriture : le fichier entier est refait à chaque changement, avec un nonce neuf tiré
//!   de l'aléa du système (fichier temporaire vidé sur disque, renommé, dossier vidé sous
//!   Unix) ; un arrêt brutal laisse l'ancien ou le nouveau, jamais un mélange. Un
//!   changement qui ne s'écrit pas est annulé en mémoire et rendu en erreur : l'ordre
//!   secret puis référence (SPEC §5.1) tient comme avec les autres coffres.
//! - Ouverture : une clé illisible, ou qui n'ouvre pas le fichier (clé fausse, fichier
//!   abîmé), est une erreur ; `aurod` refuse alors de démarrer, sans rien toucher.
//!
//! Les secrets déchiffrés restent dans la mémoire du moteur (effacés à leur libération,
//! `zeroize`), comme avec le coffre en mémoire.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::Engine as _;
use zeroize::Zeroizing;

use super::{Backend, VaultError};

/// En-tête du fichier, version comprise.
const MAGIC: &[u8; 8] = b"AUROVLT1";
/// Taille de la clé (AES-256).
pub const KEY_LEN: usize = 32;
/// Un fichier de clé plus grand n'est pas lu.
const MAX_KEY_FILE: u64 = 1024;
/// Étiquette d'authentification de GCM.
const TAG_LEN: usize = 16;

type Secrets = HashMap<(String, String), Zeroizing<Vec<u8>>>;

/// Lit la clé du fichier `path` : 32 octets en base64, espaces et fins de ligne autour
/// ignorés. Le message d'erreur ne cite jamais le contenu du fichier.
pub fn read_key(path: &Path) -> Result<Zeroizing<[u8; KEY_LEN]>, VaultError> {
    let refused = |why: &str| VaultError(format!("clé du coffre ({}) : {why}", path.display()));
    let size = fs::metadata(path)
        .map_err(|e| refused(&format!("illisible ({e})")))?
        .len();
    if size > MAX_KEY_FILE {
        return Err(refused("fichier trop grand pour une clé"));
    }
    let text = Zeroizing::new(fs::read(path).map_err(|e| refused(&format!("illisible ({e})")))?);
    let trimmed = text.trim_ascii();
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .map_err(|_| refused("pas du base64"))?,
    );
    let key: [u8; KEY_LEN] = bytes.as_slice().try_into().map_err(|_| {
        refused(&format!(
            "{} octets au lieu de {KEY_LEN} (base64 de 32 octets aléatoires)",
            bytes.len()
        ))
    })?;
    Ok(Zeroizing::new(key))
}

/// Chemin du coffre de la base `db` : même nom, extension `.vault`.
pub fn path_for(db: &Path) -> PathBuf {
    db.with_extension("vault")
}

/// Chemin d'un coffre mis de côté parce que sa clé ne l'ouvre plus (Android, SPEC §4.4) :
/// `<coffre>.illisible`.
pub fn set_aside_path(vault: &Path) -> PathBuf {
    let mut name = vault.as_os_str().to_owned();
    name.push(".illisible");
    PathBuf::from(name)
}

/// La clé d'aws-lc de `key`.
fn aead_key(key: &[u8; KEY_LEN]) -> Result<LessSafeKey, VaultError> {
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| VaultError("clé du coffre refusée par aws-lc".into()))?;
    Ok(LessSafeKey::new(unbound))
}

/// Ouvre le coffre `path` avec la clé `key` donnée par l'hôte (Android, SPEC §4.4 : clé
/// gardée chiffrée par le Keystore). Un fichier que cette clé n'ouvre pas (clé du Keystore
/// perdue, fichier abîmé) n'empêche pas de démarrer, contrairement à `aurod` : il est mis
/// de côté sous [`set_aside_path`] (remplaçant un coffre mis de côté plus tôt), et un coffre
/// neuf prend sa place ; rend alors vrai. Un disque qui refuse la lecture ou le renommage
/// reste une erreur.
pub(super) fn open_or_set_aside(
    path: &Path,
    key: &[u8; KEY_LEN],
) -> Result<(FileVault, bool), VaultError> {
    let unreadable = match fs::read(path) {
        Ok(bytes) => decrypt(&aead_key(key)?, Zeroizing::new(bytes)).is_none(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => {
            return Err(VaultError(format!(
                "coffre {} illisible : {e}",
                path.display()
            )));
        }
    };
    if unreadable {
        let aside = set_aside_path(path);
        fs::rename(path, &aside)
            .and_then(|()| sync_dir(path))
            .map_err(|e| {
                VaultError(format!(
                    "coffre {} : mise de côté impossible ({e})",
                    path.display()
                ))
            })?;
        tracing::warn!(
            chemin = %aside.display(),
            "la clé ne rouvre pas le coffre : mis de côté, coffre neuf"
        );
    }
    Ok((FileVault::open(path, key)?, unreadable))
}

pub(super) struct FileVault {
    path: PathBuf,
    key: LessSafeKey,
    secrets: Mutex<Secrets>,
}

impl FileVault {
    /// Ouvre le coffre `path` avec la clé `key` ; absent, il sera créé au premier secret.
    pub(super) fn open(path: &Path, key: &[u8; KEY_LEN]) -> Result<FileVault, VaultError> {
        let key = aead_key(key)?;
        let secrets = match fs::read(path) {
            Ok(bytes) => decrypt(&key, Zeroizing::new(bytes)).ok_or_else(|| {
                VaultError(format!(
                    "la clé donnée n'ouvre pas le coffre {} : clé fausse ou fichier abîmé ; \
                     rien n'a été touché",
                    path.display()
                ))
            })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Secrets::new(),
            Err(e) => {
                return Err(VaultError(format!(
                    "coffre {} illisible : {e}",
                    path.display()
                )));
            }
        };
        Ok(FileVault {
            path: path.to_owned(),
            key,
            secrets: Mutex::new(secrets),
        })
    }

    fn map(&self) -> MutexGuard<'_, Secrets> {
        self.secrets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Réécrit le fichier avec `secrets` (verrou tenu par l'appelant : une écriture à la
    /// fois).
    fn save(&self, secrets: &Secrets) -> Result<(), VaultError> {
        let failed = |e: io::Error| {
            VaultError(format!(
                "coffre {} : écriture impossible ({e})",
                self.path.display()
            ))
        };
        let mut nonce = [0u8; NONCE_LEN];
        aws_lc_rs::rand::fill(&mut nonce)
            .map_err(|_| VaultError("coffre : aléa du système indisponible".into()))?;
        let mut sealed = Zeroizing::new(encode(secrets));
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(MAGIC),
                &mut *sealed,
            )
            .map_err(|_| VaultError("coffre : chiffrement refusé par aws-lc".into()))?;
        let mut tmp = self.path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let written = (|| {
            // Un reste d'un arrêt brutal garderait ses droits : refait à neuf.
            match fs::remove_file(&tmp) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let mut file = create_private(&tmp)?;
            file.write_all(MAGIC)?;
            file.write_all(&nonce)?;
            file.write_all(&sealed)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, &self.path)?;
            sync_dir(&self.path)
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(failed(e));
        }
        Ok(())
    }
}

impl Backend for FileVault {
    fn kind(&self) -> &'static str {
        "fichier chiffré"
    }

    fn put(&self, namespace: &str, id: &str, secret: &[u8]) -> Result<(), VaultError> {
        let mut map = self.map();
        let key = (namespace.to_owned(), id.to_owned());
        let before = map.insert(key.clone(), Zeroizing::new(secret.to_vec()));
        if let Err(e) = self.save(&map) {
            match before {
                Some(old) => map.insert(key, old),
                None => map.remove(&key),
            };
            return Err(e);
        }
        Ok(())
    }

    fn get(&self, namespace: &str, id: &str) -> Result<Option<Vec<u8>>, VaultError> {
        Ok(self
            .map()
            .get(&(namespace.to_owned(), id.to_owned()))
            .map(|s| s.to_vec()))
    }

    fn delete(&self, namespace: &str, id: &str) -> Result<(), VaultError> {
        let mut map = self.map();
        let key = (namespace.to_owned(), id.to_owned());
        let Some(old) = map.remove(&key) else {
            return Ok(());
        };
        if let Err(e) = self.save(&map) {
            map.insert(key, old);
            return Err(e);
        }
        Ok(())
    }

    fn ids(&self, namespace: &str) -> Result<Vec<String>, VaultError> {
        Ok(self
            .map()
            .keys()
            .filter(|(ns, _)| ns == namespace)
            .map(|(_, id)| id.clone())
            .collect())
    }
}

/// Fichier neuf (remplacé s'il existe), lisible par son propriétaire seul sous Unix ; sous
/// Windows, les droits du dossier de la base, celui de l'utilisateur.
fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Vide sur disque le dossier de `path` (le renommage), sous Unix.
fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Les secrets en clair, à chiffrer : nombre (u32), puis pour chacun l'espace de noms et la
/// référence (longueur u16 et UTF-8), puis le secret (longueur u32) ; petit-boutiste.
fn encode(secrets: &Secrets) -> Vec<u8> {
    let size: usize = secrets
        .iter()
        .map(|((ns, id), s)| 8 + ns.len() + id.len() + s.len())
        .sum();
    let mut out = Vec::with_capacity(4 + size + TAG_LEN);
    out.extend_from_slice(&(secrets.len() as u32).to_le_bytes());
    for ((ns, id), secret) in secrets {
        for text in [ns, id] {
            out.extend_from_slice(&(text.len() as u16).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        out.extend_from_slice(&(secret.len() as u32).to_le_bytes());
        out.extend_from_slice(secret);
    }
    out
}

/// Le contenu d'un fichier de coffre, déchiffré et lu ; `None` s'il ne s'ouvre pas avec
/// `key` ou s'il est mal formé.
fn decrypt(key: &LessSafeKey, mut bytes: Zeroizing<Vec<u8>>) -> Option<Secrets> {
    if bytes.len() < MAGIC.len() + NONCE_LEN + TAG_LEN || !bytes.starts_with(MAGIC) {
        return None;
    }
    let nonce: [u8; NONCE_LEN] = bytes[MAGIC.len()..MAGIC.len() + NONCE_LEN]
        .try_into()
        .ok()?;
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(MAGIC),
            &mut bytes[MAGIC.len() + NONCE_LEN..],
        )
        .ok()?;
    decode(plain)
}

fn decode(mut plain: &[u8]) -> Option<Secrets> {
    fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        *rest = tail;
        Some(head)
    }
    fn text(rest: &mut &[u8]) -> Option<String> {
        let len = u16::from_le_bytes(take(rest, 2)?.try_into().ok()?);
        String::from_utf8(take(rest, usize::from(len))?.to_vec()).ok()
    }
    let count = u32::from_le_bytes(take(&mut plain, 4)?.try_into().ok()?);
    let mut secrets = Secrets::new();
    for _ in 0..count {
        let ns = text(&mut plain)?;
        let id = text(&mut plain)?;
        let len = u32::from_le_bytes(take(&mut plain, 4)?.try_into().ok()?);
        let secret = Zeroizing::new(take(&mut plain, len as usize)?.to_vec());
        secrets.insert((ns, id), secret);
    }
    plain.is_empty().then_some(secrets)
}

#[cfg(test)]
mod tests {
    use super::super::Vault;
    use super::super::tests::round_trip;
    use super::*;

    const KEY: [u8; KEY_LEN] = [7; KEY_LEN];

    fn write_key(dir: &Path, name: &str, key: &[u8]) -> PathBuf {
        let path = dir.join(name);
        let text = base64::engine::general_purpose::STANDARD.encode(key);
        fs::write(&path, format!("{text}\n")).unwrap();
        path
    }

    #[test]
    fn the_file_vault_keeps_namespaces_apart() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::with_backend(std::sync::Arc::new(
            FileVault::open(&dir.path().join("auro.vault"), &KEY).unwrap(),
        ));
        round_trip(&vault);
        assert_eq!(vault.kind(), "fichier chiffré");
    }

    /// Ce qui fait le coffre en fichier : ses secrets survivent à l'arrêt du moteur, et le
    /// fichier n'en laisse rien lire, ni les références.
    #[test]
    fn secrets_survive_a_restart_and_never_appear_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("auro.db");
        let key = write_key(dir.path(), "cle", &KEY);
        let vault = Vault::file(&db, &key).unwrap().scoped("base");
        let cookie = vault.put("session=s3cr3t-du-site").unwrap();
        let password = vault.put("mot-de-passe-du-proxy").unwrap();
        drop(vault);

        let raw = fs::read(dir.path().join("auro.vault")).unwrap();
        for needle in [
            b"s3cr3t".as_slice(),
            b"mot-de-passe",
            cookie.as_bytes(),
            b"base",
        ] {
            assert!(
                !raw.windows(needle.len()).any(|w| w == needle),
                "lisible dans le fichier : {}",
                String::from_utf8_lossy(needle)
            );
        }

        let again = Vault::file(&db, &key).unwrap().scoped("base");
        assert_eq!(
            again.get(&cookie).unwrap().as_deref(),
            Some("session=s3cr3t-du-site")
        );
        assert_eq!(
            again.get(&password).unwrap().as_deref(),
            Some("mot-de-passe-du-proxy")
        );
        again.delete(&cookie).unwrap();
        let last = Vault::file(&db, &key).unwrap().scoped("base");
        assert_eq!(last.ids().unwrap(), [password]);
    }

    /// Décision du 2026-12-04 : une clé fausse ou un fichier abîmé, refusés sans rien
    /// toucher.
    #[test]
    fn a_wrong_key_or_a_damaged_file_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("auro.db");
        let right = write_key(dir.path(), "bonne", &KEY);
        let wrong = write_key(dir.path(), "fausse", &[8; KEY_LEN]);
        Vault::file(&db, &right).unwrap().put("a=1").unwrap();
        let path = path_for(&db);
        let before = fs::read(&path).unwrap();

        let refused = Vault::file(&db, &wrong).unwrap_err().0;
        assert!(refused.contains("n'ouvre pas le coffre"), "{refused}");
        assert_eq!(fs::read(&path).unwrap(), before);

        for at in [0, MAGIC.len(), MAGIC.len() + NONCE_LEN, before.len() - 1] {
            let mut damaged = before.clone();
            damaged[at] ^= 1;
            fs::write(&path, &damaged).unwrap();
            assert!(Vault::file(&db, &right).is_err(), "octet {at} changé");
            assert_eq!(fs::read(&path).unwrap(), damaged);
        }
        for cut in [0, MAGIC.len() + NONCE_LEN, before.len() - 1] {
            fs::write(&path, &before[..cut]).unwrap();
            assert!(Vault::file(&db, &right).is_err(), "coupé à {cut}");
        }
    }

    /// Android (SPEC §4.4, choix confirmé le 2026-12-18) : la clé gardée par l'hôte rouvre
    /// le coffre ; une autre clé, ou un fichier abîmé, le met de côté (le plus récent
    /// seulement) et donne un coffre neuf, sans bloquer le démarrage.
    #[test]
    fn a_key_kept_by_the_host_sets_an_unreadable_vault_aside() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("auro.db");
        let path = path_for(&db);
        let aside = set_aside_path(&path);
        assert_eq!(aside, dir.path().join("auro.vault.illisible"));

        let (vault, set_aside) = Vault::file_with_key(&db, &KEY).unwrap();
        assert!(!set_aside, "pas de coffre : rien à mettre de côté");
        let vault = vault.scoped("base");
        let first = vault.put("mot-de-passe-du-site").unwrap();
        drop(vault);

        let (again, set_aside) = Vault::file_with_key(&db, &KEY).unwrap();
        assert!(!set_aside);
        assert_eq!(
            again.scoped("base").get(&first).unwrap().as_deref(),
            Some("mot-de-passe-du-site")
        );
        drop(again);
        assert!(!aside.exists());

        // Clé du Keystore perdue : l'application en tire une autre.
        let kept = fs::read(&path).unwrap();
        let (fresh, set_aside) = Vault::file_with_key(&db, &[8; KEY_LEN]).unwrap();
        assert!(set_aside);
        assert_eq!(fs::read(&aside).unwrap(), kept, "gardé tel quel");
        let fresh = fresh.scoped("base");
        assert!(fresh.ids().unwrap().is_empty());
        let second = fresh.put("nouveau-mot-de-passe").unwrap();
        drop(fresh);
        let (reopened, set_aside) = Vault::file_with_key(&db, &[8; KEY_LEN]).unwrap();
        assert!(!set_aside);
        assert_eq!(
            reopened.scoped("base").get(&second).unwrap().as_deref(),
            Some("nouveau-mot-de-passe")
        );
        drop(reopened);

        // Fichier abîmé : mis de côté à son tour, à la place du premier.
        let mut damaged = fs::read(&path).unwrap();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        fs::write(&path, &damaged).unwrap();
        let (_, set_aside) = Vault::file_with_key(&db, &[8; KEY_LEN]).unwrap();
        assert!(set_aside);
        assert_eq!(fs::read(&aside).unwrap(), damaged);
        assert!(!path.exists(), "coffre neuf écrit au premier secret");
    }

    /// Le fichier de clé : base64 de 32 octets exactement ; un refus ne cite pas son
    /// contenu.
    #[test]
    fn a_key_file_must_hold_32_bytes_in_base64() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(*read_key(&write_key(dir.path(), "ok", &KEY)).unwrap(), KEY);
        let spaced = dir.path().join("espaces");
        fs::write(
            &spaced,
            format!(
                "  {}\r\n\r\n",
                base64::engine::general_purpose::STANDARD.encode(KEY)
            ),
        )
        .unwrap();
        assert_eq!(*read_key(&spaced).unwrap(), KEY);

        let short = read_key(&write_key(dir.path(), "court", &[1; 16]))
            .unwrap_err()
            .0;
        assert!(short.contains("16 octets au lieu de 32"), "{short}");
        let text = dir.path().join("texte");
        fs::write(&text, "phrase-de-passe-secrete").unwrap();
        let message = read_key(&text).unwrap_err().0;
        assert!(!message.contains("phrase-de-passe"), "{message}");
        let big = dir.path().join("grand");
        fs::write(&big, "A".repeat(4096)).unwrap();
        assert!(read_key(&big).is_err());
        assert!(read_key(&dir.path().join("absente")).is_err());
    }

    /// Un nonce neuf à chaque écriture : deux écritures du même contenu diffèrent.
    #[test]
    fn every_write_takes_a_new_nonce() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.vault");
        let vault = FileVault::open(&path, &KEY).unwrap();
        vault.put("ns", "id", b"secret").unwrap();
        let first = fs::read(&path).unwrap();
        vault.put("ns", "id", b"secret").unwrap();
        let second = fs::read(&path).unwrap();
        assert_ne!(
            first[MAGIC.len()..MAGIC.len() + NONCE_LEN],
            second[MAGIC.len()..MAGIC.len() + NONCE_LEN]
        );
        assert_ne!(first, second);
    }

    /// Un changement qui ne s'écrit pas est annulé : le secret n'est ni rendu ni gardé, et
    /// un effacement raté le laisse en place.
    #[test]
    fn a_change_that_cannot_be_written_is_undone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.vault");
        let vault = FileVault::open(&path, &KEY).unwrap();
        vault.put("ns", "gardé", b"1").unwrap();
        // Le fichier temporaire ne peut plus se créer : un dossier à sa place.
        let blocker = dir.path().join("auro.vault.tmp");
        fs::create_dir(&blocker).unwrap();
        assert!(vault.put("ns", "neuf", b"2").is_err());
        assert_eq!(vault.get("ns", "neuf").unwrap(), None);
        assert!(vault.delete("ns", "gardé").is_err());
        assert_eq!(
            vault.get("ns", "gardé").unwrap().as_deref(),
            Some(&b"1"[..])
        );
        fs::remove_dir(&blocker).unwrap();
        let reopened = FileVault::open(&path, &KEY).unwrap();
        assert_eq!(reopened.ids("ns").unwrap(), ["gardé"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_vault_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.vault");
        FileVault::open(&path, &KEY)
            .unwrap()
            .put("ns", "id", b"x")
            .unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
