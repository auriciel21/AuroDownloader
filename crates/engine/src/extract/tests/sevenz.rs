//! Extraction des 7z : archives écrites ici bloc par bloc (codeurs, liaisons, flux
//! compressés par les crates du moteur), comparées aux fichiers d'origine.

use super::*;

/// Codeur d'un bloc d'essai.
struct Coder7 {
    id: &'static [u8],
    props: Vec<u8>,
    ins: u64,
}

impl Coder7 {
    fn new(id: &'static [u8], props: Vec<u8>) -> Self {
        Coder7 { id, props, ins: 1 }
    }
}

const COPY: &[u8] = &[0x00];
const LZMA: &[u8] = &[0x03, 0x01, 0x01];
const LZMA2: &[u8] = &[0x21];
const DEFLATE: &[u8] = &[0x04, 0x01, 0x08];
const BZIP2: &[u8] = &[0x04, 0x02, 0x02];
const DELTA: &[u8] = &[0x03];
const BCJ_X86: &[u8] = &[0x03, 0x03, 0x01, 0x03];
const BCJ2: &[u8] = &[0x03, 0x03, 0x01, 0x1B];
const PPMD: &[u8] = &[0x03, 0x04, 0x01];
const AES: &[u8] = &[0x06, 0xF1, 0x07, 0x01];

/// Bloc d'essai : ses fichiers dans l'ordre, ses codeurs et leurs liaisons, ses flux
/// compressés.
struct Block7 {
    files: Vec<(String, Vec<u8>)>,
    coders: Vec<Coder7>,
    /// (entrée, sortie) : l'entrée lit la sortie du codeur de ce numéro.
    binds: Vec<(u64, u64)>,
    /// Entrées lues dans les flux compressés, dans l'ordre de `packs`.
    packed_ins: Vec<u64>,
    packs: Vec<Vec<u8>>,
    unpack_sizes: Vec<u64>,
    /// CRC du bloc écrit (sinon un CRC par fichier).
    folder_crc: bool,
    /// CRC faux : celui du premier fichier, ou du bloc.
    bad_crc: bool,
}

impl Block7 {
    fn content(&self) -> Vec<u8> {
        self.files.iter().flat_map(|(_, d)| d.clone()).collect()
    }

    /// Un seul codeur qui lit un seul flux.
    fn single(files: &[(&str, &[u8])], coder: Coder7, encode: impl Fn(&[u8]) -> Vec<u8>) -> Self {
        let files: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|(n, d)| ((*n).to_owned(), d.to_vec()))
            .collect();
        let content: Vec<u8> = files.iter().flat_map(|(_, d)| d.clone()).collect();
        Block7 {
            coders: vec![coder],
            binds: Vec::new(),
            packed_ins: vec![0],
            packs: vec![encode(&content)],
            unpack_sizes: vec![content.len() as u64],
            files,
            folder_crc: false,
            bad_crc: false,
        }
    }

    /// Un filtre (entrée 0) au-dessus d'un LZMA (entrée 1, flux compressé).
    fn filtered(
        files: &[(&str, &[u8])],
        filter: Coder7,
        encode: impl Fn(&[u8]) -> Vec<u8>,
    ) -> Self {
        let mut b = Block7::single(files, filter, |c| c.to_vec());
        let filtered = encode(&b.content());
        let (packed, props) = lzma_raw(&filtered);
        b.coders.push(Coder7::new(LZMA, props));
        b.binds = vec![(0, 1)];
        b.packed_ins = vec![1];
        b.packs = vec![packed];
        b.unpack_sizes.push(filtered.len() as u64);
        b
    }
}

fn copy7(files: &[(&str, &[u8])]) -> Block7 {
    Block7::single(files, Coder7::new(COPY, Vec::new()), <[u8]>::to_vec)
}

/// LZMA brut, sans marque de fin : flux et propriétés du codeur.
fn lzma_raw(content: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let options = lzma_rust2::LzmaOptions::with_preset(6);
    let mut w = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, false).unwrap();
    let mut props = vec![w.props()];
    props.extend_from_slice(&options.dict_size.to_le_bytes());
    w.write_all(content).unwrap();
    (w.finish().unwrap(), props)
}

fn lzma7(files: &[(&str, &[u8])]) -> Block7 {
    let mut b = copy7(files);
    let (packed, props) = lzma_raw(&b.content());
    b.coders = vec![Coder7::new(LZMA, props)];
    b.packs = vec![packed];
    b
}

fn lzma2_7(files: &[(&str, &[u8])]) -> Block7 {
    let options = lzma_rust2::Lzma2Options::with_preset(6);
    let dict = options.lzma_options.dict_size;
    // Plus petite propriété dont le dictionnaire suffit.
    let prop = (0u8..40)
        .find(|p| (2 | u32::from(p & 1)) << (p / 2 + 11) >= dict)
        .unwrap();
    Block7::single(files, Coder7::new(LZMA2, vec![prop]), move |c| {
        let mut w = lzma_rust2::Lzma2Writer::new(Vec::new(), options.clone());
        w.write_all(c).unwrap();
        w.finish().unwrap()
    })
}

fn deflate7(files: &[(&str, &[u8])]) -> Block7 {
    Block7::single(files, Coder7::new(DEFLATE, Vec::new()), deflate)
}

fn bzip7(files: &[(&str, &[u8])]) -> Block7 {
    Block7::single(files, Coder7::new(BZIP2, Vec::new()), bzip)
}

fn bcj7(files: &[(&str, &[u8])]) -> Block7 {
    Block7::filtered(files, Coder7::new(BCJ_X86, Vec::new()), |c| {
        let mut w = lzma_rust2::filter::bcj::BcjWriter::new_x86(Vec::new(), 0);
        w.write_all(c).unwrap();
        w.finish().unwrap()
    })
}

fn delta7(files: &[(&str, &[u8])]) -> Block7 {
    Block7::filtered(files, Coder7::new(DELTA, vec![3]), |c| {
        let mut w = lzma_rust2::filter::delta::DeltaWriter::new(Vec::new(), 4);
        w.write_all(c).unwrap();
        w.into_inner()
    })
}

/// BCJ2 : quatre entrées, les trois premières compressées par LZMA, la dernière en clair.
fn bcj2_7(files: &[(&str, &[u8])]) -> Block7 {
    let mut b = copy7(files);
    let outputs = std::array::from_fn(|_| Vec::new());
    let mut w = lzma_rust2::filter::bcj2::Bcj2Writer::new(
        outputs,
        &lzma_rust2::filter::bcj2::Bcj2Options::default(),
    )
    .unwrap();
    w.write_all(&b.content()).unwrap();
    let [main, call, jump, rc] = w.finish().unwrap();
    b.coders = vec![Coder7 {
        id: BCJ2,
        props: Vec::new(),
        ins: 4,
    }];
    b.packs.clear();
    for s in [&main, &call, &jump] {
        let (packed, props) = lzma_raw(s);
        b.coders.push(Coder7::new(LZMA, props));
        b.packs.push(packed);
        b.unpack_sizes.push(s.len() as u64);
    }
    b.packs.push(rc);
    // Entrées : BCJ2 0 à 3, puis les trois LZMA (4, 5, 6).
    b.binds = vec![(0, 1), (1, 2), (2, 3)];
    b.packed_ins = vec![4, 5, 6, 3];
    b
}

fn num7(n: u64) -> Vec<u8> {
    for extra in 0..8usize {
        if n < 1u64 << (7 * (extra + 1)) {
            let high = (n >> (8 * extra)) as u8;
            let first = if extra == 0 {
                n as u8
            } else {
                !(0xFFu8 >> extra) | (high & ((1u8 << (7 - extra)) - 1))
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

fn crc(bytes: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(bytes);
    c.sum()
}

/// Flux et blocs (de `PACK_INFO` à la fin des sous-flux).
fn streams7(blocks: &[Block7]) -> Vec<u8> {
    let mut h = vec![0x06];
    h.extend(num7(0));
    let packs: Vec<&Vec<u8>> = blocks.iter().flat_map(|b| &b.packs).collect();
    h.extend(num7(packs.len() as u64));
    h.push(0x09);
    for p in &packs {
        h.extend(num7(p.len() as u64));
    }
    h.push(0x00);
    h.extend([0x07, 0x0B]);
    h.extend(num7(blocks.len() as u64));
    h.push(0x00);
    for b in blocks {
        h.extend(num7(b.coders.len() as u64));
        for c in &b.coders {
            let mut flags = c.id.len() as u8;
            if c.ins != 1 {
                flags |= 0x10;
            }
            if !c.props.is_empty() {
                flags |= 0x20;
            }
            h.push(flags);
            h.extend_from_slice(c.id);
            if c.ins != 1 {
                h.extend(num7(c.ins));
                h.extend(num7(1));
            }
            if !c.props.is_empty() {
                h.extend(num7(c.props.len() as u64));
                h.extend_from_slice(&c.props);
            }
        }
        for &(i, o) in &b.binds {
            h.extend(num7(i));
            h.extend(num7(o));
        }
        if b.packed_ins.len() > 1 {
            for &i in &b.packed_ins {
                h.extend(num7(i));
            }
        }
    }
    h.push(0x0C);
    for b in blocks {
        for &s in &b.unpack_sizes {
            h.extend(num7(s));
        }
    }
    if blocks.iter().any(|b| b.folder_crc) {
        h.push(0x0A);
        h.push(0);
        h.extend(bits7(
            &blocks.iter().map(|b| b.folder_crc).collect::<Vec<_>>(),
        ));
        for b in blocks.iter().filter(|b| b.folder_crc) {
            h.extend_from_slice(&(crc(&b.content()) ^ u32::from(b.bad_crc)).to_le_bytes());
        }
    }
    h.push(0x00);
    h.extend([0x08, 0x0D]);
    for b in blocks {
        h.extend(num7(b.files.len() as u64));
    }
    h.push(0x09);
    for b in blocks {
        for (_, d) in b.files.iter().take(b.files.len().saturating_sub(1)) {
            h.extend(num7(d.len() as u64));
        }
    }
    let mut digests = Vec::new();
    for b in blocks {
        if b.files.len() == 1 && b.folder_crc {
            continue;
        }
        for (i, (_, d)) in b.files.iter().enumerate() {
            let flip = b.bad_crc && !b.folder_crc && i == 0;
            digests.push(crc(d) ^ u32::from(flip));
        }
    }
    if !digests.is_empty() {
        h.extend([0x0A, 1]);
        for d in digests {
            h.extend_from_slice(&d.to_le_bytes());
        }
    }
    h.push(0x00);
    h.push(0x00);
    h
}

/// Archive 7z d'essai.
#[derive(Default)]
struct Archive7 {
    /// Dossiers (nom finissant par `/`) et fichiers vides, en tête de la liste.
    empties: Vec<String>,
    blocks: Vec<Block7>,
    /// Fichiers des blocs marqués comme liens symboliques (attributs Unix).
    links: Vec<String>,
}

/// 2026-12-15 00:00:00 UTC, en date Windows.
const MTIME: u64 = 134_102_304_000_000_000;

impl Archive7 {
    fn new(empties: &[&str], blocks: Vec<Block7>) -> Self {
        Archive7 {
            empties: empties.iter().map(|s| (*s).to_owned()).collect(),
            blocks,
            links: Vec::new(),
        }
    }

    /// En-tête en clair.
    fn header(&self) -> Vec<u8> {
        let mut h = vec![0x01];
        if !self.blocks.is_empty() {
            h.push(0x04);
            h.extend(streams7(&self.blocks));
        }
        let names: Vec<&str> = self
            .empties
            .iter()
            .map(String::as_str)
            .chain(
                self.blocks
                    .iter()
                    .flat_map(|b| b.files.iter().map(|(n, _)| n.as_str())),
            )
            .collect();
        let n = names.len();
        h.push(0x05);
        h.extend(num7(n as u64));
        if !self.empties.is_empty() {
            let empty: Vec<bool> = (0..n).map(|i| i < self.empties.len()).collect();
            h.extend(prop7(0x0E, &bits7(&empty)));
            let files: Vec<bool> = self.empties.iter().map(|e| !e.ends_with('/')).collect();
            h.extend(prop7(0x0F, &bits7(&files)));
        }
        let mut encoded = vec![0u8];
        for name in &names {
            for u in name.trim_end_matches('/').encode_utf16() {
                encoded.extend_from_slice(&u.to_le_bytes());
            }
            encoded.extend_from_slice(&[0, 0]);
        }
        h.extend(prop7(0x11, &encoded));
        let mut times = vec![1u8, 0];
        for _ in 0..n {
            times.extend_from_slice(&MTIME.to_le_bytes());
        }
        h.extend(prop7(0x14, &times));
        if !self.links.is_empty() {
            let mut attributes = vec![1u8, 0];
            for name in &names {
                let a: u32 = if self.links.iter().any(|l| l == name) {
                    0x8000 | (0o120_777 << 16)
                } else {
                    0
                };
                attributes.extend_from_slice(&a.to_le_bytes());
            }
            h.extend(prop7(0x15, &attributes));
        }
        h.push(0x00);
        h.push(0x00);
        h
    }

    fn bytes(&self) -> Vec<u8> {
        let body: Vec<u8> = self
            .blocks
            .iter()
            .flat_map(|b| b.packs.iter().flatten().copied())
            .collect();
        seven_z(&body, &self.header())
    }
}

/// Fichier 7z : en-tête de départ, `body`, puis l'en-tête de fin `next`.
fn seven_z(body: &[u8], next: &[u8]) -> Vec<u8> {
    let mut start = Vec::new();
    start.extend_from_slice(&(body.len() as u64).to_le_bytes());
    start.extend_from_slice(&(next.len() as u64).to_le_bytes());
    start.extend_from_slice(&crc(next).to_le_bytes());
    let mut out = vec![b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, 0, 4];
    out.extend_from_slice(&crc(&start).to_le_bytes());
    out.extend(start);
    out.extend_from_slice(body);
    out.extend_from_slice(next);
    out
}

/// Contenu qui ressemble à du code x86 (appels `E8`) et à du texte.
fn sample_content() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let text = b"Une ligne de texte assez longue pour se compresser.\n".repeat(200);
    let mut code = Vec::new();
    for i in 0u32..4000 {
        code.push(0xE8);
        code.extend_from_slice(&(i * 16).to_le_bytes());
        code.extend_from_slice(&[0x90, 0x55, 0x89, 0xE5]);
    }
    let small = b"court".to_vec();
    (text, code, small)
}

type Maker = fn(&[(&str, &[u8])]) -> Block7;

/// Chaque codeur pris en charge donne le même dossier ; dossiers et fichiers vides
/// compris, dates posées.
#[test]
fn every_7z_coder_is_extracted() {
    let (text, code, small) = sample_content();
    let files: [(&str, &[u8]); 3] = [
        ("projet/a.txt", &text),
        ("projet/sous/prog.bin", &code),
        ("projet/c.txt", &small),
    ];
    let makers: [(&str, Maker); 8] = [
        ("copy", copy7),
        ("lzma", lzma7),
        ("lzma2", lzma2_7),
        ("deflate", deflate7),
        ("bzip2", bzip7),
        ("bcj", bcj7),
        ("delta", delta7),
        ("bcj2", bcj2_7),
    ];
    for (name, make) in makers {
        let mut block = make(&files);
        block.folder_crc = name == "lzma2";
        let archive = Archive7::new(&["projet/", "projet/vide/", "projet/vide.txt"], vec![block]);
        let case = Case::new(&archive.bytes(), &format!("{name}.7z"));
        let (dest, report) = case.extract().unwrap_or_else(|e| panic!("{name} : {e}"));
        assert_eq!(dest, case.dir.join("projet"), "{name}");
        assert_eq!(
            tree(&dest),
            [
                ("a.txt".to_owned(), text.clone()),
                ("c.txt".to_owned(), small.clone()),
                ("sous/".to_owned(), Vec::new()),
                ("sous/prog.bin".to_owned(), code.clone()),
                ("vide.txt".to_owned(), Vec::new()),
                ("vide/".to_owned(), Vec::new()),
            ],
            "{name}"
        );
        assert_eq!(report.files, 4, "{name}");
        assert_eq!(report.skipped_method + report.skipped_encrypted, 0);
        let modified = fs::metadata(dest.join("a.txt"))
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert_eq!(modified, 1_765_756_800, "{name}");
    }
}

/// Plusieurs blocs : un chiffré et un à codeur inconnu sautés, les autres extraits ; une
/// liste chiffrée demande le mot de passe.
#[test]
fn encrypted_and_unknown_blocks_are_skipped() {
    let mut aes = copy7(&[("secret.txt", b"chiffre")]);
    aes.coders = vec![Coder7::new(AES, vec![0; 18])];
    let mut ppmd = copy7(&[("ppmd.txt", b"texte"), ("ppmd2.txt", b"texte")]);
    ppmd.coders = vec![Coder7::new(PPMD, vec![6, 0, 0, 0, 1])];
    let archive = Archive7::new(
        &[],
        vec![
            copy7(&[("x.txt", b"x")]),
            aes,
            ppmd,
            lzma2_7(&[("y.txt", b"y")]),
        ],
    );
    let case = Case::new(&archive.bytes(), "blocs.7z");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(dest, case.dir.join("blocs"));
    assert_eq!(files_of(&dest), ["x.txt", "y.txt"]);
    assert_eq!(report.skipped_encrypted, 1);
    assert_eq!(report.skipped_method, 2);

    // En-tête chiffré : rien ne se lit sans le mot de passe.
    let mut locked = copy7(&[("h", b"en-tete")]);
    locked.coders = vec![Coder7::new(AES, vec![0; 18])];
    let mut next = vec![0x17];
    next.extend(streams7(std::slice::from_ref(&locked)));
    let bytes = seven_z(&locked.packs[0], &next);
    let case = Case::new(&bytes, "verrou.7z");
    assert!(matches!(
        case.extract().unwrap_err(),
        ExtractError::PasswordNeeded
    ));
    assert!(case.names().is_empty());
}

/// Dans un bloc solide, un chemin dangereux ou un lien est lu sans être écrit : les
/// fichiers qui le suivent sont justes.
#[test]
fn unsafe_entries_inside_a_solid_block_are_passed_over() {
    let (text, code, small) = sample_content();
    let mut archive = Archive7::new(
        &[],
        vec![lzma2_7(&[
            ("ok1.txt", &text),
            ("../dehors.txt", &small),
            ("lien", b"/etc/passwd"),
            ("ok2.bin", &code),
        ])],
    );
    archive.links = vec!["lien".into()];
    let case = Case::new(&archive.bytes(), "solide.7z");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(report.skipped_unsafe, 2);
    assert_eq!(
        tree(&dest),
        [("ok1.txt".to_owned(), text), ("ok2.bin".to_owned(), code)]
    );
    assert!(!case.dir.parent().unwrap().join("dehors.txt").exists());
}

/// CRC faux d'un fichier ou d'un bloc, données abîmées : rien ne reste.
#[test]
fn damaged_7z_leaves_nothing() {
    let (text, code, _) = sample_content();
    let files: [(&str, &[u8]); 2] = [("a.txt", &text), ("b.bin", &code)];
    let mut file_crc = lzma2_7(&files);
    file_crc.bad_crc = true;
    let mut block_crc = copy7(&files);
    block_crc.folder_crc = true;
    block_crc.bad_crc = true;
    let mut broken = lzma7(&files);
    let n = broken.packs[0].len();
    broken.packs[0][n / 2] ^= 0x55;
    for (name, block) in [
        ("crc-fichier", file_crc),
        ("crc-bloc", block_crc),
        ("donnees", broken),
    ] {
        let archive = Archive7::new(&[], vec![copy7(&[("avant.txt", b"avant")]), block]);
        let case = Case::new(&archive.bytes(), &format!("{name}.7z"));
        let err = case.extract().unwrap_err();
        assert!(
            matches!(
                err,
                ExtractError::Failed {
                    cause: Cause::Damaged,
                    ..
                }
            ),
            "{name} : {err}"
        );
        assert!(case.names().is_empty(), "{name} : {:?}", case.names());
    }
}

/// Liaisons qui bouclent ou qui partagent une sortie : refusées, sans attente.
#[test]
fn looping_coder_chains_are_refused() {
    let mut b = copy7(&[("a.txt", b"abc")]);
    b.coders = vec![
        Coder7::new(COPY, Vec::new()),
        Coder7::new(COPY, Vec::new()),
        Coder7::new(COPY, Vec::new()),
    ];
    // L'entrée 0 et l'entrée 1 lisent toutes deux la sortie 1 (celle du codeur 1
    // lui-même) ; l'entrée 2 lit le flux compressé.
    b.binds = vec![(0, 1), (1, 1)];
    b.packed_ins = vec![2];
    b.unpack_sizes = vec![3, 3, 3];
    let archive = Archive7::new(&[], vec![b]);
    let case = Case::new(&archive.bytes(), "boucle.7z");
    let err = case.extract().unwrap_err();
    assert!(
        matches!(
            err,
            ExtractError::Failed {
                cause: Cause::Damaged,
                ..
            }
        ),
        "{err}"
    );
    assert!(case.names().is_empty());
}

/// Échantillons du fuzzing : un bloc solide LZMA2 et un bloc BCJ2.
pub(super) fn samples() -> Vec<Vec<u8>> {
    let (text, code, small) = sample_content();
    let text = &text[..800];
    let code = &code[..900];
    vec![
        Archive7::new(
            &["d/", "d/vide"],
            vec![lzma2_7(&[("d/a", text), ("d/b", code), ("c", &small)])],
        )
        .bytes(),
        Archive7::new(&[], vec![copy7(&[("x", &small)]), bcj2_7(&[("p", code)])]).bytes(),
    ]
}

// --- Mots de passe (SPEC §7.28, lot 2) --------------------------------------------------

const PASSWORD: &str = "secret-auro";

/// `data` chiffré par AES de 7z (2^4 tours : rapide) : flux et propriétés du codeur.
fn aes_seal(data: &[u8], cycles: u8) -> (Vec<u8>, Vec<u8>) {
    crate::archive::crypto::sevenz_encrypt(
        &Password::from(PASSWORD),
        cycles,
        &[7, 7, 7, 7],
        &[3; 16],
        data,
    )
}

/// Bloc chiffré seul (comme 7-Zip sans compression : AES lit le flux).
fn aes7(files: &[(&str, &[u8])]) -> Block7 {
    let mut b = copy7(files);
    let (sealed, props) = aes_seal(&b.content(), 4);
    b.coders = vec![Coder7::new(AES, props)];
    b.packs = vec![sealed];
    b
}

/// LZMA2 au-dessus d'AES : l'entrée 0 (LZMA2) lit la sortie d'AES (codeur 1), qui lit le
/// flux.
fn lzma2_aes7(files: &[(&str, &[u8])]) -> Block7 {
    let mut b = lzma2_7(files);
    let compressed = b.packs[0].clone();
    let (sealed, props) = aes_seal(&compressed, 4);
    b.coders.push(Coder7::new(AES, props));
    b.binds = vec![(0, 1)];
    b.packed_ins = vec![1];
    b.packs = vec![sealed];
    b.unpack_sizes.push(compressed.len() as u64);
    b
}

fn with_password(password: &str) -> Options {
    Options {
        password: Some(Password::from(password)),
        ..Options::default()
    }
}

/// Blocs chiffrés, seuls ou sous LZMA2, à côté d'un bloc en clair : tout s'extrait avec le
/// mot de passe ; sans lui, seul le bloc en clair ; faux : refusé avant d'écrire.
#[test]
fn encrypted_7z_blocks_open_with_the_password() {
    let (text, code, small) = sample_content();
    let archive = Archive7::new(
        &[],
        vec![
            aes7(&[("a.txt", &text), ("b.txt", &small)]),
            lzma2_aes7(&[("c.bin", &code), ("d.txt", &text)]),
            copy7(&[("clair.txt", b"en clair")]),
        ],
    );
    let bytes = archive.bytes();
    let case = Case::new(&bytes, "chiffre.7z");
    let (dest, report) = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(
        tree(&dest),
        [
            ("a.txt".to_owned(), text.clone()),
            ("b.txt".to_owned(), small.clone()),
            ("c.bin".to_owned(), code.clone()),
            ("clair.txt".to_owned(), b"en clair".to_vec()),
            ("d.txt".to_owned(), text.clone()),
        ]
    );
    assert_eq!(report.skipped_encrypted, 0);

    let case = Case::new(&bytes, "chiffre.7z");
    let (dest, report) = case.extract().unwrap();
    assert_eq!(files_of(&dest), ["clair.txt"]);
    assert_eq!(report.skipped_encrypted, 4);

    let case = Case::new(&bytes, "chiffre.7z");
    let err = case
        .extract_with(&with_password("faux"), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD", "{err}");
    assert!(case.names().is_empty());
}

/// Un bloc chiffré abîmé après le premier fichier vérifié : « mot de passe faux ou fichier
/// abîmé », rien ne reste. Trop de tours de dérivation : archive refusée.
#[test]
fn a_damaged_encrypted_block_or_too_many_rounds_leave_nothing() {
    let (text, code, _) = sample_content();
    let mut second = lzma2_aes7(&[("c.bin", &code)]);
    let n = second.packs[0].len();
    second.packs[0][n - 40] ^= 0x01;
    second.folder_crc = true;
    let archive = Archive7::new(&[], vec![aes7(&[("a.txt", &text)]), second]);
    let case = Case::new(&archive.bytes(), "abime.7z");
    let err = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code().0, "EXTRACT_BAD_PASSWORD", "{err}");
    assert!(case.names().is_empty());

    let mut slow = aes7(&[("a.txt", &text)]);
    slow.coders[0].props[0] = 0xC0 | 30;
    let case = Case::new(&Archive7::new(&[], vec![slow]).bytes(), "lent.7z");
    let err = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap_err();
    assert_eq!(err.code().0, "ARCHIVE_UNSUPPORTED", "{err}");
    assert!(case.names().is_empty());
}

/// Liste chiffrée écrite ici (AES seul, CRC de l'en-tête) : lue avec le mot de passe ;
/// faux, refusé.
#[test]
fn an_encrypted_7z_header_is_decrypted() {
    let header = Archive7::new(&["dossier/", "vide.txt"], Vec::new()).header();
    let (sealed, props) = aes_seal(&header, 4);
    let mut locked = copy7(&[("h", &header)]);
    locked.coders = vec![Coder7::new(AES, props)];
    locked.packs = vec![sealed];
    locked.folder_crc = true;
    let mut next = vec![0x17];
    next.extend(streams7(std::slice::from_ref(&locked)));
    let bytes = seven_z(&locked.packs[0], &next);
    let case = Case::new(&bytes, "liste.7z");
    let password = Password::from(PASSWORD);
    let listing = archive::list_file_with(&case.archive, None, Some(&password)).unwrap();
    let names: Vec<&str> = listing.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(names, ["dossier", "vide.txt"]);
    let (dest, _) = case
        .extract_with(&with_password(PASSWORD), &AtomicBool::new(false))
        .unwrap();
    assert_eq!(
        tree(&dest),
        [
            ("dossier/".to_owned(), Vec::new()),
            ("vide.txt".to_owned(), Vec::new())
        ]
    );
    let wrong = Password::from("faux");
    assert!(matches!(
        archive::list_file_with(&case.archive, None, Some(&wrong)),
        Err(ArchiveError::BadPassword)
    ));
}
