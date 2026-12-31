// firefox-updates.json : mises à jour de l'extension Firefox signée hors catalogue (SPEC 7.34).
// Firefox le lit à releases/latest/download/firefox-updates.json (`update_url` du manifeste) :
// version, adresse du .xpi dans sa publication, empreinte SHA-256 et Firefox le plus ancien.
//
//   node scripts/firefox-updates.mjs <version> <dossier> <manifest.json> [<ancien.json>]
//
// Écrit <dossier>/firefox-updates.json. Sans .xpi signé pour cette version, l'ancien fichier
// (celui de la publication précédente) est repris tel quel : Firefox garde la dernière version
// signée. Sans l'un ni l'autre, rien n'est écrit.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { REPO } from "./latest-json.mjs";

export const FILE = "firefox-updates.json";
export const UPDATE_URL = `${REPO}/releases/latest/download/${FILE}`;

export const xpiName = (version) => `AuroDownloader_${version}_firefox.xpi`;

export function firefoxUpdates(version, manifest, xpi) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`version invalide : ${version}`);
  if (manifest.version !== version) throw new Error(`manifeste en ${manifest.version}, publication en ${version}`);
  const gecko = manifest.browser_specific_settings.gecko;
  return {
    addons: {
      [gecko.id]: {
        updates: [{
          version,
          update_link: `${REPO}/releases/download/v${version}/${xpiName(version)}`,
          update_hash: `sha256:${createHash("sha256").update(xpi).digest("hex")}`,
          applications: { gecko: { strict_min_version: gecko.strict_min_version } },
        }],
      },
    },
  };
}

/// L'ancien fichier, vérifié avant d'être republié : la même extension, un .xpi de ce dépôt et
/// son empreinte.
export function carriedOver(text, manifest) {
  const json = JSON.parse(text);
  const updates = json?.addons?.[manifest.browser_specific_settings.gecko.id]?.updates;
  if (!Array.isArray(updates) || updates.length === 0) throw new Error("ancien fichier : extension absente");
  for (const { version, update_link: link, update_hash: hash } of updates) {
    if (link !== `${REPO}/releases/download/v${version}/${xpiName(version)}`) throw new Error("ancien fichier : adresse inattendue");
    if (!/^sha256:[0-9a-f]{64}$/.test(hash)) throw new Error("ancien fichier : empreinte invalide");
  }
  return json;
}

// Lancé directement (pas importé par ses tests) : même détection que scripts/latest-json.mjs.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [tag, dir, manifestFile, previous] = process.argv.slice(2);
  if (!tag || !dir || !manifestFile) {
    console.error("usage : node scripts/firefox-updates.mjs <version> <dossier> <manifest.json> [<ancien.json>]");
    process.exit(2);
  }
  const version = tag.replace(/^v/, "");
  const manifest = JSON.parse(readFileSync(manifestFile, "utf8"));
  const xpi = join(dir, xpiName(version));
  let json = null;
  if (existsSync(xpi)) json = firefoxUpdates(version, manifest, readFileSync(xpi));
  else if (previous && existsSync(previous)) json = carriedOver(readFileSync(previous, "utf8"), manifest);
  if (json) writeFileSync(join(dir, FILE), `${JSON.stringify(json, null, 2)}\n`);
  else console.log(`::warning::${FILE} absent : ni .xpi signé, ni fichier de la publication précédente`);
}
