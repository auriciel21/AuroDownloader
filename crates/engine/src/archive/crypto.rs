//! Déchiffrement des archives protégées par mot de passe (SPEC §7.28, lot 2) : ZipCrypto et
//! AES de WinZip pour les ZIP, AES-256 de 7z (données et liste des fichiers).
//!
//! Le mot de passe ne sort jamais d'ici : ni journal, ni message d'erreur, ni `Debug` ; il
//! est effacé de la mémoire à sa fin, comme les clés qui en dérivent (`zeroize`).
//!
//! Encodage du mot de passe : UTF-8 pour un ZIP (7-Zip refuse d'en chiffrer un avec un mot de
//! passe hors de l'ASCII ; WinZip et Info-ZIP prennent les octets tels quels), UTF-16
//! petit-boutiste pour un 7z (son format).

use std::fmt;
use std::io::{self, Read};

use aes::cipher::{BlockModeDecrypt, KeyIvInit, StreamCipher};
use aes::{Aes128, Aes192, Aes256};
use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use sha2::Digest;
use zeroize::{Zeroize, Zeroizing};

use super::{ArchiveError, damaged};

/// Mot de passe d'une archive, effacé de la mémoire à sa fin ; jamais affiché.
#[derive(Clone)]
pub struct Password(Zeroizing<String>);

impl Password {
    pub fn new(text: String) -> Self {
        Password(Zeroizing::new(text))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Octets d'un mot de passe de ZIP.
    fn utf8(&self) -> &[u8] {
        self.0.as_bytes()
    }

    /// Octets d'un mot de passe de 7z.
    fn utf16le(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.0.len() * 2));
        for unit in self.0.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(…)")
    }
}

impl From<&str> for Password {
    fn from(text: &str) -> Self {
        Password::new(text.to_owned())
    }
}

// ---------------------------------------------------------------------------------------
// ZipCrypto (chiffrement « traditionnel » de PKWARE).

/// Table du CRC-32 de ZIP, pour l'état de ZipCrypto.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc_byte(crc: u32, b: u8) -> u32 {
    CRC_TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8)
}

/// Longueur de l'en-tête de chiffrement de ZipCrypto, au début des données.
pub(crate) const ZIPCRYPTO_HEADER: u64 = 12;

/// État de ZipCrypto : trois clés de 32 bits.
pub(crate) struct ZipCrypto {
    keys: [u32; 3],
}

impl ZipCrypto {
    pub(crate) fn new(password: &Password) -> Self {
        let mut z = ZipCrypto {
            keys: [0x1234_5678, 0x2345_6789, 0x3456_7890],
        };
        for &b in password.utf8() {
            z.update(b);
        }
        z
    }

    fn update(&mut self, plain: u8) {
        let k = &mut self.keys;
        k[0] = crc_byte(k[0], plain);
        k[1] = k[1]
            .wrapping_add(k[0] & 0xFF)
            .wrapping_mul(134_775_813)
            .wrapping_add(1);
        k[2] = crc_byte(k[2], (k[1] >> 24) as u8);
    }

    fn stream(&self) -> u8 {
        let t = (self.keys[2] | 2) & 0xFFFF;
        (t.wrapping_mul(t ^ 1) >> 8) as u8
    }

    fn decrypt(&mut self, buf: &mut [u8]) {
        for b in buf {
            let plain = *b ^ self.stream();
            self.update(plain);
            *b = plain;
        }
    }

    /// Chiffre `buf` (archives des essais).
    #[cfg(test)]
    pub(crate) fn encrypt(&mut self, buf: &mut [u8]) {
        for b in buf {
            let plain = *b;
            *b = plain ^ self.stream();
            self.update(plain);
        }
    }

    /// Déchiffre l'en-tête de 12 octets qui précède les données : vrai si son dernier octet
    /// est l'une des valeurs de contrôle `checks` (octet de poids fort du CRC, ou de l'heure
    /// MS-DOS quand le CRC suit les données). Un seul octet : un mot de passe faux passe une
    /// fois sur 256, et se voit alors au CRC du fichier.
    pub(crate) fn header(
        &mut self,
        mut head: [u8; ZIPCRYPTO_HEADER as usize],
        checks: &[u8],
    ) -> bool {
        self.decrypt(&mut head);
        let ok = checks.contains(&head[11]);
        head.zeroize();
        ok
    }
}

impl Drop for ZipCrypto {
    fn drop(&mut self) {
        self.keys.zeroize();
    }
}

/// Données d'un fichier ZipCrypto (après son en-tête), déchiffrées à la lecture.
pub(crate) struct ZipCryptoReader<R> {
    inner: R,
    state: ZipCrypto,
}

impl<R: Read> ZipCryptoReader<R> {
    pub(crate) fn new(inner: R, state: ZipCrypto) -> Self {
        ZipCryptoReader { inner, state }
    }
}

impl<R: Read> Read for ZipCryptoReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.state.decrypt(&mut buf[..n]);
        Ok(n)
    }
}

// ---------------------------------------------------------------------------------------
// AES de WinZip (AE-1, AE-2).

/// Méthode d'un fichier chiffré par AES de WinZip ; la vraie méthode est dans le champ
/// d'extension `0x9901`.
pub(crate) const WINZIP_AES_METHOD: u16 = 99;
/// Longueur du code d'authentification, après les données chiffrées.
pub(crate) const WINZIP_MAC: u64 = 10;
/// Tours de PBKDF2 fixés par le format.
const WINZIP_ROUNDS: u32 = 1000;

type HmacSha1 = Hmac<sha1::Sha1>;

/// Champ d'extension `0x9901` d'un fichier AES de WinZip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WinZipAes {
    /// 1 (AE-1 : CRC contrôlé) ou 2 (AE-2 : CRC absent, le code d'authentification suffit).
    pub version: u16,
    /// 1, 2 ou 3 : AES-128, AES-192, AES-256.
    pub strength: u8,
    /// Méthode de compression des données déchiffrées.
    pub method: u16,
}

impl WinZipAes {
    /// Lit le champ d'extension `0x9901` (7 octets).
    pub(crate) fn parse(data: &[u8]) -> Option<WinZipAes> {
        if data.len() < 7 || &data[2..4] != b"AE" {
            return None;
        }
        Some(WinZipAes {
            version: u16::from_le_bytes([data[0], data[1]]),
            strength: data[4],
            method: u16::from_le_bytes([data[5], data[6]]),
        })
    }

    /// Longueur de la clé AES, `None` pour une force inconnue.
    fn key_len(self) -> Option<usize> {
        match self.strength {
            1 => Some(16),
            2 => Some(24),
            3 => Some(32),
            _ => None,
        }
    }

    /// Longueur du sel, au début des données ; `None` pour une force inconnue.
    pub(crate) fn salt_len(self) -> Option<usize> {
        self.key_len().map(|k| k / 2)
    }

    /// Le CRC du fichier se contrôle (AE-1 seulement).
    pub(crate) fn has_crc(self) -> bool {
        self.version != 2
    }
}

/// Clés d'un fichier AES de WinZip, tirées du mot de passe et du sel.
pub(crate) struct WinZipKeys {
    /// Clé AES, puis clé du code d'authentification, puis valeur de contrôle (2 octets).
    bytes: Zeroizing<Vec<u8>>,
    key_len: usize,
}

impl WinZipKeys {
    /// PBKDF2-HMAC-SHA1, 1 000 tours ; `None` pour une force inconnue ou un sel de travers.
    pub(crate) fn derive(password: &Password, aes: WinZipAes, salt: &[u8]) -> Option<Self> {
        let key_len = aes.key_len()?;
        if salt.len() != key_len / 2 {
            return None;
        }
        let mut bytes = Zeroizing::new(vec![0u8; 2 * key_len + 2]);
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password.utf8(), salt, WINZIP_ROUNDS, &mut bytes);
        Some(WinZipKeys { bytes, key_len })
    }

    /// Valeur de contrôle du mot de passe, écrite après le sel.
    pub(crate) fn verifier(&self) -> [u8; 2] {
        let at = 2 * self.key_len;
        [self.bytes[at], self.bytes[at + 1]]
    }

    fn cipher_key(&self) -> &[u8] {
        &self.bytes[..self.key_len]
    }

    fn mac_key(&self) -> &[u8] {
        &self.bytes[self.key_len..2 * self.key_len]
    }
}

/// AES en mode compteur, compteur de 128 bits petit-boutiste parti de 1 (WinZip).
enum Ctr {
    A128(ctr::Ctr128LE<Aes128>),
    A192(ctr::Ctr128LE<Aes192>),
    A256(ctr::Ctr128LE<Aes256>),
}

impl Ctr {
    fn new(key: &[u8]) -> Self {
        let mut iv = [0u8; 16];
        iv[0] = 1;
        let bad = "longueur de clé vérifiée par WinZipAes::key_len";
        match key.len() {
            16 => Ctr::A128(ctr::Ctr128LE::new_from_slices(key, &iv).expect(bad)),
            24 => Ctr::A192(ctr::Ctr128LE::new_from_slices(key, &iv).expect(bad)),
            _ => Ctr::A256(ctr::Ctr128LE::new_from_slices(key, &iv).expect(bad)),
        }
    }

    fn apply(&mut self, buf: &mut [u8]) {
        match self {
            Ctr::A128(c) => c.apply_keystream(buf),
            Ctr::A192(c) => c.apply_keystream(buf),
            Ctr::A256(c) => c.apply_keystream(buf),
        }
    }
}

/// Données d'un fichier AES de WinZip (après le sel et la valeur de contrôle) : `len`
/// octets chiffrés, puis le code d'authentification, contrôlé à la fin (voir
/// [`WinZipReader::finish`]).
pub(crate) struct WinZipReader<R> {
    inner: R,
    ctr: Ctr,
    mac: HmacSha1,
    left: u64,
    checked: bool,
}

impl<R: Read> WinZipReader<R> {
    pub(crate) fn new(inner: R, keys: &WinZipKeys, len: u64) -> Self {
        WinZipReader {
            inner,
            ctr: Ctr::new(keys.cipher_key()),
            mac: <HmacSha1 as KeyInit>::new_from_slice(keys.mac_key())
                .expect("HMAC accepte toute clé"),
            left: len,
            checked: false,
        }
    }

    /// Lit ce qui reste des données (un décompresseur s'arrête à la fin de son flux) et
    /// contrôle le code d'authentification : faux, les données ne sont pas celles chiffrées.
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        let mut buf = [0u8; 8192];
        while self.read(&mut buf)? != 0 {}
        self.verify()
    }

    fn verify(&mut self) -> io::Result<()> {
        if std::mem::replace(&mut self.checked, true) {
            return Ok(());
        }
        let mut code = [0u8; WINZIP_MAC as usize];
        self.inner.read_exact(&mut code)?;
        let mac = std::mem::replace(
            &mut self.mac,
            <HmacSha1 as KeyInit>::new_from_slice(&[0]).expect("HMAC accepte toute clé"),
        );
        mac.verify_truncated_left(&code).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "code d'authentification AES faux",
            )
        })
    }
}

impl<R: Read> Read for WinZipReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            self.verify()?;
            return Ok(0);
        }
        let want = buf
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "données AES tronquées",
            ));
        }
        self.mac.update(&buf[..n]);
        self.ctr.apply(&mut buf[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}

/// Chiffre un fichier pour AES de WinZip (archives des essais) : sel, valeur de contrôle,
/// données, code d'authentification.
#[cfg(test)]
pub(crate) fn winzip_encrypt(
    password: &Password,
    aes: WinZipAes,
    salt: &[u8],
    data: &[u8],
) -> Vec<u8> {
    let keys = WinZipKeys::derive(password, aes, salt).expect("force et sel valables");
    let mut body = data.to_vec();
    Ctr::new(keys.cipher_key()).apply(&mut body);
    let mut mac = <HmacSha1 as KeyInit>::new_from_slice(keys.mac_key()).unwrap();
    mac.update(&body);
    let code = mac.finalize().into_bytes();
    let mut out = salt.to_vec();
    out.extend_from_slice(&keys.verifier());
    out.extend_from_slice(&body);
    out.extend_from_slice(&code[..WINZIP_MAC as usize]);
    out
}

// ---------------------------------------------------------------------------------------
// AES-256 de 7z.

/// Identifiant du codeur AES de 7z.
pub(crate) const SEVENZ_AES: &[u8] = &[0x06, 0xF1, 0x07, 0x01];
/// Tours de SHA-256 au plus : 2^24 (7-Zip en écrit 2^19). Au-delà, la dérivation de la clé
/// prendrait des minutes : archive refusée.
pub(crate) const MAX_7Z_CYCLES: u8 = 24;
/// Valeur des tours qui veut dire « sel et mot de passe pris tels quels ».
const RAW_KEY: u8 = 0x3F;

/// Propriétés d'un codeur AES de 7z : tours (puissance de 2), sel, vecteur initial.
struct SevenZProps<'a> {
    cycles: u8,
    salt: &'a [u8],
    iv: [u8; 16],
}

fn sevenz_props(props: &[u8]) -> Result<SevenZProps<'_>, ArchiveError> {
    let b0 = *props
        .first()
        .ok_or_else(|| damaged("propriétés AES de 7z"))?;
    let cycles = b0 & 0x3F;
    if b0 & 0xC0 == 0 {
        return Ok(SevenZProps {
            cycles,
            salt: &[],
            iv: [0; 16],
        });
    }
    let b1 = *props
        .get(1)
        .ok_or_else(|| damaged("propriétés AES de 7z"))?;
    let salt_len = usize::from((b0 >> 7) & 1) + usize::from(b1 >> 4);
    let iv_len = usize::from((b0 >> 6) & 1) + usize::from(b1 & 0x0F);
    if props.len() != 2 + salt_len + iv_len {
        return Err(damaged("propriétés AES de 7z"));
    }
    let mut iv = [0u8; 16];
    iv[..iv_len].copy_from_slice(&props[2 + salt_len..]);
    Ok(SevenZProps {
        cycles,
        salt: &props[2..2 + salt_len],
        iv,
    })
}

/// Clé AES-256 de 7z : SHA-256 de (sel, mot de passe, compteur) répété 2^`cycles` fois.
fn sevenz_derive(password: &[u8], salt: &[u8], cycles: u8) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    if cycles == RAW_KEY {
        let mut raw = Zeroizing::new(Vec::with_capacity(32));
        raw.extend(salt.iter().chain(password).copied().take(32));
        key[..raw.len()].copy_from_slice(&raw);
        return key;
    }
    let mut block = Zeroizing::new(Vec::with_capacity(salt.len() + password.len() + 8));
    block.extend_from_slice(salt);
    block.extend_from_slice(password);
    let counter_at = block.len();
    block.extend_from_slice(&[0u8; 8]);
    let mut hasher = sha2::Sha256::new();
    for round in 0..1u64 << cycles {
        block[counter_at..].copy_from_slice(&round.to_le_bytes());
        hasher.update(&*block);
    }
    key.copy_from_slice(&hasher.finalize());
    key
}

/// Clés AES de 7z d'une archive : la dérivation (coûteuse) faite une fois par sel et
/// nombre de tours, pour tous les blocs.
pub(crate) struct SevenZKeys {
    password: Zeroizing<Vec<u8>>,
    known: Vec<(Vec<u8>, u8, Zeroizing<[u8; 32]>)>,
}

impl SevenZKeys {
    pub(crate) fn new(password: &Password) -> Self {
        SevenZKeys {
            password: password.utf16le(),
            known: Vec::new(),
        }
    }

    /// Déchiffreur d'un codeur AES de propriétés `props`.
    pub(crate) fn decryptor(
        &mut self,
        props: &[u8],
    ) -> Result<cbc::Decryptor<Aes256>, ArchiveError> {
        let p = sevenz_props(props)?;
        if p.cycles > MAX_7Z_CYCLES && p.cycles != RAW_KEY {
            return Err(ArchiveError::Unsupported(format!(
                "chiffrement 7z à 2^{} tours : trop long à calculer",
                p.cycles
            )));
        }
        let at = match self
            .known
            .iter()
            .position(|(salt, cycles, _)| salt == p.salt && *cycles == p.cycles)
        {
            Some(at) => at,
            None => {
                let key = sevenz_derive(&self.password, p.salt, p.cycles);
                self.known.push((p.salt.to_vec(), p.cycles, key));
                self.known.len() - 1
            }
        };
        let key = &self.known[at].2;
        Ok(cbc::Decryptor::<Aes256>::new_from_slices(&key[..], &p.iv)
            .expect("clé de 32 octets, vecteur de 16"))
    }
}

/// Déchiffre `data` (multiple de 16 octets) en entier : en-tête chiffré d'un 7z.
pub(crate) fn cbc_decrypt_all(
    mut dec: cbc::Decryptor<Aes256>,
    data: &[u8],
) -> Result<Vec<u8>, ArchiveError> {
    if !data.len().is_multiple_of(16) {
        return Err(damaged("données AES de 7z tronquées"));
    }
    let mut out = data.to_vec();
    decrypt_blocks(&mut dec, &mut out);
    Ok(out)
}

fn decrypt_blocks(dec: &mut cbc::Decryptor<Aes256>, buf: &mut [u8]) {
    for block in buf.as_chunks_mut::<16>().0 {
        dec.decrypt_block(block.into());
    }
}

/// Tampon de lecture du flux chiffré d'un bloc 7z.
const CBC_BUFFER: usize = 64 * 1024;

/// Flux chiffré d'un bloc 7z, déchiffré à la lecture (AES-256 en CBC, bloc par bloc). Sa
/// longueur est un multiple de 16 ; la sortie utile, plus courte, est coupée par le
/// lecteur du bloc.
pub(crate) struct CbcReader<R> {
    inner: R,
    dec: cbc::Decryptor<Aes256>,
    buf: Vec<u8>,
    start: usize,
    end: usize,
}

impl<R: Read> CbcReader<R> {
    pub(crate) fn new(inner: R, dec: cbc::Decryptor<Aes256>) -> Self {
        CbcReader {
            inner,
            dec,
            buf: vec![0u8; CBC_BUFFER],
            start: 0,
            end: 0,
        }
    }
}

impl<R: Read> Read for CbcReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.start == self.end {
            let mut filled = 0;
            while filled < self.buf.len() {
                match self.inner.read(&mut self.buf[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
                if filled % 16 == 0 && filled > 0 {
                    break;
                }
            }
            if filled % 16 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "bloc AES de 7z incomplet",
                ));
            }
            decrypt_blocks(&mut self.dec, &mut self.buf[..filled]);
            self.start = 0;
            self.end = filled;
        }
        let n = out.len().min(self.end - self.start);
        out[..n].copy_from_slice(&self.buf[self.start..self.start + n]);
        self.start += n;
        Ok(n)
    }
}

/// Chiffre `data`, complété de zéros jusqu'à un multiple de 16 octets, pour un codeur AES
/// de 7z (archives des essais) ; rend aussi les propriétés du codeur.
#[cfg(test)]
pub(crate) fn sevenz_encrypt(
    password: &Password,
    cycles: u8,
    salt: &[u8],
    iv: &[u8; 16],
    data: &[u8],
) -> (Vec<u8>, Vec<u8>) {
    use aes::cipher::BlockModeEncrypt;

    assert!((1..=16).contains(&salt.len()));
    let mut props = vec![cycles | 0xC0, ((salt.len() as u8 - 1) << 4) | 15];
    props.extend_from_slice(salt);
    props.extend_from_slice(iv);
    let key = sevenz_derive(&password.utf16le(), salt, cycles);
    let mut enc = cbc::Encryptor::<Aes256>::new_from_slices(&key[..], iv).unwrap();
    let mut out = data.to_vec();
    out.resize(data.len().div_ceil(16) * 16, 0);
    for block in out.as_chunks_mut::<16>().0 {
        enc.encrypt_block(block.into());
    }
    (out, props)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_never_shows_in_debug() {
        let p = Password::from("très secret");
        assert_eq!(format!("{p:?}"), "Password(…)");
        assert_eq!(
            &*p.utf16le(),
            &[
                0x74, 0, 0x72, 0, 0xE8, 0, 0x73, 0, 0x20, 0, 0x73, 0, 0x65, 0, 0x63, 0, 0x72, 0,
                0x65, 0, 0x74, 0
            ][..]
        );
    }

    #[test]
    fn zipcrypto_round_trips_and_checks_its_header() {
        let p = Password::from("secret-auro");
        let mut head = [7u8; 12];
        head[11] = 0xAB;
        let mut data = b"contenu du fichier".to_vec();
        let mut enc = ZipCrypto::new(&p);
        enc.encrypt(&mut head);
        enc.encrypt(&mut data);
        let mut dec = ZipCrypto::new(&p);
        assert!(dec.header(head, &[0xAB]));
        let mut r = ZipCryptoReader::new(&data[..], dec);
        let mut out = Vec::new();
        r.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"contenu du fichier");
        assert!(!ZipCrypto::new(&Password::from("autre")).header(head, &[0xAB]));
    }

    /// Vecteur de la note d'AES de WinZip : PBKDF2-HMAC-SHA1 de la RFC 6070 (1 000 tours
    /// ne figurent pas dans la RFC : vérifié par 2 tours, même fonction).
    #[test]
    fn pbkdf2_sha1_matches_rfc_6070() {
        let mut out = [0u8; 20];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(b"password", b"salt", 2, &mut out);
        assert_eq!(
            out,
            [
                0xea, 0x6c, 0x01, 0x4d, 0xc7, 0x2d, 0x6f, 0x8c, 0xcd, 0x1e, 0xd9, 0x2a, 0xce, 0x1d,
                0x41, 0xf0, 0xd8, 0xde, 0x89, 0x57
            ]
        );
    }

    #[test]
    fn winzip_aes_round_trips_and_checks_its_code() {
        let p = Password::from("secret-auro");
        for strength in 1..=3u8 {
            let aes = WinZipAes {
                version: 2,
                strength,
                method: 0,
            };
            let salt = vec![9u8; aes.salt_len().unwrap()];
            let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
            let sealed = winzip_encrypt(&p, aes, &salt, &data);
            let keys = WinZipKeys::derive(&p, aes, &salt).unwrap();
            let s = salt.len();
            assert_eq!(keys.verifier(), [sealed[s], sealed[s + 1]]);
            let body = &sealed[s + 2..];
            let len = body.len() as u64 - WINZIP_MAC;
            let mut r = WinZipReader::new(body, &keys, len);
            let mut out = Vec::new();
            r.read_to_end(&mut out).unwrap();
            assert_eq!(out, data);
            r.finish().unwrap();
            // Un octet changé : le code d'authentification ne va plus.
            let mut bad = body.to_vec();
            bad[10] ^= 1;
            let mut r = WinZipReader::new(&bad[..], &keys, len);
            assert_eq!(
                r.read_to_end(&mut Vec::new()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn sevenz_aes_round_trips_with_a_cached_key() {
        let p = Password::from("mot dé passe");
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let (sealed, props) = sevenz_encrypt(&p, 6, &[1, 2, 3, 4], &[5; 16], &data);
        let mut keys = SevenZKeys::new(&p);
        let mut out = Vec::new();
        CbcReader::new(&sealed[..], keys.decryptor(&props).unwrap())
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(&out[..data.len()], &data[..]);
        assert_eq!(keys.known.len(), 1);
        keys.decryptor(&props).unwrap();
        assert_eq!(keys.known.len(), 1, "clé gardée");
        let all = cbc_decrypt_all(keys.decryptor(&props).unwrap(), &sealed).unwrap();
        assert_eq!(&all[..data.len()], &data[..]);
        // Trop de tours : refusé, sans calcul.
        let mut slow = props.clone();
        slow[0] = 0xC0 | 30;
        assert!(matches!(
            keys.decryptor(&slow),
            Err(ArchiveError::Unsupported(_))
        ));
        // Flux de longueur impaire : abîmé.
        let mut r = CbcReader::new(&sealed[..sealed.len() - 3], keys.decryptor(&props).unwrap());
        assert_eq!(
            r.read_to_end(&mut Vec::new()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
