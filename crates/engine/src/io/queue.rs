//! File d'écriture d'un `.part` (SPEC §7.5, décision de l'utilisateur du 2026-12-09).
//!
//! Les connexions remettent leurs tampons pleins à un fil d'écriture propre au fichier, et
//! reprennent aussitôt la lecture du réseau. Sous Windows, un vidage (`FlushFileBuffers`)
//! bloque toute écriture du même fichier : 26 à 35 % du temps à 70 Mio/s, avec un vidage
//! toutes les 0,5 ou 2 s (mesuré le 2026-12-09). Quand les connexions écrivaient
//! elles-mêmes, elles cessaient alors de lire, et les fenêtres TCP se refermaient : 65 Mio/s
//! là où IDM, qui écrit chaque connexion dans son propre fichier, en tirait 105.
//!
//! La file garde au plus [`WRITE_QUEUE_BYTES`] : au-delà, la connexion attend qu'il y ait de
//! la place, comme quand elle écrivait elle-même. Un seul fil écrit, dans l'ordre d'arrivée :
//! les tampons d'un segment s'écrivent donc dans l'ordre, et son compteur `issued` n'avance
//! qu'après l'écriture de ses octets. La règle 1 est inchangée : relevé, vidage, puis base.
//!
//! Le fil s'arrête après une seconde sans travail, et repart au tampon suivant. Une tâche
//! (un `Job`) tient le fichier ; elle est lâchée avant d'être annoncée finie, si bien qu'une
//! fois la file vidée, plus rien n'y tient le fichier ([`PartFile::seal`](super::PartFile)).

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::{Volume, write_all_at};

/// Mémoire que la file d'un `.part` garde au plus : 64 Mio (décision de l'utilisateur du
/// 2026-12-09). Elle couvre la durée médiane d'un vidage mesurée à 70 Mio/s (0,9 s).
pub const WRITE_QUEUE_BYTES: u64 = 64 * 1024 * 1024;

/// Sans travail pendant ce temps, le fil d'écriture s'arrête.
const IDLE: Duration = Duration::from_secs(1);

/// Un segment vu par la file : son compteur, ses octets encore en file, sa première erreur.
#[derive(Debug)]
pub(super) struct SegQueue {
    #[cfg_attr(not(test), allow(dead_code))]
    idx: u32,
    issued: Arc<AtomicU64>,
    /// Octets de ce segment encore en file ; ne change que sous le verrou de la file.
    pending: AtomicU64,
    /// Première écriture ratée (genre et texte) : la suite du segment n'est plus écrite, et
    /// son écrivain rend l'erreur.
    error: Mutex<Option<(io::ErrorKind, String)>>,
}

impl SegQueue {
    pub(super) fn new(idx: u32, issued: Arc<AtomicU64>) -> Self {
        SegQueue {
            idx,
            issued,
            pending: AtomicU64::new(0),
            error: Mutex::new(None),
        }
    }

    /// Erreur de la première écriture ratée de ce segment, s'il y en a une.
    pub(super) fn error(&self) -> Option<io::Error> {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|(kind, text)| io::Error::new(*kind, text.clone()))
    }

    fn fail(&self, e: &io::Error) {
        let mut error = self.error.lock().unwrap_or_else(PoisonError::into_inner);
        if error.is_none() {
            *error = Some((e.kind(), e.to_string()));
        }
    }
}

/// Un tampon à écrire.
pub(super) struct Job {
    pub(super) file: Arc<File>,
    pub(super) volume: Arc<Volume>,
    pub(super) seg: Arc<SegQueue>,
    /// Position du premier octet dans le fichier.
    pub(super) offset: u64,
    /// Compteur `issued` du segment une fois ce tampon écrit.
    pub(super) issued_after: u64,
    pub(super) data: Vec<u8>,
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
    /// Octets en file.
    bytes: u64,
    /// Tampons remis à la file, et tampons traités (écrits, ou laissés après une erreur).
    pushed: u64,
    done: u64,
    running: bool,
    /// Essais : le fil n'écrit rien tant que c'est vrai.
    #[cfg(test)]
    held: bool,
    /// Essais : les écritures de ce segment échouent.
    #[cfg(test)]
    fail_idx: Option<u32>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    limit: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Compteurs toujours cohérents : un verrou empoisonné reste utilisable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// File d'écriture d'un `.part`, partagée par ses écrivains.
pub(super) struct WriteQueue {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for WriteQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.shared.lock();
        f.debug_struct("WriteQueue")
            .field("bytes", &s.bytes)
            .field("pushed", &s.pushed)
            .field("done", &s.done)
            .field("running", &s.running)
            .finish()
    }
}

impl Default for WriteQueue {
    fn default() -> Self {
        WriteQueue {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                changed: Condvar::new(),
                limit: AtomicU64::new(WRITE_QUEUE_BYTES),
            }),
        }
    }
}

impl WriteQueue {
    /// Remet `job` au fil d'écriture ; attend d'abord, si la file est pleine, qu'il y ait de
    /// la place (un tampon passe toujours dans une file vide).
    pub(super) fn push(&self, job: Job) -> io::Result<()> {
        let len = job.data.len() as u64;
        let mut s = self.shared.lock();
        while s.bytes > 0 && s.bytes + len > self.shared.limit.load(Ordering::Relaxed) {
            s = self.shared.wait(s);
        }
        if !s.running {
            let shared = Arc::clone(&self.shared);
            std::thread::Builder::new()
                .name("auro-ecriture".into())
                .spawn(move || run(&shared))?;
            s.running = true;
        }
        job.seg.pending.fetch_add(len, Ordering::Relaxed);
        s.bytes += len;
        s.pushed += 1;
        s.jobs.push_back(job);
        drop(s);
        self.shared.changed.notify_all();
        Ok(())
    }

    /// Revient quand tout ce qui a été remis à la file avant l'appel est traité.
    pub(super) fn settle_all(&self) {
        let mut s = self.shared.lock();
        let target = s.pushed;
        while s.done < target {
            s = self.shared.wait(s);
        }
    }

    /// Revient quand plus aucun octet de `seg` n'est en file.
    pub(super) fn settle(&self, seg: &SegQueue) {
        let mut s = self.shared.lock();
        while seg.pending.load(Ordering::Relaxed) > 0 {
            s = self.shared.wait(s);
        }
    }

    /// Essais : le fil n'écrit plus rien jusqu'à `hold(false)`.
    #[cfg(test)]
    pub(super) fn hold(&self, held: bool) {
        self.shared.lock().held = held;
        self.shared.changed.notify_all();
    }

    /// Essais : les écritures du segment `idx` échouent (disque plein).
    #[cfg(test)]
    pub(super) fn fail_segment(&self, idx: u32) {
        self.shared.lock().fail_idx = Some(idx);
    }

    /// Essais : mémoire gardée au plus.
    #[cfg(test)]
    pub(super) fn set_limit(&self, bytes: u64) {
        self.shared.limit.store(bytes, Ordering::Relaxed);
    }
}

/// Fil d'écriture : écrit les tampons dans l'ordre d'arrivée ; s'arrête après [`IDLE`] sans
/// travail.
fn run(shared: &Shared) {
    loop {
        let (job, fail) = {
            let mut s = shared.lock();
            loop {
                #[cfg(test)]
                if s.held {
                    s = shared.wait(s);
                    continue;
                }
                if let Some(job) = s.jobs.pop_front() {
                    #[cfg(test)]
                    let fail = s.fail_idx == Some(job.seg.idx);
                    #[cfg(not(test))]
                    let fail = false;
                    break (job, fail);
                }
                let (state, timeout) = shared
                    .changed
                    .wait_timeout(s, IDLE)
                    .unwrap_or_else(PoisonError::into_inner);
                s = state;
                if timeout.timed_out() && s.jobs.is_empty() {
                    s.running = false;
                    return;
                }
            }
        };
        let len = job.data.len() as u64;
        // Après une erreur, la suite du segment n'est plus écrite : son compteur ne saute
        // jamais par-dessus les octets perdus.
        if job.seg.error().is_none() {
            let written = if fail {
                Err(io::Error::new(
                    io::ErrorKind::StorageFull,
                    "disque plein (essai)",
                ))
            } else {
                write_all_at(&job.file, &job.data, job.offset)
            };
            match written {
                Ok(()) => {
                    // Publié après l'écriture : un relevé ne compte que des octets remis.
                    job.seg.issued.store(job.issued_after, Ordering::Release);
                    job.volume.add(len);
                }
                Err(e) => job.seg.fail(&e),
            }
        }
        // Le fichier est lâché avant l'annonce : une file vidée ne le tient plus.
        let seg = Arc::clone(&job.seg);
        drop(job);
        let mut s = shared.lock();
        s.bytes -= len;
        s.done += 1;
        seg.pending.fetch_sub(len, Ordering::Relaxed);
        drop(s);
        shared.changed.notify_all();
    }
}
