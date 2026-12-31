// Mises à jour de l'extension Firefox (SPEC 7.34) : node --test scripts/tests/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { carriedOver, firefoxUpdates, FILE, UPDATE_URL, xpiName } from "../firefox-updates.mjs";

const SCRIPT = fileURLToPath(new URL("../firefox-updates.mjs", import.meta.url));
const MANIFEST = fileURLToPath(new URL("../../extension/manifest.json", import.meta.url));
const manifest = JSON.parse(readFileSync(MANIFEST, "utf8"));
const { version } = manifest;
const ID = "extension@aurodownloader.org";
const XPI = Buffer.from("extension signée d'essai");
const HASH = `sha256:${createHash("sha256").update(XPI).digest("hex")}`;

function run(files, ...previous) {
  const dir = mkdtempSync(join(tmpdir(), "auro-firefox-"));
  try {
    for (const [name, content] of Object.entries(files)) writeFileSync(join(dir, name), content);
    const done = spawnSync(process.execPath, [SCRIPT, `v${version}`, dir, MANIFEST, ...previous.map((p) => join(dir, p))], { encoding: "utf8" });
    const out = join(dir, FILE);
    return { status: done.status, stdout: done.stdout, stderr: done.stderr, json: existsSync(out) ? JSON.parse(readFileSync(out, "utf8")) : null };
  } finally {
    rmSync(dir, { recursive: true });
  }
}

test("le manifeste de l'extension désigne le fichier joint à la dernière publication", () => {
  assert.equal(manifest.browser_specific_settings.gecko.update_url, UPDATE_URL);
  assert.equal(UPDATE_URL, "https://github.com/auriciel21/AuroDownloader/releases/latest/download/firefox-updates.json");
  // À la racine, cette clé ferait refuser l'extension par les boutiques d'Edge et de Chrome.
  assert.equal(manifest.update_url, undefined);
});

test("une version signée : adresse de sa publication, empreinte et Firefox le plus ancien", () => {
  const { status, json, stderr } = run({ [xpiName(version)]: XPI });
  assert.equal(status, 0, stderr);
  assert.deepEqual(json, {
    addons: {
      [ID]: {
        updates: [{
          version,
          update_link: `https://github.com/auriciel21/AuroDownloader/releases/download/v${version}/AuroDownloader_${version}_firefox.xpi`,
          update_hash: HASH,
          applications: { gecko: { strict_min_version: manifest.browser_specific_settings.gecko.strict_min_version } },
        }],
      },
    },
  });
});

test("sans signature : le fichier de la publication précédente est repris, sinon rien n'est écrit", () => {
  const old = firefoxUpdates("0.1.0", { ...manifest, version: "0.1.0" }, XPI);
  assert.deepEqual(run({ "ancien.json": JSON.stringify(old) }, "ancien.json").json, old);
  const none = run({}, "absent.json");
  assert.equal(none.status, 0, none.stderr);
  assert.equal(none.json, null);
  assert.match(none.stdout, /::warning::/);
  // Une version signée passe avant l'ancien fichier.
  const both = run({ "ancien.json": JSON.stringify(old), [xpiName(version)]: XPI }, "ancien.json");
  assert.equal(both.json.addons[ID].updates[0].version, version);
});

test("un ancien fichier inattendu, ou une version qui n'est pas celle du manifeste, est refusé", () => {
  const old = firefoxUpdates(version, manifest, XPI);
  const changed = (key, value) => {
    const copy = structuredClone(old);
    copy.addons[ID].updates[0][key] = value;
    return JSON.stringify(copy);
  };
  assert.deepEqual(carriedOver(JSON.stringify(old), manifest), old);
  assert.throws(() => carriedOver(changed("update_link", "https://exemple.org/x.xpi"), manifest), /adresse inattendue/);
  assert.throws(() => carriedOver(changed("update_hash", "sha1:00"), manifest), /empreinte invalide/);
  assert.throws(() => carriedOver("{}", manifest), /extension absente/);
  assert.throws(() => firefoxUpdates("9.9.9", manifest, XPI), /manifeste en/);
  assert.throws(() => firefoxUpdates("0.6", manifest, XPI), /version invalide/);
});
