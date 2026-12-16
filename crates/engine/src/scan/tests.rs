//! Analyse antivirus (SPEC §7.26) : sorties de Defender et de ClamAV, réglages, et de vrais
//! programmes du système en guise d'antivirus « custom » (`cmd.exe` sous Windows, `/bin/sh`
//! ailleurs).

use std::path::Path;
use std::time::Duration;

use serde_json::json;
use tokio::sync::watch;

use super::*;

/// Un antivirus `custom` : `cmd /c <windows>` sous Windows (`{chemin}` remplacé dans la
/// ligne), `sh -c <unix>` ailleurs (le chemin en `$1`).
fn shell(windows: &str, unix: &str) -> Settings {
    let (program, args) = if cfg!(windows) {
        (
            r"C:\Windows\System32\cmd.exe".to_owned(),
            vec!["/c".to_owned(), windows.to_owned()],
        )
    } else {
        (
            "/bin/sh".to_owned(),
            vec![
                "-c".to_owned(),
                unix.to_owned(),
                "sh".to_owned(),
                "{chemin}".to_owned(),
            ],
        )
    };
    Settings {
        enabled: true,
        antivirus: Some(Antivirus::Custom),
        program: Some(program),
        args,
        timeout_s: DEFAULT_TIMEOUT_S,
    }
}

fn never() -> watch::Receiver<bool> {
    let (tx, rx) = watch::channel(false);
    std::mem::forget(tx);
    rx
}

#[test]
fn defender_threat_line() {
    let out = "Scan starting...\r\nScan finished.\r\nScanning C:\\x\\eicar.com found 1 threats.\r\n\r\n\
               <===========================LIST OF DETECTED THREATS==========================>\r\n\
               ----------------------------- Threat information ------------------------------\r\n\
               Threat                  : Virus:DOS/EICAR_Test_File\r\n\
               Resources               : 1 total\r\n    file                : C:\\x\\eicar.com\r\n";
    assert_eq!(
        threat_name(Antivirus::Defender, out).as_deref(),
        Some("Virus:DOS/EICAR_Test_File")
    );
    assert_eq!(threat_name(Antivirus::Defender, "Scan finished.\n"), None);
}

#[test]
fn clamav_found_line_without_the_path() {
    let out = "/home/moi/Téléchargements/a: b.zip: Eicar-Test-Signature FOUND\n";
    assert_eq!(
        threat_name(Antivirus::ClamAv, out).as_deref(),
        Some("Eicar-Test-Signature")
    );
    assert_eq!(threat_name(Antivirus::ClamAv, "/x/y: OK\n"), None);
    assert_eq!(threat_name(Antivirus::Custom, "x: y FOUND\n"), None);
}

#[test]
fn threat_names_are_cut_and_cleaned() {
    let long = format!("Threat : {}\u{7}fin\n", "a".repeat(500));
    let name = threat_name(Antivirus::Defender, &long).unwrap();
    assert_eq!(name.chars().count(), THREAT_MAX);
    assert!(!name.contains('\u{7}'));
}

#[test]
fn exit_codes_give_the_verdict() {
    let exited = |code| Ran::Exited(code, String::new());
    assert_eq!(judge(Antivirus::Defender, exited(0)), Verdict::Clean);
    assert_eq!(
        judge(Antivirus::Defender, exited(2)),
        Verdict::Suspect(None)
    );
    assert_eq!(
        judge(Antivirus::Defender, exited(1)),
        Verdict::Error(FAILED)
    );
    assert_eq!(judge(Antivirus::ClamAv, exited(1)), Verdict::Suspect(None));
    assert_eq!(judge(Antivirus::ClamAv, exited(2)), Verdict::Error(FAILED));
    assert_eq!(judge(Antivirus::Custom, exited(1)), Verdict::Suspect(None));
    assert_eq!(
        judge(Antivirus::Custom, Ran::Broken),
        Verdict::Error(FAILED)
    );
    assert_eq!(judge(Antivirus::Custom, Ran::Late), Verdict::Error(TIMEOUT));
}

#[test]
fn defender_newest_platform_version() {
    let dir = tempfile::tempdir().unwrap();
    let platform = dir
        .path()
        .join("Microsoft")
        .join("Windows Defender")
        .join("Platform");
    for version in [
        "4.18.2207.7-0",
        "4.18.24090.11-0",
        "4.18.9999.1-0",
        "pas-une-version",
    ] {
        std::fs::create_dir_all(platform.join(version)).unwrap();
        std::fs::write(platform.join(version).join("MpCmdRun.exe"), b"").unwrap();
    }
    let found = defender_in(None, Some(dir.path())).unwrap();
    assert!(
        found.ends_with(Path::new("4.18.24090.11-0").join("MpCmdRun.exe")),
        "{found:?}"
    );
    // Celui de Program Files d'abord.
    let files = dir.path().join("pf");
    std::fs::create_dir_all(files.join("Windows Defender")).unwrap();
    std::fs::write(files.join("Windows Defender").join("MpCmdRun.exe"), b"").unwrap();
    assert_eq!(
        defender_in(Some(&files), Some(dir.path())).unwrap(),
        files.join("Windows Defender").join("MpCmdRun.exe")
    );
    assert_eq!(defender_in(None, Some(&dir.path().join("rien"))), None);
}

#[test]
fn settings_are_checked() {
    let current = Settings::default();
    let read = |v: serde_json::Value| Settings::from_json(&v, &current);
    assert!(read(json!({"inconnu": 1})).is_err());
    assert!(
        read(json!({"enabled": true}))
            .unwrap_err()
            .contains("antivirus")
    );
    assert!(read(json!({"antivirus": "norton"})).is_err());
    assert!(read(json!({"timeoutSeconds": 30})).is_err());
    assert!(read(json!({"timeoutSeconds": 7201})).is_err());
    assert_eq!(read(json!({"timeoutSeconds": 120})).unwrap().timeout_s, 120);
    let defender = read(json!({"antivirus": "defender"}));
    assert_eq!(defender.is_ok(), cfg!(windows), "{defender:?}");
    if !cfg!(target_os = "android") {
        let clam = read(json!({"enabled": true, "antivirus": "clamav"})).unwrap();
        assert!(clam.active());
        // null retire l'antivirus ; enabled doit suivre.
        assert!(Settings::from_json(&json!({"antivirus": null}), &clam).is_err());
        let off =
            Settings::from_json(&json!({"antivirus": null, "enabled": false}), &clam).unwrap();
        assert_eq!(off.antivirus, None);
        // Un programme : chemin absolu, jamais un script de cmd.exe, variables connues.
        let custom = |program: &str, args: serde_json::Value| {
            read(json!({"antivirus": "custom", "program": program, "args": args}))
        };
        assert!(
            read(json!({"antivirus": "custom"}))
                .unwrap_err()
                .contains("program")
        );
        assert!(
            custom("scan.exe", json!([]))
                .unwrap_err()
                .contains("absolu")
        );
        let script = if cfg!(windows) {
            r"C:\av\scan.cmd"
        } else {
            "/av/scan.bat"
        };
        assert!(custom(script, json!([])).unwrap_err().contains("shell"));
        let program = if cfg!(windows) {
            r"C:\av\scan.exe"
        } else {
            "/av/scan"
        };
        assert!(
            custom(program, json!(["{taille}"]))
                .unwrap_err()
                .contains("variable")
        );
        let ok = custom(program, json!(["--file", "{chemin}", "{nom}"])).unwrap();
        assert_eq!(ok.to_json()["args"], json!(["--file", "{chemin}", "{nom}"]));
    }
}

#[test]
fn custom_arguments_get_the_path() {
    let settings = Settings {
        program: Some("/av/scan".into()),
        args: vec!["--in={dossier}".into(), "{nom}".into(), "{path}".into()],
        ..shell("", "")
    };
    let path = Path::new("/dl/sous dossier/f.zip");
    let call = custom_invocation(&settings, path).unwrap();
    assert_eq!(call.program, Path::new("/av/scan"));
    assert_eq!(
        call.args,
        [
            OsString::from(format!("--in={}", Path::new("/dl/sous dossier").display())),
            OsString::from("f.zip"),
            OsString::from(path.as_os_str()),
        ]
    );
}

#[tokio::test]
async fn a_custom_antivirus_judges_by_its_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f.bin");
    std::fs::write(&file, b"x").unwrap();
    let mut stop = never();
    let clean = shell("exit 0", "exit 0");
    assert_eq!(scan(&clean, &file, &mut stop).await, Some(Verdict::Clean));
    let suspect = shell("exit 1", "exit 1");
    assert_eq!(
        scan(&suspect, &file, &mut stop).await,
        Some(Verdict::Suspect(None))
    );
    let broken = shell("exit 7", "exit 7");
    assert_eq!(
        scan(&broken, &file, &mut stop).await,
        Some(Verdict::Error(FAILED))
    );
    // Le chemin arrive en argument : l'antivirus le lit.
    let reads = shell(
        "if exist {chemin} (exit 0) else (exit 1)",
        r#"[ -f "$1" ] && exit 0 || exit 1"#,
    );
    assert_eq!(scan(&reads, &file, &mut stop).await, Some(Verdict::Clean));
    assert_eq!(
        scan(&reads, &dir.path().join("absent"), &mut stop).await,
        Some(Verdict::Suspect(None))
    );
    // Programme absent : antivirus indisponible, rien de lancé.
    let missing = Settings {
        program: Some(dir.path().join("absent.exe").to_string_lossy().into_owned()),
        ..clean.clone()
    };
    assert_eq!(
        scan(&missing, &file, &mut stop).await,
        Some(Verdict::Error(UNAVAILABLE))
    );
    let none = Settings::default();
    assert_eq!(
        scan(&none, &file, &mut stop).await,
        Some(Verdict::Error(UNAVAILABLE))
    );
}

/// Un antivirus qui ne finit pas : tué au délai, et à l'arrêt du moteur.
#[tokio::test]
async fn a_hung_antivirus_is_killed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f.bin");
    std::fs::write(&file, b"x").unwrap();
    let slow = shell("ping -n 60 127.0.0.1 >nul", "sleep 60");
    let call = custom_invocation(&slow, &file).unwrap();
    let mut stop = never();
    let started = std::time::Instant::now();
    let ran = launch(&call, Duration::from_millis(500), &mut stop)
        .await
        .unwrap();
    assert!(matches!(ran, Ran::Late), "{ran:?}");
    assert!(started.elapsed() < Duration::from_secs(20));

    let (tx, mut stop) = watch::channel(false);
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        tx.send(true).unwrap();
        tx
    });
    let started = std::time::Instant::now();
    assert!(
        scan(&slow, &file, &mut stop).await.is_none(),
        "arrêt : pas de verdict"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    drop(stopper.await.unwrap());
}

/// Une sortie abondante ne bloque pas l'antivirus ; seul son début est gardé.
#[tokio::test]
async fn a_chatty_antivirus_is_read_to_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f.bin");
    std::fs::write(&file, b"x").unwrap();
    let chatty = shell(
        "for /l %i in (1,1,3000) do @echo ligne %i de la sortie de l'antivirus",
        r#"i=1; while [ $i -le 3000 ]; do echo "ligne $i de la sortie de l'antivirus"; i=$((i+1)); done"#,
    );
    let call = custom_invocation(&chatty, &file).unwrap();
    let mut stop = never();
    match launch(&call, Duration::from_secs(60), &mut stop)
        .await
        .unwrap()
    {
        Ran::Exited(0, out) => {
            assert!(out.len() <= OUTPUT_MAX);
            assert!(out.starts_with("ligne 1"), "{}", &out[..40.min(out.len())]);
        }
        other => panic!("{other:?}"),
    }
}

/// Microsoft Defender réel, sur le fichier d'essai EICAR (ignoré : demande Defender actif,
/// sans antivirus tiers ; le fichier est écrit dans un dossier temporaire, que Defender
/// peut mettre en quarantaine).
#[tokio::test]
#[ignore = "Defender réel"]
async fn real_defender_eicar() {
    let dir = tempfile::tempdir().unwrap();
    let clean = dir.path().join("sain.txt");
    std::fs::write(&clean, b"bonjour").unwrap();
    let settings = Settings {
        enabled: true,
        antivirus: Some(Antivirus::Defender),
        ..Settings::default()
    };
    let mut stop = never();
    assert_eq!(
        scan(&settings, &clean, &mut stop).await,
        Some(Verdict::Clean)
    );
    let target = dir.path().join("eicar.com");
    std::fs::write(&target, eicar()).unwrap();
    let verdict = scan(&settings, &target, &mut stop).await.unwrap();
    assert!(matches!(verdict, Verdict::Suspect(_)), "{verdict:?}");
    eprintln!("verdict de Defender : {verdict:?}");
}

/// ClamAV réel (ignoré : `clamscan` ou `clamdscan` installé, base à jour).
#[tokio::test]
#[ignore = "ClamAV réel"]
async fn real_clamav_eicar() {
    let dir = tempfile::tempdir().unwrap();
    let clean = dir.path().join("sain.txt");
    std::fs::write(&clean, b"bonjour").unwrap();
    let settings = Settings {
        enabled: true,
        antivirus: Some(Antivirus::ClamAv),
        ..Settings::default()
    };
    let mut stop = never();
    assert_eq!(
        scan(&settings, &clean, &mut stop).await,
        Some(Verdict::Clean)
    );
    let target = dir.path().join("eicar.com");
    std::fs::write(&target, eicar()).unwrap();
    let verdict = scan(&settings, &target, &mut stop).await.unwrap();
    assert!(matches!(verdict, Verdict::Suspect(Some(_))), "{verdict:?}");
    eprintln!("verdict de ClamAV : {verdict:?}");
}

/// Fichier d'essai EICAR, assemblé à l'exécution : ni le source ni le binaire des tests ne
/// le contiennent d'un seul tenant (un antivirus les mettrait en quarantaine).
fn eicar() -> Vec<u8> {
    [
        r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!$H+H*",
    ]
    .concat()
    .into_bytes()
}
