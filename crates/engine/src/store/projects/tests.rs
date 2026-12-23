use super::*;
use crate::store::open_in_memory;

fn spec(name: &str) -> ProjectSpec {
    ProjectSpec {
        name: name.into(),
        page_url: "https://exemple.org/doc/".into(),
        settings: Settings {
            depth: 2,
            max_pages: 200,
            max_bytes: 1 << 30,
            exclude: Some("(?i)logout".into()),
            same_folder: true,
            ignore_robots: false,
        },
        filters: Filters {
            extensions: vec!["pdf".into(), "zip".into()],
            regex: Some("rapport".into()),
            min_size: Some(1024),
            max_size: None,
        },
        copy_site: false,
        keep_tree: true,
        dest_dir: Some("/tmp/projets".into()),
        queue_id: None,
        schedule: Some(Schedule::At {
            minute: 9 * 60 + 30,
            days: 0b001_1111,
        }),
        new_only: false,
        kind: ProjectKind::Site,
        feed_first: DEFAULT_FEED_FIRST,
        video: None,
    }
}

#[test]
fn a_project_is_saved_read_and_replaced_keeping_its_task() {
    let conn = open_in_memory().unwrap();
    let id = create(&conn, &spec("Docs"), Some(5_000), false, false).unwrap();
    let saved = get(&conn, &id).unwrap().unwrap();
    assert_eq!(saved.spec, spec("Docs"));
    assert_eq!(saved.next_run_at, Some(5_000));
    assert_eq!((saved.task_id, saved.last_run_at), (None, None));
    assert!(
        name_taken(&conn, "docs", None).unwrap(),
        "sans tenir compte de la casse"
    );
    assert!(!name_taken(&conn, "Docs", Some(&id)).unwrap(), "lui-même");

    // Une tâche (la clé étrangère l'exige), son lancement, puis un remplacement.
    let queue = crate::store::tasks::ensure_queue(&conn, "default").unwrap();
    crate::store::tests::insert_task(&conn, "t1", &queue, "completed").unwrap();
    mark_run(&conn, &id, Some("t1"), 7_000).unwrap();
    let mut other = spec("Docs");
    other.copy_site = true;
    other.filters = Filters::default();
    other.schedule = None;
    assert!(replace(&conn, &id, &other, None, false).unwrap());
    let saved = get(&conn, &id).unwrap().unwrap();
    assert_eq!(saved.spec, other);
    assert_eq!(saved.task_id.as_deref(), Some("t1"));
    assert_eq!(saved.last_run_at, Some(7_000));
    assert!(!replace(&conn, "absent", &other, None, false).unwrap());

    // À intervalle, nouveaux seulement (F-47) : l'heure fixe s'efface.
    let watched = ProjectSpec {
        schedule: Some(Schedule::Every { minutes: 90 }),
        new_only: true,
        ..spec("Docs")
    };
    assert!(replace(&conn, &id, &watched, Some(8_000), false).unwrap());
    let saved = get(&conn, &id).unwrap().unwrap();
    assert_eq!(saved.spec, watched);
    let (time, days): (Option<String>, i64) = conn
        .query_row(
            "SELECT schedule_time, schedule_days FROM projects WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((time, days), (None, 0));
    let interval = create(
        &conn,
        &ProjectSpec {
            name: "Flux".into(),
            ..watched.clone()
        },
        None,
        false,
        false,
    )
    .unwrap();
    assert_eq!(
        get(&conn, &interval).unwrap().unwrap().spec.schedule,
        watched.schedule
    );
    assert!(delete(&conn, &interval).unwrap());

    // La tâche retirée : le projet reste, sans tâche.
    conn.execute("DELETE FROM tasks WHERE id = 't1'", [])
        .unwrap();
    assert_eq!(get(&conn, &id).unwrap().unwrap().task_id, None);
    assert!(delete(&conn, &id).unwrap());
    assert!(!delete(&conn, &id).unwrap());
}

#[test]
fn due_projects_come_in_order_and_a_one_time_schedule_is_cleared() {
    let conn = open_in_memory().unwrap();
    let late = create(&conn, &spec("B"), Some(2_000), false, false).unwrap();
    let early = create(&conn, &spec("A"), Some(1_000), true, false).unwrap();
    let _manual = create(
        &conn,
        &ProjectSpec {
            schedule: None,
            ..spec("C")
        },
        None,
        false,
        false,
    )
    .unwrap();
    let due_ids =
        |now| -> Vec<String> { due(&conn, now).unwrap().into_iter().map(|p| p.id).collect() };
    assert!(due_ids(999).is_empty());
    assert_eq!(due_ids(2_000), [early.clone(), late.clone()]);
    assert_eq!(next_due(&conn).unwrap(), Some(1_000));
    assert!(get(&conn, &early).unwrap().unwrap().public_only);

    mark_skipped(&conn, &late, 2_100).unwrap();
    assert_eq!(
        get(&conn, &late).unwrap().unwrap().last_skipped_at,
        Some(2_100)
    );
    set_next_run(&conn, &late, Some(9_000)).unwrap();
    set_next_run(&conn, &early, None).unwrap();
    let early = get(&conn, &early).unwrap().unwrap();
    assert_eq!((early.next_run_at, early.spec.schedule), (None, None));
    assert_eq!(due_ids(5_000), Vec::<String>::new());
    assert_eq!(next_due(&conn).unwrap(), Some(9_000));
    let names: Vec<String> = list(&conn)
        .unwrap()
        .into_iter()
        .map(|p| p.spec.name)
        .collect();
    assert_eq!(names, ["A", "B", "C"]);
}

/// Pause (migration 35, SPEC §7.27) : un projet en pause n'est jamais dû, même avec une
/// heure prévue ; son programme reste ; la reprise lui rend une heure.
#[test]
fn a_paused_project_keeps_its_schedule_and_is_never_due() {
    let conn = open_in_memory().unwrap();
    let paused = create(&conn, &spec("Pause"), None, false, true).unwrap();
    let project = get(&conn, &paused).unwrap().unwrap();
    assert!(project.paused);
    assert_eq!(project.next_run_at, None);
    assert_eq!(project.spec.schedule, spec("Pause").schedule);
    // Même avec une heure écrite à côté, un projet en pause n'est pas dû.
    conn.execute(
        "UPDATE projects SET next_run_at = 1000 WHERE id = ?1",
        [&paused],
    )
    .unwrap();
    assert!(due(&conn, 5_000).unwrap().is_empty());
    assert_eq!(next_due(&conn).unwrap(), None);

    assert!(set_paused(&conn, &paused, false, Some(3_000)).unwrap());
    let project = get(&conn, &paused).unwrap().unwrap();
    assert!(!project.paused);
    assert_eq!(project.next_run_at, Some(3_000));
    assert_eq!(due(&conn, 5_000).unwrap().len(), 1);
    assert!(set_paused(&conn, &paused, true, None).unwrap());
    let project = get(&conn, &paused).unwrap().unwrap();
    assert!(project.paused && project.next_run_at.is_none());
    assert_eq!(project.spec.schedule, spec("Pause").schedule);
    assert!(!set_paused(&conn, "absent", true, None).unwrap());

    // Remplacé, il prend la pause donnée.
    assert!(replace(&conn, &paused, &spec("Pause"), Some(4_000), false).unwrap());
    assert!(!get(&conn, &paused).unwrap().unwrap().paused);
}

#[test]
fn a_feed_keeps_its_validators_its_last_pass_and_the_items_it_saw() {
    let mut conn = open_in_memory().unwrap();
    let feed = ProjectSpec {
        kind: ProjectKind::Feed,
        feed_first: 0,
        video: None,
        copy_site: false,
        ..spec("Podcast")
    };
    let id = create(&conn, &feed, None, false, false).unwrap();
    let saved = get(&conn, &id).unwrap().unwrap();
    assert_eq!(saved.spec, feed);
    assert_eq!(saved.feed, FeedState::default());
    assert!(!feed_seen_any(&conn, &id).unwrap());

    let pass = |validators, found, error| FeedPass {
        announced: None,
        validators,
        found,
        error,
        at: 9_000,
        title: None,
    };
    save_feed_pass(
        &conn,
        &id,
        &FeedPass {
            announced: Some("https://exemple.org/rss.xml"),
            title: Some("Podcast libre"),
            ..pass(Some((Some("\"v1\""), None)), 2, None)
        },
    )
    .unwrap();
    // Une erreur garde les validateurs d'avant, et le titre lu.
    save_feed_pass(&conn, &id, &pass(None, 0, Some("le serveur a répondu 500"))).unwrap();
    let saved = get(&conn, &id).unwrap().unwrap();
    assert_eq!(saved.spec.page_url, "https://exemple.org/rss.xml");
    assert_eq!(
        saved.feed,
        FeedState {
            etag: Some("\"v1\"".into()),
            last_modified: None,
            found: Some(0),
            error: Some("le serveur a répondu 500".into()),
            checked_at: Some(9_000),
            title: Some("Podcast libre".into()),
        }
    );

    mark_feed_items(&mut conn, &id, &[("ep-1", true), ("ep-2", false)], 9_000).unwrap();
    mark_feed_items(&mut conn, &id, &[("ep-2", true)], 9_500).unwrap();
    assert!(feed_seen_any(&conn, &id).unwrap());
    let seen = feed_seen(&conn, &id, &["ep-1", "ep-2", "ep-3"]).unwrap();
    assert_eq!(seen.len(), 2);
    assert!(!seen.contains("ep-3"));
    let taken: i64 = conn
        .query_row(
            "SELECT taken FROM feed_items WHERE item_key = 'ep-2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(taken, 0, "un élément noté le reste tel quel");

    // Oublier un flux (autre adresse, ou devenu une copie) efface tout ce qu'il a lu.
    forget_feed(&conn, &id).unwrap();
    assert!(!feed_seen_any(&conn, &id).unwrap());
    assert_eq!(get(&conn, &id).unwrap().unwrap().feed, FeedState::default());
}

/// Un flux en mode vidéos (SPEC §7.23, « Abonnements vidéo », migration 32) : qualité,
/// sous-titres et filtre du titre gardés, puis remplacés ; de nouveau en fichiers joints.
#[test]
fn a_video_feed_keeps_its_settings() {
    let conn = crate::store::open_in_memory().unwrap();
    let videos = ProjectSpec {
        kind: ProjectKind::Feed,
        copy_site: false,
        video: Some(VideoFeed {
            quality: VideoQuality::Max(720),
            subtitles: vec!["fr".into(), "en".into()],
            title_filter: Some("(?i)épisode".into()),
        }),
        ..spec("Chaîne")
    };
    let id = create(&conn, &videos, None, false, false).unwrap();
    assert_eq!(get(&conn, &id).unwrap().unwrap().spec, videos);
    let best = ProjectSpec {
        video: Some(VideoFeed {
            quality: VideoQuality::Best,
            subtitles: Vec::new(),
            title_filter: None,
        }),
        ..videos.clone()
    };
    assert!(replace(&conn, &id, &best, None, false).unwrap());
    assert_eq!(get(&conn, &id).unwrap().unwrap().spec, best);
    let row: (String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT feed_mode, video_quality, video_subtitles FROM projects",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(row, ("videos".into(), None, None));
    let files = ProjectSpec {
        video: None,
        ..videos
    };
    assert!(replace(&conn, &id, &files, None, false).unwrap());
    assert_eq!(get(&conn, &id).unwrap().unwrap().spec, files);
}

/// Les plafonds de qualité : texte du protocole et sélecteur de yt-dlp.
#[test]
fn video_qualities_read_and_select() {
    for text in ["best", "1080", "720", "480", "audio"] {
        assert_eq!(VideoQuality::parse(text).unwrap().as_str(), text);
    }
    for text in ["", "360", "2160", "Best", "720p"] {
        assert_eq!(VideoQuality::parse(text), None, "{text}");
    }
    assert_eq!(VideoQuality::Best.format(), None);
    assert_eq!(
        VideoQuality::Max(480).format().unwrap(),
        "bv*[height<=480]+ba/b[height<=480]/wv*+ba/w"
    );
    assert_eq!(VideoQuality::Audio.format().unwrap(), "ba/w");
}

/// Les qualités d'une liste de lecture (SPEC §7.29) : mêmes sélecteurs dans la page
/// (`videoQualityFormat` de `ui/src/model.js`), comme le plafond de la liste.
#[test]
fn the_page_asks_the_same_formats() {
    let model = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/model.js"),
    )
    .unwrap();
    let height = VideoQuality::Max(1080)
        .format()
        .unwrap()
        .replace("1080", "${quality}");
    assert!(
        model.contains(&format!("return `{height}`;")),
        "sélecteur d'un plafond différent dans ui/src/model.js"
    );
    let audio = VideoQuality::Audio.format().unwrap();
    assert!(
        model.contains(&format!("if (quality === \"audio\") return \"{audio}\";")),
        "sélecteur du son seul différent dans ui/src/model.js"
    );
    assert!(
        model.contains(&format!(
            "export const PLAYLIST_MAX = {};",
            crate::media::extract::MAX_PLAYLIST
        )),
        "PLAYLIST_MAX différent dans ui/src/model.js"
    );
}
