// Archive et fiche de la boutique d'Edge (SPEC 7.34) : node --test scripts/tests/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { edgeExtension } from "../extension-edge.mjs";

const path = (relative) => fileURLToPath(new URL(`../../${relative}`, import.meta.url));
const read = (relative) => readFileSync(path(relative), "utf8");
const manifest = JSON.parse(read("extension/manifest.json"));

test("même code, manifeste sans clé ni réglages de Firefox", () => {
  const dir = mkdtempSync(join(tmpdir(), "auro-edge-"));
  try {
    const dest = join(dir, "edge");
    edgeExtension(path("extension"), dest);
    assert.deepEqual(readdirSync(dest).sort(), readdirSync(path("extension")).filter((n) => n !== "tests").sort());
    const edge = JSON.parse(readFileSync(join(dest, "manifest.json"), "utf8"));
    for (const gone of ["key", "browser_specific_settings", "update_url"]) assert.equal(edge[gone], undefined, gone);
    assert.deepEqual(edge.background, { service_worker: "background.js" });
    for (const same of ["version", "permissions", "host_permissions", "content_scripts", "name", "commands"]) {
      assert.deepEqual(edge[same], manifest[same], same);
    }
    // Ce que le service worker charge lui-même remplace `background.scripts`.
    const worker = readFileSync(join(dest, "background.js"), "utf8");
    for (const script of manifest.background.scripts.filter((s) => s !== "background.js")) {
      assert.ok(worker.includes(`importScripts("${script}")`), script);
      assert.ok(existsSync(join(dest, script)), script);
    }
    assert.throws(() => edgeExtension(path("extension"), dest), /non vide/);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("la fiche justifie chaque permission du manifeste, et aucune autre", () => {
  const rows = [...read("docs/boutique/EDGE.md").matchAll(/^\| `([^`]+)` \|/gm)].map((m) => m[1]);
  assert.deepEqual(rows.sort(), [...manifest.permissions, ...manifest.host_permissions].sort());
});

test("descriptions dans les limites de la boutique (250 à 10 000), sept termes de recherche au plus", () => {
  const sheet = read("docs/boutique/EDGE.md");
  const found = [...sheet.matchAll(/\*\*Description\*\*\n\n((?:>.*\n)+)/g)].map((m) => m[1].replace(/^> ?/gm, ""));
  assert.equal(found.length, 2);
  for (const text of found) assert.ok(text.length >= 250 && text.length <= 10000, String(text.length));
  const terms = [...sheet.matchAll(/^\*\*Search terms\*\* : (.*)$/gm)].map((m) => m[1].split(" · "));
  assert.equal(terms.length, 2);
  for (const list of terms) {
    assert.ok(list.length <= 7);
    assert.ok(list.join(" ").split(" ").length <= 21);
  }
  for (const lang of ["fr", "en"]) {
    const { description } = JSON.parse(read(`extension/_locales/${lang}/messages.json`));
    assert.ok(description.message.length <= 132, `${lang} : ${description.message.length}`);
  }
});

test("la page de confidentialité existe dans les deux langues, et l'extension y mène", () => {
  const sections = (file) => read(file).split("\n").filter((l) => l.startsWith("## ")).length;
  assert.equal(sections("docs/PRIVACY.md"), sections("docs/CONFIDENTIALITE.md"));
  for (const [lang, file] of [["fr", "CONFIDENTIALITE.md"], ["en", "PRIVACY.md"]]) {
    const { privacyUrl } = JSON.parse(read(`extension/_locales/${lang}/messages.json`));
    assert.equal(privacyUrl.message, `https://github.com/auriciel21/AuroDownloader/blob/main/docs/${file}`);
  }
});
