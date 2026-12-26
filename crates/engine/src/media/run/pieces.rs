//! HLS par le moteur (SPEC §7.17, décisions de l'utilisateur du 2026-12-11) : les morceaux
//! d'une liste HLS non chiffrée se téléchargent à plusieurs à la fois, en mémoire (les
//! connexions de la tâche, 16 au plus), puis s'écrivent dans l'ordre à la suite du `.part`
//! du flux, derrière l'en-tête d'initialisation des morceaux fMP4.
//!
//! Règle 1 (SPEC §5.6) : la base note le nombre de morceaux écrits et la longueur du `.part`
//! seulement après son vidage sur disque. À la reprise, le `.part` est ramené à cette
//! longueur et le téléchargement repart au morceau suivant. Un seul écrivain, la boucle de
//! ce module, écrit et vide le fichier : les connexions, tâches à part, continuent de lire
//! pendant ce temps.
//!
//! Morceau de tête figé (essai réel du 2026-12-11 : un serveur laisse parfois une requête
//! sans réponse pendant 2 à 19 s, et l'écriture dans l'ordre attendait avec 15 morceaux prêts
//! derrière) : sans réponse après [`hedge_delay`], il est redemandé sur une autre connexion,
//! [`HEDGES`] fois au plus ; la première réponse complète gagne, les autres sont abandonnées.
//!
//! Toute forme que le moteur ne sait pas lire repart vers yt-dlp ([`Outcome::Ytdlp`]).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use tokio::sync::watch;
use tokio::task::JoinSet;

use super::{End, Step, failed, fragment_count};
use crate::io::{part_path, sync_parent_dir, write_all_at};
use crate::limit::Throttle;
use crate::media::hls::{self, Piece, Playlist, Unsupported};
use crate::net::{Client, NetError};
use crate::store::media::{self, Pieces, StreamRow};
use crate::store::tasks::TaskRow;
use crate::transfer::{Progress, TransferError, jitter, retry_delay, wait_stop};

/// Taille maximale d'un morceau gardé en mémoire : au-delà, le flux repart vers yt-dlp.
const MAX_PIECE: usize = 32 << 20;

/// Essais d'un morceau sur une erreur passagère, avant que la vidéo réessaie plus tard.
const PIECE_TRIES: u32 = 4;

/// Avancement annoncé au moins à cet intervalle, entre deux morceaux.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// Requêtes ajoutées au plus pour un morceau de tête figé (décision de l'utilisateur du
/// 2026-12-11).
const HEDGES: u32 = 2;

/// Délai sans réponse avant de doubler le morceau de tête : dix fois le délai de réponse
/// habituel (médiane des derniers morceaux), entre ces deux bornes.
const HEDGE_MIN: Duration = Duration::from_secs(1);
const HEDGE_MAX: Duration = Duration::from_secs(5);
const HEDGE_FACTOR: u32 = 10;

/// Délais de réponse retenus pour la médiane.
const ANSWER_SAMPLES: usize = 32;

/// Délai sans réponse au bout duquel le morceau de tête est redemandé, d'après les délais de
/// réponse des derniers morceaux reçus.
fn hedge_delay(recent: &VecDeque<Duration>) -> Duration {
    let mut sorted: Vec<Duration> = recent.iter().copied().collect();
    sorted.sort_unstable();
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or_default();
    (median * HEDGE_FACTOR).clamp(HEDGE_MIN, HEDGE_MAX)
}

/// Ce que le moteur fait d'un flux HLS, une fois sa liste lue.
pub(super) enum Plan {
    /// Ses morceaux, que le moteur télécharge.
    Pieces(Playlist),
    /// À confier à yt-dlp ; la raison, pour le journal.
    Ytdlp(&'static str),
    /// Liste refusée par le serveur (nouvelle résolution), chiffrée, coupure, arrêt.
    Step(Step),
}

/// Issue d'un flux téléchargé par le moteur.
pub(super) enum Outcome {
    Step(Step),
    /// Le moteur renonce ; la raison, pour le journal. Le flux repart vers yt-dlp.
    Ytdlp(&'static str),
}

/// Une erreur réseau : réessayée plus tard si elle est passagère, sinon un échec.
fn net_end(e: &NetError, what: &str) -> End {
    let code = e.error_code().unwrap_or("NETWORK");
    let detail = format!("{what} : {e}");
    if e.retryable() {
        End::RetryLater { code, detail }
    } else {
        failed(code, detail)
    }
}

/// Une erreur d'écriture : disque plein (pause), droits, ou autre.
fn disk_end(e: &std::io::Error) -> End {
    match e.kind() {
        std::io::ErrorKind::StorageFull => {
            End::DiskFull("plus assez de place pour un flux de la vidéo".into())
        }
        std::io::ErrorKind::PermissionDenied => failed("DEST_PERMISSION", e.to_string()),
        _ => failed("DISK_IO", e.to_string()),
    }
}

/// Lit la liste du flux `url` avec `headers` et décide qui le télécharge.
pub(super) async fn plan(
    client: &Client,
    url: &str,
    headers: &[(String, String)],
    stop: &mut watch::Receiver<bool>,
) -> Plan {
    let fetched = tokio::select! {
        r = client.fetch_small_with(url, headers, hls::MAX_PLAYLIST) => r,
        _ = wait_stop(stop) => return Plan::Step(Step::End(End::Stopped)),
    };
    match fetched {
        Ok(Some((base, bytes))) => {
            match hls::parse_media(&String::from_utf8_lossy(&bytes), &base) {
                Ok(list) => Plan::Pieces(list),
                Err(Unsupported::Encrypted) => {
                    Plan::Step(Step::End(failed("EXTRACTOR_FAILED", hls::ENCRYPTED)))
                }
                Err(other) => Plan::Ytdlp(other.reason()),
            }
        }
        // Refusée : l'adresse a expiré, la résolution se refait.
        Ok(None) => Plan::Step(Step::Refresh),
        Err(e) => Plan::Step(Step::End(net_end(&e, "liste d'un flux de la vidéo"))),
    }
}

/// Empreinte d'une liste : nombre de morceaux, en-tête, puis le nom (dernier élément du
/// chemin, sans la requête, qui porte souvent un jeton) et la plage de chaque morceau. Une
/// nouvelle résolution rend d'autres adresses ; la même liste garde la même empreinte.
fn key_of(list: &Playlist) -> String {
    let mut text = String::new();
    for p in list.init.iter().chain(&list.pieces) {
        let name = reqwest::Url::parse(&p.url)
            .ok()
            .and_then(|u| u.path_segments()?.next_back().map(str::to_owned))
            .unwrap_or_default();
        let _ = writeln!(text, "{name}|{:?}", p.range.map(|r| (r.start, r.len)));
    }
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, text.as_bytes());
    let hex: String = digest.as_ref()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let init = if list.init.is_some() { "+i" } else { "" };
    format!("{}{init}:{hex}", list.pieces.len())
}

/// Ouvre le `.part` et le ramène à `bytes` ; `None` s'il est plus court (octets perdus :
/// tout recommence).
fn open_part(part: &Path, bytes: u64) -> std::io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(part)?;
    if file.metadata()?.len() < bytes {
        return Ok(None);
    }
    file.set_len(bytes)?;
    Ok(Some(file))
}

/// Un morceau reçu et le délai de la réponse qui l'a apporté.
type Got = Result<(Vec<u8>, Duration), PieceError>;

/// Un morceau en cours : sa requête, et celles qui la doublent s'il est figé en tête. Toutes
/// sont interrompues quand il est lâché (reçu, arrêt, erreur).
struct Slot {
    requests: JoinSet<Got>,
    /// Une de ses requêtes a eu sa réponse : il n'est plus doublé.
    answered: Arc<AtomicBool>,
    /// Requêtes lancées, et quand la dernière l'a été.
    sent: u32,
    last_sent: Instant,
}

/// Octets reçus par une requête, comptés dans l'avancement tant que le morceau n'est pas
/// écrit ; retirés si elle échoue ou si elle est abandonnée (morceau reçu par une autre).
struct Counted {
    received: Arc<AtomicU64>,
    got: u64,
}

impl Counted {
    fn add(&mut self, n: u64) {
        self.received.fetch_add(n, Ordering::Relaxed);
        self.got += n;
    }

    fn forget(&mut self) {
        self.received.fetch_sub(self.got, Ordering::Relaxed);
        self.got = 0;
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.forget();
    }
}

/// Pourquoi un morceau manque.
enum PieceError {
    /// Adresse refusée (`403`, `404`, `410`) : elle a expiré, la résolution se refait.
    Refresh,
    /// Le moteur renonce (morceau trop gros, plages ignorées) : yt-dlp.
    Ytdlp(&'static str),
    Net(NetError),
}

impl From<NetError> for PieceError {
    fn from(e: NetError) -> Self {
        match e {
            NetError::Status {
                status: 403 | 404 | 410,
                ..
            } => PieceError::Refresh,
            NetError::RangeIgnored => PieceError::Ytdlp("plages ignorées par le serveur"),
            e => PieceError::Net(e),
        }
    }
}

/// Un morceau, en mémoire, et le délai de sa réponse ; une erreur passagère le fait
/// redemander ([`PIECE_TRIES`] essais). `received` compte ses octets reçus tant qu'il n'est
/// pas écrit ; `answered` passe à vrai à la première réponse.
async fn fetch(
    client: Client,
    piece: Piece,
    headers: Arc<[(String, String)]>,
    throttle: Throttle,
    received: Arc<AtomicU64>,
    answered: Arc<AtomicBool>,
) -> Got {
    let mut counted = Counted { received, got: 0 };
    let mut tries = 0;
    loop {
        match fetch_once(
            &client,
            &piece,
            &headers,
            &throttle,
            &mut counted,
            &answered,
        )
        .await
        {
            Ok(got) => {
                // Ses octets restent comptés jusqu'à leur écriture, retirés par la boucle.
                counted.got = 0;
                return Ok(got);
            }
            Err(e) => {
                counted.forget();
                match e {
                    PieceError::Net(e) if e.retryable() && tries + 1 < PIECE_TRIES => {
                        tokio::time::sleep(retry_delay(tries, e.retry_after(), jitter())).await;
                        tries += 1;
                    }
                    e => return Err(e),
                }
            }
        }
    }
}

/// Une requête du morceau. Chaque lecture attend les seaux de débit, puis les paie
/// (SPEC §7.6).
async fn fetch_once(
    client: &Client,
    piece: &Piece,
    headers: &[(String, String)],
    throttle: &Throttle,
    counted: &mut Counted,
    answered: &AtomicBool,
) -> Got {
    let asked = Instant::now();
    let range = piece.range.map(|r| (r.start, r.start + r.len - 1));
    let mut body = client.get_piece(&piece.url, headers, range).await?;
    let answer = asked.elapsed();
    answered.store(true, Ordering::Relaxed);
    let mut data = Vec::with_capacity(piece.range.map_or(0, |r| r.len as usize).min(MAX_PIECE));
    loop {
        throttle.ready().await;
        let Some(chunk) = body.chunk().await? else {
            break;
        };
        throttle.pay(chunk.len());
        counted.add(chunk.len() as u64);
        if data.len() + chunk.len() > MAX_PIECE {
            return Err(PieceError::Ytdlp("morceau trop gros"));
        }
        data.extend_from_slice(&chunk);
    }
    if piece.range.is_some_and(|r| data.len() as u64 != r.len) {
        return Err(NetError::BadResponse("morceau de longueur inattendue").into());
    }
    Ok((data, answer))
}

/// Où en est l'écriture du flux.
struct Written {
    /// Morceaux écrits, en-tête compris.
    done: u32,
    /// Longueur du `.part` après eux.
    bytes: u64,
}

/// Vide le `.part` sur disque, puis note l'avancement (règle 1).
async fn checkpoint(
    // `&mut` : une `&Connection` n'est pas `Send` à travers une attente.
    conn: &mut Connection,
    file: &Arc<File>,
    task: &TaskRow,
    stream: &StreamRow,
    written: &Written,
    key: &str,
) -> Result<Result<(), End>, TransferError> {
    let synced = tokio::task::spawn_blocking({
        let file = file.clone();
        move || file.sync_data()
    })
    .await?;
    if let Err(e) = synced {
        return Ok(Err(disk_end(&e)));
    }
    media::save_pieces(
        conn,
        &task.id,
        stream.position,
        &Pieces {
            done: written.done,
            bytes: written.bytes,
            key: key.to_owned(),
        },
    )?;
    Ok(Ok(()))
}

/// Ce que l'avancement annonce du flux.
struct Gauge<'a> {
    base: u64,
    others: Option<u64>,
    /// Taille exacte (toutes les plages connues).
    exact: Option<u64>,
    /// Estimation de yt-dlp.
    estimate: Option<u64>,
    units: u32,
    received: &'a AtomicU64,
}

impl Gauge<'_> {
    fn progress(&self, written: &Written, connections: usize) -> Progress {
        let flying = self.received.load(Ordering::Relaxed);
        let now = written.bytes + flying;
        // Sans taille exacte : la moyenne des morceaux écrits, sinon l'estimation de yt-dlp.
        let current = self
            .exact
            .or_else(|| {
                (written.done > 1).then(|| {
                    (written.bytes as f64 / f64::from(written.done) * f64::from(self.units)) as u64
                })
            })
            .or(self.estimate)
            .map(|c| c.max(now));
        Progress {
            received: self.base + now,
            total: match (self.others, current) {
                (Some(o), Some(c)) => Some(o + c),
                _ => None,
            },
            connections,
            segments: Arc::from([]),
            verified: None,
            uploaded: None,
            upload_bps: None,
            seeding: false,
            merging: false,
            site: None,
            exported: None,
            seeded_ms: None,
        }
    }
}

/// Télécharge les morceaux de `list` dans le `.part` du flux, puis lui donne son nom.
#[allow(clippy::too_many_arguments)]
pub(super) async fn download(
    conn: &mut Connection,
    client: &Client,
    opts: &crate::transfer::Options,
    task: &TaskRow,
    stream: &StreamRow,
    list: &Playlist,
    headers: &[(String, String)],
    stop: &mut watch::Receiver<bool>,
    base: u64,
    others: Option<u64>,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Outcome, TransferError> {
    let dir = Path::new(&task.dest_dir);
    let path = dir.join(&stream.file_name);
    let part = part_path(&path);
    let units: Vec<Piece> = list.init.iter().chain(&list.pieces).cloned().collect();
    let total = u32::try_from(units.len()).unwrap_or(u32::MAX);
    let key = key_of(list);
    // L'avancement noté vaut s'il est celui de cette liste.
    let noted =
        media::pieces(conn, &task.id, stream.position)?.filter(|p| p.key == key && p.done <= total);
    let fresh = noted.is_none();
    let wanted = noted.as_ref().map_or(0, |p| p.bytes);
    let opened = tokio::task::spawn_blocking({
        let (dir, name, part) = (dir.to_path_buf(), stream.file_name.clone(), part.clone());
        move || -> std::io::Result<(File, bool)> {
            if fresh {
                // Ce qu'un yt-dlp d'avant a laissé sous ce nom (`.ytdl`, `.part-FragN`).
                super::remove_ytdlp_leftovers(&dir, &name)?;
            }
            match open_part(&part, wanted)? {
                Some(file) => Ok((file, true)),
                None => Ok((open_part(&part, 0)?.expect("longueur nulle"), false)),
            }
        }
    })
    .await?;
    let (file, kept) = match opened {
        Ok(opened) => opened,
        Err(e) => return Ok(Outcome::Step(Step::End(disk_end(&e)))),
    };
    let mut written = match (kept, noted) {
        (true, Some(p)) => Written {
            done: p.done,
            bytes: p.bytes,
        },
        _ => Written { done: 0, bytes: 0 },
    };
    if written.done == 0 {
        // Rien d'écrit : l'empreinte de la liste est notée dès maintenant.
        media::save_pieces(
            conn,
            &task.id,
            stream.position,
            &Pieces {
                done: 0,
                bytes: 0,
                key: key.clone(),
            },
        )?;
    }
    let file = Arc::new(file);
    let received = Arc::new(AtomicU64::new(0));
    let gauge = Gauge {
        base,
        others,
        exact: units
            .iter()
            .map(|p| p.range.map(|r| r.len))
            .sum::<Option<u64>>(),
        estimate: stream.size,
        units: total,
        received: &received,
    };
    let headers: Arc<[(String, String)]> = headers.into();
    let parallel = fragment_count(task) as usize;
    let mut flying: VecDeque<Slot> = VecDeque::new();
    let mut answers: VecDeque<Duration> = VecDeque::new();
    let mut next = written.done as usize;
    let mut synced_bytes = written.bytes;
    let mut synced_at = Instant::now();
    let mut tick = tokio::time::interval(PROGRESS_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    on_progress(gauge.progress(&written, 0));

    let launch = |slot: &mut Slot, piece: &Piece| {
        slot.requests.spawn(fetch(
            client.clone(),
            piece.clone(),
            headers.clone(),
            opts.throttle.clone(),
            received.clone(),
            slot.answered.clone(),
        ));
        slot.sent += 1;
        slot.last_sent = Instant::now();
    };

    let end: Option<Outcome> = loop {
        while flying.len() < parallel && next < units.len() {
            let mut slot = Slot {
                requests: JoinSet::new(),
                answered: Arc::new(AtomicBool::new(false)),
                sent: 0,
                last_sent: Instant::now(),
            };
            launch(&mut slot, &units[next]);
            flying.push_back(slot);
            next += 1;
        }
        let head = written.done as usize;
        let Some(front) = flying.front_mut() else {
            break None;
        };
        // Morceau de tête sans réponse : doublé à cette heure-là.
        let hedge_at = (front.sent <= HEDGES && !front.answered.load(Ordering::Relaxed))
            .then(|| front.last_sent + hedge_delay(&answers));
        let hedge = async {
            match hedge_at {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        let got = tokio::select! {
            biased;
            _ = wait_stop(stop) => break Some(Outcome::Step(Step::End(End::Stopped))),
            got = front.requests.join_next() => got,
            () = hedge => {
                tracing::debug!(task = %task.id, piece = head, "morceau de tête redemandé");
                launch(front, &units[head]);
                continue;
            }
            _ = tick.tick() => {
                on_progress(gauge.progress(&written, flying.len()));
                continue;
            }
        };
        let got = match got {
            Some(Ok(Ok(got))) => Ok(got),
            // Une requête doublée a échoué : les autres continuent.
            Some(Ok(Err(_))) if !front.requests.is_empty() => continue,
            Some(Ok(Err(e))) => Err(e),
            Some(Err(e)) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
            // Jamais interrompue ici ; un morceau sans requête ne reste pas en tête.
            Some(Err(_)) | None => unreachable!("morceau de tête sans requête"),
        };
        // Les autres requêtes du morceau sont abandonnées.
        flying.pop_front();
        let data = match got {
            Ok((data, answer)) => {
                if answers.len() == ANSWER_SAMPLES {
                    answers.pop_front();
                }
                answers.push_back(answer);
                data
            }
            Err(PieceError::Refresh) => break Some(Outcome::Step(Step::Refresh)),
            Err(PieceError::Ytdlp(reason)) => break Some(Outcome::Ytdlp(reason)),
            Err(PieceError::Net(e)) => {
                break Some(Outcome::Step(Step::End(net_end(
                    &e,
                    "morceau d'un flux de la vidéo",
                ))));
            }
        };
        let len = data.len() as u64;
        // Écriture hors des connexions : elles continuent de lire pendant ce temps.
        let wrote = tokio::task::spawn_blocking({
            let (file, offset) = (file.clone(), written.bytes);
            move || write_all_at(&file, &data, offset)
        })
        .await?;
        received.fetch_sub(len, Ordering::Relaxed);
        if let Err(e) = wrote {
            break Some(Outcome::Step(Step::End(disk_end(&e))));
        }
        written.done += 1;
        written.bytes += len;
        if written.bytes - synced_bytes >= opts.checkpoint_bytes
            || synced_at.elapsed() >= opts.checkpoint_every
        {
            if let Err(end) = checkpoint(conn, &file, task, stream, &written, &key).await? {
                break Some(Outcome::Step(Step::End(end)));
            }
            synced_bytes = written.bytes;
            synced_at = Instant::now();
        }
        on_progress(gauge.progress(&written, flying.len()));
    };
    drop(flying);
    // Ce qui est écrit est vidé puis noté, quelle que soit la fin (règle 1).
    if written.bytes != synced_bytes
        && let Err(e) = checkpoint(conn, &file, task, stream, &written, &key).await?
    {
        return Ok(Outcome::Step(Step::End(e)));
    }
    if let Some(end) = end {
        return Ok(end);
    }
    // Complet : le `.part` fermé prend le nom du flux.
    drop(file);
    let named = tokio::task::spawn_blocking({
        let (part, path) = (part.clone(), path.clone());
        move || -> std::io::Result<()> {
            crate::io::mark_from_internet(&part);
            std::fs::rename(&part, &path)?;
            sync_parent_dir(&path).map_err(std::io::Error::other)
        }
    })
    .await?;
    if let Err(e) = named {
        return Ok(Outcome::Step(Step::End(disk_end(&e))));
    }
    media::stream_done(
        conn,
        &task.id,
        stream.position,
        &stream.file_name,
        written.bytes,
    )?;
    Ok(Outcome::Step(Step::Done(written.bytes)))
}

/// Le flux repart vers yt-dlp : le `.part` du moteur et son avancement sont oubliés (yt-dlp
/// prendrait ce `.part` pour le sien).
pub(super) fn forget(
    conn: &Connection,
    task: &TaskRow,
    stream: &StreamRow,
) -> Result<Result<(), End>, TransferError> {
    if media::pieces(conn, &task.id, stream.position)?.is_none() {
        return Ok(Ok(()));
    }
    let part = part_path(&Path::new(&task.dest_dir).join(&stream.file_name));
    match std::fs::remove_file(&part) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Ok(Err(disk_end(&e))),
        _ => {}
    }
    media::clear_pieces(conn, &task.id, stream.position)?;
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str, base: &str) -> Playlist {
        hls::parse_media(text, &reqwest::Url::parse(base).unwrap()).unwrap()
    }

    /// Dix fois la médiane des derniers délais de réponse, entre 1 et 5 s ; 1 s sans mesure.
    #[test]
    fn a_head_piece_is_doubled_after_ten_times_the_usual_answer() {
        let ms = |v: &[u64]| -> VecDeque<Duration> {
            v.iter().map(|&m| Duration::from_millis(m)).collect()
        };
        assert_eq!(hedge_delay(&ms(&[])), HEDGE_MIN);
        assert_eq!(hedge_delay(&ms(&[48, 40, 60])), HEDGE_MIN);
        assert_eq!(
            hedge_delay(&ms(&[200, 250, 19_000, 300, 220])),
            Duration::from_millis(2500)
        );
        assert_eq!(hedge_delay(&ms(&[900, 1200, 800])), HEDGE_MAX);
    }

    #[test]
    fn the_key_ignores_tokens_but_not_names_or_ranges() {
        let text = "#EXTM3U\n#EXTINF:4,\na.ts?tok=1\n#EXTINF:4,\nb.ts?tok=1\n#EXT-X-ENDLIST\n";
        let first = key_of(&list(text, "https://cdn1.example/t/abc/v.m3u8"));
        // Autre résolution : autre hôte, autre jeton dans le chemin et la requête.
        let again = key_of(&list(
            &text.replace("tok=1", "tok=2"),
            "https://cdn2.example/t/xyz/v.m3u8",
        ));
        assert_eq!(first, again);
        assert!(first.starts_with("2:"), "{first}");
        let other = key_of(&list(
            &text.replace("b.ts", "c.ts"),
            "https://cdn1.example/v.m3u8",
        ));
        assert_ne!(first, other);
        let ranged = "#EXTM3U\n#EXT-X-MAP:URI=\"m.mp4\",BYTERANGE=\"10@0\"\n\
                      #EXTINF:4,\n#EXT-X-BYTERANGE:5@10\nm.mp4\n#EXT-X-ENDLIST\n";
        let a = key_of(&list(ranged, "https://v.example/x.m3u8"));
        let b = key_of(&list(
            &ranged.replace("5@10", "6@10"),
            "https://v.example/x.m3u8",
        ));
        assert!(a.starts_with("1+i:"), "{a}");
        assert_ne!(a, b);
    }

    #[test]
    fn a_part_shorter_than_noted_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("v.f1.mp4.part");
        std::fs::write(&part, b"0123456789").unwrap();
        // Plus long que noté : ramené à la longueur notée.
        assert!(open_part(&part, 4).unwrap().is_some());
        assert_eq!(std::fs::read(&part).unwrap(), b"0123");
        // Plus court : tout recommence.
        assert!(open_part(&part, 9).unwrap().is_none());
    }
}
