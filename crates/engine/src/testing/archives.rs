//! Archives fabriquées pour les essais (contenu des archives, SPEC §7.25 ; extraction,
//! SPEC §7.28) : ZIP par la crate `zip`, TAR compressé par gzip et fichier compressé seul
//! par `flate2`, 7z sans compression écrit à la main. Fichiers donnés par (chemin, contenu) ;
//! un chemin qui finit par `/` est un dossier.

use std::io::{Cursor, Write};

/// CRC-32 (ZIP, 7z).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// ZIP de `files`, compressés par Deflate si `deflate`, sinon stockés.
pub fn zip(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    let method = if deflate {
        CompressionMethod::Deflated
    } else {
        CompressionMethod::Stored
    };
    let options = SimpleFileOptions::default().compression_method(method);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        if let Some(dir) = name.strip_suffix('/') {
            writer.add_directory(dir, options).unwrap();
        } else {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

/// En-tête ustar d'une entrée (`kind` : `b'0'` fichier, `b'5'` dossier).
fn tar_header(name: &str, kind: u8, size: u64) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..107].copy_from_slice(b"0000644");
    h[108..115].copy_from_slice(b"0000000");
    h[116..123].copy_from_slice(b"0000000");
    h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    // 2026-12-15 00:00:00 UTC
    h[136..147].copy_from_slice(format!("{:011o}", 1_797_292_800u64).as_bytes());
    h[156] = kind;
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    h
}

/// TAR de `files`, sans compression.
pub fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, content) in files {
        assert!(name.len() < 100, "nom trop long pour l'en-tête ustar");
        if name.ends_with('/') {
            out.extend_from_slice(&tar_header(name, b'5', 0));
        } else {
            out.extend_from_slice(&tar_header(name, b'0', content.len() as u64));
            out.extend_from_slice(content);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
    }
    out.resize(out.len() + 1024, 0);
    out
}

/// `bytes` compressés par gzip.
pub fn gz(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

/// TAR de `files` compressé par gzip (`.tar.gz`).
pub fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    gz(&tar(files))
}

/// Entier de taille variable de 7z.
pub fn num7(n: u64) -> Vec<u8> {
    for extra in 0..8usize {
        if n < 1u64 << (7 * (extra + 1)) {
            let first_bits = 7 - extra;
            let high = (n >> (8 * extra)) as u8;
            let mask = !(0xFFu8 >> extra);
            let first = if extra == 0 {
                n as u8
            } else {
                mask | (high & ((1u8 << first_bits) - 1))
            };
            let mut out = vec![first];
            out.extend_from_slice(&n.to_le_bytes()[..extra]);
            return out;
        }
    }
    let mut out = vec![0xFF];
    out.extend_from_slice(&n.to_le_bytes());
    out
}

/// Bits de 7z, du poids fort au plus faible.
pub fn bits7(v: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; v.len().div_ceil(8)];
    for (i, &b) in v.iter().enumerate() {
        if b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

/// Propriété d'un en-tête 7z : identifiant, taille, données.
pub fn prop7(id: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![id];
    out.extend(num7(data.len() as u64));
    out.extend_from_slice(data);
    out
}

/// En-tête 7z en clair : fichiers (nom, contenu) dans un seul bloc sans compression,
/// dossiers (nom finissant par `/`) en flux vides. Rend l'en-tête et les données.
pub fn header7(files: &[(&str, &[u8])]) -> (Vec<u8>, Vec<u8>) {
    let data: Vec<&[u8]> = files
        .iter()
        .filter(|(n, _)| !n.ends_with('/'))
        .map(|(_, d)| *d)
        .collect();
    let packed: Vec<u8> = data.concat();
    let mut h = vec![0x01];
    if !data.is_empty() {
        h.push(0x04);
        h.push(0x06);
        h.extend(num7(0));
        h.extend(num7(1));
        h.push(0x09);
        h.extend(num7(packed.len() as u64));
        h.push(0x00);
        h.push(0x07);
        h.push(0x0B);
        h.extend(num7(1));
        h.push(0x00);
        h.extend([0x01, 0x01, 0x00]); // un codeur « Copy »
        h.push(0x0C);
        h.extend(num7(packed.len() as u64));
        h.push(0x00);
        h.push(0x08);
        h.push(0x0D);
        h.extend(num7(data.len() as u64));
        h.push(0x09);
        for d in &data[..data.len() - 1] {
            h.extend(num7(d.len() as u64));
        }
        h.push(0x00);
        h.push(0x00);
    }
    h.push(0x05);
    h.extend(num7(files.len() as u64));
    let empty: Vec<bool> = files.iter().map(|(n, _)| n.ends_with('/')).collect();
    if empty.iter().any(|e| *e) {
        h.extend(prop7(0x0E, &bits7(&empty)));
    }
    let mut names = vec![0u8];
    for (n, _) in files {
        for u in n.trim_end_matches('/').encode_utf16() {
            names.extend_from_slice(&u.to_le_bytes());
        }
        names.extend_from_slice(&[0, 0]);
    }
    h.extend(prop7(0x11, &names));
    let mut times = vec![1u8, 0];
    for _ in files {
        // 2026-12-15 00:00:00 UTC
        times.extend_from_slice(&(134_102_304_000_000_000u64).to_le_bytes());
    }
    h.extend(prop7(0x14, &times));
    h.push(0x00);
    h.push(0x00);
    (h, packed)
}

/// Fichier 7z : en-tête de départ, `body`, puis l'en-tête de fin `next`.
pub fn seven_z(body: &[u8], next: &[u8]) -> Vec<u8> {
    let mut start = Vec::new();
    start.extend_from_slice(&(body.len() as u64).to_le_bytes());
    start.extend_from_slice(&(next.len() as u64).to_le_bytes());
    start.extend_from_slice(&crc32(next).to_le_bytes());
    let mut out = crate::archive::sevenz::SIGNATURE.to_vec();
    out.extend([0, 4]);
    out.extend_from_slice(&crc32(&start).to_le_bytes());
    out.extend(start);
    out.extend_from_slice(body);
    out.extend_from_slice(next);
    out
}

/// 7z de `files`, sans compression ni en-tête compressé.
pub fn seven_z_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (header, packed) = header7(files);
    seven_z(&packed, &header)
}
