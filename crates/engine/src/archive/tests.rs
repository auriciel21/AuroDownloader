//! Contenu des archives (SPEC §7.25) : archives fabriquées ici (ZIP par la crate `zip` ou
//! à la main, 7z, RAR 4 et 5, TAR écrits octet par octet), lues sur le disque, par plage
//! depuis un serveur local, et passées au fuzzing.

use std::io::{Cursor as IoCursor, Write};
use std::sync::{Arc, Mutex};

use proptest::prelude::*;

use super::*;
use crate::net::Client;
use crate::testing::{reply, serve};

// --- Fabrication des archives ---------------------------------------------------------

/// ZIP écrit par la crate `zip` : fichiers (nom, contenu), dossiers (nom finissant par
/// `/`).
fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = ::zip::ZipWriter::new(IoCursor::new(Vec::new()));
    let options = ::zip::write::SimpleFileOptions::default()
        .compression_method(::zip::CompressionMethod::Deflated);
    for (name, data) in files {
        if name.ends_with('/') {
            w.add_directory(*name, options).unwrap();
        } else {
            w.start_file(*name, options).unwrap();
            w.write_all(data).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// Entrée du répertoire central écrite à la main (tailles libres : bombes, noms
/// hostiles).
struct CdEntry<'a> {
    name: &'a [u8],
    size: u64,
    packed: u64,
    flags: u16,
    made_by: u16,
    external: u32,
}

impl<'a> CdEntry<'a> {
    fn file(name: &'a str, size: u64, packed: u64) -> Self {
        CdEntry {
            name: name.as_bytes(),
            size,
            packed,
            flags: 0x0800,
            made_by: 20,
            external: 0,
        }
    }
}

/// ZIP réduit à son répertoire central et sa fin : tout ce que le lecteur lit.
fn zip_by_hand(prefix: &[u8], entries: &[CdEntry<'_>]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    let start = out.len();
    for e in entries {
        let big = e.size > u64::from(u32::MAX) - 1 || e.packed > u64::from(u32::MAX) - 1;
        let mut extra = Vec::new();
        if big {
            extra.extend_from_slice(&1u16.to_le_bytes());
            extra.extend_from_slice(&16u16.to_le_bytes());
            extra.extend_from_slice(&e.size.to_le_bytes());
            extra.extend_from_slice(&e.packed.to_le_bytes());
        }
        let field = |v: u64| if big { u32::MAX } else { v as u32 };
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        out.extend_from_slice(&e.made_by.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&e.flags.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        // 2026-12-15 12:30:00
        out.extend_from_slice(&((12u16 << 11) | (30 << 5)).to_le_bytes());
        out.extend_from_slice(&(((2026u16 - 1980) << 9) | (12 << 5) | 15).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&field(e.packed).to_le_bytes());
        out.extend_from_slice(&field(e.size).to_le_bytes());
        out.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&e.external.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(e.name);
        out.extend_from_slice(&extra);
    }
    let cd_len = (out.len() - start) as u32;
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&(start as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Entier de taille variable de 7z.
fn num7(n: u64) -> Vec<u8> {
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
fn bits7(v: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; v.len().div_ceil(8)];
    for (i, &b) in v.iter().enumerate() {
        if b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

fn prop7(id: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![id];
    out.extend(num7(data.len() as u64));
    out.extend_from_slice(data);
    out
}

/// En-tête 7z en clair : fichiers (nom, contenu) dans un seul bloc sans compression,
/// dossiers (nom finissant par `/`) en flux vides. Rend l'en-tête et les données.
fn header7(files: &[(&str, &[u8])]) -> (Vec<u8>, Vec<u8>) {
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

/// Archive 7z : données, puis en-tête (compressé par LZMA si `compress`).
fn make_7z(files: &[(&str, &[u8])], compress: bool) -> Vec<u8> {
    let (header, packed) = header7(files);
    let (body, next) = if compress {
        let options = lzma_rust2::LzmaOptions::with_preset(6);
        let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, false).unwrap();
        w.write_all(&header).unwrap();
        let props = w.props();
        let compressed = w.finish().unwrap();
        let mut coder_props = vec![props];
        coder_props.extend_from_slice(&options.dict_size.to_le_bytes());
        let mut e = vec![0x17, 0x06];
        e.extend(num7(packed.len() as u64));
        e.extend(num7(1));
        e.push(0x09);
        e.extend(num7(compressed.len() as u64));
        e.push(0x00);
        e.extend([0x07, 0x0B]);
        e.extend(num7(1));
        e.push(0x00);
        e.extend(num7(1));
        e.push(0x23);
        e.extend([0x03, 0x01, 0x01]);
        e.extend(num7(5));
        e.extend(&coder_props);
        e.push(0x0C);
        e.extend(num7(header.len() as u64));
        e.push(0x0A);
        e.push(1);
        e.extend_from_slice(&crc32(&header).to_le_bytes());
        e.push(0x00);
        e.push(0x00);
        let mut body = packed.clone();
        body.extend(compressed);
        (body, e)
    } else {
        (packed, header)
    };
    seven_z(&body, &next)
}

/// Fichier 7z : en-tête de départ, `body`, puis l'en-tête de fin `next`.
fn seven_z(body: &[u8], next: &[u8]) -> Vec<u8> {
    let mut start = Vec::new();
    start.extend_from_slice(&(body.len() as u64).to_le_bytes());
    start.extend_from_slice(&(next.len() as u64).to_le_bytes());
    start.extend_from_slice(&crc32(next).to_le_bytes());
    let mut out = sevenz::SIGNATURE.to_vec();
    out.extend([0, 4]);
    out.extend_from_slice(&crc32(&start).to_le_bytes());
    out.extend(start);
    out.extend_from_slice(body);
    out.extend_from_slice(next);
    out
}

fn vint5(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (n & 0x7F) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

/// En-tête RAR 5 : CRC, taille, corps.
fn rar5_header(body: &[u8]) -> Vec<u8> {
    let mut sized = vint5(body.len() as u64);
    sized.extend_from_slice(body);
    let mut out = crc32(&sized).to_le_bytes().to_vec();
    out.extend(sized);
    out
}

/// Entrée d'un RAR 5 d'essai : (nom, taille décompressée, données, dossier, extension).
type Rar5File<'a> = (&'a str, u64, &'a [u8], bool, &'a [u8]);

/// Fichier RAR 5 fait de `files`.
fn make_rar5(files: &[Rar5File], encrypted_headers: bool) -> Vec<u8> {
    let mut out = rar::SIGNATURE5.to_vec();
    if encrypted_headers {
        out.extend(rar5_header(&[4, 0, 0, 0]));
        out.extend_from_slice(&[0x55; 48]);
        return out;
    }
    out.extend(rar5_header(&[1, 0, 0]));
    for (name, size, data, dir, extra) in files {
        let mut flags = 0x0002u64;
        if !extra.is_empty() {
            flags |= 0x0001;
        }
        let mut body = vint5(2);
        body.extend(vint5(flags));
        if !extra.is_empty() {
            body.extend(vint5(extra.len() as u64));
        }
        body.extend(vint5(data.len() as u64));
        body.extend(vint5(if *dir { 0x3 } else { 0x2 }));
        body.extend(vint5(*size));
        body.extend(vint5(0o100_644));
        body.extend_from_slice(&1_765_800_000u32.to_le_bytes());
        body.extend(vint5(0));
        body.extend(vint5(1));
        body.extend(vint5(name.len() as u64));
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(extra);
        out.extend(rar5_header(&body));
        out.extend_from_slice(data);
    }
    out.extend(rar5_header(&[5, 0, 0]));
    out
}

/// Fichier RAR 4 fait sous Windows : (nom, taille, données, drapeaux de fichier).
fn make_rar4(files: &[(&str, u32, &[u8], u16)], main_flags: u16) -> Vec<u8> {
    let files: Vec<(&[u8], u32, &[u8], u16)> = files
        .iter()
        .map(|&(name, size, data, flags)| (name.as_bytes(), size, data, flags))
        .collect();
    make_rar4_on(2, &files, main_flags)
}

/// Fichier RAR 4 fait sur le système `host` (0 MS-DOS, 2 Windows, 3 Unix), noms en octets.
fn make_rar4_on(host: u8, files: &[(&[u8], u32, &[u8], u16)], main_flags: u16) -> Vec<u8> {
    fn block(kind: u8, flags: u16, fields: &[u8]) -> Vec<u8> {
        let size = (7 + fields.len()) as u16;
        let mut h = vec![kind];
        h.extend_from_slice(&flags.to_le_bytes());
        h.extend_from_slice(&size.to_le_bytes());
        h.extend_from_slice(fields);
        let crc = (crc32(&h) & 0xFFFF) as u16;
        let mut out = crc.to_le_bytes().to_vec();
        out.extend(h);
        out
    }
    let mut out = rar::SIGNATURE4.to_vec();
    out.extend(block(0x73, main_flags, &[0; 6]));
    for (name, size, data, flags) in files {
        let mut f = Vec::new();
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(&size.to_le_bytes());
        f.push(host);
        f.extend_from_slice(&0u32.to_le_bytes());
        let time = (u32::from(((2026u16 - 1980) << 9) | (12 << 5) | 15) << 16) | (12 << 11);
        f.extend_from_slice(&time.to_le_bytes());
        f.extend([29, 0x33]);
        f.extend_from_slice(&(name.len() as u16).to_le_bytes());
        f.extend_from_slice(&0x20u32.to_le_bytes());
        f.extend_from_slice(name);
        out.extend(block(0x74, 0x8000 | flags, &f));
        out.extend_from_slice(data);
    }
    out.extend(block(0x7B, 0x4000, &[]));
    out
}

/// En-tête TAR ustar.
fn tar_header(name: &str, kind: u8, size: u64, link: &str) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..107].copy_from_slice(b"0000644");
    h[108..115].copy_from_slice(b"0001750");
    h[116..123].copy_from_slice(b"0001750");
    h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    h[136..147].copy_from_slice(format!("{:011o}", 1_765_800_000u64).as_bytes());
    h[156] = kind;
    h[157..157 + link.len()].copy_from_slice(link.as_bytes());
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    h
}

fn tar_entry(out: &mut Vec<u8>, name: &str, kind: u8, data: &[u8], link: &str) {
    out.extend(tar_header(name, kind, data.len() as u64, link));
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

/// TAR : nom long GNU, pax, dossier, lien, fichiers.
fn make_tar() -> Vec<u8> {
    let mut t = Vec::new();
    tar_entry(&mut t, "docs/", b'5', b"", "");
    tar_entry(&mut t, "docs/lisez-moi.txt", b'0', b"bonjour\n", "");
    let long = format!("{}/fin.txt", "d".repeat(120));
    tar_entry(
        &mut t,
        "././@LongLink",
        b'L',
        format!("{long}\0").as_bytes(),
        "",
    );
    tar_entry(&mut t, "court", b'0', b"long", "");
    let record = "path=pax/é.txt\n";
    let pax = format!("{} {record}", record.len() + 3);
    tar_entry(&mut t, "PaxHeaders/x", b'x', pax.as_bytes(), "");
    tar_entry(&mut t, "ignoré", b'0', b"pax", "");
    tar_entry(&mut t, "lien", b'2', b"", "../../etc/passwd");
    tar_entry(&mut t, "outil.sh", b'0', b"#!/bin/sh\n", "");
    t.extend(vec![0u8; 1024]);
    t
}

fn list_bytes(bytes: &[u8], name: &str) -> Result<Listing, ArchiveError> {
    list_seekable(
        IoCursor::new(bytes.to_vec()),
        bytes.len() as u64,
        name,
        None,
        1 << 20,
    )
}

fn paths(l: &Listing) -> Vec<&str> {
    l.entries.iter().map(|e| e.path.as_str()).collect()
}

// --- Lectures sur le disque ------------------------------------------------------------

#[test]
fn a_zip_lists_its_files_folders_and_sizes() {
    let data = b"contenu du fichier, assez long pour se compresser un peu".repeat(20);
    let zip = make_zip(&[("docs/", b""), ("docs/a.txt", &data), ("b.bin", b"xyz")]);
    let l = list_bytes(&zip, "x.zip").unwrap();
    assert_eq!(l.format, Format::Zip);
    assert_eq!(paths(&l), ["docs/", "docs/a.txt", "b.bin"]);
    assert!(l.entries[0].dir);
    assert_eq!(l.entries[1].size, Some(data.len() as u64));
    assert!(l.entries[1].packed.unwrap() < data.len() as u64);
    assert_eq!(l.entry_count, Some(3));
    assert_eq!(l.total_size, Some(data.len() as u64 + 3));
    assert_eq!(l.archive_size, zip.len() as u64);
    assert!(l.entries[1].modified.is_some());
    assert_eq!(l.alerts, Alerts::default());
    assert!(!l.truncated && !l.multi_volume && !l.list_encrypted);
}

#[test]
fn a_zip_file_on_disk_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive.zip");
    std::fs::write(&path, make_zip(&[("a.txt", b"a")])).unwrap();
    let l = list_file(&path, Some(1 << 30)).unwrap();
    assert_eq!(paths(&l), ["a.txt"]);
    assert!(matches!(
        list_file(dir.path(), None),
        Err(ArchiveError::Unsupported(_) | ArchiveError::Io(_))
    ));
}

#[test]
fn a_self_extracting_zip_is_read_from_its_end() {
    let mut prefix = b"MZ".to_vec();
    prefix.extend(vec![0x90; 5000]);
    let zip = zip_by_hand(&prefix, &[CdEntry::file("dedans.txt", 10, 8)]);
    let l = list_bytes(&zip, "setup.exe").unwrap();
    assert_eq!(paths(&l), ["dedans.txt"]);
    // Heure MS-DOS : l'heure locale du créateur, convertie depuis le fuseau de la machine
    // (14 h d'écart au plus).
    let naive = dos_time(
        ((2026 - 1980) << 9) | (12 << 5) | 15,
        (12 << 11) | (30 << 5),
    )
    .unwrap();
    let modified = l.entries[0].modified.unwrap();
    assert!(
        (modified - naive).abs() <= 14 * 3_600_000,
        "{modified} {naive}"
    );
}

#[test]
fn zip64_sizes_and_many_entries_are_read_and_cut() {
    let mut w = ::zip::ZipWriter::new(IoCursor::new(Vec::new()));
    let options = ::zip::write::SimpleFileOptions::default()
        .compression_method(::zip::CompressionMethod::Stored);
    for i in 0..66_000 {
        w.start_file(format!("f{i}"), options).unwrap();
    }
    let zip = w.finish().unwrap().into_inner();
    let l = list_seekable(
        IoCursor::new(zip.clone()),
        zip.len() as u64,
        "z",
        None,
        64 << 20,
    )
    .unwrap();
    assert_eq!(l.entry_count, Some(66_000));
    assert_eq!(l.entries.len(), MAX_ENTRIES);
    assert!(l.truncated);
    // Tailles ZIP64 dans le champ d'extension.
    let big = zip_by_hand(&[], &[CdEntry::file("énorme.iso", 5 << 32, 6 << 32)]);
    let l = list_bytes(&big, "z").unwrap();
    assert_eq!(l.entries[0].size, Some(5 << 32));
    assert_eq!(l.entries[0].packed, Some(6 << 32));
}

#[test]
fn hostile_names_programs_and_encryption_are_flagged() {
    let mut encrypted = CdEntry::file("secret.pdf", 10, 10);
    encrypted.flags |= 1;
    let mut link = CdEntry::file("raccourci", 10, 10);
    link.made_by = 3 << 8;
    link.external = 0o120_777 << 16;
    let mut cp437 = CdEntry::file("", 1, 1);
    cp437.flags = 0;
    cp437.name = b"r\x82sum\x82.txt";
    let zip = zip_by_hand(
        &[],
        &[
            CdEntry::file("../../evil.sh", 10, 10),
            CdEntry::file("C:\\Windows\\x.dll", 10, 10),
            CdEntry::file("/etc/passwd", 10, 10),
            CdEntry::file("\\\\serveur\\partage\\a", 10, 10),
            CdEntry::file("facture\u{202E}fdp.exe", 10, 10),
            CdEntry::file("dossier/INSTALL.MSI", 10, 10),
            CdEntry::file("ok/..fichier", 10, 10),
            encrypted,
            link,
            cp437,
        ],
    );
    let l = list_bytes(&zip, "z").unwrap();
    assert_eq!(l.alerts.unsafe_paths, 5, "{:#?}", l.entries);
    assert_eq!(l.alerts.executables, 3, "evil.sh, …exe, INSTALL.MSI");
    assert_eq!(l.alerts.encrypted, 1);
    assert!(l.entries[8].link && l.entries[8].unsafe_path);
    assert_eq!(l.entries[4].path, "facture\u{FFFD}fdp.exe");
    assert_eq!(l.entries[9].path, "résumé.txt");
    assert!(!l.entries[6].unsafe_path);
}

#[test]
fn decompression_bombs_are_flagged() {
    // Ensemble : 300 Gio décompressés dans un fichier de quelques octets.
    let zip = zip_by_hand(&[], &[CdEntry::file("zéros.bin", 300 << 30, 1 << 20)]);
    let l = list_bytes(&zip, "z").unwrap();
    assert_eq!(l.alerts.bomb, Some(Bomb::Ratio));
    // Place libre : priorité.
    let l = list_seekable(
        IoCursor::new(zip.clone()),
        zip.len() as u64,
        "z",
        Some(1 << 30),
        1 << 20,
    )
    .unwrap();
    assert_eq!(l.alerts.bomb, Some(Bomb::FreeSpace));
    // Un fichier très compressé dans une grande archive.
    let mut b = Builder::new();
    b.push(RawEntry {
        path: "a".into(),
        size: Some(300 << 20),
        packed: Some(1000),
        ..RawEntry::default()
    });
    assert_eq!(
        b.finish(Format::Zip, 10 << 30, None).alerts.bomb,
        Some(Bomb::EntryRatio)
    );
    // Petits fichiers très répétitifs : rien.
    let zip = make_zip(&[("zéros", &vec![0u8; 1 << 20])]);
    assert_eq!(list_bytes(&zip, "z").unwrap().alerts.bomb, None);
}

#[test]
fn a_7z_lists_plain_and_compressed_headers() {
    let files: &[(&str, &[u8])] = &[
        ("dossier/", b""),
        ("dossier/a.txt", b"alpha"),
        ("b.exe", b"MZ"),
    ];
    for compress in [false, true] {
        let archive = make_7z(files, compress);
        let l = list_bytes(&archive, "x.7z").unwrap();
        assert_eq!(l.format, Format::SevenZ);
        assert_eq!(
            paths(&l),
            ["dossier", "dossier/a.txt", "b.exe"],
            "compressé : {compress}"
        );
        assert!(l.entries[0].dir);
        assert_eq!(l.entries[1].size, Some(5));
        assert_eq!(l.entries[2].size, Some(2));
        assert_eq!(l.entries[1].modified, Some(1_765_756_800_000));
        assert_eq!(l.alerts.executables, 1);
        assert_eq!(l.total_size, Some(7));
    }
}

#[test]
fn an_encrypted_7z_header_gives_a_protected_list() {
    // Bloc de l'en-tête chiffré par AES : liste protégée.
    let mut e = vec![0x17, 0x06];
    e.extend(num7(0));
    e.extend(num7(1));
    e.push(0x09);
    e.extend(num7(16));
    e.extend([0x00, 0x07, 0x0B]);
    e.extend(num7(1));
    e.push(0x00);
    e.extend(num7(1));
    e.push(0x04);
    e.extend([0x06, 0xF1, 0x07, 0x01]);
    e.push(0x0C);
    e.extend(num7(100));
    e.extend([0x00, 0x00]);
    let archive = seven_z(&[0xAB; 16], &e);
    let l = list_bytes(&archive, "x.7z").unwrap();
    assert!(l.list_encrypted);
    assert!(l.entries.is_empty());
    assert_eq!(l.total_size, None);
}

#[test]
fn a_7z_volume_or_a_damaged_7z_is_refused() {
    let archive = make_7z(&[("a", b"a")], false);
    // Premier volume : l'en-tête de fin est plus loin.
    let cut = &archive[..archive.len() - 3];
    assert!(matches!(
        list_bytes(cut, "x.7z.001"),
        Err(ArchiveError::Unsupported(_))
    ));
    let mut bad = archive.clone();
    let last = bad.len() - 2;
    bad[last] ^= 0xFF;
    assert!(matches!(
        list_bytes(&bad, "x.7z"),
        Err(ArchiveError::Damaged(_))
    ));
}

#[test]
fn a_rar5_lists_its_headers() {
    let mut encrypted_record = vint5(2);
    encrypted_record.extend([0x01, 0x00]);
    let mut link_record = vint5(2);
    link_record.extend([0x05, 0x01]);
    let rar = make_rar5(
        &[
            ("dossier", 0, b"", true, b""),
            ("dossier/vidéo.mkv", 1000, b"0123456789", false, b""),
            ("secret.pdf", 30, b"xxxxx", false, &encrypted_record),
            ("lien", 0, b"", false, &link_record),
        ],
        false,
    );
    let l = list_bytes(&rar, "x.rar").unwrap();
    assert_eq!(l.format, Format::Rar);
    assert_eq!(
        paths(&l),
        ["dossier", "dossier/vidéo.mkv", "secret.pdf", "lien"]
    );
    assert!(l.entries[0].dir);
    assert_eq!(l.entries[1].size, Some(1000));
    assert_eq!(l.entries[1].packed, Some(10));
    assert_eq!(l.entries[1].modified, Some(1_765_800_000_000));
    assert!(l.entries[2].encrypted);
    assert!(l.entries[3].link && l.entries[3].unsafe_path);
    assert_eq!(l.alerts.encrypted, 1);
    let l = list_bytes(&make_rar5(&[], true), "x.rar").unwrap();
    assert!(l.list_encrypted && l.entries.is_empty());
}

#[test]
fn a_rar4_lists_its_headers() {
    let rar = make_rar4(
        &[
            ("dossier", 0, b"", 0x00E0),
            ("dossier\\setup.exe", 5000, b"12345", 0),
            ("chiffré.doc", 20, b"abc", 0x0004),
        ],
        0,
    );
    let l = list_bytes(&rar, "x.rar").unwrap();
    assert_eq!(l.format, Format::Rar);
    assert_eq!(l.entries[0].path, "dossier");
    assert!(l.entries[0].dir);
    assert_eq!(l.entries[1].size, Some(5000));
    assert_eq!(l.entries[1].packed, Some(5));
    assert!(l.entries[1].executable);
    assert!(l.entries[2].encrypted);
    assert!(l.entries[1].modified.is_some());
    // Volume, puis en-têtes chiffrés.
    assert!(
        list_bytes(&make_rar4(&[("a", 1, b"a", 0)], 0x0001), "x.part1.rar")
            .unwrap()
            .multi_volume
    );
    assert!(
        list_bytes(&make_rar4(&[("a", 1, b"a", 0)], 0x0080), "x.rar")
            .unwrap()
            .list_encrypted
    );
    // CRC faux.
    let mut bad = rar.clone();
    bad[40] ^= 0xFF;
    assert!(matches!(
        list_bytes(&bad, "x.rar"),
        Err(ArchiveError::Damaged(_))
    ));
}

#[test]
fn rar4_names_follow_the_system_that_made_them() {
    // Windows : `\` sépare les dossiers, nom sans forme Unicode en page OEM (0x82 : « é »).
    let windows = make_rar4_on(2, &[(b"dossier\\\x82t\x82.txt", 1, b"a", 0)], 0);
    let l = list_bytes(&windows, "x.rar").unwrap();
    assert_eq!(paths(&l), ["dossier/été.txt"]);
    assert!(!l.entries[0].unsafe_path);
    // Unix : UTF-8 (essai réel : archive d'essai de libarchive) ; `\` sépare aussi.
    let unix = make_rar4_on(
        3,
        &[
            ("abcテスト.txt".as_bytes(), 1, b"a", 0),
            (b"a\\b", 1, b"a", 0),
            (b"\xE9t\xE9", 1, b"a", 0),
        ],
        0,
    );
    let l = list_bytes(&unix, "x.rar").unwrap();
    assert_eq!(paths(&l), ["abcテスト.txt", "a/b", "été"]);
}

#[test]
fn rar4_unicode_names_are_decoded() {
    // « é » : octet haut 0, drapeaux 0 (un octet par caractère).
    let ascii = b"e.txt";
    let enc = [0x00, 0x00, 0xE9, b'.', b't', b'x'];
    assert_eq!(rar::decode_unicode(ascii, &enc), "é.tx");
}

#[test]
fn a_tar_lists_long_names_pax_and_links() {
    let tar = make_tar();
    let l = list_bytes(&tar, "x.tar").unwrap();
    assert_eq!(l.format, Format::Tar);
    let long = format!("{}/fin.txt", "d".repeat(120));
    assert_eq!(
        paths(&l),
        [
            "docs/",
            "docs/lisez-moi.txt",
            long.as_str(),
            "pax/é.txt",
            "lien",
            "outil.sh"
        ]
    );
    assert!(l.entries[0].dir);
    assert_eq!(l.entries[1].size, Some(8));
    assert_eq!(l.entries[1].modified, Some(1_765_800_000_000));
    assert!(l.entries[4].link && l.entries[4].unsafe_path);
    assert_eq!(l.alerts.executables, 1);
    assert_eq!(l.entry_count, Some(6));
    // Le lien, sans taille, ne rend pas le total inconnu (essai réel : sources de zstd).
    assert_eq!(l.total_size, Some(8 + 4 + 3 + 10));
}

#[test]
fn compressed_tars_and_single_files_are_listed() {
    let tar = make_tar();
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let xz = {
        let mut w =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::default()).unwrap();
        w.write_all(&tar).unwrap();
        w.finish().unwrap()
    };
    let bz = {
        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    };
    let zst =
        ruzstd::encoding::compress_to_vec(&tar[..], ruzstd::encoding::CompressionLevel::Fastest);
    for (bytes, name) in [
        (gz, "x.tar.gz"),
        (xz, "x.tar.xz"),
        (bz, "x.tar.bz2"),
        (zst, "x.tar.zst"),
    ] {
        let l = list_bytes(&bytes, name).unwrap();
        assert_eq!(l.format, Format::Tar, "{name}");
        assert_eq!(l.entries.len(), 6, "{name}");
        assert_eq!(l.archive_size, bytes.len() as u64);
    }
    // Un fichier compressé seul : nom d'origine, taille comptée.
    let text = b"une ligne\n".repeat(1000);
    let gz = {
        let mut e = flate2::GzBuilder::new()
            .filename("notes.txt")
            .write(Vec::new(), flate2::Compression::default());
        e.write_all(&text).unwrap();
        e.finish().unwrap()
    };
    let l = list_bytes(&gz, "téléchargé.gz").unwrap();
    assert_eq!(l.format, Format::Gzip);
    assert_eq!(paths(&l), ["notes.txt"]);
    assert_eq!(l.entries[0].size, Some(text.len() as u64));
    let zst =
        ruzstd::encoding::compress_to_vec(&text[..], ruzstd::encoding::CompressionLevel::Fastest);
    let l = list_bytes(&zst, "journal.log.zst").unwrap();
    assert_eq!(l.format, Format::Zstd);
    assert_eq!(paths(&l), ["journal.log"]);
    assert_eq!(l.entries[0].size, Some(text.len() as u64));
}

#[test]
fn unknown_or_damaged_files_are_refused() {
    assert!(matches!(
        list_bytes(b"ceci n'est pas une archive", "x.zip"),
        Err(ArchiveError::Unsupported(_))
    ));
    assert!(matches!(
        list_bytes(&[], "vide"),
        Err(ArchiveError::Unsupported(_))
    ));
    let mut zip = make_zip(&[("a.txt", b"a")]);
    let end = zip.len() - 22;
    // Répertoire annoncé plus grand que le fichier.
    zip[end + 12..end + 16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        list_bytes(&zip, "x.zip"),
        Err(ArchiveError::Damaged(_))
    ));
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&[7u8; 4000]).unwrap();
    let mut gz = gz.finish().unwrap();
    let mid = gz.len() / 2;
    gz.truncate(mid);
    assert!(matches!(
        list_bytes(&gz, "x.gz"),
        Err(ArchiveError::Damaged(_))
    ));
}

#[test]
fn the_executable_list_is_that_of_the_desktop() {
    let files = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/desktop/src/files.rs"
    ))
    .unwrap();
    let start = files.find("pub const EXECUTABLE: &[&str] = &[").unwrap();
    let block = &files[start..];
    let block = &block[..block.find("];").unwrap()];
    let desktop: Vec<&str> = block
        .lines()
        .skip(1)
        .map(|l| l.trim().trim_end_matches(',').trim_matches('"'))
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(desktop, EXECUTABLE);
}

#[test]
fn dates_are_converted() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    assert_eq!(dos_time(0, 0), None);
    assert_eq!(filetime(116_444_736_000_000_000), Some(0));
    assert_eq!(filetime(0), None);
}

// --- Avant le téléchargement -----------------------------------------------------------

/// Plages demandées au serveur d'essai, bornes comprises.
type Seen = Arc<Mutex<Vec<(u64, u64)>>>;

/// Sert `bytes` avec ou sans plages ; note les plages demandées.
fn serve_bytes(bytes: Vec<u8>, ranges: bool) -> (crate::testing::Server, Seen) {
    let served = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&served);
    let server = serve(move |r| {
        let total = bytes.len() as u64;
        let mut headers = vec![("ETag".to_owned(), "\"v1\"".to_owned())];
        if ranges {
            headers.push(("Accept-Ranges".into(), "bytes".into()));
        }
        headers.push(("Content-Type".into(), "application/octet-stream".into()));
        let range = r
            .header("range")
            .and_then(|v| v.strip_prefix("bytes="))
            .and_then(|v| v.split_once('-'))
            .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
            .filter(|_| ranges);
        let (status, body) = match range {
            Some((first, last)) => {
                let last = last.min(total - 1);
                seen.lock().unwrap().push((first, last));
                headers.push((
                    "Content-Range".into(),
                    format!("bytes {first}-{last}/{total}"),
                ));
                (
                    "206 Partial Content",
                    bytes[first as usize..=last as usize].to_vec(),
                )
            }
            None => ("200 OK", bytes.clone()),
        };
        headers.push(("Content-Length".into(), body.len().to_string()));
        let refs: Vec<(&str, &str)> = headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        if r.method == "HEAD" {
            reply(status, &refs, b"")
        } else {
            reply(status, &refs, &body)
        }
    });
    (server, served)
}

/// Gros ZIP : beaucoup de données, un petit répertoire à la fin.
fn big_zip() -> Vec<u8> {
    let noise: Vec<u8> = (0..600_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let mut w = ::zip::ZipWriter::new(IoCursor::new(Vec::new()));
    let options = ::zip::write::SimpleFileOptions::default()
        .compression_method(::zip::CompressionMethod::Stored);
    w.start_file("gros.bin", options).unwrap();
    w.write_all(&noise).unwrap();
    w.start_file("petit.txt", options).unwrap();
    w.write_all(b"petit").unwrap();
    w.finish().unwrap().into_inner()
}

#[tokio::test]
async fn a_zip_is_listed_before_download_by_a_few_ranges() {
    let zip = big_zip();
    let (server, served) = serve_bytes(zip.clone(), true);
    let client = Client::new().unwrap();
    let l = list_remote(&client, &server.url("/a.zip"), &[], None, None)
        .await
        .unwrap();
    assert_eq!(paths(&l), ["gros.bin", "petit.txt"]);
    assert_eq!(l.archive_size, zip.len() as u64);
    let served = served.lock().unwrap().clone();
    assert!(served.len() <= MAX_REMOTE_REQUESTS, "{served:?}");
    let read: u64 = served.iter().map(|(a, b)| b - a + 1).sum();
    assert!(read < 200_000, "{read} octets lus");
}

#[tokio::test]
async fn a_7z_is_listed_before_download() {
    let noise: Vec<u8> = (0..400_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let archive = make_7z(&[("grand.bin", &noise), ("b.txt", b"b")], true);
    let (server, served) = serve_bytes(archive, true);
    let client = Client::new().unwrap();
    let l = list_remote(&client, &server.url("/a.7z"), &[], None, None)
        .await
        .unwrap();
    assert_eq!(paths(&l), ["grand.bin", "b.txt"]);
    assert_eq!(l.entries[0].size, Some(noise.len() as u64));
    assert!(served.lock().unwrap().len() <= MAX_REMOTE_REQUESTS);
}

#[tokio::test]
async fn rar_tar_or_a_server_without_ranges_wait_for_the_download() {
    let client = Client::new().unwrap();
    let mut rar = make_rar5(&[("a", 1, b"a", false, b"")], false);
    rar.extend(vec![0u8; 300_000]);
    let (server, _) = serve_bytes(rar, true);
    let e = list_remote(&client, &server.url("/a.rar"), &[], None, None)
        .await
        .unwrap_err();
    assert!(matches!(e, ArchiveError::AfterDownload(_)), "{e}");
    let (server, _) = serve_bytes(big_zip(), false);
    let e = list_remote(&client, &server.url("/a.zip"), &[], None, None)
        .await
        .unwrap_err();
    assert!(matches!(e, ArchiveError::AfterDownload(_)), "{e}");
    // Petit fichier : lu en entier, toute sorte d'archive se lit.
    let (server, served) = serve_bytes(make_tar(), true);
    let l = list_remote(&client, &server.url("/a.tar"), &[], None, None)
        .await
        .unwrap();
    assert_eq!(l.format, Format::Tar);
    assert_eq!(served.lock().unwrap().len(), 1);
}

// --- Fuzzing ---------------------------------------------------------------------------

/// Archives valides de chaque sorte, à abîmer.
fn samples() -> Vec<Vec<u8>> {
    vec![
        make_zip(&[("a/", b""), ("a/b.txt", b"bbbb")]),
        zip_by_hand(&[], &[CdEntry::file("x", 5 << 32, 6 << 32)]),
        make_7z(&[("d/", b""), ("d/x", b"xyz"), ("y", b"")], false),
        make_7z(&[("d/x", b"xyz"), ("y", b"yy")], true),
        make_rar5(&[("a", 3, b"abc", false, b"")], false),
        make_rar4(&[("a", 3, b"abc", 0)], 0),
        make_tar(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// Octets quelconques derrière chaque signature : jamais de panique.
    #[test]
    fn any_bytes_never_panic(kind in 0usize..9, body in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let prefix: &[u8] = match kind {
            0 => b"PK\x03\x04",
            1 => sevenz::SIGNATURE,
            2 => rar::SIGNATURE4,
            3 => rar::SIGNATURE5,
            4 => &[0x1F, 0x8B, 0x08],
            5 => &[0xFD, b'7', b'z', b'X', b'Z', 0x00],
            6 => b"BZh9",
            7 => &[0x28, 0xB5, 0x2F, 0xFD],
            _ => b"",
        };
        let mut bytes = prefix.to_vec();
        bytes.extend(body);
        let _ = list_bytes(&bytes, "x");
    }

    /// Archives valides abîmées octet par octet : jamais de panique, et une liste
    /// toujours bornée.
    #[test]
    fn damaged_archives_never_panic(
        sample in 0usize..7,
        changes in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..12),
        cut in any::<usize>(),
    ) {
        let mut bytes = samples().swap_remove(sample);
        for (at, value) in changes {
            let n = bytes.len();
            bytes[at % n] = value;
        }
        if cut % 4 == 0 {
            let n = bytes.len();
            bytes.truncate(cut % n);
        }
        if let Ok(l) = list_bytes(&bytes, "x") {
            prop_assert!(l.entries.len() <= MAX_ENTRIES);
        }
    }

    /// Fin de répertoire ZIP abîmée, lue à distance : jamais de panique.
    #[test]
    fn zip_end_never_panics(tail in proptest::collection::vec(any::<u8>(), 0..400), at in 0u64..1_000_000) {
        let mut bytes = tail;
        bytes.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        bytes.extend(vec![0xFF; 18]);
        let _ = zip::find_end(&bytes, at, at + bytes.len() as u64);
    }
}

#[test]
fn the_code_page_437_table_is_complete() {
    let all: Vec<u8> = (0x80..=0xFF).collect();
    assert_eq!(zip::cp437_for_tests(&all).chars().count(), 128);
}
