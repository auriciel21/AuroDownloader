//! Banc de reprise des extractions d'archives (SPEC §7.28, phase 10, étape 3, lot 1d) :
//! `aurod` télécharge cinq archives (ZIP compressé, ZIP stocké à dossier de tête unique,
//! TAR compressé par gzip, 7z, fichier compressé seul), puis les extrait encore et encore,
//! deux à la fois, ralenties (`--extract-pace-ms`). `aurod` est tué à un instant aléatoire
//! (`TerminateProcess` sous Windows, `SIGKILL` ailleurs), pendant l'écriture dans le dossier
//! temporaire, le renommage ou la fin, puis relancé ; un cycle sur cinq se termine par un
//! arrêt demandé (`engine.shutdown`), et une extraction est parfois annulée avant l'arrêt.
//!
//! Après chaque arrêt, moteur arrêté, le banc vérifie : aucune extraction en échec ; une
//! extraction finie a son résultat entier et juste (comparé à son archive, fichier par
//! fichier, octet par octet), sans dossier temporaire ; un dossier temporaire n'existe que
//! pour une extraction en cours ou en train d'être nommée ; un nom final n'existe que pour
//! une extraction finie ou dont le renommage est fait, et il est toujours entier (jamais un
//! résultat partiel) ; un nom réservé ne l'est que par une extraction en train d'être
//! nommée. Chaque résultat vérifié est ensuite effacé, et l'archive extraite de nouveau. À
//! la fin, le dossier ne contient plus que les cinq archives, intactes, et aucun nom n'est
//! réservé.
//!
//! Second banc (lot 3) : les mêmes archives, ajoutées sans dossier, sont extraites par une
//! règle (action `extract`, archive mise à la corbeille d'essai d'`AURO_FAKE_TRASH`) pendant
//! la fin de leur tâche (`post_processing`) ; `aurod` est tué pendant le téléchargement,
//! l'extraction, le renommage ou la corbeille. Après chaque arrêt : jamais de résultat
//! partiel ni de second résultat pour une même archive ; une tâche terminée a son résultat
//! entier et juste, et son archive dans la corbeille (jamais dans les deux, jamais perdue) ;
//! puis le banc vérifie, efface et relance la tâche (`task.restart`).
//!
//! Troisième banc (lot 5) : le premier, les archives enregistrées dans des documents
//! (`--fake-documents`, comme l'hôte Android) : chaque extraction s'écrit dans le dossier
//! d'attente, puis se copie dans un dossier caché de l'arborescence, renommé à la fin ;
//! `aurod` est tué pendant l'écriture, la copie ou le renommage. Après chaque arrêt : jamais
//! de résultat partiel sous un nom final, un dossier caché ou temporaire seulement pour une
//! extraction en cours, un résultat renommé avant l'arrêt entier et juste.
//!
//! Réglages, par variables d'environnement :
//! - `AURO_CRASH_CYCLES` : lancements d'`aurod` (défaut 8) ;
//! - `AURO_CRASH_SIZE` : octets extraits de chaque archive (défaut 4 Mio) ;
//! - `AURO_CRASH_SECONDS` : durée visée d'une extraction sans arrêt (défaut 2) ;
//! - `AURO_CRASH_SEED` : graine du hasard, affichée au départ pour rejouer un échec.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auro_engine::export::FolderHost;
use auro_engine::store::extractions::{self, ExtractState, Extraction};
use auro_engine::testing::{Server, archives, content_range, serve_bytes};
use serde_json::{Value, json};

const MIB: u64 = 1024 * 1024;
/// Morceau d'écriture d'une extraction (`extract::CHUNK`) : une pause après chacun.
const CHUNK: u64 = 256 * 1024;
/// Préfixe des dossiers temporaires (`extract::STAGING_PREFIX`).
const STAGING: &str = ".auro-extract-";

/// Générateur pseudo-aléatoire xorshift64* : reproductible à partir de sa graine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .map(|v| {
            v.parse()
                .unwrap_or_else(|_| panic!("{name} : nombre attendu, reçu {v:?}"))
        })
        .unwrap_or(default)
}

/// Connexion synchrone au point d'accès local.
#[cfg(windows)]
fn open(endpoint: &str) -> std::io::Result<(Box<dyn std::io::Read>, Box<dyn Write>)> {
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(endpoint)?;
    Ok((Box::new(pipe.try_clone()?), Box::new(pipe)))
}

#[cfg(unix)]
fn open(endpoint: &str) -> std::io::Result<(Box<dyn std::io::Read>, Box<dyn Write>)> {
    let stream = std::os::unix::net::UnixStream::connect(endpoint)?;
    Ok((Box::new(stream.try_clone()?), Box::new(stream)))
}

/// Un appel du protocole, sur une connexion neuve ; `None` si le moteur ne répond pas.
fn call(endpoint: &str, method: &str, params: Value) -> Option<Value> {
    let (read, mut write) = open(endpoint).ok()?;
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    writeln!(write, "{request}").ok()?;
    let mut lines = BufReader::new(read).lines();
    loop {
        let message: Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
        if message["id"] == 1 {
            if let Some(error) = message.get("error") {
                panic!("{method} refusé : {error}");
            }
            return Some(message["result"].clone());
        }
    }
}

/// Résultat attendu d'une extraction : un dossier (chemins relatifs ; `None` pour un
/// dossier) ou un fichier seul.
#[derive(Debug, PartialEq)]
enum Expected {
    Tree(BTreeMap<String, Option<Vec<u8>>>),
    File(Vec<u8>),
}

/// Arborescence attendue de `files` (chemins de l'archive), `strip` retiré en tête : chaque
/// dossier parent y figure.
fn tree_of(files: &[(String, Vec<u8>)], strip: &str) -> Expected {
    let mut tree = BTreeMap::new();
    for (path, content) in files {
        let path = path.strip_prefix(strip).expect("dossier de tête");
        if path.is_empty() {
            continue;
        }
        let (path, content) = match path.strip_suffix('/') {
            Some(dir) => (dir, None),
            None => (path, Some(content.clone())),
        };
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            tree.insert(path[..at + slash].to_owned(), None);
            at += slash + 1;
        }
        tree.insert(path.to_owned(), content);
    }
    Expected::Tree(tree)
}

/// Ce que contient `path` : son arborescence, ou le fichier seul.
fn read_result(path: &Path) -> Expected {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                out.insert(rel, None);
                walk(root, &path, out);
            } else {
                out.insert(rel, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    if path.is_dir() {
        let mut tree = BTreeMap::new();
        walk(path, path, &mut tree);
        Expected::Tree(tree)
    } else {
        Expected::File(std::fs::read(path).unwrap())
    }
}

/// Résumé lisible d'une différence (les contenus sont longs).
fn describe(e: &Expected) -> String {
    match e {
        Expected::File(bytes) => format!("fichier de {} octets", bytes.len()),
        Expected::Tree(tree) => tree
            .iter()
            .map(|(k, v)| match v {
                Some(b) => format!("{k} ({} octets)", b.len()),
                None => format!("{k}/"),
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Une archive servie, téléchargée par une tâche, et son résultat attendu.
struct Archive {
    name: &'static str,
    bytes: Vec<u8>,
    expected: Expected,
}

/// Contenu d'un fichier de l'archive : octets du fichier servi de référence, pris à un
/// décalage propre à chaque fichier.
fn piece(index: u64, len: u64) -> Vec<u8> {
    content_range(index * 7_919 * 1_024 + index, len as usize)
}

/// Les fichiers d'une archive, empruntés pour les fabricants de `testing::archives`.
fn view(files: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    files
        .iter()
        .map(|(n, c)| (n.as_str(), c.as_slice()))
        .collect()
}

fn archives_of(size: u64) -> Vec<Archive> {
    let half = size / 2;
    let third = size / 3;
    let owned = |files: &[(&str, Vec<u8>)]| -> Vec<(String, Vec<u8>)> {
        files
            .iter()
            .map(|(n, c)| (n.to_string(), c.clone()))
            .collect()
    };

    let photos = owned(&[
        ("a.bin", piece(1, half)),
        ("sous/b.bin", piece(2, size - half - 1_000)),
        ("c.txt", piece(3, 1_000)),
        ("vide/", Vec::new()),
    ]);
    let projet = owned(&[
        ("projet/", Vec::new()),
        ("projet/doc.bin", piece(4, half)),
        ("projet/src/x.bin", piece(5, size - half - 500)),
        ("projet/LISEZMOI.txt", piece(6, 500)),
    ]);
    let sources = owned(&[
        ("lib/m.bin", piece(7, half)),
        ("n.bin", piece(8, size - half)),
    ]);
    let musique = owned(&[
        ("p1.bin", piece(9, third)),
        ("album/", Vec::new()),
        ("album/p2.bin", piece(10, third)),
        ("album/p3.bin", piece(11, size - 2 * third)),
    ]);
    let journal = piece(12, size);
    vec![
        Archive {
            name: "photos.zip",
            bytes: archives::zip(&view(&photos), true),
            expected: tree_of(&photos, ""),
        },
        Archive {
            name: "projet.zip",
            bytes: archives::zip(&view(&projet), false),
            expected: tree_of(&projet, "projet/"),
        },
        Archive {
            name: "sources.tar.gz",
            bytes: archives::tar_gz(&view(&sources)),
            expected: tree_of(&sources, ""),
        },
        Archive {
            name: "musique.7z",
            bytes: archives::seven_z_stored(&view(&musique)),
            expected: tree_of(&musique, ""),
        },
        Archive {
            name: "journal.log.gz",
            bytes: archives::gz(&journal),
            expected: Expected::File(journal),
        },
    ]
}

/// Une archive téléchargée et son extraction en cours, s'il y en a une.
struct Slot {
    archive: usize,
    task_id: String,
    pending: Option<String>,
}

#[derive(Default)]
struct Counts {
    started: u64,
    verified: u64,
    interrupted: u64,
    canceled: u64,
    /// Arrêts brutaux pendant l'écriture (`running`, dossier temporaire présent).
    writing: u64,
    /// Arrêts entre la réservation du nom et le renommage (`committing`, nom absent).
    unrenamed: u64,
    /// Arrêts entre le renommage et la fin enregistrée (`committing`, nom présent).
    renamed: u64,
    /// Archives dans des documents : arrêts pendant la copie dans l'arborescence.
    copying: u64,
}

struct Bench {
    dir: tempfile::TempDir,
    downloads: PathBuf,
    /// Corbeille d'essai (`AURO_FAKE_TRASH`) : jamais celle de l'utilisateur.
    trash: PathBuf,
    db: PathBuf,
    endpoint: String,
    log: PathBuf,
    pace_ms: u64,
    archives: Vec<Archive>,
    slots: Vec<Slot>,
    /// Extractions annulées par le banc : seules celles-ci peuvent finir `canceled`.
    canceled: HashSet<String>,
    counts: Counts,
    /// Archives dans des documents (troisième banc) : le dossier de `--fake-documents` ;
    /// `downloads` est alors le dossier `Archives` de son arborescence.
    documents: Option<PathBuf>,
}

impl Bench {
    fn new(size: u64, pace_ms: u64) -> Self {
        Self::with(size, pace_ms, false)
    }

    fn with(size: u64, pace_ms: u64, in_documents: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let documents = in_documents.then(|| dir.path().join("hote"));
        let downloads = match &documents {
            Some(host) => host.join("documents").join("Archives"),
            None => dir.path().join("dl"),
        };
        std::fs::create_dir_all(&downloads).unwrap();
        let endpoint = if cfg!(windows) {
            format!(
                r"\\.\pipe\aurodownloader-banc-{}",
                auro_engine::store::new_id()
            )
        } else {
            dir.path().join("aurod.sock").to_string_lossy().into_owned()
        };
        Bench {
            trash: dir.path().join("corbeille"),
            db: dir.path().join("auro.db"),
            log: dir.path().join("aurod.log"),
            downloads,
            endpoint,
            pace_ms,
            dir,
            archives: archives_of(size),
            slots: Vec::new(),
            canceled: HashSet::new(),
            counts: Counts::default(),
            documents,
        }
    }

    /// Dossier des dossiers temporaires : celui des archives, ou le dossier d'attente.
    fn staging_dir(&self) -> PathBuf {
        match &self.documents {
            Some(host) => host.join("attente"),
            None => self.downloads.clone(),
        }
    }

    /// Le résultat nommé d'une extraction (noté dès `committing`).
    fn result_of(&self, row: &Extraction) -> Option<PathBuf> {
        if row.in_documents() {
            row.dest_name.as_ref().map(|n| self.downloads.join(n))
        } else {
            row.result_path()
        }
    }

    /// Lance `aurod` et attend qu'il réponde (la reprise des extractions est faite avant).
    fn start(&self) -> Child {
        let log = File::options()
            .create(true)
            .append(true)
            .open(&self.log)
            .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_aurod"))
            .arg("--db")
            .arg(&self.db)
            .args(["--endpoint", &self.endpoint])
            .args(["--extract-pace-ms", &self.pace_ms.to_string()])
            .args(
                self.documents
                    .iter()
                    .flat_map(|host| [std::ffi::OsStr::new("--fake-documents"), host.as_os_str()]),
            )
            .env(auro_engine::recycle::FAKE_ENV, &self.trash)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while call(&self.endpoint, "sync.snapshot", json!({})).is_none() {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("aurod s'est arrêté ({status})\n{}", self.log_tail());
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "aurod ne répond pas\n{}",
                self.log_tail()
            );
            thread::sleep(Duration::from_millis(20));
        }
        child
    }

    /// Télécharge les archives, sans arrêt : seules les extractions sont mises à l'épreuve.
    fn download(&mut self, servers: &[Server]) {
        let mut child = self.start();
        let dest = self.downloads.to_string_lossy().into_owned();
        for (i, (archive, server)) in self.archives.iter().zip(servers).enumerate() {
            let url = server.url(&format!("/{}", archive.name));
            let params = if self.documents.is_some() {
                json!({
                    "sources": [{"url": url}],
                    "destTree": FolderHost::tree("Archives"),
                    "destLabel": "Carte SD › Archives",
                })
            } else {
                json!({"sources": [{"url": url}], "destDir": dest})
            };
            let added = call(&self.endpoint, "task.add", params).expect("task.add");
            self.slots.push(Slot {
                archive: i,
                task_id: added["taskId"].as_str().unwrap().to_owned(),
                pending: None,
            });
        }
        let start = Instant::now();
        loop {
            let snapshot = call(&self.endpoint, "sync.snapshot", json!({})).expect("moteur");
            let tasks = snapshot["tasks"].as_array().unwrap();
            assert!(
                tasks.iter().all(|t| t["state"] != "failed"),
                "téléchargement en échec : {tasks:?}"
            );
            if tasks.iter().all(|t| t["state"] == "completed") {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "téléchargements trop longs\n{}",
                self.log_tail()
            );
            thread::sleep(Duration::from_millis(50));
        }
        self.shutdown(&mut child);
        for slot in &self.slots {
            let archive = &self.archives[slot.archive];
            let bytes = std::fs::read(self.downloads.join(archive.name)).unwrap();
            assert!(
                bytes == archive.bytes,
                "archive {} téléchargée",
                archive.name
            );
        }
    }

    /// Lance une extraction de chaque archive qui n'en a pas en cours, parmi celles que
    /// `wanted` retient.
    fn top_up(&mut self, wanted: impl Fn(usize) -> bool) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.pending.is_some() || !wanted(i) {
                continue;
            }
            let started = call(
                &self.endpoint,
                "extract.start",
                json!({"taskId": slot.task_id}),
            )
            .expect("extract.start");
            slot.pending = Some(started["extractId"].as_str().unwrap().to_owned());
            self.counts.started += 1;
        }
    }

    /// Annule une extraction au hasard (en attente, en cours ou déjà finie).
    fn cancel_one(&mut self, rng: &mut Rng) {
        let pending: Vec<String> = self
            .slots
            .iter()
            .filter_map(|s| s.pending.clone())
            .collect();
        if pending.is_empty() {
            return;
        }
        let id = pending[rng.below(pending.len() as u64) as usize].clone();
        call(&self.endpoint, "extract.cancel", json!({"extractId": id})).expect("extract.cancel");
        self.canceled.insert(id);
    }

    /// Moteur en marche : solde les extractions finies (absentes d'`extract.list`) ; rend
    /// les archives soldées et l'état de fin de leur extraction.
    fn settle_finished(&mut self) -> Vec<(usize, ExtractState)> {
        let mut settled = Vec::new();
        let list = call(&self.endpoint, "extract.list", json!({})).expect("extract.list");
        let unfinished: HashSet<String> = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["extractId"].as_str().unwrap().to_owned())
            .collect();
        let conn = auro_engine::store::open(&self.db).unwrap();
        for i in 0..self.slots.len() {
            let Some(id) = self.slots[i].pending.clone() else {
                continue;
            };
            if unfinished.contains(&id) {
                continue;
            }
            let row = extractions::get(&conn, &id).unwrap().expect("extraction");
            assert!(
                row.state.is_final(),
                "{id} absente de la liste, {:?}",
                row.state
            );
            self.settle(i, &row);
            settled.push((i, row.state));
        }
        settled
    }

    /// Une extraction finie : résultat vérifié puis effacé, ou arrêt compté. L'archive
    /// pourra être extraite de nouveau.
    fn settle(&mut self, slot: usize, row: &Extraction) {
        assert!(
            !row.staging_path().exists(),
            "{} finie {:?}, dossier temporaire laissé",
            row.id,
            row.state
        );
        assert!(
            !self.downloads.join(&row.staging).exists(),
            "{} finie {:?}, dossier caché laissé",
            row.id,
            row.state
        );
        match row.state {
            ExtractState::Done => {
                let path = self.result_of(row).expect("nom du résultat");
                self.compare(slot, &path, &row.id);
                if path.is_dir() {
                    std::fs::remove_dir_all(&path).unwrap();
                } else {
                    std::fs::remove_file(&path).unwrap();
                }
                self.counts.verified += 1;
            }
            ExtractState::Interrupted => self.counts.interrupted += 1,
            ExtractState::Canceled => {
                assert!(
                    self.canceled.contains(&row.id),
                    "{} annulée sans demande",
                    row.id
                );
                self.counts.canceled += 1;
            }
            other => panic!(
                "extraction {} {other:?} : {:?}\n{}",
                row.id,
                row.error,
                self.log_tail()
            ),
        }
        if let Some(path) = self
            .result_of(row)
            .filter(|_| row.state != ExtractState::Done)
        {
            assert!(
                !path.exists(),
                "{} {:?} : nom final pris",
                row.id,
                row.state
            );
        }
        self.slots[slot].pending = None;
    }

    /// Le résultat à `path` est celui de l'archive de `slot`, entier.
    fn compare(&self, slot: usize, path: &Path, id: &str) {
        let expected = &self.archives[self.slots[slot].archive].expected;
        let actual = read_result(path);
        assert!(
            &actual == expected,
            "{id} : résultat {:?} différent\nlu : {}\nattendu : {}",
            path.file_name(),
            describe(&actual),
            describe(expected)
        );
    }

    /// Moteur arrêté : contrôle complet du journal, des noms réservés et du dossier.
    fn check(&mut self) {
        let conn = auro_engine::store::open(&self.db).unwrap();
        let mut allowed: HashSet<String> =
            self.archives.iter().map(|a| a.name.to_owned()).collect();
        // Dossiers temporaires permis (dans `allowed` sans documents).
        let mut temporary: HashSet<String> = HashSet::new();
        let mut committing = HashSet::new();
        for i in 0..self.slots.len() {
            let Some(id) = self.slots[i].pending.clone() else {
                continue;
            };
            let row = extractions::get(&conn, &id).unwrap().expect("extraction");
            if row.state.is_final() {
                self.settle(i, &row);
                continue;
            }
            let staging = row.staging_path();
            match row.state {
                ExtractState::Queued => {
                    assert!(!staging.exists(), "{id} en attente, dossier temporaire");
                }
                ExtractState::Running => {
                    if staging.exists() {
                        self.counts.writing += 1;
                    }
                }
                ExtractState::Committing if row.in_documents() => {
                    // Copie dans l'arborescence : dossier caché, puis nom noté et pris.
                    let hidden = self.downloads.join(&row.staging);
                    match self.result_of(&row) {
                        Some(path) if path.exists() && !hidden.exists() => {
                            self.compare(i, &path, &id);
                            allowed.insert(path.file_name().unwrap().to_string_lossy().into());
                            self.counts.renamed += 1;
                        }
                        _ => self.counts.copying += 1,
                    }
                    if hidden.exists() {
                        allowed.insert(row.staging.clone());
                    }
                }
                ExtractState::Committing => {
                    committing.insert(id.clone());
                    let path = row.result_path().expect("nom réservé");
                    if path.exists() {
                        // Renommage fait : le résultat est entier, le dossier temporaire
                        // vide ou effacé ; la reprise finira l'extraction.
                        self.compare(i, &path, &id);
                        if let Ok(mut left) = std::fs::read_dir(&staging) {
                            assert!(left.next().is_none(), "{id} renommée, dossier plein");
                        }
                        allowed.insert(path.file_name().unwrap().to_string_lossy().into());
                        self.counts.renamed += 1;
                    } else {
                        self.counts.unrenamed += 1;
                    }
                }
                _ => unreachable!(),
            }
            if staging.exists() {
                let name = staging.file_name().unwrap().to_string_lossy().into_owned();
                assert!(name.starts_with(STAGING), "dossier temporaire {name}");
                temporary.insert(name);
            }
        }
        if self.documents.is_some() {
            // Le dossier d'attente : seulement les dossiers temporaires des extractions en
            // cours (les téléchargements sont finis et copiés).
            let staging_dir = self.staging_dir();
            if staging_dir.exists() {
                let strays: Vec<String> = std::fs::read_dir(&staging_dir)
                    .unwrap()
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .filter(|n| !temporary.contains(n))
                    .collect();
                assert!(
                    strays.is_empty(),
                    "en trop dans le dossier d'attente : {strays:?}\n{}",
                    self.log_tail()
                );
            }
        } else {
            allowed.extend(temporary);
        }
        // Un nom réservé ne l'est que par une extraction en train d'être nommée (les
        // téléchargements sont finis).
        let mut stmt = conn.prepare("SELECT task_id FROM name_claims").unwrap();
        let owners: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for owner in owners {
            assert!(
                committing.contains(&owner),
                "nom réservé par {owner}, qui n'est pas en train d'être nommée"
            );
        }
        // Rien d'autre dans le dossier : ni dossier temporaire orphelin, ni résultat partiel.
        let mut strays: Vec<String> = std::fs::read_dir(&self.downloads)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !allowed.contains(n))
            .collect();
        strays.sort();
        assert!(
            strays.is_empty(),
            "en trop : {strays:?}\n{}",
            self.log_tail()
        );
    }

    /// Arrêt demandé : `aurod` doit tout enregistrer et se terminer de lui-même.
    fn shutdown(&self, child: &mut Child) {
        call(&self.endpoint, "engine.shutdown", json!({})).expect("engine.shutdown");
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "aurod : {status}\n{}", self.log_tail());
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "aurod ne s'arrête pas\n{}",
                self.log_tail()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn log_tail(&self) -> String {
        let text = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(8)..].join("\n")
    }
}

/// Cycles, taille, durée visée et graine du banc (variables d'environnement).
fn settings() -> (u64, u64, f64, u64) {
    let cycles = env_f64("AURO_CRASH_CYCLES", 8.0) as u64;
    let size = env_f64("AURO_CRASH_SIZE", (4 * MIB) as f64) as u64;
    let seconds = env_f64("AURO_CRASH_SECONDS", 2.0);
    let seed = std::env::var("AURO_CRASH_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64
                | 1
        });
    (cycles, size, seconds, seed)
}

#[test]
fn killed_engine_never_leaves_a_partial_extraction() {
    on_demand(false);
}

/// Troisième banc (lot 5) : archives dans des documents.
#[test]
fn killed_engine_never_leaves_a_partial_extraction_in_documents() {
    on_demand(true);
}

/// Le banc des extractions à la demande, archives dans un dossier ou dans des documents.
fn on_demand(in_documents: bool) {
    let (cycles, size, seconds, seed) = settings();
    let where_ = if in_documents { " (documents)" } else { "" };
    eprintln!(
        "banc de reprise des extractions{where_} : {cycles} cycles, 5 archives de {size} \
         octets, {seconds} s, graine {seed}"
    );

    let chunks = size.div_ceil(CHUNK).max(1);
    let pace_ms = ((seconds * 1000.0) as u64 / chunks).max(1);
    let mut bench = Bench::with(size, pace_ms, in_documents);
    let servers: Vec<Server> = bench
        .archives
        .iter()
        .map(|a| serve_bytes(a.bytes.clone(), true).0)
        .collect();
    bench.download(&servers);

    let mut rng = Rng(seed);
    // Cinq archives, deux à la fois : la file dure à peu près trois extractions.
    let horizon_ms = (seconds * 3_000.0) as u64;
    let (mut kills, mut shutdowns) = (0, 0);
    for cycle in 0..cycles {
        let mut child = bench.start();
        bench.settle_finished();
        bench.top_up(|_| true);
        let wait = rng.below(horizon_ms);
        if rng.below(4) == 0 {
            thread::sleep(Duration::from_millis(wait / 2));
            bench.cancel_one(&mut rng);
            thread::sleep(Duration::from_millis(wait - wait / 2));
        } else {
            thread::sleep(Duration::from_millis(wait));
        }
        if cycle % 5 == 4 {
            bench.shutdown(&mut child);
            shutdowns += 1;
        } else {
            // Déjà terminé si une erreur l'a arrêté : le contrôle le dira.
            let _ = child.kill();
            child.wait().unwrap();
            kills += 1;
        }
        bench.check();
    }

    // Fin : sans arrêt, chaque archive est extraite jusqu'au bout au moins une fois ; une
    // extraction laissée par le dernier arrêt est reprise ou relancée.
    let mut child = bench.start();
    let start = Instant::now();
    let mut extracted = vec![false; bench.slots.len()];
    loop {
        for (i, state) in bench.settle_finished() {
            assert!(
                matches!(state, ExtractState::Done | ExtractState::Interrupted),
                "fin sans arrêt : {state:?}"
            );
            if state == ExtractState::Done {
                extracted[i] = true;
            }
        }
        if extracted.iter().all(|&e| e) {
            break;
        }
        bench.top_up(|i| !extracted[i]);
        assert!(
            start.elapsed() < Duration::from_secs_f64(60.0 + seconds * 20.0),
            "extractions inachevées\n{}",
            bench.log_tail()
        );
        thread::sleep(Duration::from_millis(100));
    }
    bench.shutdown(&mut child);
    bench.check();

    // Le dossier ne contient plus que les archives, intactes ; aucun nom n'est réservé.
    let mut left: Vec<String> = std::fs::read_dir(&bench.downloads)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let mut names: Vec<String> = bench.archives.iter().map(|a| a.name.to_owned()).collect();
    names.sort();
    assert_eq!(left, names, "dossier à la fin");
    if in_documents && bench.staging_dir().exists() {
        let staged: Vec<_> = std::fs::read_dir(bench.staging_dir()).unwrap().collect();
        assert!(staged.is_empty(), "dossier d'attente à la fin : {staged:?}");
    }
    for archive in &bench.archives {
        let bytes = std::fs::read(bench.downloads.join(archive.name)).unwrap();
        assert!(bytes == archive.bytes, "archive {} modifiée", archive.name);
    }
    let conn = auro_engine::store::open(&bench.db).unwrap();
    let claims: i64 = conn
        .query_row("SELECT COUNT(*) FROM name_claims", [], |r| r.get(0))
        .unwrap();
    assert_eq!(claims, 0, "noms encore réservés");

    let c = &bench.counts;
    eprintln!(
        "{kills} arrêts brutaux, {shutdowns} arrêts demandés, {} extractions lancées, {} \
         résultats vérifiés fichier par fichier, {} interrompues, {} annulées ; arrêts \
         brutaux pendant l'écriture : {}, entre la réservation du nom et le renommage : {}, \
         pendant la copie dans l'arborescence : {}, entre le renommage et la fin : {} \
         (dossier {})",
        c.started,
        c.verified,
        c.interrupted,
        c.canceled,
        c.writing,
        c.unrenamed,
        c.copying,
        c.renamed,
        bench.dir.path().display()
    );
    assert!(c.verified >= bench.slots.len() as u64);
    assert_eq!(
        c.started,
        c.verified + c.interrupted + c.canceled,
        "extractions non soldées"
    );
    // Sur un banc assez long, des arrêts tombent forcément pendant l'écriture.
    assert!(
        cycles < 50 || c.writing > 0,
        "aucun arrêt pendant une extraction"
    );
}

/// Ce que le second banc a constaté.
#[derive(Default)]
struct RuleCounts {
    /// Tâches terminées vérifiées (résultat, corbeille), puis relancées.
    verified: u64,
    /// Arrêts constatés pendant le téléchargement d'une archive.
    downloading: u64,
    /// Arrêts constatés pendant la fin d'une tâche (extraction, renommage, corbeille).
    finishing: u64,
    /// Arrêts brutaux pendant l'écriture d'une extraction par une règle (dossier
    /// temporaire présent) : interrompue au démarrage suivant, puis refaite.
    writing: u64,
    /// Arrêts entre la réservation du nom final et la fin enregistrée.
    committing: u64,
    /// Archive déjà dans la corbeille quand l'arrêt a empêché de le noter : la relance
    /// dit `trashError` (fichier introuvable), sans rien perdre.
    trash_unnoted: u64,
}

impl Bench {
    /// Moteur en marche : relance les tâches vérifiées (`again`) ; l'archive sera
    /// téléchargée et extraite de nouveau par la règle.
    fn restart_verified(&mut self, again: &mut [bool]) {
        for (slot, again) in self.slots.iter().zip(again.iter_mut()) {
            if !*again {
                continue;
            }
            call(
                &self.endpoint,
                "task.restart",
                json!({"taskIds": [slot.task_id], "deleteFiles": true}),
            )
            .expect("task.restart");
            *again = false;
        }
    }

    /// Moteur arrêté : contrôle des tâches à règle, de leurs extractions, du dossier et de
    /// la corbeille. Une tâche terminée est vérifiée, puis son résultat et son archive mise
    /// à la corbeille sont effacés ; `again` la désigne pour une relance.
    fn check_rules(&mut self, counts: &mut RuleCounts, again: &mut [bool]) {
        let conn = auro_engine::store::open(&self.db).unwrap();
        let mut allowed: HashSet<String> = HashSet::new();
        let mut claimers: HashSet<String> = HashSet::new();
        for i in 0..self.slots.len() {
            let archive = &self.archives[self.slots[i].archive];
            let task_id = self.slots[i].task_id.clone();
            let state: String = conn
                .query_row("SELECT state FROM tasks WHERE id = ?1", [&task_id], |r| {
                    r.get(0)
                })
                .unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM extractions WHERE task_id = ?1 AND origin = 'rule'
                     ORDER BY created_at, rowid",
                )
                .unwrap();
            let ids: Vec<String> = stmt
                .query_map([&task_id], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let rows: Vec<Extraction> = ids
                .iter()
                .map(|id| extractions::get(&conn, id).unwrap().expect("extraction"))
                .collect();
            // Une seule extraction finie (sa fin la reprend), jamais en échec ni refusée.
            let mut done = None;
            for row in &rows {
                match row.state {
                    ExtractState::Done => {
                        assert!(done.is_none(), "{task_id} : deux extractions finies");
                        done = Some(row);
                    }
                    ExtractState::Interrupted => {}
                    ExtractState::Running | ExtractState::Queued => {
                        if row.staging_path().exists() {
                            counts.writing += 1;
                        }
                        allowed.insert(file_name(&row.staging_path()));
                    }
                    ExtractState::Committing => {
                        counts.committing += 1;
                        claimers.insert(row.id.clone());
                        allowed.insert(file_name(&row.staging_path()));
                        if let Some(path) = row.result_path().filter(|p| p.exists()) {
                            // Renommage fait : entier ; la reprise finira l'extraction.
                            self.compare(i, &path, &row.id);
                            allowed.insert(file_name(&path));
                        }
                    }
                    other => panic!(
                        "{task_id} : extraction {} {other:?} : {:?}\n{}",
                        row.id,
                        row.error,
                        self.log_tail()
                    ),
                }
            }
            if let Some(row) = done {
                let path = row.result_path().expect("nom du résultat");
                assert!(path.exists(), "{} finie, résultat absent", row.id);
                assert!(
                    !row.staging_path().exists(),
                    "{} finie, dossier laissé",
                    row.id
                );
                self.compare(i, &path, &row.id);
                allowed.insert(file_name(&path));
            }
            let in_downloads = self.downloads.join(archive.name).exists();
            let in_trash = self.trash.join(archive.name).exists();
            assert!(
                !(in_downloads && in_trash),
                "{} : dans le dossier et dans la corbeille",
                archive.name
            );
            if in_trash {
                assert!(
                    done.is_some(),
                    "{} à la corbeille avant son extraction",
                    archive.name
                );
                let bytes = std::fs::read(self.trash.join(archive.name)).unwrap();
                assert!(
                    bytes == archive.bytes,
                    "{} abîmée dans la corbeille",
                    archive.name
                );
            }
            match state.as_str() {
                "completed" => {
                    let row = done.unwrap_or_else(|| {
                        panic!(
                            "{task_id} terminée sans extraction finie\n{}",
                            self.log_tail()
                        )
                    });
                    assert!(
                        in_trash,
                        "{} terminée, archive pas à la corbeille",
                        archive.name
                    );
                    let report = row.report.clone().unwrap_or_default();
                    if report["trashed"] != true {
                        assert!(
                            report["trashError"].is_string(),
                            "{} : corbeille non notée : {report}",
                            row.id
                        );
                        counts.trash_unnoted += 1;
                    }
                    let path = row.result_path().unwrap();
                    if path.is_dir() {
                        std::fs::remove_dir_all(&path).unwrap();
                    } else {
                        std::fs::remove_file(&path).unwrap();
                    }
                    std::fs::remove_file(self.trash.join(archive.name)).unwrap();
                    allowed.remove(&file_name(&path));
                    counts.verified += 1;
                    again[i] = true;
                }
                "post_processing" => {
                    counts.finishing += 1;
                    claimers.insert(task_id.clone());
                    assert!(
                        in_downloads || in_trash,
                        "{} : archive perdue pendant la fin",
                        archive.name
                    );
                    allowed.insert(archive.name.to_owned());
                }
                "failed" | "canceled" => {
                    panic!("{task_id} {state} : {}\n{}", archive.name, self.log_tail())
                }
                _ => {
                    // Téléchargement en cours ou à reprendre : l'archive est encore un `.part`.
                    counts.downloading += 1;
                    claimers.insert(task_id.clone());
                    assert!(
                        done.is_none(),
                        "{task_id} {state} avec une extraction finie"
                    );
                    allowed.insert(archive.name.to_owned());
                    allowed.insert(format!("{}.part", archive.name));
                }
            }
        }
        // Un nom réservé ne l'est que par une tâche pas encore terminée ou une extraction en
        // train d'être nommée.
        let mut stmt = conn.prepare("SELECT task_id FROM name_claims").unwrap();
        let owners: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for owner in owners {
            assert!(claimers.contains(&owner), "nom réservé par {owner}");
        }
        // Rien d'autre : ni résultat partiel ou en double, ni dossier temporaire orphelin.
        let mut strays: Vec<String> = std::fs::read_dir(&self.downloads)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !allowed.contains(n))
            .collect();
        strays.sort();
        assert!(
            strays.is_empty(),
            "en trop : {strays:?}\n{}",
            self.log_tail()
        );
        // Corbeille : seulement les archives des tâches pas encore vérifiées.
        if let Ok(entries) = std::fs::read_dir(&self.trash) {
            for entry in entries {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    self.archives.iter().any(|a| a.name == name),
                    "corbeille : {name} en trop"
                );
            }
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn killed_engine_never_leaves_a_rule_extraction_half_done() {
    let (cycles, size, seconds, seed) = settings();
    eprintln!(
        "banc de reprise des extractions par une règle : {cycles} cycles, 5 archives de \
         {size} octets, {seconds} s, graine {seed}"
    );
    let chunks = size.div_ceil(CHUNK).max(1);
    let pace_ms = ((seconds * 1000.0) as u64 / chunks).max(1);
    let mut bench = Bench::new(size, pace_ms);
    let servers: Vec<Server> = bench
        .archives
        .iter()
        .map(|a| serve_bytes(a.bytes.clone(), true).0)
        .collect();

    // La règle, le dossier des téléchargements, puis les tâches ajoutées sans dossier.
    let mut child = bench.start();
    let dest = bench.downloads.to_string_lossy().into_owned();
    call(
        &bench.endpoint,
        "settings.set",
        json!({"values": {"downloads.dir": dest}}),
    )
    .expect("settings.set");
    call(
        &bench.endpoint,
        "rules.set",
        json!({"rules": [{
            "name": "Archives",
            "enabled": true,
            "match": {"categories": ["compressed"]},
            "actions": {"extract": {"trash": true}},
        }]}),
    )
    .expect("rules.set");
    for (i, (archive, server)) in bench.archives.iter().zip(&servers).enumerate() {
        let url = server.url(&format!("/{}", archive.name));
        let added = call(
            &bench.endpoint,
            "task.add",
            json!({"sources": [{"url": url}]}),
        )
        .expect("task.add");
        bench.slots.push(Slot {
            archive: i,
            task_id: added["taskId"].as_str().unwrap().to_owned(),
            pending: None,
        });
    }
    bench.shutdown(&mut child);

    let mut rng = Rng(seed);
    let mut counts = RuleCounts::default();
    let mut again = vec![false; bench.slots.len()];
    let horizon_ms = (seconds * 3_000.0) as u64;
    let (mut kills, mut shutdowns) = (0, 0);
    for cycle in 0..cycles {
        let mut child = bench.start();
        bench.restart_verified(&mut again);
        thread::sleep(Duration::from_millis(rng.below(horizon_ms)));
        if cycle % 5 == 4 {
            bench.shutdown(&mut child);
            shutdowns += 1;
        } else {
            let _ = child.kill();
            child.wait().unwrap();
            kills += 1;
        }
        bench.check_rules(&mut counts, &mut again);
    }

    // Fin : sans arrêt, chaque tâche se termine, extraite et mise à la corbeille.
    let mut child = bench.start();
    bench.restart_verified(&mut again);
    let start = Instant::now();
    loop {
        let snapshot = call(&bench.endpoint, "sync.snapshot", json!({})).expect("moteur");
        let tasks = snapshot["tasks"].as_array().unwrap();
        assert!(
            tasks.iter().all(|t| t["state"] != "failed"),
            "tâche en échec : {tasks:?}\n{}",
            bench.log_tail()
        );
        if tasks.iter().all(|t| t["state"] == "completed") {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs_f64(60.0 + seconds * 20.0),
            "tâches inachevées\n{}",
            bench.log_tail()
        );
        thread::sleep(Duration::from_millis(100));
    }
    bench.shutdown(&mut child);
    let before = counts.verified;
    bench.check_rules(&mut counts, &mut again);
    assert_eq!(
        counts.verified - before,
        bench.slots.len() as u64,
        "tâches vérifiées à la fin"
    );

    // Tout vérifié puis effacé : dossier et corbeille vides, aucun nom réservé.
    let left: Vec<String> = std::fs::read_dir(&bench.downloads)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(left.is_empty(), "dossier à la fin : {left:?}");
    let trash_left = std::fs::read_dir(&bench.trash).map_or(0, |e| e.count());
    assert_eq!(trash_left, 0, "corbeille à la fin");
    let conn = auro_engine::store::open(&bench.db).unwrap();
    let claims: i64 = conn
        .query_row("SELECT COUNT(*) FROM name_claims", [], |r| r.get(0))
        .unwrap();
    assert_eq!(claims, 0, "noms encore réservés");

    eprintln!(
        "{kills} arrêts brutaux, {shutdowns} arrêts demandés, {} tâches terminées vérifiées \
         (résultat fichier par fichier, archive à la corbeille) ; arrêts constatés pendant le \
         téléchargement : {}, pendant la fin : {} (dont l'écriture d'une extraction : {}, son \
         renommage : {}) ; archive à la corbeille non notée : {} (dossier {})",
        counts.verified,
        counts.downloading,
        counts.finishing,
        counts.writing,
        counts.committing,
        counts.trash_unnoted,
        bench.dir.path().display()
    );
    assert!(
        cycles < 50 || counts.writing > 0,
        "aucun arrêt pendant une extraction par la règle"
    );
}
