//! Banc de reprise du rangement selon l'âge (SPEC §7.33, phase 11, étape 4, lot 1) : `aurod`
//! télécharge des fichiers de contenus tous différents, dont plusieurs portent le même nom ;
//! deux règles les rangent dès qu'ils sont finis, l'une vers un dossier, l'autre à la
//! corbeille d'essai (`AURO_FAKE_TRASH`, jamais celle de l'utilisateur), à pas ralentis
//! (`--tidy-day-ms`, `--tidy-pace-ms`). `aurod` est tué à un instant aléatoire
//! (`TerminateProcess` sous Windows, `SIGKILL` ailleurs), puis relancé ; un cycle sur cinq
//! se termine par un arrêt demandé (`engine.shutdown`).
//!
//! Après chaque arrêt, moteur arrêté, chaque fichier fini est entier, octet pour octet, à
//! l'endroit que la base désigne ou dans la corbeille ; un nom final ne porte jamais une
//! copie partielle ; un fichier rangé ne reste pas aussi à son ancienne place ; la tâche et
//! la bibliothèque suivent le fichier. À la fin, tout est rangé, rien ne traîne, et aucun
//! nom n'est réservé.
//!
//! Second banc : les déplacements passent toujours par une copie (`--tidy-copy`), comme vers
//! un autre volume.
//!
//! Réglages, par variables d'environnement :
//! - `AURO_CRASH_CYCLES` : lancements d'`aurod` (défaut 8) ;
//! - `AURO_CRASH_SIZE` : octets de chaque fichier (défaut 1 Mio) ;
//! - `AURO_CRASH_SECONDS` : durée la plus longue d'un cycle (défaut 2) ;
//! - `AURO_CRASH_SEED` : graine du hasard, affichée au départ pour rejouer un échec.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use auro_engine::store::tidy::{self, TidyAction, TidyFile, TidyState};
use auro_engine::store::{history, tasks};
use auro_engine::testing::{Server, content_range, serve_bytes};
use serde_json::{Value, json};

/// Pause à chaque étape d'un rangement.
const PACE_MS: u64 = 60;
/// Tâches en vol ; la moitié va au dossier, l'autre à la corbeille.
const SLOTS: usize = 8;

/// Générateur pseudo-aléatoire xorshift64* : reproductible à partir de sa graine.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n.max(1)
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

/// Un fichier servi, toujours le même, et la tâche qui le télécharge en ce moment.
struct Slot {
    server: Server,
    content: Vec<u8>,
    task_id: Option<String>,
}

#[derive(Default, Debug)]
struct Counts {
    moved: u64,
    trashed: u64,
    /// Arrêts brutaux pendant un rangement, selon ce qu'ils ont laissé.
    not_moved: u64,
    copying: u64,
    placed: u64,
    original_left: u64,
    not_trashed: u64,
    in_trash: u64,
}

struct Bench {
    dir: tempfile::TempDir,
    downloads: PathBuf,
    archives: PathBuf,
    trash: PathBuf,
    db: PathBuf,
    endpoint: String,
    log: PathBuf,
    copy: bool,
    slots: Vec<Slot>,
    counts: Counts,
}

impl Bench {
    fn new(size: u64, copy: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("dl");
        std::fs::create_dir(&downloads).unwrap();
        let endpoint = if cfg!(windows) {
            format!(
                r"\\.\pipe\aurodownloader-banc-{}",
                auro_engine::store::new_id()
            )
        } else {
            dir.path().join("aurod.sock").to_string_lossy().into_owned()
        };
        let slots = (0..SLOTS as u64)
            .map(|i| {
                let content = content_range(i * 7_919 * 1_024 + i, size as usize);
                Slot {
                    server: serve_bytes(content.clone(), true).0,
                    content,
                    task_id: None,
                }
            })
            .collect();
        Bench {
            archives: downloads.join("Archives"),
            trash: dir.path().join("corbeille"),
            db: dir.path().join("auro.db"),
            log: dir.path().join("aurod.log"),
            downloads,
            endpoint,
            dir,
            copy,
            slots,
            counts: Counts::default(),
        }
    }

    fn call(&self, method: &str, params: Value) -> Value {
        call(&self.endpoint, method, params)
            .unwrap_or_else(|| panic!("{method} : aurod ne répond plus\n{}", self.log_tail()))
    }

    /// Lance `aurod` et attend qu'il réponde (la reprise des rangements est faite avant).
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
            .args(["--tidy-day-ms", "1"])
            .args(["--tidy-pace-ms", &PACE_MS.to_string()])
            .args(self.copy.then_some("--tidy-copy"))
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

    /// Dossier des téléchargements et les deux règles.
    fn set_up(&self) {
        self.call(
            "settings.set",
            json!({"values": {"downloads.dir": self.downloads.to_string_lossy()}}),
        );
        let rule = |name: &str, extension: &str, age: Value| {
            json!({"name": name, "enabled": true,
                   "match": {"extensions": [extension]},
                   "actions": {"age": age}})
        };
        self.call(
            "rules.set",
            json!({"rules": [
                rule("Dossier", "mov", json!({"days": 1, "action": "move", "folder": "Archives"})),
                rule("Corbeille", "bin", json!({"days": 1, "action": "trash"})),
            ]}),
        );
    }

    /// Ajoute une tâche pour chaque fichier servi qui n'en a pas. Même nom pour chaque
    /// moitié : les noms pris se disputent.
    fn fill(&mut self) {
        for i in 0..self.slots.len() {
            if self.slots[i].task_id.is_some() {
                continue;
            }
            let name = if i % 2 == 0 { "film.mov" } else { "vieux.bin" };
            let url = self.slots[i].server.url(&format!("/{i}/{name}"));
            let added = self.call("task.add", json!({"sources": [{"url": url}]}));
            self.slots[i].task_id = Some(added["taskId"].as_str().unwrap().to_owned());
        }
    }

    fn whole(&self, slot: usize, path: &Path) -> bool {
        std::fs::read(path).is_ok_and(|bytes| bytes == self.slots[slot].content)
    }

    /// Le contenu de l'emplacement est dans la corbeille, autant de fois qu'il y est allé.
    fn trashed(&self, slot: usize) -> usize {
        files_of(&self.trash)
            .iter()
            .filter(|p| self.whole(slot, p))
            .count()
    }

    /// Moteur arrêté : contrôle complet. Les fichiers rangés sont vérifiés, effacés, et
    /// leur emplacement libéré.
    fn check(&mut self) {
        let conn = auro_engine::store::open(&self.db).unwrap();
        let rows = tidy::list(&conn).unwrap();
        // Fichiers permis sous un nom final, dans les deux dossiers.
        let mut allowed: HashSet<PathBuf> = HashSet::new();
        let mut acting = HashSet::new();
        for i in 0..self.slots.len() {
            let Some(task_id) = self.slots[i].task_id.clone() else {
                continue;
            };
            let task = tasks::load_task(&conn, &task_id).unwrap();
            assert_ne!(
                task.state,
                tasks::TaskState::Failed,
                "tâche en échec\n{}",
                self.log_tail()
            );
            let Some(row) = rows.iter().find(|r| r.task_id.as_ref() == Some(&task_id)) else {
                assert_ne!(
                    task.state,
                    tasks::TaskState::Completed,
                    "fichier fini, pas suivi"
                );
                // Le fichier a pu prendre son nom juste avant l'arrêt.
                if let Some(name) = &task.file_name {
                    let path = Path::new(&task.dest_dir).join(name);
                    if path.exists() {
                        assert!(self.whole(i, &path), "fichier fini, pas entier");
                        allowed.insert(path);
                    }
                }
                continue;
            };
            if row.state.as_str() != "waiting" && row.state != TidyState::Done {
                acting.insert(row.id.clone());
            }
            let entry = history::get(&conn, row.history_id.as_ref().unwrap())
                .unwrap()
                .expect("entrée de la bibliothèque");
            self.check_row(i, row, &task, &entry, &mut allowed);
        }
        for claim in auro_engine::store::claims::all(&conn).unwrap() {
            let downloading = self
                .slots
                .iter()
                .any(|s| s.task_id.as_ref() == Some(&claim.task_id));
            assert!(
                downloading || acting.contains(&claim.task_id),
                "nom réservé par personne : {claim:?}"
            );
        }
        for path in files_of(&self.downloads)
            .into_iter()
            .chain(files_of(&self.archives))
        {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let provisional = name.ends_with(".part")
                || path.starts_with(&self.archives) && {
                    acting.iter().any(|id| {
                        rows.iter()
                            .find(|r| &r.id == id)
                            .and_then(|r| r.temp_path.as_deref())
                            .is_some_and(|t| Path::new(t) == path)
                    })
                };
            assert!(
                provisional || allowed.contains(&path),
                "en trop : {}\n{}",
                path.display(),
                self.log_tail()
            );
        }
    }

    fn check_row(
        &mut self,
        slot: usize,
        row: &TidyFile,
        task: &tasks::TaskRow,
        entry: &history::HistoryRow,
        allowed: &mut HashSet<PathBuf>,
    ) {
        let from = PathBuf::from(&row.path);
        let to = row.to_path.as_ref().map(PathBuf::from);
        // Là où la tâche et la bibliothèque disent que le fichier est.
        let told = Path::new(&task.dest_dir).join(task.file_name.as_ref().unwrap());
        assert_eq!(entry.final_path.as_deref().map(Path::new), Some(&*told));
        let here = self.whole(slot, &from);
        let there = to.as_ref().is_some_and(|to| self.whole(slot, to));
        let what = format!("{row:?}\n{}", self.log_tail());
        match row.state {
            TidyState::Waiting => {
                assert!(here && told == from, "en attente, pas entier : {what}");
                allowed.insert(from);
            }
            TidyState::Moving => {
                assert_eq!(told, from, "{what}");
                assert!(here || there, "perdu : {what}");
                if here {
                    allowed.insert(from);
                }
                if there {
                    allowed.insert(to.unwrap());
                    self.counts.placed += 1;
                } else if row.temp_path.is_some() {
                    self.counts.copying += 1;
                } else {
                    self.counts.not_moved += 1;
                }
            }
            TidyState::Moved => {
                assert!(there && Some(&told) == to.as_ref(), "copie : {what}");
                if here {
                    self.counts.original_left += 1;
                    allowed.insert(from);
                }
                allowed.insert(told);
            }
            TidyState::Trashing => {
                if here {
                    self.counts.not_trashed += 1;
                    allowed.insert(from);
                } else {
                    assert_eq!(self.trashed(slot), 1, "perdu : {what}");
                    self.counts.in_trash += 1;
                }
            }
            TidyState::Done => {
                assert!(!here, "rangé, et resté sur place : {what}");
                match row.action {
                    TidyAction::Move => {
                        assert!(there && Some(&told) == to.as_ref(), "rangé : {what}");
                        assert_eq!(told.parent(), Some(&*self.archives));
                        assert!(entry.trashed.is_none());
                        std::fs::remove_file(&told).unwrap();
                        self.counts.moved += 1;
                    }
                    TidyAction::Trash => {
                        assert_eq!(self.trashed(slot), 1, "corbeille : {what}");
                        assert_eq!(entry.trashed.as_ref().unwrap().1, "Corbeille");
                        for path in files_of(&self.trash) {
                            if self.whole(slot, &path) {
                                std::fs::remove_file(path).unwrap();
                            }
                        }
                        self.counts.trashed += 1;
                    }
                }
                self.slots[slot].task_id = None;
            }
            TidyState::Kept => panic!("laissé en place : {what}"),
        }
    }

    /// Arrêt demandé : `aurod` doit tout enregistrer et se terminer de lui-même.
    fn shutdown(&self, child: &mut Child) {
        self.call("engine.shutdown", json!({}));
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

/// Fichiers ordinaires d'un dossier, sans descendre ; vide s'il n'existe pas.
fn files_of(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .collect()
}

#[test]
fn killed_engine_never_loses_a_file_it_tidies() {
    bench(false);
}

/// Second banc : par une copie, comme vers un autre volume.
#[test]
fn killed_engine_never_loses_a_file_it_tidies_by_a_copy() {
    bench(true);
}

fn bench(copy: bool) {
    let cycles = env_f64("AURO_CRASH_CYCLES", 8.0) as u64;
    let size = env_f64("AURO_CRASH_SIZE", (1024 * 1024) as f64) as u64;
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
    println!("banc : {cycles} arrêts, fichiers de {size} octets, AURO_CRASH_SEED={seed}");
    let mut rng = Rng(seed);
    let mut bench = Bench::new(size, copy);
    let mut child = bench.start();
    bench.set_up();
    bench.shutdown(&mut child);
    for cycle in 1..=cycles {
        let mut child = bench.start();
        bench.fill();
        thread::sleep(Duration::from_millis(rng.below((seconds * 1000.0) as u64)));
        if cycle % 5 == 0 {
            bench.shutdown(&mut child);
        } else {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        bench.check();
    }

    // Plus d'arrêt brutal : tout finit rangé.
    let start = Instant::now();
    while bench.slots.iter().any(|s| s.task_id.is_some()) {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "rangements sans fin\n{}",
            bench.log_tail()
        );
        let mut child = bench.start();
        thread::sleep(Duration::from_secs(2));
        bench.shutdown(&mut child);
        bench.check();
    }
    let conn = auro_engine::store::open(&bench.db).unwrap();
    assert!(auro_engine::store::claims::all(&conn).unwrap().is_empty());
    for dir in [&bench.downloads, &bench.archives, &bench.trash] {
        assert_eq!(files_of(dir), Vec::<PathBuf>::new(), "restes");
    }
    drop(conn);
    println!("arrêts brutaux et rangements : {:?}", bench.counts);
    assert!(bench.counts.moved > 0 && bench.counts.trashed > 0);
    bench.dir.close().unwrap();
}
