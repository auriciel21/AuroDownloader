// Crochets de l'installateur Windows (SPEC 4.6) : node --test scripts/tests/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(process.env.AURO_HOOKS ?? new URL("../../apps/desktop/windows/hooks.nsh", import.meta.url), "utf8")
  .replace(/\r\n/g, "\n").replace(/^\s*;.*$/gm, "");
const macros = Object.fromEntries([...source.matchAll(/^!macro (\S+).*\n([\s\S]*?)^!macroend$/gm)].map((m) => [m[1], m[2]]));
const outside = source.replace(/^!macro [\s\S]*?^!macroend$/gm, "");

test("vrai ou essai : jamais décidé au premier niveau, où Tauri n'a pas encore défini PRODUCTNAME", () => {
  assert.doesNotMatch(outside, /PRODUCTNAME|AURO_REAL|define AURO_CLICK /);
  assert.match(macros.AURO_SETUP, /!if "\$\{PRODUCTNAME\}" == "AuroDownloader"\n\s*!define AURO_REAL/);
});

test("chaque crochet fait ce choix avant de s'en servir", () => {
  const hooks = Object.entries(macros).filter(([name]) => name.startsWith("NSIS_HOOK_"));
  assert.equal(hooks.length, 4);
  for (const [name, body] of hooks) assert.match(body, /^\s*!insertmacro (AURO_SETUP|AURO_STOP_ALL)\n/, name);
  assert.match(macros.AURO_STOP_ALL, /^\s*!insertmacro AURO_SETUP\n/);
});

test("désinstallation silencieuse déclarée pour winget", () => {
  assert.ok(macros.NSIS_HOOK_POSTINSTALL.includes(`"QuietUninstallString" '"$INSTDIR\\uninstall.exe" /S'`));
});
