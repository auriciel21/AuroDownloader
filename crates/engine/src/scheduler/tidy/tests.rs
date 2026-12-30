//! Rangement selon l'âge (SPEC §7.33) : un jour dure une milliseconde, et la corbeille est
//! toujours un dossier d'essai.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::timeout;

use super::super::{AddTask, Config, DISK_RECHECK, Planning};
use super::*;
use crate::net::Client;
use crate::rules::Rule;
use crate::store::open;
use crate::testing::{self, serve_bytes};
use crate::transfer::Options;

const WAIT: Duration = Duration::from_secs(30);

struct Case {
    dir: tempfile::TempDir,
}

impl Case {
    fn new() -> Case {
        let case = Case {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir(case.downloads()).unwrap();
        case
    }

    fn downloads(&self) -> PathBuf {
        self.dir.path().join("dl")
    }

    fn trash(&self) -> PathBuf {
        self.dir.path().join("corbeille")
    }

    fn db(&self) -> PathBuf {
        self.dir.path().join("auro.db")
    }

    /// Moteur dont les passages se suivent aussitôt ; `day` : durée d'un jour.
    async fn engine(&self, day: Duration) -> Engine {
        self.engine_with(Timing { day, ..quick() }).await
    }

    async fn engine_with(&self, tidy: Timing) -> Engine {
        let engine = Engine::start(Config {
            db_path: self.db(),
            client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
            transfer: Options {
                recycle: Recycle::Folder(self.trash()),
                ..Options::default()
            },
            disk_recheck: DISK_RECHECK,
            planning: Planning {
                tidy,
                ..Planning::default()
            },
        })
        .unwrap();
        // Absent quand un essai simule un volume débranché : le réglage est déjà en base.
        if self.downloads().is_dir() {
            engine
                .set_download_dir(Some(self.downloads().to_string_lossy().into_owned()))
                .await
                .unwrap();
        }
        engine
    }
}

fn quick() -> Timing {
    Timing {
        first: Duration::ZERO,
        every: Duration::ZERO,
        check: Duration::from_millis(20),
        day: Duration::from_millis(1),
        pace: Duration::ZERO,
        copy: false,
    }
}

/// Un âge jamais atteint pendant un test.
const LONG: Duration = Duration::from_secs(86_400);

async fn rule(engine: &Engine, age: Value) {
    let rule = Rule::from_json(&json!({
        "ruleId": "regle", "name": "Vieux fichiers", "enabled": true, "actions": {"age": age},
    }))
    .unwrap();
    engine.set_rules(vec![rule]).await.unwrap();
}

fn to_folder(folder: &str) -> Value {
    json!({"days": 1, "action": "move", "folder": folder})
}

fn to_trash() -> Value {
    json!({"days": 1, "action": "trash"})
}

/// Télécharge `bytes` sous `name`, sans dossier choisi sauf `dest`.
async fn download(engine: &Engine, name: &str, bytes: &[u8], dest: Option<&Path>) -> String {
    let (server, _) = serve_bytes(bytes.to_vec(), true);
    let mut events = engine.subscribe();
    let id = engine
        .add(AddTask {
            url: server.url(&format!("/{name}")),
            dest_dir: dest.map(|d| d.to_string_lossy().into_owned()),
            ..AddTask::default()
        })
        .await
        .unwrap();
    timeout(WAIT, async {
        loop {
            if let Ok(Event::StateChanged { task_id, to, .. }) = events.recv().await
                && task_id == id
                && to == tasks::TaskState::Completed
            {
                return;
            }
        }
    })
    .await
    .expect("téléchargement trop long");
    id
}

async fn pass(events: &mut broadcast::Receiver<Event>) -> TidyReport {
    timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::Tidied { report, .. }) => return *report,
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
                _ => {}
            }
        }
    })
    .await
    .expect("aucun passage")
}

/// L'unique fichier suivi.
async fn only(engine: &Engine) -> TidyFile {
    let mut files = engine.tidy_files().await.unwrap();
    assert_eq!(files.len(), 1, "{files:?}");
    files.pop().unwrap()
}

/// Attend que l'unique fichier soit repoussé pour cette raison, ou laissé.
async fn reason(engine: &Engine) -> (TidyState, String) {
    timeout(WAIT, async {
        loop {
            let file = only(engine).await;
            if let Some(reason) = file.reason
                && matches!(file.state, TidyState::Waiting | TidyState::Kept)
            {
                return (file.state, reason);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("aucune raison")
}

fn claims(case: &Case) -> usize {
    crate::store::claims::all(&open(&case.db()).unwrap())
        .unwrap()
        .len()
}

/// Déplacé vers le dossier de la règle sans rien écraser ; la tâche et la bibliothèque le
/// suivent, et il n'est rangé qu'une fois.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_file_moves_to_the_folder_of_its_rule() {
    let case = Case::new();
    let engine = case.engine(Duration::from_millis(1)).await;
    let archives = case.downloads().join("Archives");
    std::fs::create_dir(&archives).unwrap();
    std::fs::write(archives.join("a.bin"), b"deja la").unwrap();
    rule(&engine, to_folder("Archives")).await;
    let mut events = engine.subscribe();
    let id = download(&engine, "a.bin", b"contenu", None).await;
    let report = pass(&mut events).await;
    assert_eq!((report.moved, report.trashed, report.kept), (1, 0, 0));
    assert_eq!((report.bytes, report.names), (7, vec!["a.bin".into()]));

    let moved = archives.join("a (1).bin");
    assert_eq!(std::fs::read(&moved).unwrap(), b"contenu");
    assert_eq!(std::fs::read(archives.join("a.bin")).unwrap(), b"deja la");
    assert!(!case.downloads().join("a.bin").exists());
    let task = tasks::load_task(&open(&case.db()).unwrap(), &id).unwrap();
    assert_eq!(Path::new(&task.dest_dir), archives);
    assert_eq!(task.file_name.as_deref(), Some("a (1).bin"));
    assert!(!task.moving);
    let entries = engine.history(Default::default()).await.unwrap();
    assert_eq!(
        entries[0].final_path.as_deref().map(Path::new),
        Some(moved.as_path())
    );
    assert_eq!(entries[0].trashed, None);
    assert_eq!(only(&engine).await.state, TidyState::Done);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(moved.exists(), "rangé une seule fois");
    testing::stop(&engine).await;
    assert_eq!(claims(&case), 0);
}

/// Vers un autre volume : copie, puis original effacé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_file_is_copied_to_another_volume() {
    let case = Case::new();
    let engine = case.engine(Duration::from_millis(1)).await;
    rule(&engine, to_folder(crate::moves::SIMULATED_VOLUME)).await;
    let mut events = engine.subscribe();
    download(&engine, "a.bin", b"contenu", None).await;
    assert_eq!(pass(&mut events).await.moved, 1);
    let volume = case.downloads().join(crate::moves::SIMULATED_VOLUME);
    assert_eq!(std::fs::read(volume.join("a.bin")).unwrap(), b"contenu");
    assert_eq!(std::fs::read_dir(&volume).unwrap().count(), 1);
    assert!(!case.downloads().join("a.bin").exists());
    assert_eq!(only(&engine).await.state, TidyState::Done);
    testing::stop(&engine).await;
}

/// À la corbeille, même la tâche retirée de la liste ; la bibliothèque le dit, et l'oublie
/// si l'utilisateur retrouve le fichier.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_file_goes_to_the_trash_after_its_task_left() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_trash()).await;
    let id = download(&engine, "a.bin", b"contenu", None).await;
    engine.remove(&id, false).await.unwrap();
    assert_eq!(only(&engine).await.state, TidyState::Waiting);
    testing::stop(&engine).await;

    let engine = case.engine(Duration::from_millis(1)).await;
    let mut events = engine.subscribe();
    if only(&engine).await.state != TidyState::Done {
        assert_eq!(pass(&mut events).await.trashed, 1);
    }
    assert!(!case.downloads().join("a.bin").exists());
    assert_eq!(
        std::fs::read(case.trash().join("a.bin")).unwrap(),
        b"contenu"
    );
    let entry = engine.history(Default::default()).await.unwrap().remove(0);
    assert_eq!(entry.trashed.as_ref().unwrap().1, "Vieux fichiers");
    let back = case.downloads().join("a.bin");
    std::fs::rename(case.trash().join("a.bin"), &back).unwrap();
    let entry = engine
        .relocate_history(&entry.id, &back.to_string_lossy(), None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(entry.trashed, None);
    testing::stop(&engine).await;
}

/// Ce qui n'est jamais suivi : un dossier choisi, un fichier fini avant la règle, une règle
/// sans cette action.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_new_files_without_a_chosen_folder_are_followed() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    download(&engine, "avant.bin", b"1", None).await;
    rule(&engine, to_trash()).await;
    let chosen = case.dir.path().join("choisi");
    std::fs::create_dir(&chosen).unwrap();
    download(&engine, "choisi.bin", b"2", Some(&chosen)).await;
    assert_eq!(engine.tidy_files().await.unwrap(), Vec::new());
    download(&engine, "apres.bin", b"3", None).await;
    assert_eq!(file_name(&only(&engine).await.path), "apres.bin");
    // L'âge n'est pas atteint : rien ne bouge.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(only(&engine).await.state, TidyState::Waiting);
    assert!(case.downloads().join("apres.bin").exists());
    testing::stop(&engine).await;
}

/// Règle modifiée : une autre durée ou un autre dossier valent pour les fichiers déjà
/// suivis ; une autre sorte d'action, une règle désactivée ou retirée les oublient.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changing_a_rule_never_turns_a_move_into_a_deletion() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_folder("Archives")).await;
    download(&engine, "a.bin", b"1", None).await;
    rule(
        &engine,
        json!({"days": 30, "action": "move", "folder": "Ailleurs"}),
    )
    .await;
    assert_eq!(engine.tidy_files().await.unwrap().len(), 1);
    rule(&engine, to_trash()).await;
    assert_eq!(engine.tidy_files().await.unwrap(), Vec::new());

    download(&engine, "b.bin", b"2", None).await;
    assert_eq!(engine.tidy_files().await.unwrap().len(), 1);
    let mut off = engine.rules().await.unwrap();
    off[0].enabled = false;
    engine.set_rules(off).await.unwrap();
    assert_eq!(engine.tidy_files().await.unwrap(), Vec::new());
    testing::stop(&engine).await;
}

/// « Garder ce fichier », et un retéléchargement, qui repart de sa nouvelle fin.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_kept_or_restarted_file_is_no_longer_followed() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_trash()).await;
    let id = download(&engine, "a.bin", b"1", None).await;
    assert!(engine.tidy_keep(&id).await.unwrap());
    assert!(!engine.tidy_keep(&id).await.unwrap());
    let file = only(&engine).await;
    assert_eq!(
        (file.state, file.reason.as_deref()),
        (TidyState::Kept, Some("user"))
    );
    let other = download(&engine, "b.bin", b"2", None).await;
    engine.restart(&other, false).await.unwrap();
    assert_eq!(engine.tidy_files().await.unwrap().len(), 1, "oublié");
    testing::stop(&engine).await;
}

/// Prépare un fichier suivi, moteur arrêté, puis applique `change` avant un passage.
async fn after(change: impl FnOnce(&Case, &str)) -> (Case, Engine) {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_trash()).await;
    let id = download(&engine, "a.bin", b"contenu", None).await;
    testing::stop(&engine).await;
    change(&case, &id);
    let engine = case.engine(Duration::from_millis(1)).await;
    (case, engine)
}

/// Un fichier changé, disparu, remplacé par un dossier, suspect ou déplacé par l'utilisateur
/// n'est plus jamais touché.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_the_user_touched_is_left_alone() {
    let path = |case: &Case| case.downloads().join("a.bin");

    // Même taille, autre date.
    let (case, engine) = after(|case, _| {
        std::fs::write(path(case), b"CONTENU").unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(path(case))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
            .unwrap();
    })
    .await;
    assert_eq!(reason(&engine).await, (TidyState::Kept, "changed".into()));
    assert_eq!(std::fs::read(path(&case)).unwrap(), b"CONTENU");
    testing::stop(&engine).await;

    let (_case, engine) = after(|case, _| std::fs::remove_file(path(case)).unwrap()).await;
    assert_eq!(reason(&engine).await, (TidyState::Kept, "missing".into()));
    testing::stop(&engine).await;

    let (case, engine) = after(|case, _| {
        std::fs::remove_file(path(case)).unwrap();
        std::fs::create_dir(path(case)).unwrap();
    })
    .await;
    assert_eq!(
        reason(&engine).await,
        (TidyState::Kept, "not_a_file".into())
    );
    assert!(path(&case).is_dir());
    testing::stop(&engine).await;

    let (case, engine) = after(|case, id| {
        let conn = open(&case.db()).unwrap();
        conn.execute(
            "UPDATE tasks SET scan_state = 'suspect', scan_at = 1 WHERE id = ?1",
            [id],
        )
        .unwrap();
    })
    .await;
    assert_eq!(reason(&engine).await, (TidyState::Kept, "suspect".into()));
    assert!(path(&case).exists());
    testing::stop(&engine).await;

    let (case, engine) = after(|case, id| {
        let to = case.downloads().join("b.bin");
        std::fs::rename(path(case), to).unwrap();
        store::moves::set_location(
            &open(&case.db()).unwrap(),
            id,
            &case.downloads().to_string_lossy(),
            Some("b.bin"),
        )
        .unwrap();
    })
    .await;
    assert_eq!(reason(&engine).await, (TidyState::Kept, "moved".into()));
    assert!(case.downloads().join("b.bin").exists());
    testing::stop(&engine).await;
}

/// Volume absent (le dossier lui-même manque) : repoussé, puis rangé quand il revient.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_absent_volume_only_postpones() {
    let (case, engine) = after(|case, _| {
        std::fs::rename(case.downloads(), case.dir.path().join("debranche")).unwrap();
    })
    .await;
    assert_eq!(reason(&engine).await, (TidyState::Waiting, "volume".into()));
    let mut events = engine.subscribe();
    std::fs::rename(case.dir.path().join("debranche"), case.downloads()).unwrap();
    if only(&engine).await.state != TidyState::Done {
        assert_eq!(pass(&mut events).await.trashed, 1);
    }
    assert!(case.trash().join("a.bin").exists());
    testing::stop(&engine).await;
}

/// Un fichier en cours d'extraction, ou que sa tâche emploie, attend le passage suivant.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_in_use_waits() {
    let (case, engine) = after(|case, id| {
        let conn = open(&case.db()).unwrap();
        conn.execute("UPDATE tasks SET state = 'cancelled' WHERE id = ?1", [id])
            .unwrap();
    })
    .await;
    assert_eq!(reason(&engine).await, (TidyState::Waiting, "in_use".into()));
    assert!(case.downloads().join("a.bin").exists());
    testing::stop(&engine).await;
}

/// La corbeille refuse le fichier : il reste, jamais effacé pour de bon.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_the_trash_refuses_stays() {
    let (case, engine) = after(|case, _| {
        // Un fichier à la place du dossier de la corbeille.
        std::fs::write(case.trash(), b"").unwrap();
    })
    .await;
    assert_eq!(
        reason(&engine).await,
        (TidyState::Kept, "trash_refused".into())
    );
    assert!(only(&engine).await.error.is_some());
    assert!(case.downloads().join("a.bin").exists());
    testing::stop(&engine).await;
}

/// Déjà dans le dossier de la règle : rien à faire.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_already_in_the_folder_stays() {
    let case = Case::new();
    // L'âge n'est atteint qu'au lancement suivant : la tâche a bien fini de s'exécuter, sinon
    // le premier passage la trouve encore employée (« in_use »).
    let engine = case.engine(LONG).await;
    let dir = case.downloads().to_string_lossy().into_owned();
    rule(&engine, to_folder(&dir)).await;
    download(&engine, "a.bin", b"1", None).await;
    testing::stop(&engine).await;
    let engine = case.engine(Duration::from_millis(1)).await;
    assert_eq!(
        reason(&engine).await,
        (TidyState::Kept, "already_there".into())
    );
    assert!(case.downloads().join("a.bin").exists());
    testing::stop(&engine).await;
}

/// Un passage par jour au plus, d'un lancement à l'autre ; une horloge revenue en arrière ne
/// déclenche rien et ne bloque pas pour des années.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passes_are_a_day_apart() {
    let case = Case::new();
    let daily = Timing {
        every: LONG,
        ..quick()
    };
    // Un passage qui trouverait la tâche encore employée compterait pour la journée : le
    // fichier n'arrive à l'âge voulu qu'au lancement suivant.
    let engine = case.engine(LONG).await;
    rule(&engine, to_trash()).await;
    download(&engine, "a.bin", b"1", None).await;
    testing::stop(&engine).await;
    let engine = case.engine_with(daily.clone()).await;
    let mut events = engine.subscribe();
    if only(&engine).await.state != TidyState::Done {
        assert_eq!(pass(&mut events).await.trashed, 1);
    }
    download(&engine, "b.bin", b"2", None).await;
    testing::stop(&engine).await;

    let engine = case.engine_with(daily.clone()).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(case.downloads().join("b.bin").exists(), "même jour");
    testing::stop(&engine).await;

    // Dernier passage noté dans le futur.
    let conn = open(&case.db()).unwrap();
    settings::set(&conn, LAST_PASS, &(now_ms() + millis(LONG) * 900).into()).unwrap();
    drop(conn);
    let engine = case.engine_with(daily).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(case.downloads().join("b.bin").exists());
    testing::stop(&engine).await;
    let conn = open(&case.db()).unwrap();
    let last = settings::get(&conn, LAST_PASS).unwrap().unwrap();
    assert!(last.as_i64().unwrap() <= now_ms());
}

/// Une ligne et son fichier, comme un arrêt brutal les laisse.
struct Cut {
    case: Case,
    conn: Connection,
    id: String,
    from: PathBuf,
    to: PathBuf,
}

async fn cut(age: Value) -> Cut {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, age).await;
    download(&engine, "a.bin", b"contenu", None).await;
    let id = only(&engine).await.id;
    testing::stop(&engine).await;
    let conn = open(&case.db()).unwrap();
    let archives = case.downloads().join("Archives");
    std::fs::create_dir(&archives).unwrap();
    assert!(tidy::begin(&conn, &id, "R", 1).unwrap());
    Cut {
        from: case.downloads().join("a.bin"),
        to: archives.join("a.bin"),
        case,
        conn,
        id,
    }
}

impl Cut {
    fn target(&self, copy: bool) -> PathBuf {
        let temp = crate::moves::temp_for(&self.to);
        let text = temp.to_string_lossy().into_owned();
        tidy::set_target(
            &self.conn,
            &self.id,
            &self.to.to_string_lossy(),
            copy.then_some(text.as_str()),
        )
        .unwrap();
        temp
    }

    fn recovered(&mut self) -> TidyState {
        recover(&mut self.conn).unwrap();
        tidy::get(&self.conn, &self.id).unwrap().unwrap().state
    }

    fn history_path(&self) -> PathBuf {
        self.conn
            .query_row("SELECT final_path FROM history", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
            .into()
    }
}

/// Reprise après un arrêt brutal, à chaque étape : le fichier est toujours entier, à
/// l'endroit que la base désigne.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_interrupted_action_is_finished_or_undone() {
    // Avant tout changement sur le disque.
    let mut c = cut(to_folder("Archives")).await;
    assert_eq!(c.recovered(), TidyState::Waiting);
    assert!(c.from.exists());

    // Renommé, pas encore enregistré.
    let mut c = cut(to_folder("Archives")).await;
    c.target(false);
    std::fs::rename(&c.from, &c.to).unwrap();
    assert_eq!(c.recovered(), TidyState::Done);
    assert_eq!(c.history_path(), c.to);

    // Copie partielle.
    let mut c = cut(to_folder("Archives")).await;
    let temp = c.target(true);
    std::fs::write(&temp, b"cont").unwrap();
    assert_eq!(c.recovered(), TidyState::Waiting);
    assert!(!temp.exists() && c.from.exists() && !c.to.exists());

    // Copie nommée, pas encore enregistrée.
    let mut c = cut(to_folder("Archives")).await;
    let temp = c.target(true);
    crate::moves::copy_across(&c.from, &temp, &c.to).unwrap();
    assert_eq!(c.recovered(), TidyState::Done);
    assert!(!c.from.exists());
    assert_eq!(std::fs::read(&c.to).unwrap(), b"contenu");
    assert_eq!(c.history_path(), c.to);

    // Copie enregistrée, original modifié depuis : gardé.
    let mut c = cut(to_folder("Archives")).await;
    let temp = c.target(true);
    crate::moves::copy_across(&c.from, &temp, &c.to).unwrap();
    tidy::commit_move(&mut c.conn, &c.id, true, 2).unwrap();
    std::fs::write(&c.from, b"version neuve").unwrap();
    assert_eq!(c.recovered(), TidyState::Done);
    assert_eq!(std::fs::read(&c.from).unwrap(), b"version neuve");

    // Un autre fichier a pris le nom visé : l'original ne bouge pas.
    let mut c = cut(to_folder("Archives")).await;
    c.target(false);
    std::fs::write(&c.to, b"autre..").unwrap();
    assert_eq!(c.recovered(), TidyState::Waiting);
    assert!(c.from.exists());
    assert_eq!(std::fs::read(&c.to).unwrap(), b"autre..");

    // À la corbeille, avant puis après.
    let mut c = cut(to_trash()).await;
    assert_eq!(c.recovered(), TidyState::Waiting);
    let mut c = cut(to_trash()).await;
    Recycle::Folder(c.case.trash()).put(&c.from).unwrap();
    assert_eq!(c.recovered(), TidyState::Done);
    let trashed: Option<i64> = c
        .conn
        .query_row("SELECT trashed_at FROM history", [], |r| r.get(0))
        .unwrap();
    assert!(trashed.is_some());
}

/// Pendant l'action, la tâche est prise : ni retrait, ni retéléchargement, ni déplacement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_is_locked_while_its_file_is_tidied() {
    let case = Case::new();
    let engine = case
        .engine_with(Timing {
            pace: Duration::from_millis(400),
            ..quick()
        })
        .await;
    rule(&engine, to_folder("Archives")).await;
    let mut events = engine.subscribe();
    let id = download(&engine, "a.bin", b"1", None).await;
    timeout(WAIT, async {
        while only(&engine).await.state != TidyState::Moving {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(engine.remove(&id, true).await.is_err());
    assert!(engine.restart(&id, true).await.is_err());
    assert!(
        engine
            .relocate(&id, None, Some("x.bin".into()))
            .await
            .is_err()
    );
    assert_eq!(pass(&mut events).await.moved, 1);
    engine.remove(&id, true).await.unwrap();
    assert!(!case.downloads().join("Archives/a.bin").exists());
    testing::stop(&engine).await;
}

/// Les sous-titres d'une vidéo la suivent, sous le nom qu'elle a pris.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subtitles_follow_their_video() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_folder("Archives")).await;
    download(&engine, "film.mp4", b"video", None).await;
    let main = only(&engine).await;
    testing::stop(&engine).await;
    let archives = case.downloads().join("Archives");
    std::fs::create_dir(&archives).unwrap();
    std::fs::write(archives.join("film.mp4"), b"autre").unwrap();
    let sub = case.downloads().join("film.fr.vtt");
    std::fs::write(&sub, b"WEBVTT").unwrap();
    let mark = Mark::of(&std::fs::metadata(&sub).unwrap());
    let conn = open(&case.db()).unwrap();
    conn.execute(
        "INSERT INTO tidy_files (id, group_id, task_id, rule_id, action, path, base, size,
                                 modified_ns, finished_at)
         SELECT 'sous-titre', id, task_id, rule_id, action, ?2, base, 6, ?3, finished_at
           FROM tidy_files WHERE id = ?1",
        rusqlite::params![main.id, sub.to_string_lossy(), mark.modified_ns],
    )
    .unwrap();
    // Seul, il n'est jamais dû.
    let rules = store::rules::list(&conn).unwrap();
    assert_eq!(
        tidy::due(&conn, &rules, i64::MAX, 1, 10).unwrap(),
        vec![main.id.clone()]
    );
    drop(conn);
    let engine = case.engine(Duration::from_millis(1)).await;
    let end = archives.join("film (1).fr.vtt");
    timeout(WAIT, async {
        while sub.exists() || !end.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("sous-titre jamais rangé");
    assert_eq!(
        std::fs::read(archives.join("film (1).mp4")).unwrap(),
        b"video"
    );
    testing::stop(&engine).await;
}

/// Bilan gardé 30 jours ; les fichiers en attente restent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_report_is_kept_thirty_days() {
    let mut c = cut(to_trash()).await;
    tidy::commit_trash(&mut c.conn, &c.id, 1_000).unwrap();
    assert_eq!(
        tidy::purge(&c.conn, 1_000 + tidy::KEEP_REPORT_MS).unwrap(),
        0
    );
    assert_eq!(
        tidy::purge(&c.conn, 1_001 + tidy::KEEP_REPORT_MS).unwrap(),
        1
    );
}

/// Le nom que le renommage a libéré, repris par un autre fichier avant un arrêt brutal (CI
/// n° 220, audit R6) : le fichier est reconnu à sa destination, jamais confondu avec l'autre.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_taken_again_before_a_stop_is_not_the_tidied_file() {
    let mut c = cut(to_folder("Archives")).await;
    c.target(false);
    std::fs::rename(&c.from, &c.to).unwrap();
    std::fs::write(&c.from, b"un autre").unwrap();
    assert_eq!(c.recovered(), TidyState::Done);
    assert_eq!(c.history_path(), c.to);
    assert_eq!(std::fs::read(&c.from).unwrap(), b"un autre");
    // Même taille et même date (jamais du moteur : le nom reste réservé) : rien ne les
    // distingue, aucun des deux n'est effacé.
    let mut c = cut(to_folder("Archives")).await;
    c.target(false);
    std::fs::rename(&c.from, &c.to).unwrap();
    std::fs::write(&c.from, b"CONTENU").unwrap();
    assert_eq!(c.recovered(), TidyState::Waiting);
    assert_eq!(std::fs::read(&c.to).unwrap(), b"contenu");
    assert_eq!(std::fs::read(&c.from).unwrap(), b"CONTENU");
}

/// Tant que la base n'a pas suivi le fichier, aucun téléchargement ne prend son ancien nom.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_old_name_stays_reserved_until_the_base_follows() {
    let mut c = cut(to_folder("Archives")).await;
    c.target(false);
    let dir = c.case.downloads().to_string_lossy().into_owned();
    let names = |conn: &Connection| tasks::reserved_names(conn, &dir, "").unwrap();
    std::fs::rename(&c.from, &c.to).unwrap();
    assert_eq!(names(&c.conn), ["a.bin"]);
    assert_eq!(c.recovered(), TidyState::Done);
    assert!(names(&c.conn).is_empty());
}

/// Un nombre de jours augmenté pendant un passage vaut pour les fichiers qu'il n'a pas
/// encore pris (audit R2).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn more_days_during_a_pass_spare_the_files_still_queued() {
    let case = Case::new();
    let engine = case.engine(LONG).await;
    rule(&engine, to_folder("Archives")).await;
    download(&engine, "a.bin", b"un", None).await;
    download(&engine, "b.bin", b"deux", None).await;
    testing::stop(&engine).await;
    // Les deux ont l'âge voulu dès le premier passage.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let engine = case
        .engine_with(Timing {
            day: Duration::from_millis(100),
            pace: Duration::from_millis(400),
            ..quick()
        })
        .await;
    timeout(WAIT, async {
        while engine
            .tidy_files()
            .await
            .unwrap()
            .iter()
            .all(|f| f.state == TidyState::Waiting)
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    rule(
        &engine,
        json!({"days": 3650, "action": "move", "folder": "Archives"}),
    )
    .await;
    timeout(WAIT, async {
        while !case.downloads().join("Archives/a.bin").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(1800)).await;
    assert!(case.downloads().join("b.bin").exists(), "plus assez vieux");
    testing::stop(&engine).await;
}
