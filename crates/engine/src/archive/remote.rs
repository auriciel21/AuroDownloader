//! Contenu avant le téléchargement (SPEC §7.25) : quelques lectures par plage, au plus
//! [`MAX_REMOTE_REQUESTS`] et [`MAX_REMOTE_BYTES`], avec `If-Range` pour qu'un fichier
//! changé entre deux lectures ne mélange pas deux versions. ZIP et 7z seulement : RAR,
//! TAR et fichiers compressés n'ont pas de liste en un seul endroit.

use super::{
    ArchiveError, Builder, Format, HEAD, Kind, Listing, MAX_REMOTE_7Z_UNPACKED, MAX_REMOTE_BYTES,
    MAX_REMOTE_REQUESTS, list_seekable, sevenz, sniff, zip,
};
use crate::net::auth::Auth;
use crate::net::{Client, NetError, RangeRequest, headers};

/// Un fichier distant plus petit que ceci se lit en entier, d'une requête (toutes les
/// sortes d'archives se lisent alors).
const WHOLE: u64 = 128 * 1024;

/// Lectures par plage d'un même fichier distant, comptées.
struct Fetcher<'a> {
    client: &'a Client,
    url: &'a str,
    headers: &'a [(String, String)],
    auth: Option<&'a Auth>,
    total: u64,
    if_range: Option<String>,
    requests: usize,
    bytes: u64,
}

impl Fetcher<'_> {
    async fn fetch(&mut self, at: u64, len: u64) -> Result<Vec<u8>, ArchiveError> {
        if len == 0 {
            return Ok(Vec::new());
        }
        self.requests += 1;
        self.bytes = self.bytes.saturating_add(len);
        if self.requests > MAX_REMOTE_REQUESTS || self.bytes > MAX_REMOTE_BYTES {
            return Err(ArchiveError::AfterDownload(
                "répertoire de l'archive trop grand pour une lecture à distance".into(),
            ));
        }
        let req = RangeRequest {
            first: at,
            last: at + len - 1,
            total: self.total,
            if_range: self.if_range.as_deref(),
        };
        let mut body = self
            .client
            .get_range_as(self.url, self.headers, &req, self.auth)
            .await
            .map_err(net_error)?;
        let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
        while let Some(chunk) = body.chunk().await.map_err(net_error)? {
            out.extend_from_slice(&chunk);
            if out.len() as u64 > len {
                return Err(ArchiveError::Net(NetError::BadResponse(
                    "réponse plus longue que la plage demandée",
                )));
            }
        }
        if (out.len() as u64) < len {
            return Err(ArchiveError::Net(NetError::BadResponse(
                "réponse plus courte que la plage demandée",
            )));
        }
        Ok(out)
    }
}

fn net_error(e: NetError) -> ArchiveError {
    match e {
        NetError::FileChanged => ArchiveError::AfterDownload(
            "le fichier a changé sur le serveur pendant la lecture".into(),
        ),
        NetError::RangeIgnored => {
            ArchiveError::AfterDownload("le serveur ne permet pas la lecture par morceaux".into())
        }
        other => ArchiveError::Net(other),
    }
}

/// Contenu d'une archive à son adresse, avant le téléchargement. `free_space` : place
/// libre du dossier où elle irait.
pub async fn list_remote(
    client: &Client,
    url: &str,
    task_headers: &[(String, String)],
    auth: Option<&Auth>,
    free_space: Option<u64>,
) -> Result<Listing, ArchiveError> {
    let probe = client
        .probe_as(url, task_headers, auth)
        .await
        .map_err(ArchiveError::Net)?;
    if probe.is_page() == Some(true) {
        return Err(ArchiveError::Unsupported("c'est une page web".into()));
    }
    let Some(total) = probe.total_bytes else {
        return Err(ArchiveError::AfterDownload(
            "le serveur ne donne pas la taille du fichier".into(),
        ));
    };
    if !probe.accepts_ranges {
        return Err(ArchiveError::AfterDownload(
            "le serveur ne permet pas la lecture par morceaux".into(),
        ));
    }
    if total == 0 {
        return Err(ArchiveError::Unsupported("fichier vide".into()));
    }
    let mut f = Fetcher {
        client,
        url,
        headers: task_headers,
        auth,
        total,
        if_range: headers::if_range_validator(
            probe.etag.as_deref(),
            probe.last_modified.as_deref(),
        ),
        requests: 0,
        bytes: 0,
    };
    if total <= WHOLE {
        let whole = f.fetch(0, total).await?;
        return list_seekable(
            std::io::Cursor::new(whole),
            total,
            &probe.file_name,
            free_space,
            WHOLE,
            MAX_REMOTE_7Z_UNPACKED,
        );
    }
    let head = f.fetch(0, HEAD as u64).await?;
    let mut b = Builder::new();
    let format = match sniff(&head) {
        Kind::SevenZ => {
            let (at, size) = sevenz::start_header(&head, total)?;
            let mut bytes = f.fetch(at, size).await?;
            sevenz::check_next_header(&head, &bytes)?;
            for _ in 0..sevenz::MAX_ENCODED_LEVELS {
                match sevenz::read_top(&bytes)? {
                    sevenz::Top::Header => {
                        sevenz::read_header(&bytes, &mut b)?;
                        break;
                    }
                    sevenz::Top::Encrypted(_) => {
                        b.list_encrypted = true;
                        break;
                    }
                    sevenz::Top::Encoded(packed) => {
                        packed.fits(MAX_REMOTE_7Z_UNPACKED)?;
                        let (at, size) = packed.location(total)?;
                        bytes = packed.decode(&f.fetch(at, size).await?, None)?;
                    }
                }
            }
            Format::SevenZ
        }
        Kind::Zip | Kind::Unknown => {
            let tail_at = total.saturating_sub(zip::TAIL).max(HEAD as u64);
            let tail = f.fetch(tail_at, total - tail_at).await?;
            let dir = match zip::find_end(&tail, tail_at, total) {
                Ok(zip::End::Ready(dir)) => dir,
                Ok(zip::End::Zip64(at)) => {
                    zip::zip64_directory(&f.fetch(at, zip::ZIP64_RECORD).await?, at)?
                }
                Err(ArchiveError::Unsupported(_)) if sniff(&head) == Kind::Unknown => {
                    return Err(ArchiveError::Unsupported("format inconnu".into()));
                }
                Err(e) => return Err(e),
            };
            if dir.len > MAX_REMOTE_BYTES {
                return Err(ArchiveError::AfterDownload(
                    "répertoire de l'archive trop grand pour une lecture à distance".into(),
                ));
            }
            b.multi_volume = dir.multi;
            // Répertoire déjà dans la fin lue (le cas courant), sinon lu à part.
            let cd = match dir.start.checked_sub(tail_at) {
                Some(from) if dir.start + dir.len <= total => {
                    let from = usize::try_from(from).unwrap_or(usize::MAX);
                    let to = from.saturating_add(usize::try_from(dir.len).unwrap_or(usize::MAX));
                    match tail.get(from..to) {
                        Some(cd) => cd.to_vec(),
                        None => f.fetch(dir.start, dir.len).await?,
                    }
                }
                _ => f.fetch(dir.start, dir.len).await?,
            };
            zip::read_directory(&cd, dir.entries, &mut b)?;
            Format::Zip
        }
        Kind::Rar4 | Kind::Rar5 => {
            return Err(ArchiveError::AfterDownload(
                "une archive RAR n'a pas de liste rangée en un seul endroit".into(),
            ));
        }
        Kind::Tar | Kind::Gzip | Kind::Xz | Kind::Bzip2 | Kind::Zstd => {
            return Err(ArchiveError::AfterDownload(
                "une archive TAR ou un fichier compressé se lit du début à la fin".into(),
            ));
        }
    };
    Ok(b.finish(format, total, free_space))
}
