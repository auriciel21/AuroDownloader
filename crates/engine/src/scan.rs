//! Analyse antivirus des fichiers téléchargés (SPEC §7.26, phase 9, étape 6).
//!
//! Une fois réglée (désactivée par défaut), l'analyse passe sur chaque fichier fini, à son
//! nom et avec son SHA-256, avant la commande de fin de sa règle (`postproc::run`) : la
//! tâche l'attend en `post_processing`, état durable. Un fichier suspect finit marqué, une
//! analyse impossible finit en erreur d'analyse : jamais en échec de la tâche (décisions
//! de l'utilisateur du 2026-12-16). « Analyser » la relance à la demande.
//!
//! Trois antivirus : Microsoft Defender (`MpCmdRun.exe`, Windows), ClamAV (`clamdscan`,
//! sinon `clamscan`) et un programme donné par l'utilisateur, lancés sans shell. Rien de leurs
//! sorties ne va aux journaux ; seul le nom de la menace est gardé, coupé, sans chemin.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncReadExt as _;
use tokio::sync::watch;

use crate::rules::substitute;

/// Antivirus absent ou inutilisable.
pub const UNAVAILABLE: &str = "SCAN_UNAVAILABLE";
/// Code de sortie inattendu, ou lancement impossible.
pub const FAILED: &str = "SCAN_FAILED";
/// Délai dépassé : antivirus arrêté.
pub const TIMEOUT: &str = "SCAN_TIMEOUT";

/// Délai d'une analyse, par défaut et ses bornes (secondes).
pub const DEFAULT_TIMEOUT_S: u32 = 600;
pub const MIN_TIMEOUT_S: u32 = 60;
pub const MAX_TIMEOUT_S: u32 = 7_200;

/// Sorties lues pour y trouver le nom de la menace ; la suite est lue et oubliée.
const OUTPUT_MAX: usize = 64 * 1024;
/// Longueur gardée du nom de la menace (caractères).
const THREAT_MAX: usize = 200;

/// Variables des arguments d'un antivirus `custom` (français et anglais).
pub const VARIABLES: [&str; 6] = ["chemin", "path", "dossier", "dir", "nom", "name"];

/// L'antivirus choisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Antivirus {
    Defender,
    ClamAv,
    Custom,
}

impl Antivirus {
    pub fn as_str(self) -> &'static str {
        match self {
            Antivirus::Defender => "defender",
            Antivirus::ClamAv => "clamav",
            Antivirus::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<Antivirus> {
        match text {
            "defender" => Some(Antivirus::Defender),
            "clamav" => Some(Antivirus::ClamAv),
            "custom" => Some(Antivirus::Custom),
            _ => None,
        }
    }

    /// Possible sur ce système : Defender sous Windows ; ClamAV et un autre programme sous
    /// Windows et Linux ; rien sous Android (pas d'antivirus en ligne de commande).
    pub fn available_here(self) -> bool {
        match self {
            Antivirus::Defender => cfg!(windows),
            Antivirus::ClamAv | Antivirus::Custom => !cfg!(target_os = "android"),
        }
    }
}

/// Réglages de l'analyse (`scan.*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Analyser chaque fichier fini.
    pub enabled: bool,
    /// Antivirus réglé ; `None` : aucun (ni analyse de chaque fichier, ni « Analyser »).
    pub antivirus: Option<Antivirus>,
    /// Programme (chemin absolu) et arguments d'un antivirus `custom`.
    pub program: Option<String>,
    pub args: Vec<String>,
    pub timeout_s: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            antivirus: None,
            program: None,
            args: Vec::new(),
            timeout_s: DEFAULT_TIMEOUT_S,
        }
    }
}

impl Settings {
    /// Analyse de chaque fichier fini demandée, avec un antivirus.
    pub fn active(&self) -> bool {
        self.enabled && self.antivirus.is_some()
    }

    /// Lit les réglages envoyés par `scan.set` et les vérifie ; les champs absents gardent
    /// leur valeur de `current`.
    pub fn from_json(value: &Value, current: &Settings) -> Result<Settings, String> {
        let obj = value.as_object().ok_or("un objet")?;
        for key in obj.keys() {
            if !["enabled", "antivirus", "program", "args", "timeoutSeconds"]
                .contains(&key.as_str())
            {
                return Err(format!("champ inconnu : {key}"));
            }
        }
        let mut out = current.clone();
        match obj.get("enabled") {
            None => {}
            Some(Value::Bool(on)) => out.enabled = *on,
            Some(_) => return Err("enabled : oui ou non".into()),
        }
        match obj.get("antivirus") {
            None => {}
            Some(Value::Null) => out.antivirus = None,
            Some(Value::String(name)) => {
                out.antivirus =
                    Some(Antivirus::parse(name).ok_or("antivirus : defender, clamav ou custom")?);
            }
            Some(_) => return Err("antivirus : defender, clamav, custom ou null".into()),
        }
        match obj.get("program") {
            None => {}
            Some(Value::Null) => out.program = None,
            Some(Value::String(p)) => out.program = Some(p.clone()).filter(|p| !p.is_empty()),
            Some(_) => return Err("program : un chemin".into()),
        }
        match obj.get("args") {
            None => {}
            Some(Value::Null) => out.args = Vec::new(),
            Some(Value::Array(list)) => {
                out.args = list
                    .iter()
                    .map(|a| a.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .ok_or("args : des textes")?;
            }
            Some(_) => return Err("args : une liste de textes".into()),
        }
        match obj.get("timeoutSeconds") {
            None => {}
            Some(v) => {
                out.timeout_s = v
                    .as_u64()
                    .filter(|t| (u64::from(MIN_TIMEOUT_S)..=u64::from(MAX_TIMEOUT_S)).contains(t))
                    .and_then(|t| u32::try_from(t).ok())
                    .ok_or(format!(
                        "timeoutSeconds : de {MIN_TIMEOUT_S} à {MAX_TIMEOUT_S} secondes"
                    ))?;
            }
        }
        out.check()?;
        Ok(out)
    }

    /// Vérifie des réglages complets : antivirus possible ici, programme d'un `custom`
    /// (chemin absolu, jamais de shell : mêmes règles qu'une commande de fin, SPEC §7.21),
    /// arguments et leurs variables.
    pub fn check(&self) -> Result<(), String> {
        if self.enabled && self.antivirus.is_none() {
            return Err("enabled : choisir d'abord un antivirus".into());
        }
        if let Some(antivirus) = self.antivirus
            && !antivirus.available_here()
        {
            return Err(format!(
                "antivirus : {} n'existe pas sur ce système",
                antivirus.as_str()
            ));
        }
        if self.antivirus == Some(Antivirus::Custom) {
            let Some(program) = &self.program else {
                return Err("program : le chemin du programme de l'antivirus".into());
            };
            // Mêmes contrôles qu'une commande de fin : chemin absolu, pas de `.bat` ni de
            // `.cmd` (un shell), arguments bornés.
            crate::rules::Command::from_json(&json!({"program": program, "args": self.args}))
                .map_err(|e| e.replace("actions.command.", ""))?;
            for arg in &self.args {
                if substitute(arg, |v| VARIABLES.contains(&v).then(String::new)).is_none() {
                    return Err(format!(
                        "args : variable inconnue ou accolade seule dans {arg:?} (variables : {})",
                        VARIABLES.join(", ")
                    ));
                }
            }
        }
        if !(MIN_TIMEOUT_S..=MAX_TIMEOUT_S).contains(&self.timeout_s) {
            return Err(format!(
                "timeoutSeconds : de {MIN_TIMEOUT_S} à {MAX_TIMEOUT_S} secondes"
            ));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "antivirus": self.antivirus.map(Antivirus::as_str),
            "program": self.program,
            "args": self.args,
            "timeoutSeconds": self.timeout_s,
        })
    }
}

/// Contenu du fichier sain de « Essayer » (`scan.test`) : du texte, rien qu'un antivirus
/// puisse prendre pour une menace.
pub const TEST_TEXT: &str =
    "AuroDownloader : fichier d'essai de l'antivirus, sans danger. Il est effacé aussitôt.\n";

/// Verdict d'une analyse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// Fichier suspect, avec le nom de la menace quand l'antivirus le donne.
    Suspect(Option<String>),
    /// Analyse impossible : [`UNAVAILABLE`], [`FAILED`] ou [`TIMEOUT`].
    Error(&'static str),
}

impl Verdict {
    /// État enregistré (`scan_state`).
    pub fn state(&self) -> &'static str {
        match self {
            Verdict::Clean => "clean",
            Verdict::Suspect(_) => "suspect",
            Verdict::Error(_) => "error",
        }
    }

    /// Détail enregistré (`scan_detail`) : menace ou raison.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Verdict::Clean => None,
            Verdict::Suspect(threat) => threat.as_deref(),
            Verdict::Error(code) => Some(code),
        }
    }
}

/// Un lancement : programme et arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    program: PathBuf,
    args: Vec<OsString>,
}

/// Analyse `path` (un fichier, ou le dossier d'un torrent) avec l'antivirus réglé.
/// `None` : arrêt du moteur pendant l'analyse (antivirus tué) ; à refaire au démarrage.
pub async fn scan(
    settings: &Settings,
    path: &Path,
    stop: &mut watch::Receiver<bool>,
) -> Option<Verdict> {
    let Some(antivirus) = settings.antivirus else {
        return Some(Verdict::Error(UNAVAILABLE));
    };
    let limit = Duration::from_secs(u64::from(settings.timeout_s));
    match antivirus {
        Antivirus::Defender => {
            let Some(program) = defender_program() else {
                return Some(Verdict::Error(UNAVAILABLE));
            };
            let call = Invocation {
                program,
                args: vec![
                    "-Scan".into(),
                    "-ScanType".into(),
                    "3".into(),
                    "-File".into(),
                    path.as_os_str().to_owned(),
                ],
            };
            let ran = launch(&call, limit, stop).await?;
            Some(judge(antivirus, ran))
        }
        Antivirus::ClamAv => {
            let file: OsString = path.as_os_str().to_owned();
            // Le démon d'abord (rapide) ; s'il ne répond pas (code 2), `clamscan`.
            if let Some(program) = find_program("clamdscan") {
                let call = Invocation {
                    program,
                    args: vec!["--fdpass".into(), "--no-summary".into(), file.clone()],
                };
                let ran = launch(&call, limit, stop).await?;
                if matches!(ran, Ran::Exited(0 | 1, _)) {
                    return Some(judge(antivirus, ran));
                }
            }
            let Some(program) = find_program("clamscan") else {
                return Some(Verdict::Error(UNAVAILABLE));
            };
            // `--recursive` : le dossier d'un torrent et ses sous-dossiers (`clamdscan`
            // descend de lui-même) ; sans effet sur un fichier.
            let call = Invocation {
                program,
                args: vec!["--no-summary".into(), "--recursive".into(), file],
            };
            let ran = launch(&call, limit, stop).await?;
            Some(judge(antivirus, ran))
        }
        Antivirus::Custom => {
            let Some(call) = custom_invocation(settings, path) else {
                return Some(Verdict::Error(UNAVAILABLE));
            };
            if !call.program.is_file() {
                return Some(Verdict::Error(UNAVAILABLE));
            }
            let ran = launch(&call, limit, stop).await?;
            Some(judge(antivirus, ran))
        }
    }
}

/// Programme et arguments d'un antivirus `custom`, variables remplacées.
fn custom_invocation(settings: &Settings, path: &Path) -> Option<Invocation> {
    let program = settings.program.as_deref()?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let value = |var: &str| -> Option<String> {
        Some(match var {
            "chemin" | "path" => path.to_string_lossy().into_owned(),
            "dossier" | "dir" => dir.to_string_lossy().into_owned(),
            "nom" | "name" => name.clone(),
            _ => return None,
        })
    };
    let args = settings
        .args
        .iter()
        .map(|a| substitute(a, value).map(OsString::from))
        .collect::<Option<Vec<_>>>()?;
    Some(Invocation {
        program: PathBuf::from(program),
        args,
    })
}

/// Ce que le lancement a donné.
#[derive(Debug)]
enum Ran {
    /// Code de sortie, et le début de la sortie standard.
    Exited(i32, String),
    /// Lancement impossible, signal, ou attente en erreur.
    Broken,
    /// Délai dépassé : arbre des processus tué.
    Late,
}

/// Lance l'antivirus et l'attend ; `None` : arrêt du moteur (antivirus tué).
async fn launch(
    call: &Invocation,
    limit: Duration,
    stop: &mut watch::Receiver<bool>,
) -> Option<Ran> {
    let mut process = tokio::process::Command::new(&call.program);
    process
        .args(&call.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    // CREATE_NO_WINDOW : pas de fenêtre de console.
    process.creation_flags(0x0800_0000);
    crate::media::process::prepare(&mut process);
    let Ok((mut child, tree)) = crate::media::process::spawn(&mut process) else {
        return Some(Ran::Broken);
    };
    // La sortie se lit pendant l'attente (un antivirus bavard ne se bloque pas) ; seul son
    // début est gardé.
    let reader = child.stdout.take().map(|mut out| {
        tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                match out.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let room = OUTPUT_MAX.saturating_sub(kept.len());
                        kept.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    });
    enum Waited {
        Ended(std::io::Result<std::process::ExitStatus>),
        Late,
        Stopped,
    }
    // L'arbre entier meurt avec le garde, même si le premier processus a fini (audit V19).
    let waited = tokio::select! {
        status = crate::media::process::wait(&mut child, tree) => Waited::Ended(status),
        () = tokio::time::sleep(limit) => Waited::Late,
        () = stopped(stop) => Waited::Stopped,
    };
    let output = |reader: Option<tokio::task::JoinHandle<String>>| async move {
        match reader {
            Some(r) => r.await.unwrap_or_default(),
            None => String::new(),
        }
    };
    match waited {
        Waited::Ended(Ok(status)) => match status.code() {
            Some(code) => Some(Ran::Exited(code, output(reader).await)),
            None => Some(Ran::Broken),
        },
        Waited::Ended(Err(_)) => Some(Ran::Broken),
        Waited::Late => {
            let _ = child.wait().await;
            if let Some(r) = reader {
                r.abort();
            }
            Some(Ran::Late)
        }
        Waited::Stopped => {
            let _ = child.wait().await;
            if let Some(r) = reader {
                r.abort();
            }
            None
        }
    }
}

/// Le verdict d'après le code de sortie : Defender rend 2 pour une menace, ClamAV et un
/// antivirus `custom` 1 ; 0 partout pour un fichier sain.
fn judge(antivirus: Antivirus, ran: Ran) -> Verdict {
    match ran {
        Ran::Exited(0, _) => Verdict::Clean,
        Ran::Exited(2, out) if antivirus == Antivirus::Defender => {
            Verdict::Suspect(threat_name(antivirus, &out))
        }
        Ran::Exited(1, out) if antivirus != Antivirus::Defender => {
            Verdict::Suspect(threat_name(antivirus, &out))
        }
        Ran::Exited(..) | Ran::Broken => Verdict::Error(FAILED),
        Ran::Late => Verdict::Error(TIMEOUT),
    }
}

/// Nom de la première menace dans la sortie : Defender, ligne `Threat : <nom>` ; ClamAV,
/// `<chemin>: <nom> FOUND` (le chemin n'est jamais gardé). Caractères de contrôle retirés,
/// coupé à [`THREAT_MAX`] caractères.
fn threat_name(antivirus: Antivirus, output: &str) -> Option<String> {
    let found = output.lines().find_map(|line| match antivirus {
        Antivirus::Defender => {
            let rest = line.trim_start().strip_prefix("Threat")?;
            let value = rest.trim_start().strip_prefix(':')?.trim();
            (!value.is_empty()).then_some(value)
        }
        Antivirus::ClamAv => {
            let head = line.trim_end().strip_suffix(" FOUND")?;
            let (_, name) = head.rsplit_once(": ")?;
            let name = name.trim();
            (!name.is_empty()).then_some(name)
        }
        Antivirus::Custom => None,
    })?;
    let clean: String = found
        .chars()
        .filter(|c| !c.is_control())
        .take(THREAT_MAX)
        .collect();
    Some(clean).filter(|c| !c.trim().is_empty())
}

/// `MpCmdRun.exe` de Microsoft Defender : dans `%ProgramFiles%\Windows Defender`, sinon la
/// version la plus récente sous `%ProgramData%\Microsoft\Windows Defender\Platform`.
fn defender_program() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let data = std::env::var_os("ProgramData").map(PathBuf::from);
    defender_in(files.as_deref(), data.as_deref())
}

fn defender_in(program_files: Option<&Path>, program_data: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = program_files {
        let path = dir.join("Windows Defender").join("MpCmdRun.exe");
        if path.is_file() {
            return Some(path);
        }
    }
    let platform = program_data?
        .join("Microsoft")
        .join("Windows Defender")
        .join("Platform");
    std::fs::read_dir(platform)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let version = version_key(&entry.file_name().to_string_lossy())?;
            let path = entry.path().join("MpCmdRun.exe");
            path.is_file().then_some((version, path))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

/// `4.18.24090.11-0` : nombres comparés un à un ; `None` pour un autre nom.
fn version_key(name: &str) -> Option<Vec<u64>> {
    name.split(['.', '-'])
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
}

/// Un programme de ClamAV : dans le `PATH`, et sous Windows aussi dans
/// `%ProgramFiles%\ClamAV`.
fn find_program(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(windows)
        && let Some(files) = std::env::var_os("ProgramFiles")
    {
        dirs.push(PathBuf::from(files).join("ClamAV"));
    }
    dirs.into_iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
}

/// Attend une demande d'arrêt ; jamais si l'émetteur a disparu.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    if stop.wait_for(|s| *s).await.is_err() {
        std::future::pending::<()>().await;
    }
}

pub mod virustotal;

#[cfg(test)]
mod tests;
