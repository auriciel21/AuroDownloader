// Fichiers winget d'une version publiée (SPEC 7.36), à proposer à microsoft/winget-pkgs : même
// arborescence que ce dépôt, adresses et empreintes des installateurs Windows de la publication.
//
//   node scripts/winget.mjs <version> <SHA256SUMS> <dossier>
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { REPO } from "./latest-json.mjs";

// Identifiant définitif (décision du 2027-01-02) : en changer ferait un autre paquet.
export const ID = "Auriciel.AuroDownloader";
const SCHEMA = "1.28.0";

const LOCALES = {
  "en-US": {
    short: "Free and open source download manager",
    long: "AuroDownloader downloads files in segments over several connections and resumes them after a crash or a power cut. HTTP, HTTPS, FTP, SFTP, BitTorrent and Metalink, queues, speed limits, schedules, checksums, a searchable library, and an extension for Firefox, Chrome and Edge. No ads, no telemetry.",
    guide: ["User guide", `${REPO}/tree/main/docs/guide/en`],
    tags: ["bittorrent", "download", "download-manager", "downloader", "ftp", "metalink", "open-source", "sftp", "torrent"],
  },
  "fr-FR": {
    short: "Gestionnaire de téléchargement libre et gratuit",
    long: "AuroDownloader télécharge les fichiers en segments sur plusieurs connexions et les reprend après un plantage ou une coupure de courant. HTTP, HTTPS, FTP, SFTP, BitTorrent et Metalink, files d'attente, limites de débit, plages horaires, empreintes, bibliothèque avec recherche, et extension pour Firefox, Chrome et Edge. Ni publicité ni télémétrie.",
    guide: ["Guide de l'utilisateur", `${REPO}/tree/main/docs/guide/fr`],
    tags: ["bittorrent", "ftp", "metalink", "sftp", "téléchargement", "torrent"],
  },
};

const text = (value) => JSON.stringify(value);

function file(kind, version, lines) {
  return [
    `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${kind}.${SCHEMA}.schema.json`,
    "",
    `PackageIdentifier: ${ID}`,
    `PackageVersion: ${version}`,
    ...lines,
    `ManifestType: ${kind}`,
    `ManifestVersion: ${SCHEMA}`,
    "",
  ].join("\n");
}

/** Les fichiers : chemin dans winget-pkgs vers contenu. */
export function wingetFiles(version, sums) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`version invalide : ${version}`);
  const installers = ["x64", "arm64"].flatMap((arch) => {
    const name = `AuroDownloader_${version}_${arch}-setup.exe`;
    const found = sums.split("\n").map((line) => line.trim().split(/\s+\*?/)).filter(([, n]) => n === name);
    if (found.length !== 1 || !/^[0-9a-f]{64}$/.test(found[0][0])) throw new Error(`empreinte de ${name} absente`);
    return [
      `- Architecture: ${arch}`,
      `  InstallerUrl: ${REPO}/releases/download/v${version}/${name}`,
      `  InstallerSha256: ${found[0][0].toUpperCase()}`,
    ];
  });
  const files = {
    [`${ID}.installer.yaml`]: file("installer", version, [
      "InstallerType: nullsoft",
      "Scope: user",
      // L'application se met à jour elle-même, sur accord : `winget upgrade --all` ne doit pas
      // la fermer pendant des téléchargements.
      "RequireExplicitUpgrade: true",
      // Entrée de désinstallation écrite par l'installateur : winget reconnaît par elle une
      // application installée sans lui.
      "ProductCode: AuroDownloader",
      "AppsAndFeaturesEntries:",
      "- DisplayName: AuroDownloader",
      "  Publisher: AuroDownloader",
      "  ProductCode: AuroDownloader",
      "Installers:",
      ...installers,
    ]),
    [`${ID}.yaml`]: file("version", version, ["DefaultLocale: en-US"]),
  };
  for (const [locale, { short, long, guide, tags }] of Object.entries(LOCALES)) {
    files[`${ID}.locale.${locale}.yaml`] = file(locale === "en-US" ? "defaultLocale" : "locale", version, [
      `PackageLocale: ${locale}`,
      "Publisher: Auriciel",
      "PublisherUrl: https://github.com/auriciel21",
      `PublisherSupportUrl: ${REPO}/issues`,
      "PackageName: AuroDownloader",
      `PackageUrl: ${REPO}`,
      "License: GPL-3.0-or-later",
      `LicenseUrl: ${REPO}/blob/v${version}/LICENSE`,
      `ShortDescription: ${text(short)}`,
      `Description: ${text(long)}`,
      ...(locale === "en-US" ? ["Moniker: aurodownloader"] : []),
      "Tags:",
      ...tags.map((tag) => `- ${tag}`),
      "Documentations:",
      `- DocumentLabel: ${text(guide[0])}`,
      `  DocumentUrl: ${guide[1]}`,
      `ReleaseNotesUrl: ${REPO}/releases/tag/v${version}`,
    ]);
  }
  const [publisher, name] = ID.split(".");
  const dir = `manifests/${publisher[0].toLowerCase()}/${publisher}/${name}/${version}`;
  return { dir, files };
}

// Lancé directement (pas importé par ses tests) : même détection que scripts/latest-json.mjs.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [version, sums, dest] = process.argv.slice(2);
  if (!version || !sums || !dest) {
    console.error("usage : node scripts/winget.mjs <version> <SHA256SUMS> <dossier>");
    process.exit(2);
  }
  const { dir, files } = wingetFiles(version.replace(/^v/, ""), readFileSync(sums, "utf8"));
  mkdirSync(join(dest, dir), { recursive: true });
  for (const [name, content] of Object.entries(files)) writeFileSync(join(dest, dir, name), content);
  console.log(dir);
}
