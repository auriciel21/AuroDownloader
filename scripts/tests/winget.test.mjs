// Fichiers winget (SPEC 7.36) : node --test scripts/tests/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { ID, wingetFiles } from "../winget.mjs";

const x64 = "a".repeat(64);
const arm64 = "b".repeat(64);
const sums = `${x64}  AuroDownloader_1.2.3_x64-setup.exe\n${arm64}  AuroDownloader_1.2.3_arm64-setup.exe\n${"c".repeat(64)}  latest.json\n`;

test("quatre fichiers à leur place, avec l'adresse et l'empreinte de chaque installateur", () => {
  const { dir, files } = wingetFiles("1.2.3", sums);
  assert.equal(dir, "manifests/a/Auriciel/AuroDownloader/1.2.3");
  assert.deepEqual(Object.keys(files).sort(),
    [`${ID}.installer.yaml`, `${ID}.locale.en-US.yaml`, `${ID}.locale.fr-FR.yaml`, `${ID}.yaml`].sort());
  for (const content of Object.values(files)) {
    assert.match(content, /^PackageIdentifier: Auriciel\.AuroDownloader$/m);
    assert.match(content, /^PackageVersion: 1\.2\.3$/m);
  }
  const installer = files[`${ID}.installer.yaml`];
  for (const [arch, sha] of [["x64", x64], ["arm64", arm64]]) {
    assert.ok(installer.includes(`- Architecture: ${arch}\n` +
      `  InstallerUrl: https://github.com/auriciel21/AuroDownloader/releases/download/v1.2.3/AuroDownloader_1.2.3_${arch}-setup.exe\n` +
      `  InstallerSha256: ${sha.toUpperCase()}\n`), arch);
  }
});

test("installateur absent des empreintes, ou version invalide : refus", () => {
  assert.throws(() => wingetFiles("1.2.3", sums.split("\n")[0]), /arm64/);
  assert.throws(() => wingetFiles("1.2.4", sums), /x64/);
  assert.throws(() => wingetFiles("1.2.3/..", sums), /version invalide/);
});

test("même nom et même éditeur que l'entrée de désinstallation de l'installateur", () => {
  const conf = JSON.parse(readFileSync(new URL("../../apps/desktop/tauri.conf.json", import.meta.url), "utf8"));
  const installer = wingetFiles("1.2.3", sums).files[`${ID}.installer.yaml`];
  assert.ok(installer.includes(`- DisplayName: ${conf.productName}\n  Publisher: ${conf.bundle.publisher}\n  ProductCode: ${conf.productName}\n`));
  assert.equal(conf.bundle.windows.nsis.installMode, "currentUser");
});
