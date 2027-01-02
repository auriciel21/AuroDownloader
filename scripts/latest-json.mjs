// latest.json des mises à jour de l'application de bureau (SPEC 4.6, étape 8c) : lu par le
// greffon de Tauri à releases/latest/download/latest.json. Pour chaque plateforme, l'adresse
// du paquet dans la publication et sa signature (fichier .sig voisin, clé de l'utilisateur).
//
//   node scripts/latest-json.mjs <version> <dossier des paquets> <notes.md> > latest.json
//
// Paquets attendus (noms de Tauri) : *_x64-setup.exe, *_arm64-setup.exe (NSIS),
// *_amd64.AppImage, *_aarch64.AppImage. Un paquet manquant, ou sans signature, est une
// erreur : une publication incomplète laisserait une plateforme sans mise à jour.
//
// Champ `android` (SPEC 7.35) : l'APK, sa taille et son SHA-256, lus par l'application Android ;
// à la racine, car le greffon de Tauri exige une signature à lui pour chaque plateforme.
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const REPO = "https://github.com/auriciel21/AuroDownloader";

export const PLATFORMS = {
  "windows-x86_64": /_x64-setup\.exe$/,
  "windows-aarch64": /_arm64-setup\.exe$/,
  "linux-x86_64": /_amd64\.AppImage$/,
  "linux-aarch64": /_aarch64\.AppImage$/,
};

/** L'APK de la publication : `{url, sha256, size}`. */
export function androidApk(version, files, readFile) {
  const name = `AuroDownloader_${version}_arm64.apk`;
  if (!files.includes(name)) throw new Error(`APK ${name} absent`);
  const bytes = readFile(name);
  if (bytes.length === 0) throw new Error(`APK ${name} vide`);
  return {
    url: `${REPO}/releases/download/v${version}/${name}`,
    sha256: createHash("sha256").update(bytes).digest("hex"),
    size: bytes.length,
  };
}

export function latestJson(version, files, readSig, notes, date) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`version invalide : ${version}`);
  const platforms = {};
  for (const [platform, pattern] of Object.entries(PLATFORMS)) {
    const found = files.filter((name) => pattern.test(name));
    if (found.length !== 1) throw new Error(`${platform} : ${found.length} paquet(s) au lieu d'un`);
    const [name] = found;
    if (!files.includes(`${name}.sig`)) throw new Error(`${platform} : signature ${name}.sig absente`);
    const signature = readSig(`${name}.sig`).trim();
    if (!signature) throw new Error(`${platform} : signature vide`);
    platforms[platform] = { signature, url: `${REPO}/releases/download/v${version}/${encodeURIComponent(name)}` };
  }
  return { version, notes: notes.trim(), pub_date: date.toISOString().replace(/\.\d{3}Z$/, "Z"), platforms };
}

// Lancé directement (pas importé par ses tests) : même détection que scripts/guide.mjs.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [version, dir, notesFile] = process.argv.slice(2);
  if (!version || !dir || !notesFile) {
    console.error("usage : node scripts/latest-json.mjs <version> <dossier> <notes.md>");
    process.exit(2);
  }
  const files = readdirSync(dir);
  const number = version.replace(/^v/, "");
  const json = latestJson(number, files, (name) => readFileSync(join(dir, name), "utf8"),
    readFileSync(notesFile, "utf8"), new Date());
  json.android = androidApk(number, files, (name) => readFileSync(join(dir, name)));
  process.stdout.write(`${JSON.stringify(json, null, 2)}\n`);
}
