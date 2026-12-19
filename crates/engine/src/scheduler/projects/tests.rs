//! Projets (SPEC §7.18 quater) par le planificateur, sur un petit site local.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16, AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::time::timeout;

use crate::net::Client;
use crate::schedule::{LocalNow, Zone};
use crate::scheduler::{Config, DISK_RECHECK, Engine, EngineError, Planning};
use crate::store::projects::{
    DEFAULT_FEED_FIRST, ProjectKind, ProjectSpec, Schedule, VideoFeed, VideoQuality,
};
use crate::store::site::{Filters, Settings};
use crate::store::tasks::TaskState;
use crate::testing::{Pace, Server, reply, serve_paced};
use crate::transfer::Options;

const WAIT: Duration = Duration::from_secs(60);
/// Lundi 2026-11-02, minuit, en heure locale (décalage nul).
const MONDAY: i64 = 20_759 * 86_400_000;

fn at(day: i64, h: i64, m: i64) -> i64 {
    MONDAY + day * 86_400_000 + h * 3_600_000 + m * 60_000
}

/// Une horloge par test : ils tournent en même temps.
static CLOCK_A: AtomicI64 = AtomicI64::new(0);
static CLOCK_B: AtomicI64 = AtomicI64::new(0);
static CLOCK_C: AtomicI64 = AtomicI64::new(0);
static CLOCK_D: AtomicI64 = AtomicI64::new(0);

fn fixed(ms: i64) -> LocalNow {
    LocalNow {
        utc_ms: ms,
        offset_ms: 0,
        zone: Zone::Fixed,
    }
}

fn clock_a(_: &Connection) -> LocalNow {
    fixed(CLOCK_A.load(Ordering::SeqCst))
}

fn clock_b(_: &Connection) -> LocalNow {
    fixed(CLOCK_B.load(Ordering::SeqCst))
}

fn clock_c(_: &Connection) -> LocalNow {
    fixed(CLOCK_C.load(Ordering::SeqCst))
}

fn clock_d(_: &Connection) -> LocalNow {
    fixed(CLOCK_D.load(Ordering::SeqCst))
}

fn engine(dir: &Path, clock: fn(&Connection) -> LocalNow) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            site_spacing: Duration::from_millis(5),
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            clock,
            check_every: Duration::from_millis(20),
            ..Planning::default()
        },
    })
    .unwrap()
}

/// `/` lie un PDF et une archive ; servi lentement avec `slow` (une copie qui dure).
fn site(slow: bool) -> Server {
    let pace = slow.then_some(Pace {
        chunk: 512,
        delay: Duration::from_millis(100),
    });
    serve_paced(
        |r| {
            let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
                "/" => (
                    "text/html",
                    br#"<a href="/doc.pdf">pdf</a> <a href="/archive.zip">zip</a>"#.to_vec(),
                ),
                "/doc.pdf" => ("application/pdf", vec![b'%'; 4096]),
                "/archive.zip" => ("application/zip", b"PK".to_vec()),
                _ => return reply("404 Not Found", &[("Content-Length", "0")], b""),
            };
            reply(
                "200 OK",
                &[
                    ("Content-Type", kind),
                    ("Content-Length", &body.len().to_string()),
                ],
                &body,
            )
        },
        pace,
    )
}

fn spec(name: &str, server: &Server, dest: &Path) -> ProjectSpec {
    ProjectSpec {
        name: name.into(),
        page_url: server.url("/"),
        settings: Settings {
            depth: 1,
            max_pages: 200,
            max_bytes: 1 << 30,
            exclude: None,
            same_folder: false,
            ignore_robots: false,
        },
        filters: Filters {
            extensions: vec!["pdf".into()],
            ..Filters::default()
        },
        copy_site: false,
        keep_tree: false,
        dest_dir: Some(dest.to_string_lossy().into_owned()),
        queue_id: None,
        schedule: None,
        new_only: false,
        kind: ProjectKind::Site,
        feed_first: DEFAULT_FEED_FIRST,
        video: None,
    }
}

async fn finished(engine: &Engine, id: &str) -> crate::store::tasks::TaskRow {
    timeout(WAIT, async {
        loop {
            let task = engine.get(id).await.unwrap();
            if matches!(task.state, TaskState::Completed | TaskState::Failed) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("tâche finie")
}

/// Le projet tel que le moteur le garde.
async fn project(engine: &Engine, id: &str) -> crate::store::projects::Project {
    engine
        .projects()
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.id == id)
        .expect("projet")
}

#[tokio::test]
async fn a_project_is_saved_run_and_updated_in_place() {
    CLOCK_A.store(at(0, 12, 0), Ordering::SeqCst);
    let server = site(false);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_a);
    let id = engine
        .set_project(None, spec("Docs", &server, dir.path()))
        .await
        .unwrap();
    // Un nom déjà pris, sans tenir compte de la casse ; un nom vide.
    let taken = engine
        .set_project(None, spec(" docs ", &server, dir.path()))
        .await;
    assert!(
        matches!(taken, Err(EngineError::ProjectExists(_))),
        "{taken:?}"
    );
    let empty = engine
        .set_project(None, spec("  ", &server, dir.path()))
        .await;
    assert!(
        matches!(empty, Err(EngineError::BadRequest(_))),
        "{empty:?}"
    );
    // Une copie invalide est refusée à l'enregistrement.
    let mut bad = spec("Autre", &server, dir.path());
    bad.settings.depth = 9;
    assert!(engine.set_project(None, bad).await.is_err());

    let task_id = engine.run_project(&id).await.unwrap().unwrap();
    // Sa copie tourne : un second lancement est refusé.
    assert!(matches!(
        engine.run_project(&id).await,
        Err(EngineError::InvalidState { .. })
    ));
    let task = finished(&engine, &task_id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let root = dir.path().join(task.file_name.as_deref().unwrap());
    assert_eq!(
        std::fs::read(root.join("doc.pdf")).unwrap(),
        vec![b'%'; 4096]
    );
    assert!(!root.join("archive.zip").exists());
    let saved = project(&engine, &id).await;
    assert_eq!(saved.task_id.as_deref(), Some(task_id.as_str()));
    assert_eq!(saved.last_run_at, Some(at(0, 12, 0)));

    // Relancé : la même tâche, mise à jour sur place.
    CLOCK_A.store(at(0, 13, 0), Ordering::SeqCst);
    assert_eq!(engine.run_project(&id).await.unwrap().unwrap(), task_id);
    let again = finished(&engine, &task_id).await;
    assert_eq!(again.state, TaskState::Completed);
    assert_eq!(again.file_name, task.file_name, "même dossier");
    assert_eq!(project(&engine, &id).await.last_run_at, Some(at(0, 13, 0)));

    // Modifié (une autre page) : une nouvelle copie au lancement suivant.
    let mut moved = spec("Docs", &server, dir.path());
    moved.page_url = server.url("/?autre");
    engine.set_project(Some(id.clone()), moved).await.unwrap();
    let other = engine.run_project(&id).await.unwrap().unwrap();
    assert_ne!(other, task_id);
    finished(&engine, &other).await;

    engine.delete_project(&id).await.unwrap();
    assert!(engine.projects().await.unwrap().is_empty());
    assert!(matches!(
        engine.delete_project(&id).await,
        Err(EngineError::ProjectNotFound(_))
    ));
    assert!(matches!(
        engine.run_project(&id).await,
        Err(EngineError::ProjectNotFound(_))
    ));
    // Sa tâche reste.
    assert_eq!(
        engine.get(&task_id).await.unwrap().state,
        TaskState::Completed
    );
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn a_missed_run_happens_once_and_a_busy_project_skips_its_turn() {
    CLOCK_B.store(at(0, 9, 0), Ordering::SeqCst);
    let server = site(true);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_b);
    // Une seule fois, à 09:30.
    let once = engine
        .set_project(
            None,
            ProjectSpec {
                schedule: Some(Schedule::At {
                    minute: 9 * 60 + 30,
                    days: 0,
                }),
                ..spec("Une fois", &server, dir.path())
            },
        )
        .await
        .unwrap();
    assert_eq!(
        project(&engine, &once).await.next_run_at,
        Some(at(0, 9, 30))
    );

    // Le moteur n'a pas vu l'heure passer : le lendemain, le lancement manqué se fait une
    // fois, et le programme d'une seule fois s'efface.
    CLOCK_B.store(at(1, 10, 0), Ordering::SeqCst);
    let saved = timeout(WAIT, async {
        loop {
            let p = project(&engine, &once).await;
            if p.task_id.is_some() {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("lancement manqué fait");
    assert_eq!(saved.last_run_at, Some(at(1, 10, 0)));
    assert_eq!((saved.next_run_at, saved.spec.schedule), (None, None));

    // Tous les jours à 10:30 : à l'heure dite, sa copie tourne encore (site lent), et
    // l'occurrence est sautée, puis la suivante prévue.
    let daily = engine
        .set_project(
            None,
            ProjectSpec {
                schedule: Some(Schedule::At {
                    minute: 10 * 60 + 30,
                    days: 0x7F,
                }),
                ..spec("Chaque jour", &server, dir.path())
            },
        )
        .await
        .unwrap();
    let task_id = engine.run_project(&daily).await.unwrap().unwrap();
    CLOCK_B.store(at(1, 10, 31), Ordering::SeqCst);
    let skipped = timeout(WAIT, async {
        loop {
            let p = project(&engine, &daily).await;
            if p.last_skipped_at.is_some() {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("occurrence sautée");
    assert_eq!(skipped.last_skipped_at, Some(at(1, 10, 31)));
    assert_eq!(skipped.next_run_at, Some(at(2, 10, 30)));
    assert_eq!(
        skipped.last_run_at,
        Some(at(1, 10, 0)),
        "le lancement à la main"
    );
    assert_eq!(skipped.task_id.as_deref(), Some(task_id.as_str()));
    finished(&engine, &task_id).await;
    finished(&engine, saved.task_id.as_deref().unwrap()).await;
    crate::testing::stop(&engine).await;
}

static CLOCK_H: AtomicI64 = AtomicI64::new(0);

fn clock_h(_: &Connection) -> LocalNow {
    fixed(CLOCK_H.load(Ordering::SeqCst))
}

/// Pause d'un projet (SPEC §7.27) : son heure passe sans lancement, « Lancer maintenant »
/// reste possible sans rien prévoir, la reprise rend son heure et le lance à l'heure dite ;
/// modifié sans `paused`, il garde sa pause.
#[tokio::test]
async fn a_paused_project_waits_until_it_is_resumed() {
    CLOCK_H.store(at(0, 9, 0), Ordering::SeqCst);
    let server = site(false);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_h);
    let daily = ProjectSpec {
        schedule: Some(Schedule::At {
            minute: 10 * 60 + 30,
            days: 0x7F,
        }),
        ..spec("En pause", &server, dir.path())
    };
    let id = engine
        .set_project_in(None, daily.clone(), Vec::new(), Some(true))
        .await
        .unwrap();
    let paused = project(&engine, &id).await;
    assert!(paused.paused);
    assert_eq!(paused.next_run_at, None);
    assert_eq!(paused.spec.schedule, daily.schedule);

    // Son heure passe : rien n'est lancé.
    CLOCK_H.store(at(0, 10, 31), Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(project(&engine, &id).await.task_id, None);

    // À la main, il part, et rien n'est prévu ensuite.
    let task_id = engine.run_project(&id).await.unwrap().unwrap();
    finished(&engine, &task_id).await;
    let ran = project(&engine, &id).await;
    assert!(ran.paused);
    assert_eq!(ran.next_run_at, None);

    // Modifié sans dire sa pause : il la garde.
    engine
        .set_project(Some(id.clone()), daily.clone())
        .await
        .unwrap();
    assert!(project(&engine, &id).await.paused);

    // Repris : son heure revient, et il part à l'heure dite.
    engine.pause_project(&id, false).await.unwrap();
    let resumed = project(&engine, &id).await;
    assert!(!resumed.paused);
    assert_eq!(resumed.next_run_at, Some(at(1, 10, 30)));
    CLOCK_H.store(at(1, 10, 31), Ordering::SeqCst);
    let rerun = timeout(WAIT, async {
        loop {
            let p = project(&engine, &id).await;
            if p.last_run_at == Some(at(1, 10, 31)) {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("lancé après la reprise");
    assert_eq!(rerun.next_run_at, Some(at(2, 10, 30)));
    finished(&engine, rerun.task_id.as_deref().unwrap()).await;

    // De nouveau en pause : l'heure prévue s'efface, le programme reste.
    engine.pause_project(&id, true).await.unwrap();
    let again = project(&engine, &id).await;
    assert!(again.paused && again.next_run_at.is_none());
    assert_eq!(again.spec.schedule, daily.schedule);
    assert!(matches!(
        engine.pause_project("absent", true).await,
        Err(EngineError::ProjectNotFound(_))
    ));
    crate::testing::stop(&engine).await;
}

static CLOCK_N: AtomicI64 = AtomicI64::new(0);

fn clock_n(_: &Connection) -> LocalNow {
    fixed(CLOCK_N.load(Ordering::SeqCst))
}

/// Android (SPEC §4.4, « au mieux », phase 10, étape 2) : un projet dû attend que le réseau
/// soit dit utilisable, puis part une seule fois, même après plusieurs heures manquées.
#[tokio::test]
async fn a_due_project_waits_for_a_usable_network() {
    CLOCK_N.store(at(0, 9, 0), Ordering::SeqCst);
    let server = site(false);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_n);
    engine.set_network(false, false).await.unwrap();
    let hourly = ProjectSpec {
        schedule: Some(Schedule::Every { minutes: 60 }),
        ..spec("Sans réseau", &server, dir.path())
    };
    let id = engine.set_project(None, hourly).await.unwrap();
    assert_eq!(project(&engine, &id).await.next_run_at, Some(at(0, 10, 0)));

    // Trois heures passent sans réseau : rien n'est lancé.
    CLOCK_N.store(at(0, 12, 30), Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let waiting = project(&engine, &id).await;
    assert_eq!(waiting.task_id, None);
    assert_eq!(waiting.last_run_at, None);

    // Le réseau revient : une seule fois, puis l'heure suivante depuis maintenant.
    engine.set_network(true, false).await.unwrap();
    let ran = timeout(WAIT, async {
        loop {
            let p = project(&engine, &id).await;
            if p.last_run_at.is_some() {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("lancé au retour du réseau");
    assert_eq!(ran.last_run_at, Some(at(0, 12, 30)));
    assert_eq!(ran.next_run_at, Some(at(0, 13, 30)));
    finished(&engine, ran.task_id.as_deref().unwrap()).await;
    crate::testing::stop(&engine).await;
}

/// La page surveillée : `/` lie `doc.pdf`, puis aussi `new.pdf` quand `WATCHED_NEW` est
/// vrai ; `WATCHED_DOC` compte les requêtes vers `doc.pdf`.
static WATCHED_NEW: AtomicBool = AtomicBool::new(false);
static WATCHED_DOC: AtomicUsize = AtomicUsize::new(0);

fn watched_site() -> Server {
    serve_paced(
        |r| {
            let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
                "/" if WATCHED_NEW.load(Ordering::SeqCst) => (
                    "text/html",
                    br#"<a href="/doc.pdf">a</a> <a href="/new.pdf">b</a>"#.to_vec(),
                ),
                "/" => ("text/html", br#"<a href="/doc.pdf">a</a>"#.to_vec()),
                "/doc.pdf" => {
                    WATCHED_DOC.fetch_add(1, Ordering::SeqCst);
                    ("application/pdf", vec![b'%'; 2048])
                }
                "/new.pdf" if WATCHED_NEW.load(Ordering::SeqCst) => {
                    ("application/pdf", vec![b'n'; 1024])
                }
                _ => return reply("404 Not Found", &[("Content-Length", "0")], b""),
            };
            reply(
                "200 OK",
                &[
                    ("Content-Type", kind),
                    ("Content-Length", &body.len().to_string()),
                ],
                &body,
            )
        },
        None,
    )
}

/// Surveillance (F-47, SPEC §7.23, décisions du 2026-12-04) : un projet à intervalle, de
/// 15 minutes au moins, est lancé quand il est dû puis compté depuis chaque lancement, même
/// fait à la main ; « nouveaux seulement » ne redemande jamais un fichier déjà pris, même
/// effacé du disque, et prend le nouveau.
#[tokio::test]
async fn a_watched_page_runs_every_n_minutes_and_takes_only_new_files() {
    CLOCK_C.store(at(0, 12, 0), Ordering::SeqCst);
    let server = watched_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_c);
    let watched = |minutes| ProjectSpec {
        schedule: Some(Schedule::Every { minutes }),
        new_only: true,
        ..spec("Veille", &server, dir.path())
    };
    for minutes in [14, 10_081] {
        let refused = engine.set_project(None, watched(minutes)).await;
        assert!(
            matches!(refused, Err(EngineError::BadRequest(_))),
            "{minutes} : {refused:?}"
        );
    }
    let id = engine.set_project(None, watched(60)).await.unwrap();
    let saved = project(&engine, &id).await;
    assert_eq!(saved.next_run_at, Some(at(0, 13, 0)));
    assert!(saved.spec.new_only);

    // Dû : lancé par le moteur, puis prévu une heure plus tard.
    CLOCK_C.store(at(0, 13, 0), Ordering::SeqCst);
    let first = timeout(WAIT, async {
        loop {
            let p = project(&engine, &id).await;
            if p.task_id.is_some() {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("lancement à l'intervalle");
    assert_eq!(first.last_run_at, Some(at(0, 13, 0)));
    assert_eq!(first.next_run_at, Some(at(0, 14, 0)));
    let task_id = first.task_id.unwrap();
    let task = finished(&engine, &task_id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let root = dir.path().join(task.file_name.as_deref().unwrap());
    assert_eq!(
        std::fs::read(root.join("doc.pdf")).unwrap(),
        vec![b'%'; 2048]
    );
    let hits = WATCHED_DOC.load(Ordering::SeqCst);
    let details = engine
        .details(&task_id, crate::scheduler::Include::default())
        .await
        .unwrap();
    assert!(
        details.site.unwrap().job.new_only,
        "la copie suit le projet"
    );

    // Le fichier effacé du disque, un nouveau sur la page ; lancé à la main à 13:30 :
    // l'intervalle repart de là.
    std::fs::remove_file(root.join("doc.pdf")).unwrap();
    WATCHED_NEW.store(true, Ordering::SeqCst);
    CLOCK_C.store(at(0, 13, 30), Ordering::SeqCst);
    assert_eq!(engine.run_project(&id).await.unwrap().unwrap(), task_id);
    assert_eq!(project(&engine, &id).await.next_run_at, Some(at(0, 14, 30)));
    let again = finished(&engine, &task_id).await;
    assert_eq!(
        again.state,
        TaskState::Completed,
        "{:?}",
        again.error_detail
    );
    assert_eq!(
        std::fs::read(root.join("new.pdf")).unwrap(),
        vec![b'n'; 1024]
    );
    assert!(!root.join("doc.pdf").exists(), "jamais retéléchargé");
    assert_eq!(WATCHED_DOC.load(Ordering::SeqCst), hits, "jamais redemandé");
    crate::testing::stop(&engine).await;
}

/// Le flux de test : `/blog` l'annonce ; `/rss.xml` donne les épisodes 1 à `FEED_EPISODES`
/// (le plus récent d'abord), son `ETag` change avec leur nombre, `304` quand il n'a pas
/// changé ; `FEED_FAIL` le fait répondre `500`. L'épisode 6 joint aussi une vidéo.
static FEED_EPISODES: AtomicUsize = AtomicUsize::new(7);
static FEED_FAIL: AtomicBool = AtomicBool::new(false);

fn feed_site() -> Server {
    serve_paced(
        |r| {
            let count = FEED_EPISODES.load(Ordering::SeqCst);
            let etag = format!("\"v{count}\"");
            let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
                "/blog" => (
                    "text/html",
                    br#"<html><head><link rel="alternate" type="application/rss+xml" href="/rss.xml"></head></html>"#
                        .to_vec(),
                ),
                "/rss.xml" if FEED_FAIL.load(Ordering::SeqCst) => {
                    return reply("500 Internal Server Error", &[("Content-Length", "0")], b"");
                }
                "/rss.xml" if r.header("If-None-Match") == Some(etag.as_str()) => {
                    return reply("304 Not Modified", &[("ETag", &etag)], b"");
                }
                "/rss.xml" => {
                    let items: String = (1..=count)
                        .rev()
                        .map(|n| {
                            let video = if n == 6 {
                                r#"<media:content url="/ep6.mp4" type="video/mp4"/>"#
                            } else {
                                ""
                            };
                            format!(
                                r#"<item><title>Épisode {n}</title><guid>ep-{n}</guid>
<pubDate>Mon, {n:02} Nov 2026 10:00:00 GMT</pubDate>
<enclosure url="/ep{n}.mp3" length="100" type="audio/mpeg"/>{video}</item>"#
                            )
                        })
                        .collect();
                    let doc = format!(
                        r#"<?xml version="1.0"?><rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/"><channel><title>Podcast</title>{items}</channel></rss>"#
                    );
                    return reply(
                        "200 OK",
                        &[
                            ("Content-Type", "application/rss+xml"),
                            ("ETag", &etag),
                            ("Content-Length", &doc.len().to_string()),
                        ],
                        doc.as_bytes(),
                    );
                }
                path if path.starts_with("/ep") => {
                    ("audio/mpeg", path.as_bytes().repeat(10))
                }
                _ => return reply("404 Not Found", &[("Content-Length", "0")], b""),
            };
            reply(
                "200 OK",
                &[
                    ("Content-Type", kind),
                    ("Content-Length", &body.len().to_string()),
                ],
                &body,
            )
        },
        None,
    )
}

/// Le projet après son passage fini à `checked_at`.
async fn feed_pass(engine: &Engine, id: &str, checked_at: i64) -> crate::store::projects::Project {
    timeout(WAIT, async {
        loop {
            let p = project(engine, id).await;
            if p.feed.checked_at == Some(checked_at) {
                return p;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("passage du flux")
}

/// Les tâches terminées, par nom de fichier, quand il y en a `count`.
async fn feed_files(engine: &Engine, count: usize) -> Vec<crate::store::tasks::TaskRow> {
    timeout(WAIT, async {
        loop {
            let mut tasks = engine.snapshot().await.unwrap().tasks;
            if tasks.len() == count && tasks.iter().all(|t| t.state == TaskState::Completed) {
                tasks.sort_by(|a, b| a.file_name.cmp(&b.file_name));
                return tasks;
            }
            assert!(tasks.len() <= count, "trop de tâches : {}", tasks.len());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("fichiers du flux")
}

/// Flux (F-47, SPEC §7.23, décisions du 2026-12-04) : la page annonce son flux, suivi et
/// gardé ; le premier passage prend les N plus récents, les suivants seulement les
/// nouveaux, en tâches ordinaires nommées « date titre.ext » dans un sous-dossier au nom du
/// projet ; les filtres limitent les pièces jointes ; un flux inchangé (`304`) ne prend
/// rien ; une erreur se garde jusqu'au passage suivant.
#[tokio::test]
async fn a_feed_takes_its_latest_items_then_only_new_ones() {
    let clock = at(0, 12, 0);
    CLOCK_D.store(clock, Ordering::SeqCst);
    let server = feed_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), clock_d);
    let feed = |first| ProjectSpec {
        page_url: server.url("/blog"),
        filters: Filters {
            extensions: vec!["mp3".into()],
            ..Filters::default()
        },
        kind: ProjectKind::Feed,
        feed_first: first,
        video: None,
        ..spec("Podcast", &server, dir.path())
    };
    let refused = engine.set_project(None, feed(101)).await;
    assert!(
        matches!(refused, Err(EngineError::BadRequest(_))),
        "{refused:?}"
    );
    let copy = ProjectSpec {
        copy_site: true,
        ..feed(3)
    };
    let refused = engine.set_project(None, copy).await;
    assert!(
        matches!(refused, Err(EngineError::BadRequest(_))),
        "{refused:?}"
    );
    let id = engine.set_project(None, feed(3)).await.unwrap();

    // Premier passage : la page annonce le flux ; les 3 plus récents, en mp3 seulement.
    assert_eq!(
        engine.run_project(&id).await.unwrap(),
        None,
        "pas de tâche à lui"
    );
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(
        p.spec.page_url,
        server.url("/rss.xml"),
        "le flux annoncé, gardé"
    );
    assert_eq!((p.feed.found, p.feed.error.as_deref()), (Some(3), None));
    assert_eq!(p.feed.etag.as_deref(), Some("\"v7\""));
    assert_eq!(p.task_id, None);
    assert_eq!(p.last_run_at, Some(clock));
    let tasks = feed_files(&engine, 3).await;
    let names: Vec<&str> = tasks
        .iter()
        .filter_map(|t| t.file_name.as_deref())
        .collect();
    assert_eq!(
        names,
        [
            "2026-11-05 Épisode 5.mp3",
            "2026-11-06 Épisode 6.mp3",
            "2026-11-07 Épisode 7.mp3"
        ]
    );
    let folder = dir.path().join("Podcast");
    assert_eq!(
        std::fs::read(folder.join("2026-11-07 Épisode 7.mp3")).unwrap(),
        b"/ep7.mp3".repeat(10)
    );

    // Inchangé : `304`, rien de pris.
    let clock = at(0, 13, 0);
    CLOCK_D.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(0));
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.path == "/rss.xml" && r.header("If-None-Match") == Some("\"v7\"")),
        "lecture conditionnelle"
    );

    // Un nouvel épisode : lui seul ; les anciens (1 à 4) ne sont jamais pris.
    FEED_EPISODES.store(8, Ordering::SeqCst);
    let clock = at(0, 14, 0);
    CLOCK_D.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(1));
    let tasks = feed_files(&engine, 4).await;
    assert_eq!(
        tasks.last().unwrap().file_name.as_deref(),
        Some("2026-11-08 Épisode 8.mp3")
    );
    let asked: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    for never in ["/ep1.mp3", "/ep4.mp3", "/ep6.mp4"] {
        assert!(!asked.iter().any(|p| p == never), "{never} demandé");
    }

    // En erreur : gardée, sans rien prendre ; le passage suivant repart.
    FEED_FAIL.store(true, Ordering::SeqCst);
    let clock = at(0, 15, 0);
    CLOCK_D.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(0));
    assert_eq!(p.feed.error.as_deref(), Some("le serveur a répondu 500"));
    assert_eq!(p.feed.etag.as_deref(), Some("\"v8\""), "validateurs gardés");
    crate::testing::stop(&engine).await;
}

/// Port du serveur de `guarded_feed_site`, pour les adresses absolues qu'il écrit.
static GUARDED_PORT: AtomicU16 = AtomicU16::new(0);
static CLOCK_E: AtomicI64 = AtomicI64::new(0);

fn clock_e(_: &Connection) -> LocalNow {
    fixed(CLOCK_E.load(Ordering::SeqCst))
}

/// Un flux dont l'épisode 1 est sur son hôte et l'épisode 2 sur `localhost` (même serveur,
/// autre nom : réseau local) ; `/blog` annonce un flux sur `localhost`.
fn guarded_feed_site() -> Server {
    let server = serve_paced(
        |r| {
            let port = GUARDED_PORT.load(Ordering::SeqCst);
            let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
                "/blog" => (
                    "text/html",
                    format!(
                        r#"<html><head><link rel="alternate" type="application/rss+xml" href="http://localhost:{port}/rss.xml"></head></html>"#
                    )
                    .into_bytes(),
                ),
                "/rss.xml" => (
                    "application/rss+xml",
                    format!(
                        r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Podcast</title>
<item><title>Épisode 2</title><guid>ep-2</guid><pubDate>Mon, 02 Nov 2026 10:00:00 GMT</pubDate>
<enclosure url="http://localhost:{port}/ep2.mp3" type="audio/mpeg"/></item>
<item><title>Épisode 1</title><guid>ep-1</guid><pubDate>Sun, 01 Nov 2026 10:00:00 GMT</pubDate>
<enclosure url="/ep1.mp3" type="audio/mpeg"/></item></channel></rss>"#
                    )
                    .into_bytes(),
                ),
                path if path.starts_with("/ep") => ("audio/mpeg", path.as_bytes().repeat(10)),
                _ => return reply("404 Not Found", &[("Content-Length", "0")], b""),
            };
            reply(
                "200 OK",
                &[
                    ("Content-Type", kind),
                    ("Content-Length", &body.len().to_string()),
                ],
                &body,
            )
        },
        None,
    );
    let base = server.url("");
    let port = base.rsplit(':').next().unwrap().trim_end_matches('/');
    GUARDED_PORT.store(port.parse().unwrap(), Ordering::SeqCst);
    server
}

/// Garde du réseau local des flux (audit S1, décision de l'utilisateur du 2026-12-05 : comme
/// G1) : un flux public (simulé : `site_start_public`) ne fait pas lire au moteur une pièce
/// jointe du réseau local ; le passage le dit, l'élément est noté vu et ne revient pas ; une
/// page publique qui annonce un flux du réseau local n'est pas suivie.
#[tokio::test]
async fn a_public_feed_never_makes_the_engine_read_the_local_network() {
    let clock = at(0, 12, 0);
    CLOCK_E.store(clock, Ordering::SeqCst);
    let server = guarded_feed_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            site_start_public: true,
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            clock: clock_e,
            check_every: Duration::from_millis(20),
            ..Planning::default()
        },
    })
    .unwrap();
    let feed = |name: &str, path: &str| ProjectSpec {
        page_url: server.url(path),
        filters: Filters::default(),
        kind: ProjectKind::Feed,
        feed_first: 5,
        video: None,
        ..spec(name, &server, dir.path())
    };
    let id = engine
        .set_project(None, feed("Podcast", "/rss.xml"))
        .await
        .unwrap();
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(1));
    assert_eq!(
        p.feed.error.as_deref(),
        Some("adresse du réseau local refusée : le flux est sur le réseau public")
    );
    let tasks = feed_files(&engine, 1).await;
    assert_eq!(
        tasks[0].file_name.as_deref(),
        Some("2026-11-01 Épisode 1.mp3")
    );

    // Passage suivant : l'élément refusé est vu, il ne revient pas.
    let clock = at(0, 13, 0);
    CLOCK_E.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!((p.feed.found, p.feed.error.as_deref()), (Some(0), None));

    // Une page publique qui annonce un flux du réseau local.
    let page = engine
        .set_project(None, feed("Page", "/blog"))
        .await
        .unwrap();
    engine.run_project(&page).await.unwrap();
    let p = feed_pass(&engine, &page, clock).await;
    assert_eq!(p.feed.found, Some(0));
    assert!(p.feed.error.is_some(), "flux annoncé refusé");
    assert_eq!(
        p.spec.page_url,
        server.url("/blog"),
        "flux annoncé non gardé"
    );

    let asked: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert!(
        !asked.iter().any(|p| p == "/ep2.mp3"),
        "pièce jointe locale lue"
    );
    assert_eq!(
        asked.iter().filter(|p| *p == "/rss.xml").count(),
        2,
        "flux annoncé lu : {asked:?}"
    );
    assert_eq!(engine.snapshot().await.unwrap().tasks.len(), 1);
    crate::testing::stop(&engine).await;
}

static CLOCK_F: AtomicI64 = AtomicI64::new(0);
static CLOCK_G: AtomicI64 = AtomicI64::new(0);

fn clock_f(_: &Connection) -> LocalNow {
    fixed(CLOCK_F.load(Ordering::SeqCst))
}

fn clock_g(_: &Connection) -> LocalNow {
    fixed(CLOCK_G.load(Ordering::SeqCst))
}

/// Épisodes de la chaîne de `channel_site` (le n-ième, du jour n de novembre).
static CHANNEL_EPISODES: AtomicUsize = AtomicUsize::new(3);
/// La chaîne a aussi un élément sans lien et une deuxième bande-annonce, plus récents que
/// tous.
static CHANNEL_LINKLESS: AtomicBool = AtomicBool::new(false);

/// Une chaîne vidéo : `/c/chaine` annonce son flux `/flux.xml`, dont chaque élément mène à
/// la page de sa vidéo (`/w/<n>`), avec une pièce jointe ignorée en mode vidéos ; une
/// bande-annonce plus ancienne ; `/v.mp4` est le flux que rend le faux yt-dlp.
fn channel_site() -> Server {
    serve_paced(
        |r| {
            let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
                "/c/chaine" => (
                    "text/html",
                    br#"<html><head><link rel="alternate" type="application/rss+xml" title="Chaine" href="/flux.xml"></head></html>"#.to_vec(),
                ),
                "/flux.xml" => {
                    let mut items: String = (1..=CHANNEL_EPISODES.load(Ordering::SeqCst))
                        .rev()
                        .map(|n| {
                            format!(
                                r#"<item><title>Épisode {n}</title><link>/w/{n}</link><guid>ep-{n}</guid>
<pubDate>Mon, {n:02} Nov 2026 10:00:00 GMT</pubDate>
<enclosure url="/ep{n}.mp4" length="100" type="video/mp4"/></item>"#
                            )
                        })
                        .collect();
                    items.push_str(
                        r#"<item><title>Bande-annonce</title><link>/w/ba</link><guid>ba</guid>
<pubDate>Sat, 31 Oct 2026 10:00:00 GMT</pubDate></item>"#,
                    );
                    if CHANNEL_LINKLESS.load(Ordering::SeqCst) {
                        items.insert_str(
                            0,
                            r#"<item><title>Épisode sans lien</title><guid>sans-lien</guid>
<pubDate>Mon, 30 Nov 2026 10:00:00 GMT</pubDate></item>
<item><title>Bande-annonce 2</title><link>/w/ba2</link><guid>ba2</guid>
<pubDate>Sun, 29 Nov 2026 10:00:00 GMT</pubDate></item>"#,
                        );
                    }
                    (
                        "application/rss+xml",
                        format!(
                            r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Chaîne libre</title>{items}</channel></rss>"#
                        )
                        .into_bytes(),
                    )
                }
                "/v.mp4" => ("video/mp4", vec![b'v'; 2048]),
                _ => return reply("404 Not Found", &[("Content-Length", "0")], b""),
            };
            reply(
                "200 OK",
                &[
                    ("Content-Type", kind),
                    ("Content-Length", &body.len().to_string()),
                ],
                &body,
            )
        },
        None,
    )
}

/// Un moteur avec de faux outils de la vidéo (prêts avec `ready`, sinon absents).
fn video_engine(
    dir: &Path,
    clock: fn(&Connection) -> LocalNow,
    server: &Server,
    ready: bool,
) -> Engine {
    let fake = dir.join("faux");
    let sources = if ready {
        let answer = serde_json::json!({
            "title": "Titre de yt-dlp", "duration": 6.0,
            "requested_formats": [
                {"format_id": "f1", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a",
                 "protocol": "http", "url": server.url("/v.mp4")}
            ]
        })
        .to_string();
        crate::media::tools::Sources {
            local_ytdlp: Some(crate::testing::tools::fake_ytdlp_media(
                &fake, &answer, b"x", 0,
            )),
            local_ffmpeg: Some(crate::testing::tools::fake_ffmpeg(&fake, "6.0")),
            system_ffmpeg: false,
            ..Default::default()
        }
    } else {
        crate::media::tools::Sources {
            system_ffmpeg: false,
            ..Default::default()
        }
    };
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            media: crate::media::Options {
                sources,
                dir: None,
                fragment_stall: None,
            },
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            clock,
            check_every: Duration::from_millis(20),
            ..Planning::default()
        },
    })
    .unwrap()
}

/// Un abonnement vidéo sur la chaîne de `channel_site`.
fn channel(name: &str, server: &Server, dest: &Path, first: u32) -> ProjectSpec {
    ProjectSpec {
        page_url: server.url("/c/chaine"),
        filters: Filters::default(),
        kind: ProjectKind::Feed,
        feed_first: first,
        video: Some(VideoFeed {
            quality: VideoQuality::Max(720),
            subtitles: vec!["fr".into()],
            title_filter: Some("épisode".into()),
        }),
        ..spec(name, server, dest)
    }
}

/// Le nombre de tâches de l'instantané, quand il vaut `count`.
async fn task_count(engine: &Engine, count: usize) {
    timeout(WAIT, async {
        loop {
            let n = engine.snapshot().await.unwrap().tasks.len();
            if n == count {
                return;
            }
            assert!(n < count, "trop de tâches : {n}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("tâches du flux");
}

/// Abonnements vidéo (SPEC §7.23, décisions de l'utilisateur du 2026-12-15) : réglages
/// vérifiés ; la page de la chaîne annonce son flux ; le lien de chaque élément nouveau
/// devient une tâche vidéo (plafond de qualité, sous-titres, nom « date titre » dans le
/// sous-dossier du projet, pièces jointes ignorées) ; le filtre du titre écarte la
/// bande-annonce ; 10 vidéos au plus par passage, le reste au suivant ; un élément sans
/// lien est noté vu et le passage le dit ; le titre du flux lu est gardé.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_video_feed_hands_each_new_item_to_ytdlp() {
    let clock = at(0, 12, 0);
    CLOCK_F.store(clock, Ordering::SeqCst);
    let server = channel_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = video_engine(dir.path(), clock_f, &server, true);

    // Réglages refusés : plus de 10 au premier passage, filtres de fichiers, expression
    // invalide, langue invalide, vidéos d'une copie de site.
    let base = channel("Chaîne", &server, dir.path(), 2);
    let with = |change: &dyn Fn(&mut ProjectSpec)| {
        let mut spec = base.clone();
        change(&mut spec);
        spec
    };
    for refused in [
        with(&|s| s.feed_first = 11),
        with(&|s| s.filters.extensions = vec!["mp4".into()]),
        with(&|s| s.video.as_mut().unwrap().title_filter = Some("(".into())),
        with(&|s| s.video.as_mut().unwrap().subtitles = vec!["f r".into()]),
        with(&|s| s.kind = ProjectKind::Site),
    ] {
        let result = engine.set_project(None, refused).await;
        assert!(
            matches!(result, Err(EngineError::BadRequest(_))),
            "{result:?}"
        );
    }
    let id = engine.set_project(None, base.clone()).await.unwrap();

    // Premier passage : les 2 plus récents ; épisode 1 et bande-annonce notés vus.
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!((p.feed.found, p.feed.error.as_deref()), (Some(2), None));
    assert_eq!(p.spec.page_url, server.url("/flux.xml"));
    assert_eq!(p.feed.title.as_deref(), Some("Chaîne libre"));
    assert_eq!(p.spec.video, base.video, "réglages gardés");
    let tasks = feed_files(&engine, 2).await;
    let names: Vec<&str> = tasks
        .iter()
        .filter_map(|t| t.file_name.as_deref())
        .collect();
    assert_eq!(
        names,
        ["2026-11-02 Épisode 2.mp4", "2026-11-03 Épisode 3.mp4"]
    );
    let folder = dir.path().join("Chaîne");
    assert!(folder.join("2026-11-03 Épisode 3.mp4").exists());
    {
        let conn = Connection::open(dir.path().join("auro.db")).unwrap();
        let mut stmt = conn
            .prepare("SELECT page_url, format_selector, subtitles_json FROM media_jobs ORDER BY page_url")
            .unwrap();
        let jobs: Vec<(String, String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].0, server.url("/w/2"));
        assert_eq!(jobs[1].0, server.url("/w/3"));
        for (_, format, subtitles) in &jobs {
            assert_eq!(format, "bv*[height<=720]+ba/b[height<=720]/wv*+ba/w");
            assert!(subtitles.as_deref().unwrap_or_default().contains("fr"));
        }
    }
    let asked: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert!(
        !asked.iter().any(|p| p.starts_with("/ep")),
        "pièce jointe demandée : {asked:?}"
    );

    // Douze nouveaux épisodes, un élément sans lien et une bande-annonce écartée par le
    // filtre du titre : 10 vidéos, puis les 2 autres.
    CHANNEL_EPISODES.store(15, Ordering::SeqCst);
    CHANNEL_LINKLESS.store(true, Ordering::SeqCst);
    let clock = at(0, 13, 0);
    CLOCK_F.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(10));
    assert_eq!(
        p.feed.error.as_deref(),
        Some("élément sans lien vers sa page : ignoré")
    );
    task_count(&engine, 12).await;
    let clock = at(0, 14, 0);
    CLOCK_F.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!((p.feed.found, p.feed.error.as_deref()), (Some(2), None));
    task_count(&engine, 14).await;
    let clock = at(0, 15, 0);
    CLOCK_F.store(clock, Ordering::SeqCst);
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!((p.feed.found, p.feed.error.as_deref()), (Some(0), None));
    let conn = Connection::open(dir.path().join("auro.db")).unwrap();
    let mut stmt = conn.prepare("SELECT page_url FROM media_jobs").unwrap();
    let mut pages: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(stmt);
    drop(conn);
    pages.sort();
    pages.dedup();
    assert_eq!(pages.len(), 14, "chaque vidéo une fois");
    for never in ["/w/1", "/w/ba", "/w/ba2"] {
        assert!(!pages.iter().any(|u| u.ends_with(never)), "{never} pris");
    }
    crate::testing::stop(&engine).await;
}

/// Abonnement vidéo sans les outils (décision du 2026-12-15) : le passage s'arrête sur
/// « outils vidéo manquants » sans rien noter vu ; un flux en fichiers joints n'en a pas
/// besoin.
#[tokio::test]
async fn a_video_feed_waits_for_the_tools() {
    let clock = at(0, 12, 0);
    CLOCK_G.store(clock, Ordering::SeqCst);
    let server = channel_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = video_engine(dir.path(), clock_g, &server, false);
    let id = engine
        .set_project(None, channel("Chaîne", &server, dir.path(), 2))
        .await
        .unwrap();
    engine.run_project(&id).await.unwrap();
    let p = feed_pass(&engine, &id, clock).await;
    assert_eq!(p.feed.found, Some(0));
    assert_eq!(
        p.feed.error.as_deref(),
        Some("outils vidéo manquants : yt-dlp, ffmpeg ou ffprobe n'est pas installé")
    );
    let seen: i64 = Connection::open(dir.path().join("auro.db"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM feed_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(seen, 0, "les éléments reviendront après l'installation");
    assert!(engine.snapshot().await.unwrap().tasks.is_empty());
    crate::testing::stop(&engine).await;
}
