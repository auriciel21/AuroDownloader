//! Gardes de la base réelle (SPEC §4.6). Audit R3 : `aurod` lancé avec `AURO_ENDPOINT` (navigateur d'essai, relais) et sans
//! `--db` refuse de démarrer, au lieu d'ouvrir la base par défaut, celle du moteur réel.
//!
//! Le dossier des données est redirigé vers un dossier temporaire : même si le garde
//! manquait, le test n'ouvrirait jamais la vraie base de l'utilisateur.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use auro_engine::launch::{ConnectError, TEST_BUILD_EXIT, connect_or_start};
use auro_engine::paths;
use auro_engine::rpc::local;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn auro_endpoint_without_a_database_refuses_to_start() {
    let data = tempfile::tempdir().unwrap();
    let endpoint = if cfg!(windows) {
        format!(r"\\.\pipe\auro-essai-r3-{}", std::process::id())
    } else {
        data.path()
            .join("essai.sock")
            .to_string_lossy()
            .into_owned()
    };
    let (code, stderr) = refused(data.path(), &endpoint, &[]);
    assert_ne!(code, Some(0), "{stderr}");
    assert!(stderr.contains("AURO_ENDPOINT"), "{stderr}");
}

/// Incident du 2026-12-29 : un `aurod` d'essai lancé par le vrai relais, au point d'accès par
/// défaut, avait migré la base réelle. Il la refuse désormais, donnée par `--db` ou prise par
/// défaut, même pour effacer ses secrets, et n'y touche pas.
#[test]
fn a_test_build_never_opens_the_real_database() {
    if paths::RELEASE_BUILD {
        return; // Construit avec la marque : rien à refuser.
    }
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join(if cfg!(windows) {
        "AuroDownloader"
    } else {
        "aurodownloader"
    });
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join("auro.db");
    std::fs::write(&db, b"base de l'utilisateur").unwrap();
    let given = db.to_string_lossy().into_owned();
    // Jamais le vrai point d'accès : le défaut est imité par --db, sur un point d'essai.
    let endpoint = if cfg!(windows) {
        format!(r"\\.\pipe\auro-essai-garde-{}", std::process::id())
    } else {
        data.path().join("g.sock").to_string_lossy().into_owned()
    };
    for args in [
        vec!["--db", given.as_str()],
        vec!["--db", given.as_str(), "--erase-secrets"],
    ] {
        let (code, stderr) = refused(data.path(), &endpoint, &args);
        assert_eq!(code, Some(TEST_BUILD_EXIT), "{stderr}");
        assert!(stderr.contains("AURO_RELEASE_BUILD"), "{stderr}");
    }
    assert_eq!(std::fs::read(&db).unwrap(), b"base de l'utilisateur");
    assert_eq!(walk(data.path()), [db]);
}

/// L'incident du 2026-12-29 rejoué : un client (le relais) lance, par `AURO_DAEMON`, un moteur
/// d'essai au point d'accès par défaut et sans base. Il apprend le refus aussitôt. Le client
/// est ce programme de test relancé, avec un utilisateur et des dossiers imités : ni le point
/// d'accès ni la base ne sont ceux de l'utilisateur.
#[test]
fn a_client_learns_at_once_that_its_engine_is_a_test_build() {
    if paths::RELEASE_BUILD {
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let user = format!("auro-essai-{}", std::process::id());
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "client_of_the_incident",
            "--nocapture",
        ])
        .env("AURO_DAEMON", env!("CARGO_BIN_EXE_aurod"))
        .env_remove("AURO_ENDPOINT")
        .env("USERNAME", &user)
        .env("USER", &user)
        .env("LOCALAPPDATA", data.path())
        .env("XDG_DATA_HOME", data.path())
        .env("XDG_RUNTIME_DIR", data.path().join("run"))
        .env("HOME", data.path())
        .env("AURO_ESSAI_INCIDENT", &user)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("refus reçu"), "{said}");
    let left = walk(data.path());
    assert!(!left.iter().any(|p| p.ends_with("auro.db")), "{left:?}");
}

/// Le client du test précédent, dans son environnement imité ; ne fait rien sans lui.
#[tokio::test]
#[ignore = "lancé par a_client_learns_at_once_that_its_engine_is_a_test_build"]
async fn client_of_the_incident() {
    let endpoint = paths::default_endpoint();
    match std::env::var("AURO_ESSAI_INCIDENT") {
        Ok(user) if user.starts_with("auro-essai-") => {
            assert!(cfg!(unix) || endpoint.ends_with(&user), "{endpoint}");
        }
        _ => return,
    }
    let started = Instant::now();
    let connect = || local::connect(&endpoint);
    match connect_or_start(&endpoint, true, None, None, || Ok(()), connect).await {
        Err(ConnectError::TestBuild(_)) => {
            assert!(
                started.elapsed() < Duration::from_secs(8),
                "refus trop tardif"
            );
            println!("refus reçu");
        }
        Err(e) => panic!("{e}"),
        Ok((mut read, mut write)) => {
            // Il a démarré : arrêté par sa propre connexion, avant l'échec du test.
            let stop = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"engine.shutdown\"}\n";
            write.write_all(stop.as_bytes()).await.unwrap();
            let _ = read.read_to_end(&mut Vec::new()).await;
            panic!("le moteur d'essai a ouvert la base par défaut");
        }
    }
}

/// Lance `aurod`, dossier des données redirigé dans `data`, et attend son refus : code de
/// sortie et message. Il ne doit créer aucune base.
fn refused(data: &Path, endpoint: &str, args: &[&str]) -> (Option<i32>, String) {
    let before = walk(data);
    let mut child = Command::new(env!("CARGO_BIN_EXE_aurod"))
        .args(args)
        .env("AURO_ENDPOINT", endpoint)
        .env("LOCALAPPDATA", data)
        .env("XDG_DATA_HOME", data)
        .env("HOME", data)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if started.elapsed() > Duration::from_secs(20) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let Some(status) = status else {
        // Il a démarré : arrêté par son propre identifiant, jamais par son nom.
        let _ = child.kill();
        let _ = child.wait();
        panic!("aurod a démarré sur le point d'accès {endpoint} ({args:?})");
    };
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
    assert_eq!(walk(data), before, "rien de créé");
    (status.code(), stderr)
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}
