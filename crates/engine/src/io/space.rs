//! Espace disque (F-18) : place libre d'un volume, place occupée par un `.part`, et
//! réservation de la place d'un fichier (F-10).

use std::io;
use std::path::Path;

/// Octets libres pour l'utilisateur courant sur le volume qui contient `dir`.
#[cfg(windows)]
pub fn free_space(dir: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0u64;
    // SAFETY : chemin terminé par un zéro et compteur valides pendant l'appel ; les deux
    // autres sorties sont facultatives.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(available)
}

/// Octets libres pour l'utilisateur courant sur le volume qui contient `dir`.
#[cfg(unix)]
pub fn free_space(dir: &Path) -> io::Result<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let path = CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "chemin avec un octet nul"))?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY : chemin terminé par un zéro et structure de sortie valides pendant l'appel.
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `statvfs` a réussi, la structure est remplie.
    let stat = unsafe { stat.assume_init() };
    // `f_bavail` : blocs libres pour un utilisateur sans privilège.
    #[allow(clippy::useless_conversion)] // u32 ou u64 selon la plateforme
    let (blocks, size) = (u64::from(stat.f_bavail), u64::from(stat.f_frsize));
    Ok(blocks.saturating_mul(size))
}

#[cfg(not(any(windows, unix)))]
pub fn free_space(_dir: &Path) -> io::Result<u64> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Octets qu'un fichier occupe vraiment, car un fichier creux occupe moins que sa
/// longueur : sous Unix ses blocs ; sous Windows ce que rend `GetCompressedFileSizeW`, les
/// clusters attribués d'un fichier creux (les `.part` le sont, [`sparse`]) et la longueur
/// des autres ; ailleurs sa longueur.
#[cfg(unix)]
pub fn allocated(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(std::fs::metadata(path)?.blocks().saturating_mul(512))
}

/// Octets qu'un fichier occupe vraiment, car un fichier creux occupe moins que sa
/// longueur : sous Unix ses blocs ; sous Windows ce que rend `GetCompressedFileSizeW`, les
/// clusters attribués d'un fichier creux (les `.part` le sont, [`sparse`]) et la longueur
/// des autres ; ailleurs sa longueur.
#[cfg(windows)]
pub fn allocated(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, NO_ERROR, SetLastError};
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut high = 0u32;
    // SAFETY : chemin terminé par un zéro et sortie valides pendant l'appel. L'erreur est
    // remise à zéro avant : une partie basse égale à INVALID_FILE_SIZE peut être une
    // taille, que seul GetLastError distingue d'un échec.
    let low = unsafe {
        SetLastError(NO_ERROR);
        GetCompressedFileSizeW(wide.as_ptr(), &mut high)
    };
    // SAFETY : aucun argument.
    if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != NO_ERROR {
        return Err(io::Error::last_os_error());
    }
    Ok((u64::from(high) << 32) | u64::from(low))
}

/// Octets qu'un fichier occupe vraiment : ici, sa longueur.
#[cfg(not(any(unix, windows)))]
pub fn allocated(path: &Path) -> io::Result<u64> {
    Ok(std::fs::metadata(path)?.len())
}

/// Déclare `file` creux (Windows, volumes NTFS et ReFS) : une écriture loin dans le fichier
/// n'oblige plus NTFS à remplir d'abord de zéros, d'une seule traite, tout ce qui la
/// précède encore vide. Sans cela, le segment le plus loin d'un fichier de 30 Gio attendait
/// plus de 2 minutes, et tous les autres avec lui, pendant que 30 Gio de zéros s'écrivaient
/// sur le disque (mesure du 2026-12-09 : 35 s pour 8 Gio sur un SSD SATA). Les octets déjà
/// écrits ne changent pas ; des clusters attribués mais jamais écrits sont rendus.
///
/// À faire à l'ouverture d'un `.part` écrit dans le désordre (segments, torrents). Renvoie
/// `false` sans effet ailleurs, sur un autre système de fichiers, ou si le système refuse :
/// rien n'en dépend, seulement le temps des écritures lointaines.
#[cfg(windows)]
pub fn sparse(file: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

    if !matches!(file_system(file).as_deref(), Ok("NTFS" | "ReFS")) {
        return false;
    }
    let mut returned = 0u32;
    // SAFETY : poignée ouverte en écriture pendant l'appel ; sans tampon d'entrée, le
    // fichier est déclaré creux ; ni tampon de sortie ni opération asynchrone.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    ok != 0
}

/// Déclare `file` creux : sans objet hors de Windows (`fallocate` n'écrit pas de zéros, et
/// une écriture lointaine n'en fait pas écrire), `false`.
#[cfg(not(windows))]
pub fn sparse(_file: &std::fs::File) -> bool {
    false
}

/// Réserve sur le disque la place d'un fichier de `len` octets (F-10, SPEC §7.6 bis) : sa
/// longueur devient `len`, et ses blocs lui sont attribués sans écrire de zéros. Les
/// octets déjà écrits ne bougent pas. Renvoie `false`, sans rien faire, quand le système
/// de fichiers ne sait pas réserver vite : la place se prendra à l'écriture, comme avant.
///
/// Linux : `fallocate`, sans repli (`posix_fallocate` écrirait des zéros, très lent sur un
/// gros fichier). Windows : rien depuis le 2026-12-09. NTFS réserve bien les clusters d'un
/// fichier allongé, mais une écriture loin dans le fichier y fait ensuite écrire des zéros
/// jusqu'à elle, pendant des minutes sur un gros fichier ; les `.part` y sont creux à la
/// place ([`sparse`]). Ailleurs : rien.
pub fn preallocate(file: &std::fs::File, len: u64) -> io::Result<bool> {
    reserve(file, len)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn reserve(file: &std::fs::File, len: u64) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    if file.metadata()?.len() >= len && allocated_of(file)? >= len {
        return Ok(true);
    }
    let len =
        libc::off_t::try_from(len).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    loop {
        // SAFETY : descripteur ouvert pendant l'appel ; aucun pointeur.
        if unsafe { libc::fallocate(file.as_raw_fd(), 0, 0, len) } == 0 {
            return Ok(true);
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EOPNOTSUPP | libc::ENOSYS) => return Ok(false),
            _ => return Err(e),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn reserve(_file: &std::fs::File, _len: u64) -> io::Result<bool> {
    Ok(false)
}

/// Nom du système de fichiers du volume qui contient `file` (« NTFS », « FAT32 »…).
#[cfg(windows)]
fn file_system(file: &std::fs::File) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let mut name = [0u16; 64];
    // SAFETY : poignée ouverte pendant l'appel ; tampon de `name.len()` caractères, les
    // autres sorties facultatives.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Ok(String::from_utf16_lossy(&name[..end]))
}

/// [`allocated`] d'un fichier ouvert.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn allocated_of(file: &std::fs::File) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.blocks().saturating_mul(512))
}

/// Place qu'il reste à prendre sur le disque pour finir un fichier de `total` octets,
/// dont le `.part` est `part` (absent : tout reste à prendre).
pub fn space_needed(part: &Path, total: u64) -> u64 {
    total.saturating_sub(allocated(part).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_has_some_free_space() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).unwrap() > 0);
        assert!(free_space(&dir.path().join("absent")).is_err());
    }

    #[test]
    fn written_bytes_reduce_the_space_still_needed() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("f.part");
        assert_eq!(space_needed(&part, 1 << 20), 1 << 20);
        std::fs::write(&part, vec![7u8; 256 * 1024]).unwrap();
        assert!(allocated(&part).unwrap() >= 256 * 1024);
        assert!(space_needed(&part, 1 << 20) <= 768 * 1024);
        assert_eq!(space_needed(&part, 1000), 0);
    }

    #[test]
    fn preallocation_reserves_the_space_and_keeps_the_written_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("g.part");
        std::fs::write(&part, b"debut").unwrap();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&part)
            .unwrap();
        let len = 4 << 20;
        let reserved = preallocate(&file, len).unwrap();
        // Les dossiers temporaires des postes d'essai sont en ext4 : réservé. Sous Windows,
        // jamais (les `.part` y sont creux).
        if cfg!(target_os = "linux") {
            assert!(reserved, "réservation attendue sur ce système");
        }
        if cfg!(windows) {
            assert!(!reserved, "rien à réserver sous Windows");
            assert_eq!(std::fs::metadata(&part).unwrap().len(), 5);
        }
        if reserved {
            assert_eq!(std::fs::metadata(&part).unwrap().len(), len);
            assert!(allocated(&part).unwrap() >= len);
            assert_eq!(space_needed(&part, len), 0, "plus rien à prendre");
            // Déjà réservé : rien à refaire.
            assert!(preallocate(&file, len).unwrap());
        }
        drop(file);
        let bytes = std::fs::read(&part).unwrap();
        assert_eq!(&bytes[..5], b"debut");
        assert!(bytes[5..].iter().all(|&b| b == 0));
    }

    /// Un `.part` creux (Windows, NTFS) : une écriture lointaine ne prend que sa place, sans
    /// zéros écrits devant elle, et la place qu'il reste à prendre se compte juste.
    #[cfg(windows)]
    #[test]
    fn a_sparse_part_takes_only_the_space_written() {
        use std::os::windows::fs::FileExt;
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("h.part");
        std::fs::write(&part, b"debut").unwrap();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&part)
            .unwrap();
        // Les dossiers temporaires des postes d'essai et de la CI sont en NTFS.
        assert!(sparse(&file), "fichier creux attendu sur ce système");
        assert!(sparse(&file), "deux fois sans dommage");
        let far = 64u64 << 20;
        file.seek_write(b"fin", far).unwrap();
        file.sync_all().unwrap();
        drop(file);
        let used = allocated(&part).unwrap();
        assert!(used < 4 << 20, "{used} octets occupés : zéros écrits ?");
        let total = far + 3;
        assert_eq!(space_needed(&part, total), total - used);
        let bytes = std::fs::read(&part).unwrap();
        assert_eq!(bytes.len() as u64, total);
        assert_eq!(&bytes[..5], b"debut");
        assert_eq!(&bytes[far as usize..], b"fin");
        assert!(bytes[5..far as usize].iter().all(|&b| b == 0));
    }

    #[test]
    fn a_missing_file_occupies_nothing_known() {
        let dir = tempfile::tempdir().unwrap();
        assert!(allocated(&dir.path().join("absent")).is_err());
    }
}
