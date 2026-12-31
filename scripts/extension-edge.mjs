// Extension à déposer dans la boutique d'Edge (SPEC 7.34) : le même code que `extension/`, sans
// ses tests, et un manifeste sans ce qui n'est pas pour elle : `key` (la boutique donne son
// propre identifiant), les réglages de Firefox et `background.scripts`.
//
//   node scripts/extension-edge.mjs <extension> <dossier neuf>
import { cpSync, existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function edgeManifest(manifest) {
  const { key, browser_specific_settings, ...rest } = manifest;
  const { scripts, ...background } = manifest.background;
  return { ...rest, background };
}

export function edgeExtension(source, dest) {
  if (existsSync(dest) && readdirSync(dest).length) throw new Error(`dossier non vide : ${dest}`);
  const tests = resolve(source, "tests");
  cpSync(source, dest, { recursive: true, filter: (path) => resolve(path) !== tests });
  const file = join(dest, "manifest.json");
  writeFileSync(file, `${JSON.stringify(edgeManifest(JSON.parse(readFileSync(file, "utf8"))), null, 2)}\n`);
}

// Lancé directement (pas importé par ses tests) : même détection que scripts/latest-json.mjs.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [source, dest] = process.argv.slice(2);
  if (!source || !dest) {
    console.error("usage : node scripts/extension-edge.mjs <extension> <dossier neuf>");
    process.exit(2);
  }
  edgeExtension(source, dest);
}
