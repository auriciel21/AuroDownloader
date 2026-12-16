// Contenu d'une archive dans l'extension (extension/archive.js, étape 5c), sans navigateur :
// règles et textes identiques à ceux de la page de l'application (`ui/src/model.js`,
// `ui/src/i18n.js`), motifs du menu.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
require("../archive.js");

const archive = globalThis.AuroArchive;
const ui = (file) => import(pathToFileURL(path.join(__dirname, "../../ui/src", file)).href);
const messages = (lang) =>
  JSON.parse(fs.readFileSync(path.join(__dirname, "..", "_locales", lang, "messages.json"), "utf8"));

/// Textes de la page repris tels quels : clé de l'extension → texte source de la page
/// (`{0}` devient `$1`).
const SAME_TEXTS = {
  archiveTitle: "Contenu de l'archive",
  archiveReading: "Lecture du contenu…",
  archiveFormat: "Archive {0}",
  archiveCountUnknown: "nombre d'entrées inconnu",
  archiveCount: "{0} entrée(s)",
  archiveSizeUnknown: "taille décompressée inconnue",
  archiveSize: "{0} décompressés",
  archiveOf: "archive de {0}",
  archiveAlertsBelow: "{0} {1} alerte(s) ci-dessous.",
  archiveListEncrypted: "Liste protégée par mot de passe : noms des fichiers illisibles.",
  archiveExecutables: "{0} programme(s) ou script(s) : à n'ouvrir que si la source est sûre.",
  archiveUnsafePaths: "{0} chemin(s) qui sortirai(en)t du dossier à l'extraction, ou lien(s).",
  archiveBombRatio: "Bombe de décompression possible : plus de 100 fois la taille de l'archive une fois décompressée.",
  archiveBombEntry: "Bombe de décompression possible : un fichier plus de 1 000 fois plus grand une fois décompressé.",
  archiveBombSpace: "Plus grande, une fois décompressée, que la place libre du dossier.",
  archiveEncrypted: "{0} fichier(s) protégé(s) par mot de passe.",
  archiveMultiVolume: "Volume d'une archive en plusieurs volumes : liste incomplète.",
  archiveCut: "Liste coupée : {0} entrées reçues sur {1}.",
  archiveIncomplete: "Liste incomplète : {0} entrées lues.",
  archiveAlerts: "Alertes",
  archiveFilter: "Filtrer par nom",
  archiveEntries: "Entrées de l'archive",
  archiveName: "Nom",
  archiveSizeColumn: "Taille",
  archiveDate: "Date",
  archiveSortBy: "Trier par {0}",
  archiveMatched: "{0} entrée(s) sur {1} correspondent au filtre.",
  archiveTotal: "{0} entrée(s).",
  archiveTotalUp: "{0} entrée(s), triées par {1}, ordre croissant.",
  archiveTotalDown: "{0} entrée(s), triées par {1}, ordre décroissant.",
  archiveMatchedUp: "{0} entrée(s) sur {1} correspondent au filtre, triées par {2}, ordre croissant.",
  archiveMatchedDown: "{0} entrée(s) sur {1} correspondent au filtre, triées par {2}, ordre décroissant.",
  archiveShown: "{0} {1} montrées.",
  archiveMore: "Afficher plus",
  archiveMarkExecutable: "programme",
  archiveMarkUnsafePath: "chemin dangereux",
  archiveMarkLink: "lien",
  archiveMarkEncrypted: "chiffré",
  archiveUnknown: "—",
};

test("extensions, format et taille des pages identiques à ceux de l'application", async () => {
  const model = await ui("model.js");
  assert.deepEqual(archive.ARCHIVE_EXTENSIONS, model.ARCHIVE_EXTENSIONS);
  assert.equal(archive.ARCHIVE_PAGE, model.ARCHIVE_PAGE);
  assert.deepEqual(archive.ARCHIVE_FORMATS, model.ARCHIVE_FORMATS);
  for (const name of ["a.zip", "A.ZIP", "dossier/b.tar.gz", "c\\d.7z", ".zip", "e.zip.part", "f", "g.CbR", "h.exe"]) {
    assert.equal(archive.isArchiveName(name), model.isArchiveName(name), name);
  }
  for (const text of ["Été", "ÉCOLE", "ﬁ", "Ångström", "İ", "日本"]) assert.equal(archive.fold(text), model.fold(text), text);
});

// Android (étape 5c) : même liste, écrite en Kotlin.
test("extensions d'Android identiques à celles de l'application", async () => {
  const model = await ui("model.js");
  const kotlin = fs.readFileSync(
    path.join(__dirname, "../../apps/android/app/src/main/java/org/aurodownloader/ui/Archive.kt"), "utf8");
  const list = kotlin.match(/val ARCHIVE_EXTENSIONS = listOf\(([^)]*)\)/);
  assert.ok(list, "ARCHIVE_EXTENSIONS introuvable dans Archive.kt");
  assert.deepEqual([...list[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]), model.ARCHIVE_EXTENSIONS);
});

test("filtre et tri identiques à ceux de l'application", async () => {
  const model = await ui("model.js");
  const entries = [
    { path: "doc/Été.txt", size: 10, modified: 3 },
    { path: "doc", dir: true },
    { path: "a10.bin", size: 5, modified: null },
    { path: "a2.bin", size: 5, modified: 1 },
    { path: "outil.EXE", size: 900, modified: 2, executable: true },
    { path: "lien", size: null, link: true },
  ];
  for (const column of [null, "name", "size", "date"]) {
    for (const descending of [false, true]) {
      for (const filter of ["", "ete", " BIN ", "zzz"]) {
        for (const shown of [2, 500]) {
          const view = { filter, column, descending };
          assert.deepEqual(archive.archiveRows(entries, view, shown), model.archiveRows(entries, view, shown),
            JSON.stringify({ ...view, shown }));
        }
      }
    }
  }
  assert.equal(archive.archivePath({ path: "doc", dir: true }), model.archivePath({ path: "doc", dir: true }));
});

test("textes repris identiques à ceux de la page, en français et en anglais", async () => {
  const i18n = await ui("i18n.js");
  const model = await ui("model.js");
  const fr = messages("fr");
  const en = messages("en");
  const dollars = ["$1", "$2", "$3"];
  const texts = { ...SAME_TEXTS };
  // Refus d'`archive.list` : les textes d'`archiveFailure`.
  for (const code of ["ARCHIVE_AFTER_DOWNLOAD", "ARCHIVE_UNSUPPORTED", "ARCHIVE_DAMAGED", "FILE_MISSING"]) {
    const ours = archive.archiveFailure(code);
    const theirs = model.archiveFailure(code);
    assert.equal(ours.info, theirs.info, code);
    texts[ours.key] = theirs.text;
  }
  assert.equal(archive.archiveFailure("NET_TIMEOUT"), model.archiveFailure("NET_TIMEOUT"));
  for (const [key, source] of Object.entries(texts)) {
    assert.equal(fr[key]?.message, i18n.translator("fr")(source, ...dollars), `${key} (fr)`);
    assert.ok(source in i18n.EN || source === "—", `${key} : texte de la page sans traduction`);
    assert.equal(en[key]?.message, i18n.translator("en")(source, ...dollars), `${key} (en)`);
  }
});

test("alertes dans l'ordre de la page, avec le renvoi vers l'application d'une liste coupée", () => {
  const full = {
    listEncrypted: true,
    alerts: { executables: 2, unsafePaths: 1, bomb: "freeSpace", encrypted: 3 },
    multiVolume: true,
    truncated: true,
    entryCount: 2500,
    entries: new Array(2000).fill({ path: "x" }),
  };
  assert.deepEqual(archive.archiveAlerts(full), [
    ["archiveListEncrypted"],
    ["archiveExecutables", 2],
    ["archiveUnsafePaths", 1],
    ["archiveBombSpace"],
    ["archiveEncrypted", 3],
    ["archiveMultiVolume"],
    ["archiveCut", 2000, 2500],
    ["archiveSeeAll"],
  ]);
  assert.deepEqual(archive.archiveAlerts({ truncated: true, entries: [{}] }), [["archiveIncomplete", 1], ["archiveSeeAll"]]);
  assert.deepEqual(archive.archiveAlerts({ alerts: { bomb: "inconnue" }, entries: [] }), [["archiveBombRatio"]]);
  assert.deepEqual(archive.archiveAlerts({ entries: [] }), []);
  // Chaque clé a ses textes.
  const fr = messages("fr");
  const en = messages("en");
  for (const [key] of archive.archiveAlerts(full)) assert.ok(fr[key] && en[key], key);
});

/// Motif de `targetUrlPatterns` comparé comme le navigateur : schéma `*` (HTTP et HTTPS),
/// tout hôte, chemin suivi des paramètres, sans l'ancre ; `*` vaut n'importe quoi.
function matches(pattern, url) {
  const u = new URL(url);
  if (!/^https?:$/.test(u.protocol)) return false;
  const glob = pattern.replace(/^\*:\/\/\*/, "");
  const re = new RegExp(`^${glob.split("*").map((p) => p.replace(/[.?+^$()[\]{}|\\]/g, "\\$&")).join(".*")}$`);
  return re.test(u.pathname + u.search);
}

test("l'entrée du menu ne s'offre qu'aux liens dont le nom porte une extension d'archive", () => {
  const patterns = archive.archiveUrlPatterns();
  const offered = (url) => patterns.some((p) => matches(p, url));
  for (const url of [
    "https://exemple.org/pub/sources.zip",
    "http://exemple.org/a/b/sources.tar.gz",
    "https://exemple.org/SOURCES.ZIP",
    "https://exemple.org/lib.jar?version=2",
    "https://exemple.org/bd.cbr#page",
    "https://exemple.org/x.7z",
  ]) {
    assert.ok(offered(url), url);
    assert.ok(archive.isArchiveName(archive.archiveName(url)), url);
  }
  for (const url of [
    "https://exemple.org/page.html",
    "https://exemple.org/zip",
    "https://exemple.org/sources.zip.html",
    "https://exemple.org/download",
    "ftp://exemple.org/a.zip",
  ]) {
    assert.ok(!offered(url), url);
  }
  assert.equal(patterns.length, archive.ARCHIVE_EXTENSIONS.length * 4);
  assert.equal(archive.archiveName("https://exemple.org/dossier/notice%20v2.zip?x=1"), "notice v2.zip");
  assert.equal(archive.archiveName("https://exemple.org/%E0%A4%A.zip"), "%E0%A4%A.zip");
  assert.equal(archive.archiveName("pas une adresse"), "");
});
