use super::*;
use crate::store::history::{self, HistoryFilter};
use crate::store::{MIGRATIONS, open_in_memory, settings, tasks};

/// Torrent ou copie de site dans la liste, dans l'état voulu.
fn task(conn: &Connection, id: &str, kind: &str, name: &str, state: &str) {
    let queue = tasks::ensure_queue(conn, "default").unwrap();
    conn.execute(
        "INSERT INTO tasks (id, queue_id, kind, state, position, display_name, dest_dir,
                            created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, '/dl', 0, 0)",
        params![id, queue, kind, state, name],
    )
    .unwrap();
}

fn file(conn: &Connection, task: &str, index: i64, path: &str, selected: bool) {
    conn.execute(
        "INSERT INTO task_files (task_id, file_index, path, length, selected)
         VALUES (?1, ?2, ?3, 1, ?4)",
        params![task, index, path, selected],
    )
    .unwrap();
}

fn item(conn: &Connection, task: &str, seq: i64, kind: &str, url: &str, path: Option<&str>) {
    conn.execute(
        "INSERT INTO site_items (task_id, seq, url, kind, state, path, run, fetched_run)
         VALUES (?1, ?2, ?3, ?4, 'done', ?5, 1, 1)",
        params![task, seq, url, kind, path],
    )
    .unwrap();
}

fn torrent(conn: &Connection, id: &str) {
    task(conn, id, "torrent", "Dossier partagé", "verifying");
    file(conn, id, 0, "docs/Notice été.pdf", true);
    file(conn, id, 1, "docs/rapport.pdf", true);
    file(conn, id, 2, "bonus/laisse-de-cote.pdf", false);
}

fn site(conn: &Connection, id: &str) {
    task(conn, id, "site", "exemple.org", "verifying");
    let page = "https://exemple.org:8080/guide/";
    item(
        conn,
        id,
        0,
        "page",
        page,
        Some("exemple.org+8080/guide/index.html"),
    );
    let pdf = "https://cdn.example/manuel.pdf";
    item(conn, id, 1, "file", pdf, Some("cdn.example/manuel.pdf"));
    let logo = "https://exemple.org:8080/logo.png";
    item(
        conn,
        id,
        2,
        "resource",
        logo,
        Some("exemple.org+8080/logo.png"),
    );
    // Lue seulement pour ses liens (mode `files`) : pas de chemin.
    item(conn, id, 3, "page", "https://exemple.org:8080/lue", None);
}

fn finish(conn: &mut Connection, id: &str) {
    tasks::complete_task(conn, id, &format!("/dl/{id}"), 10).unwrap();
}

/// Une entrée trouvée : sa tâche, puis le nombre et les noms des fichiers qui répondent.
type Found = (String, Option<(u64, Vec<String>)>);

fn search(conn: &Connection, text: &str) -> Vec<Found> {
    let filter = HistoryFilter {
        search: Some(text.into()),
        ..HistoryFilter::default()
    };
    let mut found: Vec<_> = history::list(conn, &filter)
        .unwrap()
        .into_iter()
        .map(|h| (h.task_id.unwrap(), h.inside.map(|i| (i.count, i.names))))
        .collect();
    found.sort();
    found
}

fn saved(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT names FROM history_files ORDER BY names")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn the_library_finds_what_a_download_contains_even_once_removed() {
    let mut conn = open_in_memory().unwrap();
    torrent(&conn, "t");
    site(&conn, "s");
    task(&conn, "f", "http", "notice seule.pdf", "verifying");
    for id in ["t", "s", "f"] {
        finish(&mut conn, id);
    }
    tasks::remove_task(&mut conn, "t").unwrap();
    tasks::remove_task(&mut conn, "s").unwrap();

    let one = |id: &str, names: &[&str]| {
        let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        (id.to_owned(), Some((names.len() as u64, names)))
    };
    let alone = |id: &str| (id.to_owned(), None);
    // Un mot, sans casse ni accents ; l'entrée d'un seul fichier par son nom.
    assert_eq!(
        search(&conn, "NOTICE"),
        [alone("f"), one("t", &["docs/Notice été.pdf"])]
    );
    assert_eq!(search(&conn, "fichier:notice"), search(&conn, "notice"));
    assert_eq!(
        search(&conn, "file:ete"),
        [one("t", &["docs/Notice été.pdf"])]
    );
    // Dossier compris, et valeurs en OU.
    assert_eq!(
        search(&conn, "fichier:docs/rap,manuel"),
        [one("s", &["manuel.pdf"]), one("t", &["docs/rapport.pdf"])]
    );
    // Le mot que l'entrée a déjà n'est pas montré comme un fichier trouvé.
    assert_eq!(
        search(&conn, "partage rapport"),
        [one("t", &["docs/rapport.pdf"])]
    );
    // Les termes peuvent répondre par des fichiers différents.
    assert_eq!(
        search(&conn, "fichier:rapport fichier:notice"),
        [one("t", &["docs/Notice été.pdf", "docs/rapport.pdf"])]
    );
    // Laissé de côté, image de décor, page non gardée, dossier de l'hôte : rien.
    for text in [
        "fichier:laisse",
        "fichier:logo",
        "fichier:lue",
        "fichier:8080",
    ] {
        assert_eq!(search(&conn, text), [], "{text}");
    }
    assert_eq!(
        search(&conn, "fichier:index"),
        [one("s", &["guide/index.html"])]
    );
    // Un nom de dossier n'est pas celui d'un fichier contenu.
    assert_eq!(search(&conn, "fichier:partage"), []);
    // Exclusions : le mot regarde l'entrée seule, `-fichier:` ses fichiers.
    assert_eq!(search(&conn, "-rapport").len(), 3);
    assert_eq!(search(&conn, "-fichier:rapport"), [alone("f"), alone("s")]);
    assert_eq!(search(&conn, "100%"), []);

    // Effacées avec leur entrée.
    assert_eq!(saved(&conn).len(), 2);
    history::clear(&conn, None).unwrap();
    assert!(saved(&conn).is_empty());
}

#[test]
fn a_failed_download_keeps_its_names_and_no_history_keeps_none() {
    let mut conn = open_in_memory().unwrap();
    torrent(&conn, "t");
    conn.execute("UPDATE tasks SET state = 'failed'", [])
        .unwrap();
    tasks::remove_task(&mut conn, "t").unwrap();
    assert_eq!(search(&conn, "fichier:rapport").len(), 1);

    let mut conn = open_in_memory().unwrap();
    settings::set_flag(&conn, settings::Flag::HistoryEnabled, false).unwrap();
    torrent(&conn, "t");
    finish(&mut conn, "t");
    tasks::remove_task(&mut conn, "t").unwrap();
    assert!(saved(&conn).is_empty());
}

#[test]
fn an_updated_copy_keeps_only_its_last_list() {
    let mut conn = open_in_memory().unwrap();
    site(&conn, "s");
    finish(&mut conn, "s");
    conn.execute("UPDATE tasks SET state = 'verifying' WHERE id = 's'", [])
        .unwrap();
    let url = "https://exemple.org:8080/neuf";
    item(&conn, "s", 4, "file", url, Some("exemple.org+8080/neuf"));
    finish(&mut conn, "s");
    assert_eq!(
        saved(&conn),
        ["guide/index.html\nmanuel.pdf\nneuf"],
        "deux entrées, une liste"
    );
    let filter = HistoryFilter::default();
    assert_eq!(history::list(&conn, &filter).unwrap().len(), 2);
    assert_eq!(search(&conn, "fichier:neuf").len(), 1);
}

#[test]
fn a_torrent_of_one_file_needs_no_list() {
    let mut conn = open_in_memory().unwrap();
    task(&conn, "t", "torrent", "debian.iso", "verifying");
    file(&conn, "t", 0, "debian.iso", true);
    finish(&mut conn, "t");
    assert!(saved(&conn).is_empty());
    assert_eq!(search(&conn, "fichier:debian"), [("t".into(), None)]);
}

#[test]
fn the_list_is_searched_term_by_term_before_the_end() {
    let conn = open_in_memory().unwrap();
    torrent(&conn, "t");
    site(&conn, "s");
    let found = |text: &str| -> Vec<(usize, Vec<(String, u64)>)> {
        find(&conn, &crate::search::parse(text))
            .unwrap()
            .into_iter()
            .map(|h| {
                let tasks = h.tasks.into_iter().map(|(id, i)| (id, i.count));
                (h.index, tasks.collect())
            })
            .collect()
    };
    let hit = |id: &str, n: u64| (id.to_owned(), n);
    assert_eq!(
        found("pdf ext:iso -rapport -fichier:index"),
        [(0, vec![hit("s", 1), hit("t", 2)]), (3, vec![hit("s", 1)]),],
        "rangs de la recherche lue ; un mot exclu ne regarde pas les fichiers"
    );
    assert_eq!(found("ext:iso >1G"), []);
    assert_eq!(found("absent"), [(0, vec![])]);
}

#[test]
fn many_matches_show_three_names_the_best_first() {
    let mut conn = open_in_memory().unwrap();
    task(&conn, "t", "torrent", "lot", "verifying");
    for i in 0..10 {
        file(&conn, "t", i, &format!("a{i}.txt"), true);
    }
    file(&conn, "t", 10, "b/a-final.txt", true);
    finish(&mut conn, "t");
    let found = search(&conn, "fichier:a fichier:final");
    let (count, names) = found[0].1.clone().unwrap();
    assert_eq!(count, 11);
    assert_eq!(names, ["b/a-final.txt", "a0.txt", "a1.txt"]);
}

/// Migration 41 : les entrées dont la tâche est encore dans la liste reçoivent leurs noms,
/// les mêmes que ceux d'une fin nouvelle ; les autres restent sans liste.
#[test]
fn migration_41_fills_the_entries_still_in_the_list() {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::store::configure(&conn).unwrap();
    crate::store::migrate(&mut conn, &MIGRATIONS[..40]).unwrap();
    torrent(&conn, "t");
    site(&conn, "s");
    task(&conn, "u", "torrent", "seul.iso", "completed");
    file(&conn, "u", 0, "seul.iso", true);
    conn.execute_batch(
        "INSERT INTO history (id, task_id, display_name, final_state, finished_at, kind)
         VALUES ('t1', 't', 'Dossier partagé', 'completed', 1, 'torrent'),
                ('t2', 't', 'Dossier partagé', 'completed', 2, 'torrent'),
                ('s1', 's', 'exemple.org', 'completed', 3, 'site'),
                ('u1', 'u', 'seul.iso', 'completed', 4, 'torrent'),
                ('v1', 'retiree', 'vieux', 'completed', 0, 'torrent');",
    )
    .unwrap();
    crate::store::migrate(&mut conn, MIGRATIONS).unwrap();
    let entries: Vec<String> = conn
        .prepare("SELECT history_id FROM history_files ORDER BY history_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(entries, ["s1", "t2"], "la dernière entrée de chaque tâche");
    let migrated = saved(&conn);
    for (entry, task) in [("s1", "s"), ("t2", "t")] {
        save(&conn, entry, task).unwrap();
    }
    assert_eq!(saved(&conn), migrated);
}

/// Mesure (SPEC §7.37) : `cargo test --release -p auro-engine --lib -- --ignored
/// measure_a_search_in_big_copies --nocapture`.
#[test]
#[ignore = "mesure, en --release"]
fn measure_a_search_in_big_copies() {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch("BEGIN").unwrap();
    for copy in 0..5 {
        let id = format!("s{copy}");
        task(&conn, &id, "site", "exemple.org", "verifying");
        for seq in 0..20_000 {
            let path = format!(
                "exemple.org/documentation/chapitre-{}/page-{seq}.html",
                seq % 97
            );
            let url = format!("https://{path}");
            item(&conn, &id, seq, "page", &url, Some(&path));
        }
    }
    conn.execute_batch("COMMIT").unwrap();
    let time = |what: &str, run: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        run();
        println!("{what} : {:?}", start.elapsed());
    };
    for copy in 0..5 {
        time("fin d'une copie", &mut || {
            finish(&mut conn, &format!("s{copy}"))
        });
    }
    for text in ["absent", "page-19999", "documentation chapitre"] {
        time(&format!("bibliothèque, {text:?}"), &mut || {
            search(&conn, text);
        });
        let terms = crate::search::parse(text);
        time(&format!("liste, {text:?}"), &mut || {
            find(&conn, &terms).unwrap();
        });
    }
    let bytes: i64 = conn
        .query_row("SELECT SUM(length(names)) FROM history_files", [], |r| {
            r.get(0)
        })
        .unwrap();
    println!("noms gardés : {bytes} octets");
}
