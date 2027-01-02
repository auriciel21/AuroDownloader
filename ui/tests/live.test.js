// Accessibilité de la page vivante (WCAG 2.2 AA, N-09) : la vraie page (main.js) dans jsdom,
// branchée à un faux moteur qui tient des tâches dans tous les états ; axe-core contrôle
// ce que le script dessine (lignes du tableau, arborescence, menu, Propriétés, Options),
// que l'audit du balisage seul (axe.test.js) ne voit pas.
import { test, before } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import axe from "axe-core";
import { JSDOM } from "jsdom";
import { plainTextCanvas } from "./text-canvas.cjs";

const html = readFileSync(new URL("../src/index.html", import.meta.url), "utf8");

const OPTIONS = {
  runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] },
  rules: { "color-contrast": { enabled: false } },
  resultTypes: ["violations", "incomplete"],
};

const NOW = Date.parse("2026-11-18T10:00:00Z");
const MIB = 1024 * 1024;

function task(taskId, state, extra = {}) {
  return {
    taskId, kind: "http", queueId: "default", state, priority: 0,
    displayName: `${taskId}.iso`, destDir: "/home/essai/Téléchargements", fileName: `${taskId}.iso`,
    totalBytes: 100 * MIB, doneBytes: 40 * MIB, maxConnections: 0, speedLimitBps: null,
    pauseReason: null, errorCode: null, errorDetail: null, retryCount: 0,
    createdAt: NOW - 3600_000, finishedAt: null, moving: false, publicOnly: false, checksum: null,
    ...extra,
  };
}

const TASKS = [
  task("actif", "active"),
  task("attente", "queued", { doneBytes: 0 }),
  task("pause", "paused", { pauseReason: "user" }),
  task("echec", "failed", { errorCode: "HOST_KEY_UNKNOWN", errorDetail: "ssh-ed25519 SHA256:abc" }),
  task("fini", "completed", { doneBytes: 100 * MIB, finishedAt: NOW - 60_000 }),
  task("partage", "seeding", { kind: "torrent", doneBytes: 100 * MIB }),
  task("fusion", "post_processing", { kind: "media", doneBytes: 100 * MIB }),
];

const DETAILS = {
  segments: [
    { idx: 0, start: 0, end: 50 * MIB - 1, doneBytes: 30 * MIB, receiving: true, sourceId: "s1" },
    { idx: 1, start: 50 * MIB, end: 100 * MIB - 1, doneBytes: 10 * MIB, receiving: false, sourceId: "s1" },
  ],
  sources: [{ sourceId: "s1", url: "https://exemple.org/actif.iso", acceptsRanges: true, rank: 0, state: "ok", avgBps: 1_000_000, failCount: 0, lastError: null }],
  files: [],
};

/** Réponses du faux moteur ; une méthode absente rend un objet vide. */
const ENGINE = {
  "sync.snapshot": () => ({ rev: 1, tasks: TASKS, queues: [{ queueId: "default", name: "Principale", position: 0, maxActive: 3, speedLimitBps: null, scheduleId: null }] }),
  "task.get": ({ taskId }) => ({ ...TASKS.find((t) => t.taskId === taskId), ...DETAILS }),
  "login.list": () => ({ items: [{ site: "sftp://exemple.org", username: "moi", allowPlain: false, keyPath: "/home/essai/.ssh/id_ed25519" }] }),
  "hostkey.list": () => ({ items: [{ host: "exemple.org", port: 22, algorithm: "ssh-ed25519", fingerprint: "SHA256:abc", acceptedAt: NOW }], pending: [{ host: "exemple.org", port: 22, algorithm: "ssh-ed25519", fingerprint: "SHA256:abc" }] }),
  "rules.list": () => ({ rules: [] }),
  "plugin.list": () => ({ items: [] }),
  "token.list": () => ({ items: [] }),
  "notify.list": () => ({ items: [{ targetId: "n1", name: "Téléphone", kind: "ntfy", url: "https://ntfy.sh/auro-essai", hasToken: true, events: ["failed", "diskFull"], discreet: false, enabled: true, language: "fr", publicOnly: false, lastOkAt: null, lastError: "HTTP 401", createdAt: NOW, updatedAt: NOW }] }),
  "history.list": () => ({ items: [], next: null }),
  "task.add": ({ sources }) => {
    if (!/^https?:\/\//.test(sources?.[0]?.url ?? "")) throw new Error("adresse invalide");
    return { taskId: "nouvelle" };
  },
};

const APP_INFO = { lang: "fr", prefs: { lang: "fr", closeToTray: true, showOnAdd: true }, tray: true, executableExtensions: ["exe"], platform: "linux", autostart: false, version: "0.1.0", extensions: true };
/** Dossier des extensions (SPEC 4.5) : vrai pour un dossier disparu depuis le lancement. */
let extensionsGone = false;
/** Navigateurs trouvés (SPEC 7.34). */
const BROWSERS = [{ id: "firefox", found: true, install: true }, { id: "edge", found: true, install: true }, { id: "chrome", found: false, install: false }];

/** Faux hôte des mises à jour (étape 8b) : installation qui se met à jour, clé présente. */
const FOUND = {
  version: "0.2.0", current: "0.1.0", date: null,
  page: "https://github.com/auriciel21/AuroDownloader/releases/tag/v0.2.0",
  // Notes venues de la publication : du texte, jamais interprété comme du HTML.
  notes: "Corrections.\n<img src=x onerror=\"globalThis.piege = 1\">",
};
const UPDATE = {
  status: { kind: "install", configured: true, enabled: true, lastCheck: null, found: null },
  next: FOUND,
  installs: 0,
  pages: [],
};

/** Faux hôte de la bibliothèque (étape 8.3b) : pages ouvertes, fichiers demandés. */
const LIBRARY = { pages: [], picked: [], pick: null, trashed: [] };
// « Ouvrir le dossier » d'un fichier suspect : la boîte était-elle encore ouverte à l'appel ?
const REVEALS = [];
/** Faux hôte des fichiers de réglages (SPEC 7.27) : fichier choisi, son texte, enregistrements. */
const SETTINGS_FILE = { pick: null, text: "", savePath: null, saved: [] };

let window;
const calls = [];
// Navigateurs demandés à install_extension.
const installs = [];
/** Écouteurs des événements de l'hôte (« engine » : notifications du moteur). */
const listeners = {};
let rev = 1;

function notify(method, params) {
  rev += 1;
  listeners.engine({ payload: { kind: "message", message: { method, params: { rev, ...params } } } });
}

async function settle() {
  for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 20));
}

async function audit(context) {
  const result = await window.axe.run(context, OPTIONS);
  const found = Array.from(result.violations).flatMap((v) =>
    Array.from(v.nodes).map((n) => `${v.id} (${v.impact}) : ${Array.from(n.target).join(" ")} — ${n.failureSummary.split("\n").slice(1).join(" ").trim()}`));
  const skipped = Array.from(result.incomplete).filter((r) => r.error).map((r) => `${r.id} sautée : ${r.error.message}`);
  return [...found, ...skipped];
}

before(async () => {
  const dom = new JSDOM(html, { runScripts: "outside-only", pretendToBeVisual: true, url: "http://localhost/" });
  window = dom.window;
  const { document } = window;
  document.elementFromPoint = () => null;
  document.elementsFromPoint = () => [];
  // Pas de canvas dans jsdom : contexte 2D minimal pour la règle des libellés (text-canvas.cjs).
  plainTextCanvas(window);
  // jsdom n'ouvre pas les boîtes. Comme un navigateur (HTML, « dialog focusing steps ») :
  // le focus va à l'élément `autofocus`, sinon au premier qui le prend.
  const proto = window.HTMLDialogElement.prototype;
  // À la fermeture, le focus revient à l'élément qui l'avait avant l'ouverture.
  const previous = new WeakMap();
  proto.showModal = function () {
    previous.set(this, document.activeElement);
    this.setAttribute("open", "");
    const candidates = [...this.querySelectorAll("button, input, select, textarea, [tabindex]")]
      .filter((el) => el.tabIndex >= 0 && !el.disabled && !el.closest("[hidden], .lacks"));
    (candidates.find((el) => el.hasAttribute("autofocus")) ?? candidates[0])?.focus();
  };
  proto.show = proto.showModal;
  proto.close = function (value) {
    if (value !== undefined) this.returnValue = value;
    this.removeAttribute("open");
    if (this.contains(document.activeElement)) previous.get(this)?.focus();
    this.dispatchEvent(new window.Event("close"));
  };
  window.matchMedia ??= () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  window.HTMLElement.prototype.scrollIntoView ??= () => {};
  window.__TAURI__ = {
    core: {
      invoke: async (command, args = {}) => {
        calls.push(command === "rpc" ? args.method : command);
        switch (command) {
          case "rpc": return (ENGINE[args.method] ?? (() => ({})))(args.params ?? {});
          case "app_info": return APP_INFO;
          case "save_prefs":
            APP_INFO.prefs = args.prefs;
            return APP_INFO;
          // Mises à jour (étape 8b).
          case "update_status": return { ...UPDATE.status };
          case "update_check": return { checkedAt: 1_790_000_000, found: UPDATE.next };
          case "update_install": UPDATE.installs += 1; return null;
          case "update_open_page": UPDATE.pages.push(args.version); return null;
          case "browsers": return structuredClone(BROWSERS);
          case "install_extension":
            if (extensionsGone) throw "dossier des extensions introuvable";
            installs.push(args.browser);
            return null;
          case "open_extensions":
            if (extensionsGone) throw "dossier des extensions introuvable";
            return null;
          case "engine_status": return { state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl"], scope: "admin" } };
          case "links_status": return { available: false, enabled: false };
          // Bibliothèque (étape 8.3b).
          case "open_page": LIBRARY.pages.push(args.url); return null;
          case "pick_file": LIBRARY.picked.push(args.near); return LIBRARY.pick;
          // Doublons (étape 8.4b).
          case "trash_file": LIBRARY.trashed.push(args.path); return null;
          case "reveal_file": REVEALS.push(window.document.getElementById("suspect-dialog")?.open ?? false); return null;
          case "take_opened": return [];
          // Export et import des réglages (SPEC 7.27) : seul le fichier choisi se lit.
          case "save_settings": SETTINGS_FILE.saved.push(args); return SETTINGS_FILE.savePath;
          case "pick_settings": return SETTINGS_FILE.pick;
          case "read_settings":
            if (args.path !== SETTINGS_FILE.pick) throw "fichier non choisi";
            return { name: "reglages.json", text: SETTINGS_FILE.text };
          default: return null;
        }
      },
    },
    event: { listen: async (name, fn) => { listeners[name] = fn; return () => {}; } },
  };
  // Fichiers de la page (guide de l'utilisateur, étape 9d), comme les servirait l'hôte.
  globalThis.fetch = async (url) => {
    const path = new URL(url, "http://localhost/").pathname;
    try {
      const text = readFileSync(new URL(`../src${path}`, import.meta.url), "utf8");
      return { ok: true, status: 200, text: async () => text };
    } catch {
      return { ok: false, status: 404, text: async () => "" };
    }
  };
  window.eval(axe.source);
  // La page est un module : chargée par Node, avec la fenêtre de jsdom comme globale.
  for (const key of Object.getOwnPropertyNames(window)) {
    if (!(key in globalThis)) {
      try { globalThis[key] = window[key]; } catch { /* propriété en lecture seule */ }
    }
  }
  // Fonctions héritées de la fenêtre (addEventListener vient d'EventTarget) : depuis
  // Node 21, la liste des propriétés propres de la fenêtre de jsdom ne les donne plus.
  for (let proto = Object.getPrototypeOf(window); proto && proto !== Object.prototype && proto !== window.Object.prototype; proto = Object.getPrototypeOf(proto)) {
    for (const key of Object.getOwnPropertyNames(proto)) {
      if (key === "constructor" || key in globalThis) continue;
      const value = Object.getOwnPropertyDescriptor(proto, key).value;
      if (typeof value === "function") globalThis[key] = value;
    }
  }
  for (const key of ["Option", "Image", "Audio"]) globalThis[key] ??= window[key];
  // Absent de jsdom ; les identifiants de la page n'ont que des lettres, chiffres, - et _.
  globalThis.CSS ??= { escape: (text) => String(text).replace(/[^\w-]/g, (c) => `\\${c}`) };
  globalThis.window = window;
  globalThis.document = document;
  globalThis.navigator ??= window.navigator;
  await import("../src/main.js");
  await settle();
});

test("mises à jour : l'avis du premier lancement, une fois, puis la préférence enregistrée", async () => {
  const document = window.document;
  const notice = document.getElementById("update-notice");
  assert.ok(notice.open, "avis montré au premier lancement");
  assert.ok(notice.contains(document.activeElement), "focus dans l'avis");
  assert.deepEqual(await audit(notice), []);
  notice.close("off");
  await settle();
  assert.equal(APP_INFO.prefs.updateNoticeShown, true);
  assert.equal(APP_INFO.prefs.checkUpdates, false, "« Ne pas rechercher » coupe la recherche");
  assert.equal(document.getElementById("pref-updates").checked, false);
  // Recochée pour la suite.
  const box = document.getElementById("pref-updates");
  box.checked = true;
  box.dispatchEvent(new window.Event("change", { bubbles: true }));
  await settle();
  assert.equal(APP_INFO.prefs.checkUpdates, true);
});

test("la page s'est remplie depuis le faux moteur", () => {
  assert.equal(window.document.getElementById("error").hidden, true, window.document.getElementById("error").textContent);
  assert.equal(window.document.querySelectorAll("#grid tbody tr").length, TASKS.length, calls.join(", "));
});

test("chaque boîte a ses zones de messages dès le chargement, avant tout message", () => {
  // Une zone `aria-live` créée au moment du message n'est pas lue (essai NVDA).
  const missing = [...window.document.querySelectorAll("dialog")]
    .filter((dialog) => !dialog.querySelector('[data-live="status"][aria-live="polite"]') || !dialog.querySelector('[data-live="alert"][role="alert"]'))
    .map((dialog) => dialog.id);
  assert.deepEqual(missing, []);
});

test("fenêtre principale, avec ses lignes et son arborescence", async () => {
  assert.deepEqual(await audit(window.document), []);
});

function row(taskId) {
  return window.document.querySelector(`#grid tbody tr[data-task-id="${taskId}"]`);
}

test("chaque ligne du tableau porte un nom tiré de ses cellules (WebKitGTK ne le calcule pas)", () => {
  const document = window.document;
  for (const { taskId } of TASKS) {
    const r = row(taskId);
    const ids = (r.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean);
    const parts = ids.map((id) => document.getElementById(id));
    assert.ok(parts.length >= 4 && parts.every((el) => el && r.contains(el)), `${taskId} : ${ids.join(" ")}`);
    const name = parts.map((el) => el.textContent.trim()).filter(Boolean).join(" ");
    assert.ok(name.startsWith(`${taskId}.iso`), name);
    assert.ok(name.includes(r.querySelector(".state").textContent.trim()), name);
  }
});

function key(target, key, extra = {}) {
  target.dispatchEvent(new window.KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...extra }));
}

async function closeAll() {
  for (const dialog of window.document.querySelectorAll("dialog[open]")) dialog.close();
  const menu = window.document.getElementById("menu");
  if (menu && !menu.hidden) key(menu, "Escape");
  await settle();
}

for (const { taskId, state } of TASKS) {
  test(`Propriétés d'une tâche ${state}`, async () => {
    await closeAll();
    row(taskId).firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    const details = window.document.getElementById("details");
    assert.ok(details.open, "Propriétés ouvertes");
    assert.deepEqual(await audit(details), []);
  });
}

test("Propriétés : la clé du serveur SSH d'une tâche arrêtée par elle", async () => {
  await closeAll();
  row("echec").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
  await settle();
  assert.equal(window.document.getElementById("d-hostkey").hidden, false);
});

// Audit W7 : « Supprimer » une tâche qui finit sa fusion ou sa commande de fin le dit, au
// lieu de ne rien faire ; rien n'est demandé au moteur pour elle.
test("supprimer une tâche en post_processing : annoncé, rien d'envoyé", async () => {
  await closeAll();
  const { document } = window;
  row("fusion").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
  await settle();
  const before = calls.length;
  document.getElementById("tb-remove").click();
  await settle();
  const dialog = document.getElementById("remove-dialog");
  assert.ok(dialog.open, "boîte de confirmation ouverte");
  dialog.close("confirm");
  await settle();
  const sent = calls.slice(before).filter((c) => c === "task.remove" || c === "task.cancel");
  assert.deepEqual(sent, []);
  assert.equal(document.getElementById("error").hidden, false);
  assert.match(document.getElementById("error-text").textContent, /fusion\.iso.*fusion ou sa commande de fin/);
  document.getElementById("error").hidden = true;
});

// Audit W14 (leçon A15) : l'erreur d'un champ lui est liée avant qu'il prenne le focus.
test("Options : une adresse de proxy refusée est liée à son champ, qui prend le focus", async () => {
  await closeAll();
  const { document } = window;
  ENGINE["proxy.set"] = () => { throw new Error("url : adresse de proxy illisible"); };
  try {
    document.getElementById("tb-settings").click();
    await settle();
    // Le proxy est dans la rubrique « Connexion » : hors d'elle, son champ est caché et ne
    // prend pas le focus (jsdom 31, comme un navigateur).
    document.getElementById("tab-connection").click();
    await settle();
    document.getElementById("proxy-manual").click();
    await settle();
    const url = document.getElementById("proxy-url");
    url.value = "pas un proxy";
    document.getElementById("proxy-apply").click();
    await settle();
    assert.equal(url.getAttribute("aria-invalid"), "true");
    assert.ok((url.getAttribute("aria-describedby") ?? "").split(/\s+/).includes("proxy-error-text"));
    assert.match(document.getElementById("proxy-error").textContent, /illisible/);
    assert.equal(document.activeElement?.id, "proxy-url");
  } finally {
    delete ENGINE["proxy.set"];
    await closeAll();
  }
});

// Notifications du moteur (SPEC 7.24) : rubrique, boîte d'une destination, erreur liée à
// son champ, jeton jamais rendu ni gardé dans la page, essai.
test("Options › Notifications : destination, erreur liée au champ, jeton gardé, essai", async () => {
  await closeAll();
  const { document } = window;
  const sent = [];
  ENGINE["notify.set"] = (params) => {
    sent.push(params);
    if (params.url.startsWith("ftp:")) throw new Error("demande invalide : adresse : http:// ou https:// attendu");
    return { targetId: params.targetId ?? "n2", name: params.name };
  };
  ENGINE["notify.test"] = () => ({ ok: false, code: "HTTP_STATUS", status: 401, error: "HTTP 401" });
  try {
    document.getElementById("tb-settings").click();
    await settle();
    document.getElementById("tab-notify").click();
    await settle();
    const summary = document.getElementById("notify-summary").textContent;
    assert.match(summary, /ntfy, https:\/\/ntfy\.sh\/auro-essai ; prévient pour : échecs, place manquante\./);
    assert.match(summary, /Dernière erreur : HTTP 401\./);
    // Nouvelle : événements par défaut, pas de case « Retirer le jeton ».
    document.getElementById("notify-new").click();
    await settle();
    const dialog = document.getElementById("notify-dialog");
    assert.ok(dialog.open, "boîte ouverte");
    assert.equal(document.activeElement?.id, "notify-name");
    const checked = () => [...document.querySelectorAll("#notify-events input:checked")].map((b) => b.value);
    assert.deepEqual(checked(), ["failed", "newItems", "diskFull", "suspect"]);
    // Une case par événement du protocole : sinon enregistrer la boîte le retirerait.
    const { NOTIFY_EVENTS } = await import("../src/model.js");
    assert.deepEqual([...document.querySelectorAll("#notify-events input")].map((b) => b.value), NOTIFY_EVENTS);
    assert.equal(document.getElementById("notify-drop-row").hidden, true);
    assert.deepEqual(await audit(dialog), []);
    // Gotify : le jeton devient obligatoire, et son aide le dit.
    const kind = document.getElementById("notify-kind");
    kind.value = "gotify";
    kind.dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal(document.getElementById("notify-token").required, true);
    assert.match(document.getElementById("notify-token-note").textContent, /obligatoire/);
    kind.value = "webhook";
    kind.dispatchEvent(new window.Event("change", { bubbles: true }));
    // Adresse refusée : l'erreur liée au champ, qui prend le focus ; la boîte reste ouverte.
    document.getElementById("notify-name").value = "Maison";
    const url = document.getElementById("notify-url");
    url.value = "ftp://exemple.org/hook";
    document.getElementById("notify-save").click();
    await settle();
    assert.ok(dialog.open, "boîte encore ouverte");
    assert.equal(url.getAttribute("aria-invalid"), "true");
    assert.ok((url.getAttribute("aria-describedby") ?? "").split(/\s+/).includes("notify-form-error-text"));
    assert.equal(document.activeElement?.id, "notify-url");
    assert.equal(document.getElementById("notify-form-error").textContent, "adresse : http:// ou https:// attendu");
    url.value = "https://exemple.org/hook";
    document.getElementById("notify-token").value = "secret-essai";
    document.getElementById("notify-save").click();
    await settle();
    assert.equal(dialog.open, false, "boîte fermée");
    assert.equal(document.getElementById("notify-token").value, "", "jeton effacé de la page");
    assert.deepEqual(sent.at(-1), { name: "Maison", kind: "webhook", url: "https://exemple.org/hook", events: ["failed", "newItems", "diskFull", "suspect"], discreet: false, enabled: true, language: "fr", token: "secret-essai" });
    // Modifier : jeton vide gardé (rien d'envoyé pour lui), case « Retirer » montrée.
    const list = document.getElementById("notify-targets");
    list.value = "n1";
    list.dispatchEvent(new window.Event("change", { bubbles: true }));
    document.getElementById("notify-edit").click();
    await settle();
    assert.equal(document.getElementById("notify-name").value, "Téléphone");
    assert.equal(document.getElementById("notify-token").value, "");
    assert.equal(document.getElementById("notify-drop-row").hidden, false);
    assert.match(document.getElementById("notify-token-note").textContent, /garder le jeton/);
    document.getElementById("notify-save").click();
    await settle();
    assert.equal(sent.at(-1).targetId, "n1");
    assert.equal("token" in sent.at(-1), false, "jeton gardé");
    // Essai refusé : dit dans la rubrique.
    document.getElementById("notify-test").click();
    await settle();
    assert.equal(document.getElementById("notify-error").hidden, false);
    assert.match(document.getElementById("notify-error").textContent, /Essai refusé : HTTP 401/);
  } finally {
    delete ENGINE["notify.set"];
    delete ENGINE["notify.test"];
    await closeAll();
  }
});

// Audit W15 : sans la portée `admin`, les Options ne demandent ni les identifiants ni les
// interfaces réseau (le moteur les refuserait).
test("Options sans droit d'administration : rien de réservé n'est demandé", async () => {
  await closeAll();
  const { document } = window;
  const up = (scope) => listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl"], scope } } });
  up("control");
  await settle();
  try {
    const before = calls.length;
    document.getElementById("tb-settings").click();
    await settle();
    const asked = calls.slice(before);
    for (const method of ["login.list", "torrent.interfaces", "hostkey.list", "proxy.get", "notify.list"]) {
      assert.ok(!asked.includes(method), `${method} : ${asked.join(" ")}`);
    }
  } finally {
    await closeAll();
    up("admin");
    await settle();
  }
});

test("menu contextuel ouvert au clavier", async () => {
  await closeAll();
  const body = window.document.querySelector("#grid tbody");
  row("actif").focus();
  key(body, "ContextMenu");
  await settle();
  const menu = window.document.getElementById("menu");
  assert.equal(menu.hidden, false, "menu ouvert");
  assert.deepEqual(await audit(menu), []);
  assert.equal(window.document.activeElement?.getAttribute("role"), "menuitem", "le focus entre dans le menu");
});

test("menu « Aide » : guide, raccourcis clavier et À propos, au clavier", async () => {
  await closeAll();
  const document = window.document;
  const button = document.getElementById("tb-help");
  const menu = document.getElementById("help-menu");
  assert.equal(button.getAttribute("aria-haspopup"), "menu");
  // Flèche vers le bas sur le bouton : menu ouvert, focus sur la première entrée.
  button.focus();
  key(button, "ArrowDown");
  await settle();
  assert.equal(menu.hidden, false, "menu ouvert");
  assert.equal(button.getAttribute("aria-expanded"), "true");
  assert.equal(document.activeElement?.dataset.help, "guide");
  assert.deepEqual(await audit(menu), []);
  key(document.activeElement, "ArrowDown");
  assert.equal(document.activeElement?.dataset.help, "keys");
  key(document.activeElement, "End");
  assert.equal(document.activeElement?.dataset.help, "about");
  // Échap : menu fermé, focus rendu au bouton.
  key(document.activeElement, "Escape");
  assert.equal(menu.hidden, true);
  assert.equal(button.getAttribute("aria-expanded"), "false");
  assert.equal(document.activeElement, button);

  // Raccourcis clavier : le guide s'ouvre sur leur section, qui prend le focus.
  button.click();
  await settle();
  menu.querySelector('[data-help="keys"]').click();
  await settle();
  const guide = document.getElementById("guide-dialog");
  assert.ok(guide.open, "guide ouvert");
  assert.equal(document.activeElement?.id, "guide-13-accessibilite-clavier-dans-la-fenêtre");
  assert.equal(menu.hidden, true);
  guide.close();
  await settle();

  // Guide : au début.
  button.click();
  await settle();
  menu.querySelector('[data-help="guide"]').click();
  await settle();
  assert.ok(guide.open);
  assert.equal(document.activeElement, document.getElementById("guide-content"));
  guide.close();
  await settle();

  // À propos : les Options, sur leur rubrique.
  button.click();
  await settle();
  menu.querySelector('[data-help="about"]').click();
  await settle();
  const settings = document.getElementById("settings");
  assert.ok(settings.open, "Options ouvertes");
  assert.equal(document.getElementById("tab-about").getAttribute("aria-selected"), "true");
  assert.equal(document.getElementById("panel-about").hidden, false);
  settings.close();
  await settle();
});

test("guide : recherche sans casse ni accents, résultats suivants et précédents, impression", async () => {
  await closeAll();
  const document = window.document;
  key(document.body, "F1");
  await settle();
  const dialog = document.getElementById("guide-dialog");
  assert.ok(dialog.open);
  const field = document.getElementById("guide-search");
  const count = document.getElementById("guide-count");
  assert.equal(field.value, "");
  assert.equal(count.textContent, "");
  // Pas de `role="status"` : lié au champ, il serait muet sous Linux (A31).
  assert.equal(count.getAttribute("aria-live"), "polite", "nombre de résultats annoncé");
  assert.equal(count.getAttribute("role"), null);
  assert.deepEqual(await audit(dialog), []);

  // Ctrl+F : le champ de recherche.
  key(document.getElementById("guide-content"), "f", { ctrlKey: true });
  assert.equal(document.activeElement, field);
  // « EMPREINTE » sans accent ni casse ; Entrée lance la recherche sans fermer la boîte.
  field.value = "EMPREINTE";
  key(field, "Enter");
  assert.ok(dialog.open, "Entrée ne ferme pas le guide");
  const hits = document.querySelectorAll("#guide-content mark.guide-hit");
  assert.ok(hits.length >= 5, `${hits.length} résultats`);
  assert.match(count.textContent, new RegExp(`^1 sur ${hits.length}$`));
  assert.equal(document.querySelectorAll("#guide-content mark.current").length, 1);
  assert.match(hits[0].textContent, /^empreinte$/i);
  key(field, "Enter");
  assert.match(count.textContent, /^2 sur /);
  assert.ok(hits[1].classList.contains("current"));
  key(field, "Enter", { shiftKey: true });
  assert.match(count.textContent, /^1 sur /);
  document.getElementById("guide-prev").click();
  assert.match(count.textContent, new RegExp(`^${hits.length} sur `), "en boucle");
  key(dialog, "F3");
  assert.match(count.textContent, /^1 sur /);
  // « deja » trouve « déjà ».
  field.value = "deja";
  key(field, "Enter");
  assert.ok(document.querySelector("#guide-content mark.guide-hit")?.textContent.includes("é"));
  // Rien de trouvé : dit, et les boutons sont inactifs.
  field.value = "zzqqxx";
  key(field, "Enter");
  assert.equal(count.textContent, "Aucun résultat");
  assert.equal(document.querySelectorAll("#guide-content mark").length, 0, "marques retirées");
  assert.ok(document.getElementById("guide-next").disabled);

  // Imprimer : une copie du guide, sans identifiants, par la fenêtre de l'application.
  const before = calls.length;
  document.getElementById("guide-print").click();
  await settle();
  assert.ok(calls.slice(before).includes("print_page"));
  const area = document.getElementById("print-area");
  assert.ok(area.querySelectorAll("section").length >= 10, "tout le guide");
  assert.equal(area.querySelectorAll("[id]").length, 0, "aucun identifiant en double");
  dialog.close();
  await settle();
  assert.equal(area.childNodes.length, 0, "copie retirée à la fermeture");

  // Rouvert : la recherche repart de zéro.
  key(document.body, "F1");
  await settle();
  assert.equal(field.value, "");
  assert.equal(count.textContent, "");
  dialog.close();
});

test("boîtes déplaçables : par le titre, par Alt+flèches, gardées à la réouverture", async () => {
  await closeAll();
  const document = window.document;
  // Chaque boîte a son titre pour poignée.
  for (const dialog of document.querySelectorAll("dialog")) {
    const title = document.getElementById(dialog.getAttribute("aria-labelledby"));
    assert.ok(title?.classList.contains("drag-handle"), dialog.id);
  }
  document.getElementById("tb-settings").click();
  await settle();
  const settings = document.getElementById("settings");
  assert.ok(settings.open);
  assert.equal(settings.dataset.offset, undefined, "au centre");
  // Au clavier, depuis n'importe quel élément de la boîte.
  const tab = document.getElementById("tab-general");
  tab.focus();
  key(tab, "ArrowRight", { altKey: true });
  assert.equal(settings.dataset.offset, "24 0");
  key(tab, "ArrowDown", { altKey: true });
  assert.equal(settings.dataset.offset, "24 24");
  assert.equal(document.activeElement, tab, "le focus ne bouge pas");
  // Alt+flèche vers le bas dans une liste déroulante : la liste, pas la boîte.
  const select = document.getElementById("pref-lang");
  select.focus();
  key(select, "ArrowDown", { altKey: true });
  assert.equal(settings.dataset.offset, "24 24");
  // Rouverte : à la même place.
  settings.close();
  await settle();
  document.getElementById("tb-settings").click();
  await settle();
  assert.equal(settings.dataset.offset, "24 24", "position gardée");
  // Alt+Début : au centre.
  key(document.getElementById("tab-general"), "Home", { altKey: true });
  assert.equal(settings.dataset.offset, undefined);
  // À la souris, par le titre.
  const title = document.getElementById("settings-title");
  // Comme un navigateur : un `PointerEvent` de la souris (identifiant 1), seul accepté par
  // `setPointerCapture` (jsdom 31).
  const pointer = (type, x, y) => title.dispatchEvent(new window.PointerEvent(type, { pointerId: 1, pointerType: "mouse", isPrimary: true, clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true }));
  pointer("pointerdown", 100, 100);
  pointer("pointermove", 160, 130);
  assert.equal(settings.dataset.offset, "60 30");
  pointer("pointerup", 160, 130);
  pointer("pointermove", 300, 300);
  assert.equal(settings.dataset.offset, "60 30", "plus rien après le relâchement");
  settings.close();
  await settle();
});

/// Les sections visées par « Raccourcis clavier » existent dans les deux copies du guide.
test("menu « Aide » : la section des raccourcis existe dans chaque langue", () => {
  for (const [langue, id] of [["fr", "guide-13-accessibilite-clavier-dans-la-fenêtre"], ["en", "guide-13-accessibility-keyboard-in-the-window"]]) {
    const html = readFileSync(new URL(`../src/guide/${langue}.html`, import.meta.url), "utf8");
    assert.ok(html.includes(`id="${id}"`), `${langue} : ${id}`);
  }
});

test("Options › BitTorrent : durée de partage, et « Partagé pendant » des Propriétés (F-20)", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  const original = { set: ENGINE["settings.set"], get: ENGINE["task.get"] };
  const sent = [];
  let refuse = false;
  ENGINE["settings.set"] = ({ values }) => {
    if (refuse) throw { code: "BAD_REQUEST", message: "refusé" };
    sent.push(values);
    return { values };
  };
  try {
    $("tb-settings").click();
    await settle();
    $("tab-torrent").click();
    await settle();
    const select = $("pref-seed-time");
    assert.deepEqual([...select.options].map((o) => o.textContent),
      ["Ne pas partager", "1 h", "6 h", "1 j", "3 j", "7 j", "Sans limite de durée"]);
    assert.equal(select.value, "none", "sans limite par défaut");
    const choose = async (value) => {
      select.value = value;
      select.dispatchEvent(new window.Event("change", { bubbles: true }));
      await settle();
    };
    await choose("21600");
    await choose("0");
    assert.deepEqual(sent, [{ "torrent.seedLimitS": 21600 }, { "torrent.seedLimitS": 0 }]);
    assert.equal(select.value, "0");
    // Refusée : le choix revient à la valeur du moteur.
    refuse = true;
    await choose("3600");
    assert.equal(select.value, "0");
    refuse = false;
    // Durée réglée ailleurs : montrée à sa place parmi les autres.
    ENGINE["settings.set"] = () => ({ values: { "torrent.seedLimitS": 5400 } });
    await choose("3600");
    assert.equal(select.value, "5400");
    assert.deepEqual([...select.options].slice(1, 4).map((o) => o.textContent), ["1 h", "1 h 30 min", "6 h"]);
    assert.deepEqual(await audit($("settings")), []);
    ENGINE["settings.set"] = ({ values }) => ({ values });
    await choose("none");
    assert.equal(select.value, "none");

    await closeAll();
    let seededS = 5400;
    const open = async (id) => {
      row(id).firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
      await settle();
    };
    ENGINE["task.get"] = (params) => ({ ...original.get(params), seededS });
    await open("partage");
    assert.equal($("f-seeded").hidden, false);
    assert.equal($("d-seeded").textContent, "1 h 30 min");
    await closeAll();
    seededS = 0;
    await open("partage");
    assert.equal($("f-seeded").hidden, true, "rien partagé encore");
  } finally {
    ENGINE["settings.set"] = original.set;
    ENGINE["task.get"] = original.get;
    if (!original.set) delete ENGINE["settings.set"];
    await closeAll();
  }
});

test("Options, chaque rubrique", async () => {
  await closeAll();
  window.document.getElementById("tb-settings").click();
  await settle();
  const settings = window.document.getElementById("settings");
  assert.ok(settings.open, "Options ouvertes");
  const tabs = [...settings.querySelectorAll('[role="tab"]')].filter((tab) => !tab.hidden && !tab.classList.contains("lacks"));
  assert.ok(tabs.length >= 8, tabs.map((tab) => tab.id).join(", "));
  for (const tab of tabs) {
    tab.click();
    await settle();
    assert.equal(tab.getAttribute("aria-selected"), "true", tab.id);
    assert.deepEqual(await audit(settings), [], tab.id);
  }
});

test("Options › Général : « Ouvrir le dossier des extensions », et son refus dit dans la boîte", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-settings").click();
  await settle();
  const settings = document.getElementById("settings");
  document.getElementById("tab-general").click();
  await settle();
  const section = document.getElementById("extensions-section");
  assert.ok(!section.classList.contains("lacks"), "rubrique montrée : dossier installé");
  const button = document.getElementById("open-extensions");
  assert.match(described(button), /README\.txt/);
  calls.length = 0;
  button.click();
  await settle();
  assert.deepEqual(calls, ["open_extensions"]);
  extensionsGone = true;
  try {
    button.click();
    await settle();
    assertAlertIn(settings, /dossier des extensions introuvable/);
  } finally {
    extensionsGone = false;
  }
});

test("Options › Général, « Navigateurs » : Firefox et Edge installés d'ici, Edge aussi à la main, étapes dites, refus dans la boîte", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-settings").click();
  await settle();
  const settings = document.getElementById("settings");
  const items = [...document.querySelectorAll("#browsers li")];
  assert.deepEqual(items.map((li) => li.querySelector("span").textContent), [
    "Firefox : Trouvé sur cet ordinateur", "Microsoft Edge : Trouvé sur cet ordinateur", "Google Chrome : Non trouvé",
  ]);
  const buttons = [...document.querySelectorAll("#browsers button")];
  assert.deepEqual(buttons.map((b) => b.getAttribute("aria-label")), [
    "Installer l'extension : Firefox", "Installer l'extension : Microsoft Edge", "Installer à la main : Microsoft Edge",
  ], "navigateur absent : rien à installer");
  const status = document.getElementById("browsers-status");
  const press = async (button) => {
    calls.length = 0;
    button.click();
    await settle();
    await new Promise((done) => window.requestAnimationFrame(done));
    return [...calls];
  };
  assert.deepEqual(await press(buttons[0]), ["install_extension"]);
  assert.match(status.textContent, /Firefox s'ouvre : confirmez/);
  assert.deepEqual(installs, ["firefox"]);
  assert.deepEqual(await press(buttons[1]), ["install_extension"]);
  assert.deepEqual(installs, ["firefox", "edge"]);
  assert.match(status.textContent, /Edge s'ouvre sur la page de l'extension/);
  assert.deepEqual(await press(buttons[2]), ["open_extensions"]);
  assert.match(status.textContent, /Dossier ouvert\. Dans Edge, ouvrez edge:\/\/extensions/);
  assert.deepEqual(await audit(settings), []);
  extensionsGone = true;
  try {
    await press(buttons[0]);
    assertAlertIn(settings, /dossier des extensions introuvable/);
    assert.equal(status.textContent, "", "pas d'étapes après un refus");
  } finally {
    extensionsGone = false;
  }
});

for (const [button, dialog] of [["tb-add", "add-dialog"], ["tb-history", "history-dialog"], ["tb-schedule", "schedule-dialog"]]) {
  test(`boîte ${dialog} ouverte par la barre d'outils`, async () => {
    await closeAll();
    window.document.getElementById(button).click();
    await settle();
    const box = window.document.getElementById(dialog);
    assert.ok(box.open, `${dialog} ouverte`);
    assert.deepEqual(await audit(box), []);
  });
}

// Une boîte modale rend le reste de la page inerte : un message hors d'elle n'est pas lu
// (essai NVDA du 2026-11-18, ajout refusé muet). Il doit être dans la boîte au premier plan.
/** Description d'un champ, telle que la lit un lecteur d'écran (`aria-describedby`). */
function described(field) {
  return (field.getAttribute("aria-describedby") ?? "").split(/\s+/).filter(Boolean)
    .map((id) => {
      const box = window.document.getElementById(id);
      // WebKitGTK en rend une description vide (A31).
      assert.ok(!["alert", "status"].includes(box?.getAttribute("role")), `${id} : lié, mais muet sous Linux`);
      return box?.textContent.trim() ?? "";
    }).join(" ");
}

/// Attend une annonce dite à part (`announceLater`, 0,9 s) : jusqu'à 5 s, sur une machine
/// chargée ; `expected` : texte exact ou expression.
async function heard(read, expected) {
  const ok = () => (expected instanceof RegExp ? expected.test(read()) : read() === expected);
  for (let i = 0; i < 100 && !ok(); i += 1) await new Promise((resolve) => setTimeout(resolve, 50));
  if (expected instanceof RegExp) assert.match(read(), expected);
  else assert.equal(read(), expected);
}

function assertAlertIn(dialog, pattern) {
  const document = window.document;
  assert.equal(document.getElementById("error").hidden, true, "bandeau de la fenêtre, inerte derrière la boîte");
  const alerts = [...dialog.querySelectorAll('[role="alert"]')].filter((el) => !el.hidden && el.textContent.trim());
  assert.equal(alerts.length, 1, dialog.innerHTML.slice(-300));
  assert.match(alerts[0].textContent, pattern);
}

test("boîte d'ajout : un ajout refusé est annoncé dans la boîte rouverte, le curseur dans le champ", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-add").click();
  await settle();
  const box = document.getElementById("add-dialog");
  let closes = 0;
  box.addEventListener("close", () => { closes += 1; }, { once: true });
  const urls = document.getElementById("urls");
  urls.value = "pas-une-adresse";
  // Une alerte seule est coupée par l'annonce du focus (essai NVDA) : le champ porte déjà
  // l'erreur quand il le prend, et le lecteur d'écran la lit avec lui.
  const heard = [];
  const onFocus = () => heard.push(described(urls));
  urls.addEventListener("focus", onFocus);
  const start = document.getElementById("add-start");
  start.focus();
  start.click();
  await settle();
  urls.removeEventListener("focus", onFocus);
  // Refermée puis rouverte, elle était relue en entier, le message en dernier (essai NVDA).
  assert.ok(box.open, "boîte restée ouverte");
  assert.equal(closes, 0, "jamais fermée");
  assertAlertIn(box, /refusé.*adresse invalide/);
  assert.equal(document.activeElement?.id, "urls");
  assert.ok(heard.length > 0 && heard.every((text) => /refusé.*adresse invalide/.test(text)), heard.join(" | "));
  assert.equal(urls.getAttribute("aria-invalid"), "true");
  assert.deepEqual(await audit(box), []);
  // Fermée, elle oublie le message.
  box.close("cancel");
  await settle();
  assert.equal([...box.querySelectorAll('[role="alert"]')].filter((el) => !el.hidden).length, 0);
  assert.equal(urls.hasAttribute("aria-invalid"), false);
  assert.equal(described(urls), "");
  urls.value = "";
});

// Audit W11 : moteur perdu, « Démarrer » garde la boîte ouverte, la saisie et le dit.
test("boîte d'ajout : moteur perdu, la boîte reste ouverte et le dit", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-add").click();
  await settle();
  const box = document.getElementById("add-dialog");
  const urls = document.getElementById("urls");
  urls.value = "https://exemple.org/garde.iso";
  listeners.engine({ payload: { kind: "status", state: "down", message: "moteur injoignable" } });
  await settle();
  const before = calls.length;
  document.getElementById("add-start").click();
  await settle();
  assert.ok(box.open, "boîte restée ouverte");
  assert.equal(urls.value, "https://exemple.org/garde.iso", "saisie gardée");
  assertAlertIn(box, /moteur ne répond pas/);
  assert.ok(!calls.slice(before).includes("task.add"));
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl"], scope: "admin" } } });
  await settle();
  box.close("cancel");
  await settle();
});

test("jeton « Ajouter seulement » : un ajout se voit, avec son heure (la liste n'est pas montrée)", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  const up = (scope) => listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl"], scope } } });
  const plain = ENGINE["task.add"];
  const adds = [];
  ENGINE["task.add"] = (params) => { adds.push(params); return { taskId: "neuve" }; };
  try {
    up("add");
    await settle();
    const line = $("add-only-status");
    assert.equal(line.hidden, false, "zone d'annonce présente d'avance");
    assert.equal(line.textContent, "");
    assert.equal($("empty-add-only").hidden, false);
    $("tb-add").click();
    await settle();
    $("urls").value = "https://exemple.org/a.iso\nhttps://exemple.org/b.iso";
    $("add-dialog").querySelector('button[value="start"]').click();
    await settle();
    await settle();
    assert.equal(adds.length, 2);
    assert.ok(!$("add-dialog").open);
    assert.match(line.textContent, /^\d.* : 2 téléchargement\(s\) ajouté\(s\)\.$/);
    assert.deepEqual(await audit(document.querySelector("main")), []);
  } finally {
    if (plain) ENGINE["task.add"] = plain; else delete ENGINE["task.add"];
    up("admin");
    await settle();
  }
  assert.equal($("add-only-status").hidden, true, "une portée qui lit a la liste");
});

test("boîte d'ajout : un ajout accepté la ferme et rend le focus à la barre d'outils", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-add").click();
  await settle();
  const box = document.getElementById("add-dialog");
  document.getElementById("urls").value = "https://exemple.org/essai.iso";
  const before = calls.filter((c) => c === "task.add").length;
  document.getElementById("add-start").click();
  await settle();
  assert.equal(calls.filter((c) => c === "task.add").length, before + 1);
  assert.equal(box.open, false, "boîte fermée");
  assert.equal(document.activeElement?.id, "tb-add");
  assert.equal(document.getElementById("error").hidden, true);
});

test("Propriétés : erreur et annonce dans la boîte", async () => {
  await closeAll();
  const document = window.document;
  row("pause").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
  await settle();
  const details = document.getElementById("details");
  const input = document.getElementById("d-checksum-input");
  const note = described(input);
  input.value = "pas-une-empreinte";
  document.getElementById("d-checksum-apply").focus();
  document.getElementById("d-checksum-apply").click();
  await settle();
  assertAlertIn(details, /Empreinte illisible/);
  assert.equal(document.activeElement?.id, "d-checksum-input");
  assert.match(described(input), /Empreinte illisible/, "erreur lue avec le champ");
  assert.equal(input.getAttribute("aria-invalid"), "true");
  input.value = "";
  document.getElementById("d-checksum-apply").click();
  await settle();
  assert.equal([...details.querySelectorAll('[role="alert"]')].filter((el) => !el.hidden).length, 0, "erreur effacée");
  assert.equal(input.hasAttribute("aria-invalid"), false);
  assert.equal(described(input), note, "description d'origine rendue");
  const status = details.querySelector('[aria-live="polite"][data-live]');
  assert.match(status?.textContent ?? "", /Empreinte retirée/);
  assert.doesNotMatch(document.getElementById("announce").textContent, /Empreinte/, "annonce de la fenêtre, inerte derrière la boîte");
});

test("mises à jour : « Rechercher maintenant », la version proposée, notes en texte, installation", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-settings").click();
  await settle();
  const section = document.getElementById("updates-section");
  assert.equal(section.classList.contains("lacks"), false, "rubrique visible : cette installation se met à jour");
  document.getElementById("update-check-now").click();
  await settle();
  const dialog = document.getElementById("update-dialog");
  assert.ok(dialog.open, "version proposée par-dessus les Options");
  assert.match(document.getElementById("update-text").textContent, /0\.2\.0.*0\.1\.0/);
  const notes = document.getElementById("update-notes");
  assert.match(notes.textContent, /<img src=x/, "notes montrées telles quelles");
  assert.equal(dialog.querySelector("img"), null, "rien d'interprété comme du HTML");
  assert.equal(globalThis.piege, undefined);
  assert.equal(document.getElementById("update-install").hidden, false);
  assert.equal(document.activeElement?.id, "update-install");
  assert.deepEqual(await audit(dialog), []);
  document.getElementById("update-install").click();
  await settle();
  assert.equal(UPDATE.installs, 1, "installation demandée à l'hôte");
  assert.equal(document.getElementById("update-progress-row").hidden, false);
  listeners["update-progress"]({ payload: { done: 512, total: 1024 } });
  assert.equal(document.getElementById("update-progress").value, 512);
  dialog.close("later");
  await settle();
  assert.ok(document.getElementById("settings").open, "les Options restent ouvertes");
});

test("mises à jour : à jour, l'état le dit dans la rubrique", async () => {
  await closeAll();
  const document = window.document;
  UPDATE.next = null;
  try {
    document.getElementById("tb-settings").click();
    await settle();
    document.getElementById("update-check-now").click();
    await settle();
    assert.equal(document.getElementById("update-dialog").open, false);
    assert.match(document.getElementById("update-state").textContent, /à jour \(version 0\.1\.0\)/);
  } finally {
    UPDATE.next = FOUND;
  }
});

test("mises à jour : paquet .deb, la version signalée avec sa page, sans installation", async () => {
  await closeAll();
  const document = window.document;
  UPDATE.status.kind = "notify";
  try {
    // Trouvée par la recherche de fond, aucune boîte ouverte.
    listeners["update-available"]({ payload: FOUND });
    await settle();
    const dialog = document.getElementById("update-dialog");
    assert.ok(dialog.open);
    assert.equal(document.getElementById("update-install").hidden, true, "pas d'installation pour un .deb");
    assert.equal(document.getElementById("update-page-note").hidden, false);
    assert.equal(document.activeElement?.id, "update-page");
    document.getElementById("update-page").click();
    await settle();
    assert.deepEqual(UPDATE.pages, ["0.2.0"]);
    dialog.close("later");
  } finally {
    UPDATE.status.kind = "install";
  }
});

test("mises à jour : trouvée pendant qu'une autre boîte est ouverte, proposée à sa fermeture", async () => {
  await closeAll();
  const document = window.document;
  row("pause").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
  await settle();
  listeners["update-available"]({ payload: FOUND });
  await settle();
  const dialog = document.getElementById("update-dialog");
  assert.equal(dialog.open, false, "pas par-dessus les Propriétés");
  document.getElementById("details").close();
  await settle();
  assert.ok(dialog.open, "proposée à la fermeture");
  dialog.close("later");
});

test("guide de l'utilisateur : F1, le fragment de la langue, liens internes qui donnent le focus", async () => {
  await closeAll();
  const document = window.document;
  key(document.body, "F1");
  await settle();
  const dialog = document.getElementById("guide-dialog");
  assert.ok(dialog.open, "guide ouvert par F1");
  const content = document.getElementById("guide-content");
  assert.equal(content.dataset.lang, "fr");
  assert.equal(document.activeElement, content, "focus dans le guide, au début");
  assert.ok(content.querySelectorAll("section").length >= 10);
  assert.equal(content.querySelector("script"), null);
  // Le sommaire (première section) mène aux autres : le titre visé prend le focus.
  const link = content.querySelector('a[href="#guide-07-organisation"]');
  assert.ok(link, "lien du sommaire vers Organisation");
  link.click();
  assert.equal(document.activeElement?.id, "guide-07-organisation");
  const anchor = content.querySelector('a[href="#guide-07-organisation-règles-de-rangement"]');
  anchor.click();
  assert.equal(document.activeElement?.id, "guide-07-organisation-règles-de-rangement");
  assert.equal(window.location.hash, "", "l'adresse de la page ne change pas");
  assert.deepEqual(await audit(dialog), []);
  dialog.close();
  await settle();
  // Aussi depuis Options, À propos.
  document.getElementById("tb-settings").click();
  await settle();
  document.getElementById("guide-open").click();
  await settle();
  assert.ok(dialog.open, "guide ouvert depuis les Options");
  dialog.close();
});

test("action de fin annoncée pendant qu'une boîte est ouverte : dite dans la boîte", async () => {
  await closeAll();
  const document = window.document;
  document.getElementById("tb-add").click();
  await settle();
  notify("engine.endAction", { pending: { action: "sleep", queueId: "default", at: NOW + 60_000 } });
  try {
    await settle();
    assert.equal(document.getElementById("end-action").hidden, false, "bandeau de la fenêtre");
    const status = document.getElementById("add-dialog").querySelector('[aria-live="polite"][data-live]');
    assert.match(status?.textContent ?? "", /Mise en veille/);
  } finally {
    // Sinon le décompte du bandeau tient Node en vie.
    notify("engine.endAction", { pending: null });
    await settle();
  }
  assert.equal(document.getElementById("end-action").hidden, true);
});

test("clavier : Entrée ouvre les Propriétés, le focus y entre puis revient à la ligne", async () => {
  await closeAll();
  const body = window.document.querySelector("#grid tbody");
  row("pause").focus();
  key(body, "Home");
  key(body, "ArrowDown");
  key(body, "ArrowDown");
  await settle();
  const third = body.rows[2].dataset.taskId;
  assert.equal(window.document.activeElement?.dataset.taskId, third, "flèches : la ligne suivante prend le focus");
  key(body, "Enter");
  await settle();
  const details = window.document.getElementById("details");
  assert.ok(details.open);
  assert.ok(details.contains(window.document.activeElement), `focus dans les Propriétés : ${window.document.activeElement?.outerHTML.slice(0, 80)}`);
  details.close();
  await settle();
  assert.equal(window.document.activeElement?.dataset.taskId, third, "focus rendu à la ligne");
});

test("clavier : Échap ferme le menu et rend le focus à la ligne", async () => {
  await closeAll();
  const body = window.document.querySelector("#grid tbody");
  row("fini").focus();
  key(body, "F10", { shiftKey: true });
  await settle();
  const menu = window.document.getElementById("menu");
  assert.equal(menu.hidden, false);
  key(window.document.activeElement, "ArrowDown");
  assert.equal(window.document.activeElement?.getAttribute("role"), "menuitem");
  key(window.document.activeElement, "Escape");
  await settle();
  assert.equal(menu.hidden, true, "menu fermé");
  assert.equal(window.document.activeElement?.dataset.taskId, "fini", "focus rendu à la ligne");
});

test("chaque élément qui prend le focus a un nom", () => {
  const focusable = [...window.document.querySelectorAll("button, input, select, textarea, [tabindex]")]
    .filter((el) => el.tabIndex >= 0 && !el.closest("[hidden], .lacks, dialog:not([open])") && !el.disabled);
  assert.ok(focusable.length > 10);
  const nameless = focusable.filter((el) => {
    const labelled = el.getAttribute("aria-labelledby")?.split(/\s+/).map((id) => window.document.getElementById(id)?.textContent.trim()).join("");
    return !(el.getAttribute("aria-label") || labelled || el.labels?.length || el.textContent.trim() || el.title);
  });
  assert.deepEqual(nameless.map((el) => el.outerHTML.slice(0, 100)), []);
});

test("exploration d'un site : modèle, avancement, colonnes, arborescence, arrêt", async () => {
  await closeAll();
  const document = window.document;
  const crawls = [];
  const cancels = [];
  const batches = [];
  let ending = "done";
  ENGINE["linkscan.crawl"] = (params) => {
    crawls.push(params);
    return { crawlId: `crawl-${crawls.length}` };
  };
  ENGINE["linkscan.crawlResult"] = ({ crawlId }) => ({
    crawlId, state: ending, stop: ending === "done" ? "maxPages" : undefined, pagesRead: 3, pagesQueued: 0,
    bytesRead: 10, pageUrl: "https://exemple.org/",
    links: [
      { url: "https://exemple.org/docs/a.pdf", name: "a.pdf", ext: "pdf", kind: "file", depth: 2, foundOn: "https://exemple.org/docs/", sitePath: "exemple.org/docs" },
      { url: "https://exemple.org/p.html", name: "p.html", ext: "html", kind: "page", depth: 1, foundOn: "https://exemple.org/", sitePath: "exemple.org", visit: "robots" },
    ],
  });
  ENGINE["linkscan.cancel"] = ({ crawlId }) => {
    cancels.push(crawlId);
    return { crawlId, state: "cancelled", pagesRead: 1, pagesQueued: 0, links: 2, bytesRead: 0 };
  };
  ENGINE["linkscan.probe"] = ({ urls }) => ({ items: urls.map((url) => ({ url, size: 1000, name: "x", kind: null })) });
  ENGINE["task.addBatch"] = ({ items }) => {
    batches.push(items);
    return { tasks: items.map((_, index) => ({ index, taskId: `t${index}` })), errors: [] };
  };
  const progress = (crawlId, params) => listeners.engine({ payload: { kind: "message", message: {
    method: "linkscan.progress", params: { rev, crawlId, pagesQueued: 0, bytesRead: 0, ...params } } } });
  const $ = (id) => document.getElementById(id);
  try {
    $("tb-links").click();
    await settle();
    assert.ok($("links-dialog").open);
    assert.equal($("l-crawl-box").hidden, false);
    assert.deepEqual(await audit($("links-dialog")), []);

    // Un modèle : exploration cochée, profondeur et extensions remplies ; changé à la main,
    // le modèle redevient « Personnalisé ».
    $("l-template").value = "documents";
    $("l-template").dispatchEvent(new window.Event("change"));
    assert.equal($("l-crawl").checked, true);
    assert.equal($("l-depth").value, "1");
    assert.match($("l-ext").value, /\bpdf\b/);
    $("l-depth").value = "3";
    $("l-depth").dispatchEvent(new window.Event("input"));
    assert.equal($("l-template").value, "");
    $("l-depth").value = "1";
    $("l-depth").dispatchEvent(new window.Event("input"));
    assert.equal($("l-template").value, "documents");

    // Un texte : l'exploration demande une page.
    $("l-source").value = "voir https://exemple.org/a.zip et https://exemple.org/b.zip";
    $("l-scan").click();
    await settle();
    assert.equal(crawls.length, 0);
    assert.match($("l-error").textContent, /adresse d'une page/);
    // Une profondeur hors des bornes : refusée, liée au champ.
    $("l-source").value = "https://exemple.org/";
    $("l-depth").value = "9";
    $("l-scan").click();
    await settle();
    assert.equal(crawls.length, 0);
    assert.equal(document.activeElement, $("l-depth"));
    assert.equal($("l-depth").getAttribute("aria-invalid"), "true");
    $("l-depth").value = "1";

    // Une page : lancée avec les réglages ; l'avancement s'affiche, la fin remplit le tableau.
    $("l-scan").click();
    await settle();
    assert.deepEqual(crawls[0], {
      pageUrl: "https://exemple.org/", depth: 1, maxPages: 200,
      exclude: "(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]", sameFolder: false, ignoreRobots: false,
    });
    assert.equal($("l-crawling").hidden, false);
    assert.equal($("l-scan").disabled, true);
    progress("autre", { state: "running", pagesRead: 9, links: 9 });
    progress("crawl-1", { state: "running", pagesRead: 2, links: 5, pagesQueued: 3 });
    assert.equal($("l-progress").textContent, "2 page(s) lue(s), 3 en attente, 5 lien(s) trouvé(s)");
    progress("crawl-1", { state: "done", pagesRead: 3, links: 2, stop: "maxPages" });
    await settle();
    assert.equal($("l-crawling").hidden, true);
    assert.equal($("l-scan").disabled, false);
    assert.match($("l-status").textContent, /^2 lien\(s\) trouvé\(s\) en explorant https:\/\/exemple\.org\/ \(3 page\(s\) lue\(s\)\)\. Limite de pages/);
    const table = $("l-links");
    assert.ok(table.classList.contains("crawled"));
    let rows = [...table.tBodies[0].rows];
    assert.equal(rows.length, 1, "filtre des documents : la page est masquée");
    assert.equal(rows[0].cells[4].textContent, "2");
    assert.equal(rows[0].cells[5].textContent, "https://exemple.org/docs/");
    // Les pages montrées disent ce qu'il en est advenu.
    $("l-ext").value = "";
    $("l-ext").dispatchEvent(new window.Event("input"));
    $("l-all").checked = true;
    $("l-all").dispatchEvent(new window.Event("change"));
    rows = [...table.tBodies[0].rows];
    assert.equal(rows[1].cells[4].textContent, "1 (non lue : robots.txt)");
    $("l-all").checked = false;
    $("l-all").dispatchEvent(new window.Event("change"));

    // Arborescence du site : le sous-dossier de chaque lien.
    assert.equal($("l-tree-box").hidden, false);
    $("l-tree").checked = true;
    $("l-start").click();
    await settle();
    assert.equal(batches.length, 1, calls.slice(-5).join(", "));
    assert.equal(batches[0][0].subDir, "exemple.org/docs");
    assert.equal($("links-dialog").open, false);

    // « Arrêter l'exploration » : ce qui a été trouvé est gardé.
    ending = "cancelled";
    $("tb-links").click();
    await settle();
    $("l-source").value = "https://exemple.org/";
    $("l-crawl").checked = true;
    $("l-scan").click();
    await settle();
    $("l-stop").focus();
    $("l-stop").click();
    await settle();
    assert.deepEqual(cancels, ["crawl-2"]);
    assert.match($("l-status").textContent, /^Exploration arrêtée : 2 lien\(s\)/);
    assert.equal($("l-crawling").hidden, true);
    assert.equal(document.activeElement, $("l-scan"), "focus rendu à « Analyser »");

    // Fermer la boîte pendant une exploration l'arrête.
    $("l-scan").click();
    await settle();
    $("links-dialog").close();
    await settle();
    assert.deepEqual(cancels, ["crawl-2", "crawl-3"]);
    assert.equal($("l-crawling").hidden, true);
  } finally {
    for (const m of ["linkscan.crawl", "linkscan.crawlResult", "linkscan.cancel", "linkscan.probe", "task.addBatch"]) delete ENGINE[m];
    $("l-crawl").checked = false;
    await closeAll();
  }
});

test("copie d'un site : case de la boîte « Liens », ligne, Propriétés, Ouvrir", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  // Un moteur qui sait copier un site (capacité `site`).
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site"], scope: "admin" } } });
  await settle();
  // La page a relu l'instantané du faux moteur, à la révision 1.
  rev = 1;
  const adds = [];
  const plain = { add: ENGINE["task.add"], get: ENGINE["task.get"] };
  ENGINE["linkscan.crawl"] = () => ({ crawlId: "crawl-site" });
  ENGINE["linkscan.crawlResult"] = ({ crawlId }) => ({
    crawlId, state: "done", stop: "finished", pagesRead: 2, pagesQueued: 0, bytesRead: 10, pageUrl: "https://exemple.org/",
    links: [
      { url: "https://exemple.org/docs/a.pdf", name: "a.pdf", ext: "pdf", kind: "file", depth: 1, foundOn: "https://exemple.org/", sitePath: "exemple.org/docs" },
      { url: "https://exemple.org/p.html", name: "p.html", ext: "html", kind: "page", depth: 1, foundOn: "https://exemple.org/", sitePath: "exemple.org" },
      { url: "magnet:?xt=urn:btih:abc", name: "abc", ext: null, kind: "magnet", depth: 1, foundOn: "https://exemple.org/", sitePath: "" },
    ],
  });
  ENGINE["linkscan.probe"] = ({ urls }) => ({ items: urls.map((url) => ({ url, size: 1000, name: "x", kind: null })) });
  ENGINE["task.add"] = (params) => {
    adds.push(params);
    return { taskId: "copie" };
  };
  try {
    $("tb-links").click();
    await settle();
    $("l-source").value = "https://exemple.org/";
    $("l-crawl").checked = true;
    $("l-depth").value = "2";
    $("l-scan").click();
    await settle();
    listeners.engine({ payload: { kind: "message", message: { method: "linkscan.progress", params: {
      rev, crawlId: "crawl-site", state: "done", pagesRead: 2, pagesQueued: 0, links: 3, bytesRead: 10, stop: "finished" } } } });
    await settle();
    assert.equal($("l-site-box").hidden, false);
    assert.equal($("l-tree").disabled, false);
    $("l-site").checked = true;
    $("l-site").dispatchEvent(new window.Event("change"));
    assert.equal($("l-tree").disabled, true, "la copie garde toujours l'arborescence");
    assert.deepEqual(await audit($("links-dialog")), []);
    // Sans fichier coché, la copie se fait quand même.
    $("l-all").checked = true;
    $("l-all").dispatchEvent(new window.Event("change"));
    $("l-check-none").click();
    assert.equal($("l-start").disabled, false);
    $("l-check-all").click();
    // Les réglages de l'exploration lancée, même changés depuis ; ni page ni lien magnet.
    $("l-depth").value = "5";
    $("l-later").click();
    await settle();
    assert.deepEqual(adds, [{
      site: {
        pageUrl: "https://exemple.org/", depth: 2, maxPages: 200,
        exclude: "(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]", sameFolder: false, ignoreRobots: false,
        files: ["https://exemple.org/docs/a.pdf"],
      },
      startPaused: true,
    }]);
    assert.equal($("links-dialog").open, false);
    assert.equal($("l-site").checked, false);
    assert.equal($("l-tree").disabled, false);

    // La ligne : « Site : … », ses éléments au lieu d'un pourcentage.
    const copy = task("copie", "active", {
      kind: "site", displayName: "exemple.org", fileName: "exemple.org", totalBytes: null, doneBytes: 3000,
    });
    notify("task.added", { task: copy });
    await settle();
    listeners.engine({ payload: { kind: "message", message: { method: "task.progress", params: { rev, items: [{
      taskId: "copie", doneBytes: 4000, totalBytes: null, bps: 100, connections: 0, etaS: null,
      site: { pages: 3, resources: 7, files: 0, failed: 1, ignored: 5, queued: 2 } }] } } } });
    await settle();
    assert.equal(row("copie").querySelector(".name .text").textContent, "Site : exemple.org");
    assert.equal(row("copie").querySelector(".pct").textContent, "10 téléchargée(s), 1 échec(s), 5 ignorée(s)");
    assert.equal(row("copie").querySelector(".pct").title, "10 téléchargée(s), 1 échec(s), 5 ignorée(s)");

    // Finie : Propriétés de la copie, éléments en échec, « Ouvrir » vers la page de départ.
    const site = {
      pageUrl: "https://exemple.org/", startPath: "exemple.org/index.html", depth: 2, maxPages: 200,
      maxBytes: 1024 * MIB, exclude: "", sameFolder: true, ignoreRobots: false, stop: "maxPages",
      pages: 3, resources: 7, files: 1, failed: 1, ignored: 6, skipped: 4, queued: 0,
      items: [
        { url: "https://exemple.org/", kind: "page", state: "done", path: "exemple.org/index.html", size: 100, error: null },
        { url: "https://exemple.org/manque.png", kind: "resource", state: "failed", path: null, size: null, error: "HTTP_STATUS" },
        { url: "https://exemple.org/LISEZMOI", kind: "page", state: "ignored", path: null, size: null, error: "NOT_HTML" },
        { url: "https://ailleurs.org/", kind: "page", state: "ignored", path: null, size: null, error: "OFFSITE" },
        { url: "https://exemple.org/p.html", kind: "page", state: "skipped", path: null, size: null, error: null },
      ],
    };
    ENGINE["task.get"] = ({ taskId }) => taskId === "copie"
      ? { ...copy, state: "completed", finishedAt: NOW, doneBytes: 5000, totalBytes: 5000, site }
      : plain.get({ taskId });
    notify("task.stateChanged", { taskId: "copie", from: "active", to: "completed" });
    await settle();
    row("copie").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.ok($("details").open);
    assert.equal($("d-site-section").hidden, false);
    assert.equal($("d-name").textContent, "exemple.org", "le dossier de la copie");
    assert.notEqual($("d-size").textContent, "inconnue");
    assert.equal($("d-site-page").textContent, "https://exemple.org/");
    assert.equal($("d-site-start").textContent, "exemple.org/index.html");
    assert.match($("d-site-settings").textContent, /^profondeur 2, 200 pages au plus, .* au plus, sous le dossier de départ$/);
    assert.equal($("d-site-counts").textContent, "11 (3 page(s), 7 ressource(s), 1 fichier(s))");
    assert.equal($("d-site-failed-count").textContent, "1");
    assert.equal($("d-site-ignored-count").textContent, "6");
    assert.equal($("d-site-stop").textContent, "arrêtée : limite de pages atteinte");
    const failed = [...$("d-site-failed").tBodies[0].rows].map((r) => [...r.cells].map((c) => c.textContent));
    assert.deepEqual(failed, [["https://exemple.org/manque.png", "refusé par le serveur"]]);
    // Laissés en ligne par choix : à part des échecs techniques, avec leur raison.
    assert.equal($("d-site-ignored-box").hidden, false);
    const ignored = [...$("d-site-ignored").tBodies[0].rows].map((r) => [...r.cells].map((c) => c.textContent));
    assert.deepEqual(ignored, [
      ["https://exemple.org/LISEZMOI", "pas une page web"],
      ["https://ailleurs.org/", "autre site"],
      ["https://exemple.org/p.html", "limite atteinte"],
    ]);
    assert.equal($("d-open").hidden, false);
    assert.deepEqual(await audit($("details")), []);
    const before = calls.length;
    $("d-open").click();
    await settle();
    assert.ok(calls.slice(before).includes("open_site"), calls.slice(before).join(", "));
    assert.ok(!calls.slice(before).includes("open_file"));
  } finally {
    for (const m of ["linkscan.crawl", "linkscan.crawlResult", "linkscan.probe"]) delete ENGINE[m];
    ENGINE["task.add"] = plain.add;
    ENGINE["task.get"] = plain.get;
    $("l-crawl").checked = false;
    $("l-all").checked = false;
    $("l-depth").value = "1";
    await closeAll();
    notify("task.removed", { taskId: "copie" });
    await settle();
  }
});

test("projets : boîte « Projets », « Enregistrer comme projet… », « Modifier », ligne « Fichiers : … »", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site", "projects"], scope: "admin" } } });
  await settle();
  rev = 1;
  const sent = [];
  for (const method of ["project.set", "project.run", "project.delete"]) {
    ENGINE[method] = (params) => {
      sent.push([method, params]);
      if (method === "project.set") return { projectId: params.projectId ?? "neuf" };
      return method === "project.run" ? { taskId: "projtache" } : {};
    };
  }
  const docs = {
    projectId: "p1", name: "Docs", pageUrl: "https://exemple.org/docs/", depth: 2, maxPages: 200, maxBytes: 1024 * MIB,
    exclude: null, sameFolder: false, ignoreRobots: false,
    filters: { extensions: ["pdf"], regex: null, minSize: MIB, maxSize: null },
    copySite: false, keepTree: true, destDir: "/home/essai/Docs", queueId: null,
    schedule: { time: "03:30", days: [1, 2, 3, 4, 5] }, nextRunAt: NOW + 3600_000,
    taskId: "projtache", lastRunAt: NOW - 60_000, lastSkippedAt: null, publicOnly: false,
  };
  try {
    assert.equal($("tb-projects").hidden, false);
    notify("project.updated", { projectId: "p1", project: docs });
    notify("task.added", { task: task("projtache", "completed", { kind: "site", displayName: "exemple.org", fileName: "exemple.org", totalBytes: null }) });
    await settle();
    // Fichiers seuls d'un projet : le nom de la ligne le dit, avant tout avancement.
    assert.equal(row("projtache").querySelector(".name .text").textContent, "Fichiers : exemple.org");

    $("tb-projects").click();
    await settle();
    assert.ok($("projects-dialog").open);
    assert.equal($("pj-box").hidden, false);
    const cells = [...$("pj-table").tBodies[0].rows[0].cells].map((c) => c.textContent);
    assert.equal(cells[0], "Docs");
    assert.equal(cells[1], "https://exemple.org/docs/");
    assert.match(cells[2], / à 03:30$/);
    assert.match(cells[4], /Terminé/);
    assert.deepEqual(await audit($("projects-dialog")), []);

    // « Lancer » : la copie du projet.
    $("pj-table").querySelector('button[data-action="run"]').click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.run", { projectId: "p1" }]);

    // « Modifier » : la boîte « Liens » remplie, en mode projet ; « Projets » se ferme.
    $("pj-table").querySelector('button[data-action="edit"]').click();
    await settle();
    assert.equal($("projects-dialog").open, false);
    assert.ok($("links-dialog").open);
    assert.equal(document.activeElement, $("l-p-name"));
    assert.equal($("l-p-name").value, "Docs");
    assert.equal($("l-source").value, "https://exemple.org/docs/");
    assert.equal($("l-depth").value, "2");
    assert.equal($("l-ext").value, "pdf");
    assert.equal($("l-min").value, "1M");
    assert.equal($("l-filters").hidden, false, "les filtres, sans liens analysés");
    assert.equal($("l-site").checked, false);
    assert.equal($("l-tree").checked, true);
    assert.equal($("l-p-at").checked, true);
    assert.equal($("l-p-every").disabled, true, "intervalle non choisi");
    assert.equal($("l-p-time").value, "03:30");
    assert.deepEqual([...$("l-p-days").querySelectorAll("input:checked")].map((b) => b.value), ["1", "2", "3", "4", "5"]);
    assert.equal($("l-p-run").checked, false);
    assert.equal($("l-p-back").hidden, true, "ouverte depuis « Projets »");
    assert.equal($("l-start").hidden, true);
    assert.equal($("l-dest").textContent, "/home/essai/Docs");
    assert.deepEqual(await audit($("links-dialog")), []);

    // Un nom vide : refusé, lié au champ, qui prend le focus ; rien d'envoyé.
    $("l-p-name").value = " ";
    $("l-p-save").click();
    await settle();
    assert.equal(sent.length, 0);
    assert.equal(document.activeElement, $("l-p-name"));
    assert.equal($("l-p-name").getAttribute("aria-invalid"), "true");
    assertAlertIn($("links-dialog"), /Nom du projet : de 1 à 100 caractères/);

    // Enregistré : ce que la boîte montre, plus ce qu'elle ne montre pas (dossier, volume).
    $("l-p-name").value = "Docs 2";
    $("l-p-save").click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.set", {
      projectId: "p1", name: "Docs 2", pageUrl: "https://exemple.org/docs/", depth: 2, maxPages: 200, exclude: "",
      sameFolder: false, ignoreRobots: false,
      filters: { extensions: ["pdf"], regex: null, minSize: MIB, maxSize: null },
      copySite: false, keepTree: true, schedule: { time: "03:30", days: [1, 2, 3, 4, 5] }, newOnly: false,
      destDir: "/home/essai/Docs", maxBytes: 1024 * MIB,
    }]);
    assert.equal(sent.length, 0, "pas de lancement : « Lancer maintenant » décoché");
    assert.equal($("links-dialog").open, false);
    assert.ok($("projects-dialog").open, "« Projets » rouverte");

    // « Supprimer » : envoyé ; la notification retire la ligne.
    $("pj-table").querySelector('button[data-action="delete"]').click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.delete", { projectId: "p1" }]);
    notify("project.updated", { projectId: "p1", project: null });
    await settle();
    assert.equal($("pj-table").tBodies[0].rows.length, 0);
    assert.match($("pj-status").textContent, /^Aucun projet/);
    assert.ok($("pj-box").hidden, "tableau vide masqué");
    // Sans son projet, la copie reprend le nom d'une copie, jusqu'à son avancement.
    assert.equal(row("projtache").querySelector(".name .text").textContent, "Site : exemple.org");
    listeners.engine({ payload: { kind: "message", message: { method: "task.progress", params: { rev, items: [{
      taskId: "projtache", doneBytes: 10, totalBytes: null, bps: 0, connections: 0, etaS: null,
      site: { pages: 3, resources: 0, files: 2, failed: 0, ignored: 1, unchanged: 4, queued: 0, mode: "files" } }] } } } });
    await settle();
    assert.equal(row("projtache").querySelector(".name .text").textContent, "Fichiers : exemple.org");
    assert.equal(row("projtache").querySelector(".pct").textContent, "2 téléchargée(s), 4 inchangée(s), 1 ignorée(s)");

    // Depuis la boîte « Liens » : la page et ses réglages, le nom de son hôte, lancé.
    await closeAll();
    $("tb-links").click();
    await settle();
    $("l-source").value = "https://exemple.org/docs/";
    $("l-depth").value = "1";
    $("l-ext").value = "";
    $("l-min").value = "";
    $("l-tree").checked = false;
    assert.equal($("l-project").hidden, false);
    $("l-project").click();
    await settle();
    assert.equal($("l-project-box").hidden, false);
    assert.equal($("l-p-name").value, "exemple.org");
    assert.equal($("l-p-run").checked, true);
    assert.equal($("l-p-back").hidden, false);
    assert.equal($("l-p-time").disabled, true, "programme décoché");
    $("l-p-at").checked = true;
    $("l-p-at").dispatchEvent(new window.Event("change"));
    assert.equal($("l-p-time").disabled, false);
    $("l-p-days").querySelectorAll("input").forEach((b) => { b.checked = false; });
    $("l-p-save").click();
    await settle();
    assert.deepEqual(sent.shift(), ["project.set", {
      name: "exemple.org", pageUrl: "https://exemple.org/docs/", depth: 1, maxPages: 200,
      exclude: "(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]", sameFolder: false, ignoreRobots: false,
      filters: { extensions: [], regex: null, minSize: null, maxSize: null },
      copySite: false, keepTree: false, schedule: { time: "03:00", days: [] }, newOnly: false,
    }]);
    assert.deepEqual(sent.shift(), ["project.run", { projectId: "neuf" }]);
    assert.equal($("links-dialog").open, false);
    assert.equal(document.activeElement, $("tb-links"));
    await new Promise((resolve) => setTimeout(resolve, 1000));
    assert.equal($("announce").textContent, "Projet « exemple.org » enregistré et lancé");
  } finally {
    for (const m of ["project.set", "project.run", "project.delete"]) delete ENGINE[m];
    $("l-crawl").checked = false;
    $("l-depth").value = "1";
    await closeAll();
    notify("task.removed", { taskId: "projtache" });
    await settle();
  }
});

test("flux et surveillance : « Nouveau flux… », « Modifier » un flux, intervalle, « Surveiller cette page… »", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site", "projects"], scope: "admin" } } });
  await settle();
  rev = 1;
  const sent = [];
  for (const method of ["project.set", "project.run"]) {
    ENGINE[method] = (params) => {
      sent.push([method, params]);
      return method === "project.set" ? { projectId: params.projectId ?? "neuf" } : {};
    };
  }
  const podcast = {
    projectId: "f1", name: "Podcast", kind: "feed", firstItems: 3, pageUrl: "https://exemple.org/flux.xml",
    depth: 1, maxPages: 200, maxBytes: 1024 * MIB, exclude: null, sameFolder: false, ignoreRobots: false,
    filters: { extensions: ["mp3"], regex: "episode", minSize: null, maxSize: null },
    copySite: false, keepTree: false, newOnly: false, destDir: "/home/essai/Podcasts", queueId: null,
    schedule: { every: 120 }, nextRunAt: NOW + 3600_000, taskId: null, lastRunAt: NOW - 60_000, lastSkippedAt: null,
    publicOnly: false, feed: { found: 2, error: null, checkedAt: NOW - 30_000 },
  };
  try {
    // Un flux : sa sorte, son programme et sa dernière lecture dans le tableau.
    notify("project.updated", { projectId: "f1", project: podcast });
    await settle();
    $("tb-projects").click();
    await settle();
    const cells = [...$("pj-table").tBodies[0].rows[0].cells].map((c) => c.textContent);
    assert.equal(cells[1], "Flux : https://exemple.org/flux.xml");
    assert.match(cells[2], /^Toutes les /);
    assert.match(cells[4], / — 2 élément\(s\) nouveau\(x\)$/);
    assert.equal($("pj-feed").disabled, false);

    // « Modifier » un flux : la boîte « Flux », remplie ; « Projets » se ferme.
    $("pj-table").querySelector('button[data-action="edit"]').click();
    await settle();
    assert.equal($("projects-dialog").open, false);
    assert.ok($("feed-dialog").open);
    assert.equal($("feed-title").textContent, "Modifier le flux");
    assert.equal(document.activeElement, $("fd-name"));
    assert.equal($("fd-name").value, "Podcast");
    assert.equal($("fd-url").value, "https://exemple.org/flux.xml");
    assert.equal($("fd-first").value, "3");
    assert.equal($("fd-ext").value, "mp3");
    assert.equal($("fd-interval").checked, true);
    assert.equal($("fd-every").value, "2");
    assert.equal($("fd-unit").value, "hours");
    assert.equal($("fd-time").disabled, true, "heure fixe non choisie");
    assert.equal($("fd-run").checked, false);
    assert.equal($("fd-dest").textContent, "/home/essai/Podcasts");
    assert.deepEqual(await audit($("feed-dialog")), []);

    // Un intervalle trop court : refusé, lié au champ, qui prend le focus ; rien d'envoyé.
    $("fd-every").value = "10";
    $("fd-unit").value = "minutes";
    $("fd-save").click();
    await settle();
    assert.equal(sent.length, 0);
    assert.equal(document.activeElement, $("fd-every"));
    assert.equal($("fd-every").getAttribute("aria-invalid"), "true");
    assertAlertIn($("feed-dialog"), /Intervalle refusé : de 15 minutes à 7 jours/);

    // Enregistré : ce que la boîte montre, et ce qu'elle garde (dossier, expression).
    $("fd-every").value = "30";
    $("fd-save").click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.set", {
      name: "Podcast", kind: "feed", pageUrl: "https://exemple.org/flux.xml", firstItems: 3,
      filters: { extensions: ["mp3"], regex: "episode", minSize: null, maxSize: null },
      copySite: false, schedule: { every: 30 }, projectId: "f1", destDir: "/home/essai/Podcasts",
    }]);
    assert.equal(sent.length, 0, "pas de lecture : « Lire maintenant » décoché");
    assert.equal($("feed-dialog").open, false);
    assert.ok($("projects-dialog").open, "« Projets » rouverte");

    // « Nouveau flux… » : lu toutes les heures, et tout de suite.
    $("pj-feed").click();
    await settle();
    assert.ok($("feed-dialog").open);
    assert.equal($("feed-title").textContent, "Nouveau flux");
    assert.equal(document.activeElement, $("fd-url"));
    assert.equal($("fd-interval").checked, true);
    assert.equal($("fd-every").value, "1");
    assert.equal($("fd-unit").value, "hours");
    assert.equal($("fd-first").value, "5");
    assert.equal($("fd-run").checked, true);
    $("fd-url").value = "https://exemple.org/blog/";
    $("fd-name").value = "Blog";
    $("fd-save").click();
    await settle();
    assert.deepEqual(sent.shift(), ["project.set", {
      name: "Blog", kind: "feed", pageUrl: "https://exemple.org/blog/", firstItems: 5,
      filters: { extensions: [], regex: null, minSize: null, maxSize: null }, copySite: false, schedule: { every: 60 },
    }]);
    assert.deepEqual(sent.shift(), ["project.run", { projectId: "neuf" }]);
    assert.ok($("projects-dialog").open);

    // « Surveiller cette page… » : fichiers seuls, nouveaux seulement, toutes les heures.
    await closeAll();
    $("tb-links").click();
    await settle();
    $("l-source").value = "https://exemple.org/docs/";
    $("l-ext").value = "pdf";
    assert.equal($("l-watch").hidden, false);
    $("l-watch").click();
    await settle();
    assert.equal($("l-project-box").hidden, false);
    assert.equal($("l-p-new-only").checked, true);
    assert.equal($("l-p-interval").checked, true);
    assert.equal($("l-p-every").value, "1");
    assert.equal($("l-p-unit").value, "hours");
    assert.equal($("l-site").checked, false);
    assert.equal($("l-p-new-only").disabled, false);
    assert.deepEqual(await audit($("links-dialog")), []);
    // Copier le site : « Nouveaux fichiers seulement » ne s'applique pas.
    $("l-site").checked = true;
    $("l-site").dispatchEvent(new window.Event("change"));
    assert.equal($("l-p-new-only").disabled, true);
    $("l-site").checked = false;
    $("l-site").dispatchEvent(new window.Event("change"));
    $("l-p-run").checked = false;
    $("l-p-save").click();
    await settle();
    const [method, params] = sent.shift();
    assert.equal(method, "project.set");
    assert.deepEqual(params.schedule, { every: 60 });
    assert.equal(params.newOnly, true);
    assert.equal(params.copySite, false);
    assert.deepEqual(params.filters.extensions, ["pdf"]);
    assert.equal(sent.length, 0);
  } finally {
    for (const m of ["project.set", "project.run"]) delete ENGINE[m];
    $("l-crawl").checked = false;
    $("l-ext").value = "";
    await closeAll();
    notify("project.updated", { projectId: "f1", project: null });
    await settle();
  }
});

test("abonnement vidéo : « Les vidéos, par yt-dlp », qualité, sous-titres, titre, outils à installer, flux lu", async () => {
  await closeAll();
  const document = window.document;
  const $ = (id) => document.getElementById(id);
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site", "projects"], scope: "admin" } } });
  await settle();
  rev = 1;
  const sent = [];
  ENGINE["project.set"] = (params) => {
    sent.push(["project.set", params]);
    return { projectId: params.projectId ?? "neuf" };
  };
  ENGINE["project.run"] = (params) => {
    sent.push(["project.run", params]);
    return {};
  };
  ENGINE["media.tools"] = () => ({ ready: false, installing: false, ytdlp: null, ffmpeg: null, error: null });
  ENGINE["media.installTools"] = (params) => {
    sent.push(["media.installTools", params]);
    return { ready: false, installing: true, ytdlp: null, ffmpeg: null, error: null };
  };
  const chaine = {
    projectId: "v1", name: "Chaîne", kind: "feed", firstItems: 2, pageUrl: "https://exemple.org/feeds/videos.xml",
    depth: 1, maxPages: 200, maxBytes: 1024 * MIB, exclude: null, sameFolder: false, ignoreRobots: false,
    filters: { extensions: [], regex: null, minSize: null, maxSize: null },
    copySite: false, keepTree: false, newOnly: false, destDir: "/home/essai/Vidéos", queueId: null,
    schedule: { every: 60 }, nextRunAt: NOW + 3600_000, taskId: null, lastRunAt: NOW - 60_000, lastSkippedAt: null,
    publicOnly: false, feed: { found: 2, error: null, checkedAt: NOW - 30_000, title: "Blender Video" },
    feedMode: "videos", video: { quality: "720", subtitles: ["fr"] }, titleFilter: "épisode",
  };
  try {
    // Le tableau : « Vidéos : … », vidéos nouvelles et titre du flux lu.
    notify("project.updated", { projectId: "v1", project: chaine });
    await settle();
    $("tb-projects").click();
    await settle();
    const cells = [...$("pj-table").tBodies[0].rows[0].cells].map((c) => c.textContent);
    assert.equal(cells[1], "Vidéos : https://exemple.org/feeds/videos.xml");
    assert.match(cells[4], / — 2 vidéo\(s\) nouvelle\(s\) — flux lu : « Blender Video »$/);

    // « Modifier » : mode vidéos, ses réglages, les extensions masquées, le flux lu.
    $("pj-table").querySelector('button[data-action="edit"]').click();
    await settle();
    assert.ok($("feed-dialog").open);
    assert.equal($("fd-take-videos").checked, true);
    assert.equal($("fd-video").hidden, false);
    assert.equal($("fd-ext-field").hidden, true);
    assert.equal($("fd-quality").value, "720");
    assert.equal($("fd-subs").value, "fr");
    assert.equal($("fd-title").value, "épisode");
    assert.equal($("fd-read").hidden, false);
    assert.equal($("fd-read").textContent, "Flux lu à la dernière lecture : « Blender Video »");
    assert.equal($("fd-first").max, "10");
    // Outils absents : l'offre d'installation, dans la boîte.
    assert.equal($("fd-tools").hidden, false);
    assert.deepEqual(await audit($("feed-dialog")), []);
    $("fd-tools-install").click();
    await settle();
    assert.deepEqual(sent.shift(), ["media.installTools", { force: false }]);

    // Trop de vidéos au premier passage, puis une langue illisible : refusés, liés au champ.
    $("fd-first").value = "11";
    $("fd-save").click();
    await settle();
    assert.equal(sent.length, 0);
    assert.equal(document.activeElement, $("fd-first"));
    assertAlertIn($("feed-dialog"), /Vidéos de la première lecture : de 0 à 10/);
    $("fd-first").value = "3";
    $("fd-subs").value = "fr/en";
    $("fd-save").click();
    await settle();
    assert.equal(document.activeElement, $("fd-subs"));
    assertAlertIn($("feed-dialog"), /Sous-titres : des codes de langue/);

    // Enregistré : mode, qualité, langues, titre ; les filtres de fichiers vides.
    $("fd-subs").value = "fr, en";
    $("fd-quality").value = "audio";
    $("fd-save").click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.set", {
      name: "Chaîne", kind: "feed", pageUrl: "https://exemple.org/feeds/videos.xml", firstItems: 3,
      filters: { extensions: [], regex: null, minSize: null, maxSize: null },
      copySite: false, schedule: { every: 60 }, feedMode: "videos",
      video: { quality: "audio", subtitles: ["fr", "en"] }, titleFilter: "épisode",
      projectId: "v1", destDir: "/home/essai/Vidéos",
    }]);

    // « Nouveau flux… » : fichiers joints d'abord ; « Les vidéos » montre leurs champs.
    $("pj-feed").click();
    await settle();
    assert.equal($("fd-take-files").checked, true);
    assert.equal($("fd-video").hidden, true);
    assert.equal($("fd-tools").hidden, true);
    assert.equal($("fd-read").hidden, true);
    $("fd-take-videos").checked = true;
    $("fd-take").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal($("fd-video").hidden, false);
    assert.equal($("fd-ext-field").hidden, true);
    assert.equal($("fd-tools").hidden, false);
    assert.deepEqual(await audit($("feed-dialog")), []);
  } finally {
    for (const m of ["project.set", "project.run", "media.tools", "media.installTools"]) delete ENGINE[m];
    // Fermer « Flux » rouvre « Projets » : deux fois.
    await closeAll();
    await settle();
    await closeAll();
    notify("project.updated", { projectId: "v1", project: null });
    await settle();
  }
});

test("bibliothèque : choisir une entrée, tags et note, filtres, page source, retélécharger, retrouver", async () => {
  const { document } = window;
  const entry = (over) => ({
    historyId: "h1", taskId: null, displayName: "Guide Garmin.pdf", finalPath: "/dl/Guide Garmin.pdf",
    totalBytes: 4096, sourceHost: "garmin.com", finalState: "completed", sha256: "ab".repeat(32),
    finishedAt: 1_700_000_000_000, url: "https://garmin.com/f/guide.pdf", pageUrl: "https://garmin.com/manuels",
    tags: ["gps"], note: null, present: true, kind: "http", ...over,
  });
  let items = [
    entry({}),
    entry({ historyId: "h2", displayName: "Concert.mkv", finalPath: "/dl/Concert.mkv", sourceHost: "framatube.org",
      url: "https://framatube.org/w/abc", pageUrl: null, kind: "media", present: false, tags: [], sha256: null }),
  ];
  const listed = [];
  const saved = [];
  const added = [];
  const located = [];
  const original = { ...ENGINE };
  ENGINE["history.list"] = (params) => { listed.push(params); return { items, nextCursor: null }; };
  ENGINE["history.update"] = (params) => {
    saved.push(params);
    const before = items.find((h) => h.historyId === params.historyId);
    return { ...before, tags: params.tags, note: params.note || null };
  };
  ENGINE["history.locate"] = (params) => {
    located.push(params);
    return { ...items.find((h) => h.historyId === params.historyId), finalPath: params.path, present: true };
  };
  ENGINE["task.add"] = (params) => { added.push(params); return { taskId: "nouvelle" }; };
  try {
    document.getElementById("tb-history").click();
    await settle();
    const dialog = document.getElementById("history-dialog");
    assert.ok(dialog.hasAttribute("open"));
    assert.equal(dialog.querySelector("h2").textContent, "Bibliothèque");
    const picks = () => [...dialog.querySelectorAll("#h-table button.pick")];
    assert.equal(picks().length, 2);
    assert.ok(dialog.querySelector("#h-table span.missing"), "introuvable marqué");
    assert.ok(document.getElementById("h-details").hidden, "rien de choisi");

    // Choisir la première : détails, bouton pressé, focus gardé.
    picks()[0].click();
    await settle();
    assert.equal(document.getElementById("h-details").hidden, false);
    assert.equal(document.getElementById("hd-title").textContent, "Guide Garmin.pdf");
    assert.equal(document.getElementById("hd-url").textContent, "https://garmin.com/f/guide.pdf");
    assert.equal(document.getElementById("hd-page").textContent, "https://garmin.com/manuels");
    assert.equal(picks()[0].getAttribute("aria-pressed"), "true");
    assert.equal(document.activeElement, picks()[0]);
    assert.equal(document.getElementById("hd-locate").disabled, true, "présent : rien à retrouver");
    assert.deepEqual(await audit(dialog), []);

    // Tags et note.
    document.getElementById("hd-tags").value = " gps, montre ,";
    document.getElementById("hd-note").value = "Notice d'origine";
    document.getElementById("hd-save").click();
    await settle();
    assert.deepEqual(saved.at(-1), { historyId: "h1", tags: ["gps", "montre"], note: "Notice d'origine" });
    assert.equal(document.getElementById("hd-done").textContent, "Tags et note enregistrés", "visible");
    assert.equal(document.getElementById("hd-tags").value, "gps, montre");

    // Page source, dans le navigateur.
    document.getElementById("hd-open-page").click();
    await settle();
    assert.deepEqual(LIBRARY.pages, ["https://garmin.com/manuels"]);

    // Filtre par type : relu avec le type.
    const type = document.getElementById("h-type");
    assert.ok([...type.options].some((o) => o.value === "documents"), "types remplis");
    type.value = "documents";
    type.dispatchEvent(new window.Event("change"));
    await settle();
    assert.deepEqual(listed.at(-1).types, ["documents"]);

    // La vidéo introuvable : retéléchargée par sa page, puis retrouvée.
    picks()[1].click();
    await settle();
    assert.equal(document.getElementById("hd-page").textContent, "https://framatube.org/w/abc", "page d'une vidéo");
    assert.equal(document.getElementById("hd-open").disabled, true, "introuvable : rien à ouvrir");
    document.getElementById("hd-redo").click();
    await settle();
    assert.deepEqual(added.at(-1), { media: { pageUrl: "https://framatube.org/w/abc" }, destDir: "/dl" });
    assert.equal(document.getElementById("hd-done").textContent, "« Concert.mkv » est ajouté à la liste");
    LIBRARY.pick = "/rangement/Concert.mkv";
    document.getElementById("hd-locate").click();
    await settle();
    assert.deepEqual(LIBRARY.picked, ["/dl"], "en partant de son ancien dossier");
    assert.deepEqual(located.at(-1), { historyId: "h2", path: "/rangement/Concert.mkv" });
    assert.equal(document.getElementById("hd-path").textContent, "/rangement/Concert.mkv");
    assert.equal(document.getElementById("hd-locate").disabled, true);

    dialog.querySelector('button[value="close"]').click();
    await settle();
  } finally {
    Object.assign(ENGINE, original);
    for (const key of ["history.update", "history.locate"]) if (!(key in original)) delete ENGINE[key];
  }
});

test("recherche dans les fichiers contenus : ligne trouvée, son explication, bibliothèque (SPEC 7.37)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const status = (capabilities) => listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities, scope: "admin" } } });
  const base = ["media", "linkscan", "crawl"];
  const original = ENGINE["history.list"];
  const asked = [];
  let fail = false;
  const shown = () => [...document.querySelectorAll("#tasks tr[data-task-id]")].map((r) => r.dataset.taskId);
  ENGINE["task.findFiles"] = (params) => {
    asked.push(params);
    if (fail) throw new Error("arrêté");
    return { terms: [{ index: 0, tasks: params.search.includes("notice")
      ? [{ taskId: "pause", count: 5, names: ["docs/notice.pdf", "docs/b-notice.pdf", "c-notice.pdf"] }] : [] }] };
  };
  ENGINE["history.list"] = (params) => ({ nextCursor: null, items: params.search ? [{
    historyId: "h1", taskId: null, displayName: "Dossier partagé", finalPath: "/dl/Dossier partagé", totalBytes: 1,
    sourceHost: null, finalState: "completed", sha256: null, finishedAt: NOW, url: null, pageUrl: null,
    tags: [], note: null, present: false, kind: "torrent",
    inside: { count: 5, names: ["docs/notice.pdf", "docs/b-notice.pdf", "c-notice.pdf"] },
  }] : [] });
  const field = $("ls-query");
  const type = async (text) => {
    field.value = text;
    field.dispatchEvent(new window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 350));
    await settle();
  };
  try {
    status([...base, "findFiles"]);
    await settle();
    document.querySelector('#tree [data-view="all"]').click();
    await type("notice");
    assert.deepEqual(asked, [{ search: "notice" }]);
    assert.deepEqual(shown(), ["pause"]);
    assert.equal($("ls-count").textContent, "1 dans la liste", "compté avec la réponse du moteur");
    const row = document.querySelector('#tasks tr[data-task-id="pause"]');
    const line = row.querySelector(".inside");
    assert.equal(line.hidden, false);
    assert.equal(line.textContent, "Contient : notice.pdf et 4 autres");
    assert.equal(line.title, "docs/notice.pdf\ndocs/b-notice.pdf\nc-notice.pdf\net 2 autres");
    // Lue avec la ligne, juste après son nom.
    const parts = row.getAttribute("aria-labelledby").split(" ");
    assert.equal(parts[1], line.id);
    assert.deepEqual(await audit($("grid")), []);

    // Un terme sans fichiers : rien n'est demandé, et l'explication part.
    await type("état:pause");
    assert.equal(asked.length, 1);
    assert.ok(shown().includes("pause"));
    assert.equal(line.hidden, true);
    assert.equal(line.textContent, "");

    // Moteur en échec, puis plus ancien : la recherche de la page reste.
    fail = true;
    await type("notice");
    assert.deepEqual(shown(), []);
    fail = false;
    status(base);
    await settle();
    await type("notices");
    assert.equal(asked.length, 2);

    // Bibliothèque : sous le nom, dans le nom du bouton, et en entier dans les détails.
    $("ls-library").click();
    await settle();
    const pick = $("h-table").querySelector("button.pick");
    assert.equal(pick.getAttribute("aria-label"), "Dossier partagé (introuvable). Contient : notice.pdf et 4 autres");
    pick.click();
    await settle();
    assert.equal($("hd-inside-box").hidden, false);
    assert.deepEqual([...$("hd-inside").children].map((li) => li.textContent),
      ["docs/notice.pdf", "docs/b-notice.pdf", "c-notice.pdf", "et 2 autres"]);
    assert.deepEqual(await audit($("history-dialog")), []);
    $("history-dialog").close();
  } finally {
    ENGINE["history.list"] = original;
    delete ENGINE["task.findFiles"];
    status(base);
    await settle();
    await type("");
  }
});

test("recherche de la liste : Ctrl+F, sans casse ni accents, nombres, lien vers la bibliothèque", async () => {
  const { document } = window;
  const listed = [];
  const original = ENGINE["history.list"];
  const found = { pause: 3, tout: 101 };
  ENGINE["history.list"] = (params) => {
    listed.push(params);
    const n = found[params.search.toLowerCase()] ?? 0;
    const items = Array.from({ length: n }, (_, i) => ({
      historyId: `h${i}`, taskId: null, displayName: `${i}.iso`, finalPath: null, totalBytes: null,
      sourceHost: null, finalState: "completed", sha256: null, finishedAt: NOW, url: null, pageUrl: null,
      tags: [], note: null, present: false, kind: "http",
    }));
    return { items, nextCursor: null };
  };
  const field = document.getElementById("ls-query");
  const link = document.getElementById("ls-library");
  const shown = () => [...document.querySelectorAll("#tasks tr[data-task-id]")].map((r) => r.dataset.taskId);
  const type = async (text) => {
    field.value = text;
    field.dispatchEvent(new window.Event("input", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 350));
    await settle();
  };
  try {
    await closeAll();
    document.querySelector('#tree [data-view="all"]').click();
    await settle();
    const all = shown().length;
    assert.ok(all > 3);

    // Ctrl+F, de la fenêtre : le champ prend le focus.
    key(document.body, "f", { ctrlKey: true });
    assert.equal(document.activeElement, field);

    // Casse ignorée ; nombre de lignes et lien vers la bibliothèque, avec la même recherche.
    document.getElementById("announce").textContent = "";
    await type("PAUSE");
    assert.deepEqual(shown(), ["pause"]);
    assert.equal(document.getElementById("ls-count").textContent, "1 dans la liste");
    assert.equal(link.hidden, false);
    assert.equal(link.textContent, "3 résultats dans la bibliothèque");
    assert.deepEqual(listed.at(-1), { search: "PAUSE", limit: 101 });
    // Dits par la zone des annonces : celle d'à côté du champ restait muette (essai NVDA du
    // 2026-12-29, A21).
    const said = document.getElementById("announce");
    assert.equal(said.textContent, "", "pas aussitôt : NVDA le perdrait");
    await new Promise((resolve) => setTimeout(resolve, 1000));
    assert.equal(said.textContent, "1 dans la liste. 3 résultats dans la bibliothèque.");
    assert.equal(document.getElementById("ls-status").hasAttribute("aria-live"), false);

    // Accents ignorés, dans le dossier (« Téléchargements »).
    await type("telechargements");
    assert.equal(shown().length, all);
    assert.equal(link.hidden, true, "rien dans la bibliothèque : pas de lien");

    // Rien : le message de la recherche, pas celui d'une liste vide.
    await type("zzz");
    assert.deepEqual(shown(), []);
    assert.equal(document.getElementById("empty-search").hidden, false);
    assert.equal(document.getElementById("empty").hidden, true);
    assert.equal(document.getElementById("ls-count").textContent, "Rien dans la liste");

    // Plus de 100 entrées : dit tel quel.
    await type("tout");
    assert.equal(link.textContent, "Plus de 100 résultats dans la bibliothèque");
    assert.deepEqual(await audit(document.querySelector("header")), []);

    // Le lien ouvre la bibliothèque sur la même recherche ; le focus lui revient.
    await type("pause");
    link.focus();
    link.click();
    await settle();
    const dialog = document.getElementById("history-dialog");
    assert.ok(dialog.hasAttribute("open"));
    assert.equal(document.getElementById("h-query").value, "pause");
    // Ctrl+F dans la bibliothèque : sa propre recherche.
    document.getElementById("h-type").focus();
    key(document.getElementById("h-type"), "f", { ctrlKey: true });
    assert.equal(document.activeElement, document.getElementById("h-query"));
    dialog.close();
    await settle();
    assert.equal(document.activeElement, link);

    // Entrée : la première ligne trouvée ; Échap vide le champ.
    await type("Pause");
    said.textContent = "";
    key(field, "Enter");
    assert.equal(document.activeElement.dataset.taskId, "pause");
    // Entrée aussitôt après la frappe couvre l'annonce : redite après la ligne.
    await new Promise((resolve) => setTimeout(resolve, 1400));
    assert.equal(said.textContent, "1 dans la liste. 3 résultats dans la bibliothèque.");
    field.focus();
    key(field, "Escape");
    assert.equal(field.value, "");
    assert.equal(shown().length, all);
    await settle();
    await new Promise((resolve) => setTimeout(resolve, 350));
    assert.equal(document.getElementById("ls-count").textContent, "");
    assert.equal(link.hidden, true);
  } finally {
    // Même en échec : la liste filtrée ferait échouer les tests suivants.
    await type("");
    ENGINE["history.list"] = original;
  }
});

test("bibliothèque au lecteur d'écran : nombre, détails, fichier introuvable, confirmation (A21 à A23)", async () => {
  const original = ENGINE["history.list"];
  const originalUpdate = ENGINE["history.update"];
  const entry = (id, name, present) => ({
    historyId: id, taskId: null, displayName: name, finalPath: `C:\\Essai\\${name}`, totalBytes: 1000,
    sourceHost: "a.example", finalState: "completed", sha256: null, finishedAt: NOW, url: null, pageUrl: null,
    tags: [], note: null, present, kind: "http",
  });
  const all = [entry("s1", "film.mp4", true), entry("s2", "rapport.pdf", false)];
  ENGINE["history.list"] = (params) => ({
    items: params.search ? all.filter((h) => h.displayName.includes(params.search)) : all, nextCursor: null,
  });
  ENGINE["history.update"] = (params) => ({ ...all[0], tags: params.tags, note: params.note });
  const dialog = document.getElementById("history-dialog");
  const said = () => dialog.querySelector('[data-live="status"]').textContent;
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const picks = () => [...document.querySelectorAll("#h-table button.pick")];
  try {
    await closeAll();
    document.getElementById("tb-history").click();
    await settle();
    // Le nombre se dit à part, une fois le tableau posé : en même temps, NVDA le taisait.
    assert.equal(document.getElementById("h-status").textContent, "2 entrée(s)");
    assert.equal(said(), "", "pas pendant le changement du tableau");
    await heard(() => said(), "2 entrée(s)");
    const query = document.getElementById("h-query");
    query.value = "film";
    query.dispatchEvent(new window.Event("input", { bubbles: true }));
    await heard(() => said(), "1 entrée(s)");
    query.value = "";
    query.dispatchEvent(new window.Event("input", { bubbles: true }));
    await heard(() => said(), "2 entrée(s)");

    // Tab ne lit que le bouton du nom : il dit que le fichier est introuvable.
    assert.equal(picks()[0].getAttribute("aria-label"), null);
    assert.equal(picks()[1].getAttribute("aria-label"), "rapport.pdf (introuvable)");

    // Choisir une entrée ouvre ses détails plus bas : dit.
    picks()[0].click();
    await heard(() => said(), "Détails affichés sous la liste.");

    // Confirmation d'une action : visible, et dite à part elle aussi.
    document.getElementById("hd-save").click();
    await settle();
    assert.equal(document.getElementById("hd-done").textContent, "Tags et note enregistrés");
    await heard(said, "Tags et note enregistrés");
    for (const id of ["h-status", "hd-done", "st-total"]) {
      assert.equal(document.getElementById(id).getAttribute("role"), null, `${id} : dit une seule fois`);
    }
    // Refermée avant l'annonce : rien n'est dit après coup.
    picks()[1].click();
    dialog.close();
    await wait(1000);
    assert.equal(said(), "");
  } finally {
    ENGINE["history.list"] = original;
    ENGINE["history.update"] = originalUpdate;
    await closeAll();
  }
});

test("vidéo, liens, projets et flux au lecteur d'écran : états dits à part, focus gardé (A24 à A26)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const said = (box) => $(box).querySelector('[data-live="status"]').textContent;
  const wait = (ms = 1000) => new Promise((resolve) => setTimeout(resolve, ms));
  const originalTools = ENGINE["media.tools"];
  listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site", "projects"], scope: "admin" } } });
  await settle();
  rev = 1;
  const project = {
    projectId: "p9", name: "Docs", pageUrl: "https://exemple.org/docs/", depth: 2, maxPages: 200, maxBytes: 1024 * MIB,
    exclude: null, sameFolder: false, ignoreRobots: false,
    filters: { extensions: ["pdf"], regex: null, minSize: null, maxSize: null },
    copySite: false, keepTree: true, destDir: "/home/essai/Docs", queueId: null,
    schedule: { time: "03:30", days: [1] }, nextRunAt: NOW + 3600_000,
    taskId: null, lastRunAt: null, lastSkippedAt: null, publicOnly: false,
  };
  ENGINE["media.probe"] = ({ pageUrl }) => pageUrl.endsWith("/liste")
    ? {
      title: "Cours", durationS: null, extractor: "PeerTube", thumbnail: null, formats: [], subtitles: [],
      playlist: { title: "Cours", folder: "Cours", truncated: false,
        entries: [1, 2].map((i) => ({ index: i, pageUrl: `https://exemple.org/v/${i}`, title: `Épisode ${i}`, durationS: 60 })) },
    }
    : { title: "Notice", durationS: 90, extractor: "PeerTube", thumbnail: null, subtitles: [],
      formats: [{ formatId: "400p", height: 400, filesize: 50, vcodec: "h264", acodec: "aac", drm: false, protocol: "https" }] };
  ENGINE["linkscan.run"] = () => {
    // Un navigateur retire le focus d'un bouton grisé.
    if ($("l-scan").disabled && document.activeElement === $("l-scan")) $("l-scan").blur();
    return { pageUrl: "https://exemple.org/", links: ["a.zip", "b.iso"].map((name) => ({
      url: `https://exemple.org/${name}`, name, kind: "file", ext: name.slice(-3), text: null })) };
  };
  ENGINE["linkscan.probe"] = ({ urls }) => ({ items: urls.map((url) => ({ url, size: 1000 })) });
  ENGINE["project.pause"] = () => ({});
  ENGINE["project.set"] = () => ({ projectId: "neuf" });
  ENGINE["media.installTools"] = () => ({ ready: false, installing: true, error: null, ytdlp: null, ffmpeg: null });
  try {
    for (const id of ["v-status", "l-status", "pj-status", "m-state"]) {
      assert.equal($(id).getAttribute("role"), null, `${id} : dit une seule fois`);
    }
    // Vidéo : adresse refusée liée au champ, puis ce que l'analyse a trouvé.
    $("tb-video").click();
    await settle();
    $("v-page").value = "essai";
    $("v-probe").click();
    await settle();
    assert.equal($("v-page").getAttribute("aria-invalid"), "true");
    assert.equal(document.activeElement, $("v-page"));
    $("v-page").value = "https://exemple.org/video";
    $("v-probe").click();
    await settle();
    assert.equal($("v-page").getAttribute("aria-invalid"), null);
    assert.equal(document.activeElement, $("v-quality"));
    assert.equal(said("video-dialog"), "", "pas pendant le changement de focus");
    await heard(() => said("video-dialog"), "Vidéo trouvée : Notice");
    $("v-page").value = "https://exemple.org/liste";
    $("v-probe").click();
    await settle();
    await heard(() => said("video-dialog"), "Liste de lecture trouvée : Cours. 2 cochée(s) sur 2");
    $("v-list-none").click();
    await heard(() => said("video-dialog"), "0 cochée(s) sur 2");

    // Outils : le bouton garde le focus, le début et la fin de l'installation sont dits.
    const button = $("v-tools-install");
    $("v-tools").hidden = false;
    button.focus();
    button.click();
    await settle();
    assert.equal(button.disabled, false);
    assert.equal(button.getAttribute("aria-disabled"), "true");
    assert.equal(document.activeElement, button);
    await heard(() => said("video-dialog"), "Installation en cours…");
    notify("media.tools", { ready: false, installing: false, error: "réseau", ytdlp: null, ffmpeg: null });
    await settle();
    await heard(() => said("video-dialog"), "Dernière installation en échec : réseau");
    await closeAll();

    // Liens : nombre trouvé, focus rendu, filtre et cases dits.
    $("tb-links").click();
    await settle();
    $("l-source").value = "https://exemple.org/";
    $("l-scan").focus();
    $("l-scan").click();
    await settle();
    assert.equal(document.activeElement, $("l-scan"));
    await heard(() => said("links-dialog"), "2 lien(s) trouvé(s) dans https://exemple.org/");
    $("l-ext").value = "zip";
    $("l-ext").dispatchEvent(new window.Event("input", { bubbles: true }));
    await heard(() => said("links-dialog"), "1 coché(s) sur 1 montré(s), 2 trouvé(s)");
    $("l-check-none").click();
    await heard(() => said("links-dialog"), "0 coché(s) sur 1 montré(s), 2 trouvé(s)");
    await closeAll();

    // Projets : nombre à l'ouverture, action dite après la notification qui refait le tableau.
    notify("project.updated", { projectId: "p9", project });
    await settle();
    $("tb-projects").click();
    await settle();
    await heard(() => said("projects-dialog"), $("pj-status").textContent);
    assert.match(said("projects-dialog"), /projet\(s\)$/);
    $("pj-table").querySelector('button[data-project="p9"][data-action="pause"]').click();
    await settle();
    notify("project.updated", { projectId: "p9", project: { ...project, paused: true } });
    await settle();
    assert.match(said("projects-dialog"), /projet\(s\)$/, "pas encore");
    await heard(() => said("projects-dialog"), /^Projet « Docs » en pause/);

    // Flux enregistré : dit une fois « Projets » rouverte, à la place du nombre.
    $("pj-feed").click();
    await settle();
    $("fd-url").value = "https://exemple.org/flux.xml";
    $("fd-name").value = "Podcast";
    $("fd-run").checked = false;
    $("fd-save").click();
    await settle();
    assert.ok($("projects-dialog").open);
    await heard(() => said("projects-dialog"), "Flux « Podcast » enregistré");
  } finally {
    for (const m of ["media.probe", "linkscan.run", "linkscan.probe", "project.pause", "project.set", "media.installTools"]) delete ENGINE[m];
    if (originalTools) ENGINE["media.tools"] = originalTools;
    notify("media.tools", { ready: true, installing: false, error: null, ytdlp: { version: "1", origin: "managed" }, ffmpeg: { version: "1", origin: "managed" } });
    notify("project.updated", { projectId: "p9", project: null });
    $("l-ext").value = "";
    await closeAll();
  }
});

test("extraction et règles au lecteur d'écran : étapes, fin et corbeille ensemble, règle choisie (A27)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const said = (box) => $(box).querySelector('[data-live="status"]').textContent;
  const wait = (ms = 1000) => new Promise((resolve) => setTimeout(resolve, ms));
  const rulesList = ENGINE["rules.list"];
  const extraction = (over = {}) => ({
    extractId: "a1", taskId: "archive", historyId: null, fileIndex: null, state: "running", byRule: false,
    totalBytes: 3 * MIB, doneBytes: 0, path: null, isFile: false, report: null, error: null, createdAt: NOW, finishedAt: null, ...over,
  });
  const note = (over) => listeners.engine({
    payload: { kind: "message", message: { method: "extract.updated", params: { rev, extraction: extraction(over) } } },
  });
  ENGINE["archive.list"] = () => ({
    format: "zip", archiveSize: 4096, entryCount: 3, totalSize: 3 * MIB, truncated: true, entries: [],
    listEncrypted: false, multiVolume: false, alerts: { executables: 0, unsafePaths: 0, encrypted: 0, bomb: null },
  });
  let busy = true;
  ENGINE["extract.start"] = () => {
    // Un navigateur retire le focus d'un bouton grisé.
    if ($("xt-go").disabled) document.activeElement.blur();
    if (busy) throw { code: "EXTRACT_BUSY", message: "déjà" };
    return extraction();
  };
  const rule = (id, name, ext) => ({ ruleId: id, name, enabled: true, match: { extensions: [ext] }, actions: { folder: "Rangés" } });
  let saved = [rule("r1", "Un", "iso"), rule("r2", "Deux", "zip")];
  ENGINE["rules.list"] = () => ({ rules: saved });
  ENGINE["rules.set"] = (params) => {
    if (params.rules[0].name === "refus") throw new Error("disque plein");
    saved = params.rules;
    return { rules: saved };
  };
  notify("task.added", { task: task("archive", "completed", { fileName: "archive.zip", displayName: "archive.zip", doneBytes: 100 * MIB, finishedAt: NOW }) });
  await settle();
  try {
    for (const id of ["xt-summary", "rule-summary"]) {
      assert.equal($(id).getAttribute("role") ?? $(id).getAttribute("aria-live"), null, `${id} : dit une seule fois`);
    }
    row("archive").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("archive").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    document.querySelector('#menu [data-command="extract"]').click();
    await settle();
    assert.equal(said("extract-dialog"), "", "pas pendant le changement de focus");
    await heard(() => said("extract-dialog"), /^Archive ZIP, 3[,.]0 Mio décompressés\.$/);
    // Refus sans champ : le bouton reprend le focus.
    $("xt-trash").checked = true;
    $("xt-go").focus();
    $("xt-go").click();
    await settle();
    assert.equal(document.activeElement, $("xt-go"));
    busy = false;
    $("xt-go").click();
    await settle();
    // Extraction plus courte que l'annonce : la fin et la corbeille, ensemble.
    const done = { state: "done", doneBytes: 3 * MIB, path: "/dl/archive", report: { files: 3, dirs: 1, bytes: 3 * MIB } };
    note(done);
    await settle();
    note({ ...done, report: { ...done.report, trashed: true } });
    await settle();
    await heard(() => said("extract-dialog"), /^Extraction finie : 3 fichier\(s\), 1 dossier\(s\), 3[,.]0 Mio\. Archive mise à la corbeille\.$/);
    await closeAll();

    // Règles : le résumé de celle choisie, puis chaque action, jamais les deux.
    $("tb-settings").click();
    await settle();
    $("tab-rules").click();
    await settle();
    assert.match($("rules").getAttribute("aria-describedby"), /^rule-summary /);
    $("rules").value = "r2";
    $("rules").dispatchEvent(new window.Event("change", { bubbles: true }));
    await heard(() => said("settings"), "Si type .zip, alors dossier Rangés.");
    $("rule-toggle").click();
    await settle();
    await heard(() => said("settings"), "Règle désactivée");
    // Refus sans champ : dit, et le bouton reprend le focus.
    $("rules").value = "r1";
    $("rule-edit").click();
    await settle();
    $("rule-name").value = "refus";
    $("rule-save").focus();
    $("rule-save").click();
    $("rule-save").blur();
    await settle();
    assert.equal(document.activeElement, $("rule-save"));
    $("rule-name").value = "Un bis";
    $("rule-save").click();
    await settle();
    assert.equal($("rule-dialog").open, false);
    await heard(() => said("settings"), "Règle enregistrée");
  } finally {
    for (const m of ["archive.list", "extract.start", "rules.set"]) delete ENGINE[m];
    ENGINE["rules.list"] = rulesList;
    await closeAll();
    notify("task.removed", { taskIds: ["archive"] });
    await settle();
  }
});

test("notifications, export et import au lecteur d'écran, avertissements liés aux boîtes (A29, A30)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const said = (box) => $(box).querySelector('[data-live="status"]')?.textContent ?? "";
  const wait = (ms = 1000) => new Promise((resolve) => setTimeout(resolve, ms));
  const described = (box) => ($(box).getAttribute("aria-describedby") ?? "").split(/\s+/);
  // Un navigateur retire le focus d'un bouton grisé.
  const grey = (id) => { if ($(id).disabled) document.activeElement.blur(); };
  const hostKeys = ENGINE["hostkey.list"];
  const taskGet = ENGINE["task.get"];
  const keep = { ...SETTINGS_FILE };
  let refuse = true;
  ENGINE["notify.set"] = (params) => {
    grey("notify-save");
    if (refuse) throw new Error("disque plein");
    return { targetId: "n1", name: params.name };
  };
  ENGINE["notify.test"] = () => { grey("notify-test"); return { ok: true }; };
  ENGINE["settings.export"] = () => { grey("ex-save"); return { document: {} }; };
  ENGINE["settings.import"] = (params) => {
    if (params.apply) {
      grey("im-apply");
      if (refuse) throw new Error("base occupée");
    }
    return { items: [{ group: "engine", kind: "setting", name: "downloads.dir", action: "add", changes: [], warnings: [] }], toEnter: [], ignored: 0, applied: !!params.apply };
  };
  try {
    for (const id of ["notify-summary", "im-status", "settings-file-error", "update-progress-label"]) {
      assert.equal($(id).getAttribute("role") ?? $(id).getAttribute("aria-live"), null, `${id} : dit une seule fois`);
    }
    $("tb-settings").click();
    await settle();
    $("tab-notify").click();
    await settle();
    assert.match($("notify-targets").getAttribute("aria-describedby"), /^notify-summary /);
    $("notify-targets").dispatchEvent(new window.Event("change", { bubbles: true }));
    await heard(() => said("settings"), /^ntfy, https:/, "résumé de la destination choisie");
    // Refus sans champ : dit, et le bouton reprend le focus.
    $("notify-edit").click();
    await settle();
    $("notify-save").focus();
    $("notify-save").click();
    await settle();
    assert.equal($("notify-form-error").textContent, "disque plein");
    assert.equal(document.activeElement, $("notify-save"));
    refuse = false;
    $("notify-save").click();
    await settle();
    assert.equal(document.activeElement, $("notify-targets"));
    assert.doesNotMatch(said("settings"), /enregistrée/, "pas pendant le changement de focus");
    await heard(() => said("settings"), "Destination Téléphone enregistrée");
    $("notify-test").focus();
    $("notify-test").click();
    await settle();
    assert.equal(document.activeElement, $("notify-test"));
    await heard(() => said("settings"), "Essai envoyé à Téléphone");

    // Export : renoncer dans la boîte du système rend le focus au bouton.
    $("tab-general").click();
    $("settings-export").click();
    await settle();
    SETTINGS_FILE.savePath = null;
    $("ex-save").focus();
    $("ex-save").click();
    await settle();
    assert.ok($("export-dialog").open);
    assert.equal(document.activeElement, $("ex-save"));
    SETTINGS_FILE.savePath = "/home/essai/r.json";
    $("ex-save").click();
    await settle();
    await heard(() => said("settings"), "Réglages exportés dans /home/essai/r.json");

    // Import : fichier illisible, refus, puis résultat.
    SETTINGS_FILE.pick = "/home/essai/r.json";
    SETTINGS_FILE.text = "pas du json";
    $("settings-import").click();
    await settle();
    await heard(() => said("settings"), /pas du JSON lisible/);
    SETTINGS_FILE.text = JSON.stringify({ format: "aurodownloader-settings", version: 1, settings: { "downloads.dir": "/x" } });
    $("settings-import").click();
    await settle();
    assert.deepEqual(described("import-dialog"), ["im-source", "im-note"], "ce qui arrive désactivé est lu");
    refuse = true;
    $("im-apply").click();
    await settle();
    assert.equal($("im-error").textContent, "Action refusée : base occupée");
    assert.equal(document.activeElement, $("im-apply"));
    refuse = false;
    $("im-apply").click();
    await settle();
    assert.equal(document.activeElement, $("im-close"));
    assert.doesNotMatch(said("import-dialog"), /terminé/);
    await heard(() => said("import-dialog"), /^Import terminé : 1 ajout/);
    await closeAll();

    // Confirmations : leurs avertissements montrés, et eux seuls, sont lus à l'ouverture.
    const pick = async (id) => {
      row(id).firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
      await settle();
    };
    await pick("echec");
    $("tb-remove").click();
    await settle();
    assert.deepEqual(described("remove-dialog"), ["remove-text", "remove-note"]);
    await closeAll();
    notify("task.added", { task: task("fini4", "completed", { fileName: "fini4.pdf", displayName: "fini4.pdf", finishedAt: NOW }) });
    await settle();
    await pick("fini4");
    $("tb-remove").click();
    await settle();
    assert.deepEqual(described("remove-dialog"), ["remove-text"]);
    await closeAll();
    ENGINE["hostkey.list"] = () => {
      const list = hostKeys();
      return { ...list, pending: list.pending.map((k) => ({ ...k, changed: true })) };
    };
    ENGINE["task.get"] = (params) => ({ ...taskGet(params), sources: [{ url: "sftp://exemple.org/f.bin" }] });
    notify("task.added", { task: task("cle", "failed", { errorCode: "HOST_KEY_CHANGED" }) });
    await settle();
    row("cle").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    $("d-hostkey-accept").click();
    await settle();
    assert.ok($("hostkey-dialog").open);
    assert.equal($("hostkey-warning").hidden, false);
    assert.deepEqual(described("hostkey-dialog"), ["hostkey-text", "hostkey-fingerprint", "hostkey-warning"]);
  } finally {
    for (const m of ["notify.set", "notify.test", "settings.export", "settings.import"]) delete ENGINE[m];
    ENGINE["hostkey.list"] = hostKeys;
    ENGINE["task.get"] = taskGet;
    Object.assign(SETTINGS_FILE, keep);
    await closeAll();
    notify("task.removed", { taskIds: ["fini4", "cle"] });
    await settle();
  }
});

test("Orca : boutons des listes des Options décrits par l'élément choisi, mot de passe faux lié à « Extraire » (A31)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const rulesList = ENGINE["rules.list"];
  const rule = (id, name) => ({ ruleId: id, name, enabled: true, match: { extensions: ["zip"] }, actions: { folder: "Rangés" } });
  ENGINE["rules.list"] = () => ({ rules: [rule("r1", "Un"), rule("r2", "Deux")] });
  ENGINE["archive.list"] = () => ({
    format: "zip", archiveSize: 4096, entryCount: 3, totalSize: 3 * MIB, truncated: true, entries: [],
    listEncrypted: false, multiVolume: false, alerts: { executables: 0, unsafePaths: 0, encrypted: 3, bomb: null },
  });
  ENGINE["extract.start"] = () => { throw { code: "EXTRACT_BAD_PASSWORD", message: "faux" }; };
  const lists = {
    rules: ["rule-edit", "rule-up", "rule-down", "rule-toggle", "rule-delete"],
    logins: ["login-edit", "login-delete"],
    hostkeys: ["hostkey-forget"],
    "notify-targets": ["notify-edit", "notify-test", "notify-delete"],
    plugins: ["plugin-toggle", "plugin-remove"],
    "r-tokens": ["r-token-revoke"],
  };
  notify("task.added", { task: task("chiffree", "completed", { fileName: "chiffree.zip", displayName: "chiffree.zip", finishedAt: NOW }) });
  await settle();
  try {
    $("tb-settings").click();
    await settle();
    $("tab-rules").click();
    await settle();
    // Aucune description prise dans une alerte ou un état : vide sous WebKitGTK.
    for (const field of document.querySelectorAll("[aria-describedby]")) described(field);
    // Toute liste à plusieurs lignes des Options, y compris une future.
    assert.deepEqual([...document.querySelectorAll("#settings select[size]")].map((s) => s.id).sort(), Object.keys(lists).sort());
    let filled = 0;
    for (const [list, buttons] of Object.entries(lists)) {
      if ($(list).options.length) {
        $(list).selectedIndex = 0;
        $(list).dispatchEvent(new window.Event("change", { bubbles: true }));
      }
      const chosen = $(list).selectedOptions[0]?.textContent ?? "";
      if (chosen) filled += 1;
      assert.equal($(`${list}-chosen`).textContent, chosen, list);
      for (const id of buttons) assert.equal($(id).getAttribute("aria-describedby"), `${list}-chosen`, id);
    }
    assert.ok(filled >= 3, `listes remplies : ${filled}`);
    $("rules").value = "r2";
    $("rules").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal($("rules-chosen").textContent, "2. Deux");
    await closeAll();

    row("chiffree").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("chiffree").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    document.querySelector('#menu [data-command="extract"]').click();
    await settle();
    $("xt-password").value = "faux";
    $("xt-go").click();
    await settle();
    assert.equal(document.activeElement, $("xt-password"));
    assert.match(described($("xt-password")), /Mot de passe faux/);
    assert.match(described($("xt-go")), /Mot de passe faux/);
    // Un nouvel essai efface l'erreur, et son lien.
    ENGINE["extract.start"] = () => new Promise(() => {});
    $("xt-password").value = "juste";
    $("xt-go").click();
    await settle();
    assert.equal($("xt-go").getAttribute("aria-describedby"), null);
  } finally {
    for (const m of ["archive.list", "extract.start"]) delete ENGINE[m];
    ENGINE["rules.list"] = rulesList;
    await closeAll();
    notify("task.removed", { taskIds: ["chiffree"] });
    await settle();
  }
});

test("recherche à syntaxe : exemple dans les champs, « ? » vers la rubrique du guide (phase 9)", async () => {
  await closeAll();
  const { document } = window;
  const guide = document.getElementById("guide-dialog");
  const section = "guide-07-organisation-syntaxe-de-la-recherche";

  // Liste : l'exemple dans le champ vide ; « ? » nommé, ouvre la rubrique, puis rend le focus.
  assert.match(document.getElementById("ls-query").placeholder, /ext:iso >1G/);
  const listHelp = document.getElementById("ls-help");
  assert.equal(listHelp.getAttribute("aria-label"), "Aide de la recherche");
  listHelp.focus();
  listHelp.click();
  await settle();
  assert.ok(guide.open);
  assert.equal(document.activeElement?.id, section, "la rubrique de la syntaxe");
  guide.close();
  await settle();
  assert.equal(document.activeElement, listHelp);
  assert.deepEqual(await audit(document.querySelector("header")), []);

  // Bibliothèque : le guide par-dessus, elle reste ouverte et retrouve son « ? ».
  document.getElementById("tb-history").click();
  await settle();
  const library = document.getElementById("history-dialog");
  assert.ok(library.hasAttribute("open"));
  assert.match(document.getElementById("h-query").placeholder, /site:debian\.org ext:iso >1G depuis:30j/);
  assert.equal(document.querySelector('label[for="h-query"]').textContent,
    "Rechercher (nom, dossier, site, adresse, tags, note ou fichiers contenus)");
  const libraryHelp = document.getElementById("h-help");
  libraryHelp.focus();
  libraryHelp.click();
  await settle();
  assert.ok(guide.open);
  assert.ok(library.hasAttribute("open"), "la bibliothèque reste ouverte");
  assert.equal(document.activeElement?.id, section);
  guide.close();
  await settle();
  assert.equal(document.activeElement, libraryHelp);
  assert.deepEqual(await audit(library), []);
  await closeAll();
});

test("statistiques : par-dessus la bibliothèque, sur sa recherche, trois tableaux, focus rendu (phase 9)", async () => {
  await closeAll();
  const { document } = window;
  const asked = [];
  let reply = {
    total: { count: 3, bytes: 3072, bytesPerSecond: 1024 },
    months: [
      { month: "2026-12", count: 2, bytes: 2048, bytesPerSecond: 1024 },
      { month: null, count: 1, bytes: 1024, bytesPerSecond: null },
    ],
    types: [{ type: "compressed", count: 3, bytes: 3072 }],
    sites: [
      { host: "deb.debian.org", count: 1, bytes: 2048, bytesPerSecond: 1024 },
      { host: null, other: true, count: 1, bytes: 512, bytesPerSecond: null },
      { host: null, count: 1, bytes: 512, bytesPerSecond: null },
    ],
  };
  const original = { ...ENGINE };
  ENGINE["history.stats"] = (params) => { asked.push(params); return reply; };
  try {
    document.getElementById("tb-history").click();
    await settle();
    const library = document.getElementById("history-dialog");
    document.getElementById("h-query").value = "ext:iso";
    const button = document.getElementById("h-stats");
    assert.equal(button.textContent, "Statistiques…");
    button.focus();
    button.click();
    await settle();
    const dialog = document.getElementById("stats-dialog");
    assert.ok(dialog.open);
    assert.ok(library.hasAttribute("open"), "la bibliothèque reste ouverte");
    assert.deepEqual(asked, [{ search: "ext:iso" }]);
    assert.equal(document.activeElement?.id, "st-content", "le contenu, qui défile au clavier");
    assert.match(document.getElementById("st-scope").textContent, /^Selon la recherche/);
    assert.match(document.getElementById("st-total").textContent, /^3 fichier\(s\), .+, vitesse moyenne .+\/s$/);
    const rows = (id) => [...document.querySelectorAll(`#${id} tbody tr`)]
      .map((tr) => [...tr.cells].map((td) => td.textContent));
    const months = rows("st-months");
    assert.equal(months.length, 2);
    assert.match(months[0][0], /^décembre 2026$/i);
    assert.equal(months[1][0], "Avant");
    assert.equal(months[1][3], "—", "vitesse inconnue");
    assert.deepEqual(rows("st-types").map((r) => r[0]), ["Archives"]);
    assert.equal(rows("st-types")[0].length, 3, "pas de vitesse par type");
    assert.deepEqual(rows("st-sites").map((r) => r[0]), ["deb.debian.org", "Autres sites", "Sans site"]);
    const bars = [...document.querySelectorAll("#st-sites .bar")];
    assert.ok(bars.every((b) => b.getAttribute("aria-hidden") === "true"), "barres décoratives");
    assert.deepEqual(bars.map((b) => b.style.width), ["100%", "25%", "25%"]);
    assert.deepEqual(await audit(dialog), []);
    dialog.close();
    await settle();
    assert.equal(document.activeElement, button, "focus rendu au bouton");
    assert.ok(library.hasAttribute("open"));

    // Rien qui corresponde : le message, sans tableaux ; toute la bibliothèque sans recherche.
    reply = { total: { count: 0, bytes: 0, bytesPerSecond: null }, months: [], types: [], sites: [] };
    document.getElementById("h-query").value = "";
    button.click();
    await settle();
    assert.deepEqual(asked.at(-1), {});
    assert.match(document.getElementById("st-scope").textContent, /^Toute la bibliothèque/);
    assert.equal(document.getElementById("st-total").textContent, "Aucun fichier terminé ne correspond.");
    assert.ok([...dialog.querySelectorAll("section")].every((sec) => sec.hidden));
    dialog.close();
    await settle();
  } finally {
    Object.assign(ENGINE, original);
    delete ENGINE["history.stats"];
    await closeAll();
  }
});

/** Une entrée de la bibliothèque, pour les tests des doublons (F-46). */
function libraryEntry(over) {
  return {
    historyId: "h1", taskId: null, displayName: "notice.pdf", finalPath: "/dl/notice.pdf", totalBytes: 4096,
    sourceHost: "exemple.org", finalState: "completed", sha256: "cd".repeat(32), finishedAt: NOW - 86_400_000,
    url: "https://exemple.org/notice.pdf", pageUrl: null, tags: [], note: null, present: true, kind: "http", ...over,
  };
}

test("ajout : une adresse déjà téléchargée est signalée dans la boîte, puis ajoutée quand même (F-46)", async () => {
  await closeAll();
  const { document } = window;
  const sent = [];
  const original = ENGINE["task.add"];
  const entry = libraryEntry({});
  ENGINE["task.add"] = (params) => {
    sent.push(params);
    if (params.checkDuplicate) {
      throw { code: "ALREADY_DOWNLOADED", message: "déjà téléchargé : notice.pdf", data: { code: "ALREADY_DOWNLOADED", entry } };
    }
    return { taskId: "nouvelle" };
  };
  try {
    document.getElementById("tb-add").click();
    await settle();
    const box = document.getElementById("add-dialog");
    const urls = document.getElementById("urls");
    urls.value = "https://exemple.org/notice.pdf";
    document.getElementById("add-start").click();
    await settle();
    assert.ok(box.open, "restée ouverte");
    assert.equal(sent.at(-1).checkDuplicate, true);
    assert.equal(urls.value, "https://exemple.org/notice.pdf", "l'adresse reste dans le champ");
    assert.equal(document.getElementById("add-already-row").hidden, false);
    assert.match(document.getElementById("add-already").textContent, /^notice\.pdf : déjà téléchargé le .+ \(\/dl\/notice\.pdf\)$/);
    assertAlertIn(box, /déjà téléchargé.*Les télécharger quand même/);
    assert.deepEqual(await audit(box), []);

    document.getElementById("add-force").checked = true;
    document.getElementById("add-start").click();
    await settle();
    assert.equal(box.open, false, "ajoutée, boîte fermée");
    assert.equal("checkDuplicate" in sent.at(-1), false, "sans vérification");
    assert.equal(document.getElementById("add-force").checked, false, "case remise à zéro");
    assert.equal(document.getElementById("add-already-row").hidden, true);
  } finally {
    if (original) ENGINE["task.add"] = original;
    else delete ENGINE["task.add"];
  }
});

test("Propriétés : une tâche arrêtée devant un doublon se télécharge quand même, ou mène à la bibliothèque (F-46)", async () => {
  await closeAll();
  const { document } = window;
  notify("task.added", { task: task("doublon", "paused", { pauseReason: "duplicate", duplicateOf: "h1", fileName: null, doneBytes: 0 }) });
  await settle();
  assert.match(row("doublon").textContent, /déjà dans la bibliothèque/);
  row("doublon").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
  await settle();
  const details = document.getElementById("details");
  assert.ok(details.open);
  assert.equal(document.getElementById("d-duplicate").hidden, false);
  assert.deepEqual(await audit(details), []);
  const before = calls.length;
  document.getElementById("d-duplicate-go").click();
  await settle();
  assert.ok(calls.slice(before).includes("task.resume"), calls.slice(before).join(", "));
  document.getElementById("d-duplicate-show").click();
  await settle();
  assert.equal(details.open, false);
  assert.ok(document.getElementById("history-dialog").open, "bibliothèque ouverte");
  assert.equal(document.getElementById("h-query").value, '"doublon.iso"', "le nom en phrase");
  await closeAll();
  notify("task.removed", { taskIds: ["doublon"] });
  await settle();
});

test("bibliothèque : doublons seulement, autres copies, mise à la corbeille confirmée (F-46)", async () => {
  await closeAll();
  const { document } = window;
  const listed = [];
  const items = [
    libraryEntry({}),
    libraryEntry({ historyId: "h2", finalPath: "/rangement/notice.pdf", finishedAt: NOW - 3_600_000 }),
  ];
  const original = ENGINE["history.list"];
  ENGINE["history.list"] = (params) => {
    listed.push(params);
    const shown = params.sha256 ? items.filter((h) => h.sha256 === params.sha256) : items;
    return { items: shown, nextCursor: null };
  };
  try {
    document.getElementById("tb-history").click();
    await settle();
    const dialog = document.getElementById("history-dialog");
    const dups = document.getElementById("h-dups");
    dups.checked = true;
    dups.dispatchEvent(new window.Event("change"));
    await settle();
    assert.equal(listed.at(-1).duplicates, true);

    // Choisir la première : ses autres copies, lues par leur empreinte.
    dialog.querySelectorAll("#h-table button.pick")[0].click();
    await settle();
    assert.ok(listed.some((p) => p.sha256 === "cd".repeat(32)), JSON.stringify(listed));
    assert.equal(document.getElementById("hd-copies-box").hidden, false);
    assert.match(document.getElementById("hd-copies").textContent, /\/rangement\/notice\.pdf/);
    assert.doesNotMatch(document.getElementById("hd-copies").textContent, /\/dl\/notice\.pdf/, "pas elle-même");
    assert.deepEqual(await audit(dialog), []);

    // Corbeille : confirmée, puis l'entrée est introuvable.
    const trash = document.getElementById("hd-trash");
    assert.equal(trash.disabled, false);
    trash.click();
    await settle();
    const confirm = document.getElementById("history-trash-dialog");
    assert.ok(confirm.open);
    assert.match(document.getElementById("ht-text").textContent, /notice\.pdf.*\/dl\/notice\.pdf/);
    assert.deepEqual(await audit(confirm), []);
    confirm.close("confirm");
    await settle();
    assert.deepEqual(LIBRARY.trashed, ["/dl/notice.pdf"]);
    assert.equal(document.getElementById("hd-done").textContent, "« notice.pdf » est dans la corbeille");
    assert.equal(trash.disabled, true, "plus rien à mettre à la corbeille");
    assert.ok(dialog.querySelector("#h-table span.missing"), "marquée introuvable");

    // Retirer de la bibliothèque (phase 10) : confirmé, l'entrée seule ; annulé, rien.
    const removed = [];
    ENGINE["history.remove"] = (params) => {
      removed.push(params.historyId);
      items.splice(items.findIndex((h) => h.historyId === params.historyId), 1);
      return { removed: 1 };
    };
    const remove = document.getElementById("hd-remove");
    assert.equal(remove.disabled, false);
    const ask = document.getElementById("history-remove-dialog");
    remove.click();
    await settle();
    assert.ok(ask.open);
    assert.equal(document.getElementById("hr-text").textContent,
      "« notice.pdf » sera retirée de la bibliothèque. Le fichier reste sur le disque.");
    assert.deepEqual(await audit(ask), []);
    ask.close("cancel");
    await settle();
    assert.deepEqual(removed, []);
    assert.equal(document.activeElement, remove, "le focus revient au bouton");
    remove.click();
    await settle();
    ask.close("confirm");
    await settle();
    assert.deepEqual(removed, ["h1"]);
    assert.equal(dialog.querySelectorAll("#h-table button.pick").length, 1);
    assert.equal(document.getElementById("h-details").hidden, true, "plus d'entrée choisie");
    assert.equal(document.activeElement, document.getElementById("h-query"));
    assert.deepEqual(LIBRARY.trashed, ["/dl/notice.pdf"], "aucun fichier touché de plus");
  } finally {
    ENGINE["history.list"] = original;
    delete ENGINE["history.remove"];
    await closeAll();
  }
});

test("contenu d'une archive : menu, Propriétés, torrent, bibliothèque et « Ajouter » ; alertes, tri, filtre, par 500 (SPEC 7.25)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const asked = [];
  const entry = (path, over = {}) => ({
    path, dir: false, size: 1, packedSize: 1, modified: NOW, encrypted: false, link: false, executable: false,
    unsafePath: false, ...over,
  });
  const entries = [
    entry("docs", { dir: true, size: null, packedSize: null, modified: null }),
    entry("outil.exe", { executable: true, size: 2048 }),
    entry("../evil.txt", { unsafePath: true }),
    entry("raccourci", { link: true, unsafePath: true, size: null }),
    entry("secret.doc", { encrypted: true, size: 10 }),
    ...Array.from({ length: 620 }, (_, i) => entry(`docs/f${String(i).padStart(3, "0")}.txt`, { size: i })),
  ];
  const listing = {
    format: "zip", archiveSize: 4096, entryCount: entries.length, totalSize: 999_999, truncated: false, entries,
    listEncrypted: false, multiVolume: false, alerts: { executables: 1, unsafePaths: 2, encrypted: 1, bomb: "ratio" },
  };
  let reply = () => listing;
  ENGINE["archive.list"] = (params) => { asked.push(params); return reply(params); };
  const original = { get: ENGINE["task.get"], list: ENGINE["history.list"] };
  notify("task.added", { task: task("paquet", "completed", { fileName: "paquet.zip", displayName: "paquet.zip", doneBytes: 100 * MIB, finishedAt: NOW }) });
  await settle();
  const body = () => [...$("ar-table").tBodies[0].rows];
  const dialog = $("archive-dialog");
  try {
    // Menu contextuel d'une tâche terminée au nom d'archive, choisie d'un clic.
    row("paquet").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("paquet").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    const item = document.querySelector('#menu [data-command="archive"]');
    assert.equal(item.textContent, "Contenu de l'archive…");
    assert.equal(item.disabled, false);
    item.click();
    await settle();
    assert.ok(dialog.open);
    assert.deepEqual(asked.at(-1), { taskId: "paquet" });
    assert.equal($("ar-name").textContent, "paquet.zip");
    assert.match($("ar-summary").textContent, /^Archive ZIP, 625 entrée\(s\), .+ décompressés, archive de 4[,.]0 Kio\. 4 alerte\(s\) ci-dessous\.$/);
    const alerts = [...$("ar-alerts").children].map((li) => li.textContent);
    assert.deepEqual(alerts.map((a) => a.slice(0, 12)), ["1 programme(", "2 chemin(s) ", "Bombe de déc", "1 fichier(s)"]);
    assert.equal(body().length, 500, "500 lignes d'abord");
    assert.deepEqual(body().slice(0, 5).map((r) => r.cells[0].textContent), [
      "docs/", "outil.exe programme", "../evil.txt chemin dangereux", "raccourci lien", "secret.doc chiffré",
    ]);
    assert.equal(body()[0].cells[1].textContent, "—", "un dossier n'a pas de taille");
    assert.equal($("ar-count").textContent, "625 entrée(s). 500 montrées.");
    assert.equal(document.activeElement?.id, "ar-filter");
    assert.deepEqual(await audit(dialog), []);
    // « Afficher plus » : tout, puis le focus va au tableau.
    $("ar-more").focus();
    $("ar-more").click();
    await settle();
    assert.equal(body().length, 625);
    assert.equal($("ar-more").hidden, true);
    assert.equal(document.activeElement?.id, "ar-box");
    // Tri par taille : décroissant d'abord, inconnues en bas ; puis croissant.
    const sizeHead = $("ar-table").tHead.rows[0].cells[1];
    sizeHead.firstElementChild.click();
    await settle();
    assert.equal(sizeHead.getAttribute("aria-sort"), "descending");
    // Sens du tri dit par la ligne polie (NVDA ne relit pas l'en-tête sous le focus).
    assert.equal($("ar-count").textContent, "625 entrée(s), triées par Taille, ordre décroissant.");
    assert.equal(body()[0].cells[0].textContent, "outil.exe programme");
    assert.equal(body().at(-1).cells[0].textContent, "raccourci lien");
    sizeHead.firstElementChild.click();
    await settle();
    assert.equal(sizeHead.getAttribute("aria-sort"), "ascending");
    assert.equal($("ar-table").tHead.rows[0].cells[0].hasAttribute("aria-sort"), false);
    // Filtre sans casse ; Entrée ne ferme pas la boîte.
    $("ar-filter").value = "F01";
    $("ar-filter").dispatchEvent(new window.Event("input"));
    await settle();
    assert.equal(body().length, 10);
    assert.equal($("ar-count").textContent,
      "10 entrée(s) sur 625 correspondent au filtre, triées par Taille, ordre croissant.");
    key($("ar-filter"), "Enter");
    assert.ok(dialog.open);
    dialog.close();
    await settle();
    assert.equal(document.activeElement, row("paquet"), "focus rendu à la ligne");

    // Propriétés : section et bouton ; focus rendu au bouton.
    row("paquet").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-archive").hidden, false);
    assert.deepEqual(await audit($("details")), []);
    $("d-archive-show").focus();
    $("d-archive-show").click();
    await settle();
    assert.ok(dialog.open && $("details").open);
    assert.deepEqual(asked.at(-1), { taskId: "paquet" });
    assert.equal($("ar-filter").value, "", "filtre remis à zéro");
    assert.equal(body().length, 500);
    dialog.close();
    await settle();
    assert.equal(document.activeElement?.id, "d-archive-show");
    await closeAll();
    // Une tâche finie qui n'est pas une archive : ni section, ni entrée du menu.
    row("fini").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-archive").hidden, true);
    await closeAll();
    row("fini").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("fini").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    assert.equal(document.querySelector('#menu [data-command="archive"]').disabled, true);
    await closeAll();

    // Torrent : bouton « Contenu » sur chaque fichier d'archive reçu en entier.
    const torrent = task("torrentarc", "seeding", { kind: "torrent", fileName: "Lot", displayName: "Lot", doneBytes: 100 * MIB });
    ENGINE["task.get"] = (params) => params.taskId === "torrentarc"
      ? { ...torrent, sources: [], files: [
        { index: 0, path: "Lot/lisez-moi.txt", length: 10, doneBytes: 10, selected: true },
        { index: 1, path: "Lot/sources.tar.xz", length: 50, doneBytes: 50, selected: true },
        { index: 2, path: "Lot/extra.zip", length: 50, doneBytes: 0, selected: false },
      ] }
      : original.get(params);
    notify("task.added", { task: torrent });
    await settle();
    row("torrentarc").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-archive").hidden, true, "un torrent : par fichier");
    const shown = [...$("d-files").tBodies[0].rows].map((r) => !r.cells[4].firstElementChild.hidden);
    assert.deepEqual(shown, [false, true, false]);
    assert.deepEqual(await audit($("details")), []);
    const button = $("d-files").tBodies[0].rows[1].cells[4].firstElementChild;
    assert.equal(button.getAttribute("aria-label"), "Contenu de Lot/sources.tar.xz");
    button.click();
    await settle();
    assert.deepEqual(asked.at(-1), { taskId: "torrentarc", fileIndex: 1 });
    assert.equal($("ar-name").textContent, "Lot/sources.tar.xz");
    dialog.close();
    await settle();
    assert.equal(document.activeElement, button);
    await closeAll();

    // Refus montrés dans la boîte : lisible après le téléchargement (pas une erreur), abîmée.
    reply = () => { throw { code: "ARCHIVE_AFTER_DOWNLOAD", message: "le contenu sera visible après le téléchargement" }; };
    $("tb-add").click();
    await settle();
    const urls = $("urls");
    const add = $("add-archive");
    urls.value = "https://exemple.org/a.zip\nhttps://exemple.org/b.zip";
    urls.dispatchEvent(new window.Event("input"));
    assert.equal(add.disabled, true, "une seule adresse");
    urls.value = "https://exemple.org/sources.tar.xz";
    urls.dispatchEvent(new window.Event("input"));
    assert.equal(add.disabled, false);
    add.focus();
    add.click();
    await settle();
    assert.deepEqual(asked.at(-1), { url: "https://exemple.org/sources.tar.xz" });
    assert.ok(dialog.open && $("add-dialog").open);
    assert.match($("ar-summary").textContent, /^Le contenu sera visible après le téléchargement/);
    assert.equal($("ar-summary").classList.contains("warn"), false);
    assert.equal($("ar-body").hidden, true);
    assert.equal(document.activeElement?.id, "ar-close");
    assert.deepEqual(await audit(dialog), []);
    dialog.close();
    await settle();
    assert.equal(document.activeElement, add);
    reply = () => { throw { code: "ARCHIVE_DAMAGED", message: "archive abîmée : en-tête" }; };
    add.click();
    await settle();
    assert.equal($("ar-summary").textContent, "Archive abîmée : sa structure est illisible.");
    assert.equal($("ar-summary").classList.contains("warn"), true);
    await closeAll();
    urls.value = "";

    // Bibliothèque : « Voir le contenu » d'une archive présente ; pas pour un autre fichier.
    reply = () => ({ ...listing, format: "7z", entries: entries.slice(0, 3), entryCount: 3, alerts: { executables: 1, unsafePaths: 1, encrypted: 0, bomb: null } });
    const items = [
      libraryEntry({ displayName: "paquet.7z", finalPath: "/dl/paquet.7z" }),
      libraryEntry({ historyId: "h2", displayName: "notice.pdf" }),
      libraryEntry({ historyId: "h3", displayName: "vieux.zip", finalPath: "/dl/vieux.zip", present: false }),
    ];
    ENGINE["history.list"] = () => ({ items, nextCursor: null });
    $("tb-history").click();
    await settle();
    const picks = () => [...document.querySelectorAll("#h-table button.pick")];
    picks()[0].click();
    await settle();
    const show = $("hd-archive");
    assert.equal(show.hidden, false);
    assert.equal(show.disabled, false);
    show.focus();
    show.click();
    await settle();
    assert.deepEqual(asked.at(-1), { historyId: "h1" });
    assert.match($("ar-summary").textContent, /^Archive 7z, 3 entrée\(s\)/);
    assert.equal($("ar-more").hidden, true);
    assert.equal($("ar-count").textContent, "3 entrée(s).");
    dialog.close();
    await settle();
    assert.equal(document.activeElement, show);
    picks()[1].click();
    await settle();
    assert.equal($("hd-archive").hidden, true, "pas une archive");
    picks()[2].click();
    await settle();
    assert.equal($("hd-archive").hidden, false);
    assert.equal($("hd-archive").disabled, true, "introuvable");
  } finally {
    delete ENGINE["archive.list"];
    ENGINE["task.get"] = original.get;
    ENGINE["history.list"] = original.list;
    await closeAll();
    notify("task.removed", { taskIds: ["paquet", "torrentarc"] });
    await settle();
  }
});

test("antivirus : onglet des Options, état « Suspect », jamais ouvert, Propriétés et VirusTotal (SPEC 7.26)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const sent = { set: [], test: [] };
  let saved = { enabled: false, antivirus: null, program: null, args: [], timeoutSeconds: 600, hasVirustotalKey: false };
  ENGINE["scan.get"] = () => saved;
  ENGINE["scan.set"] = (params) => {
    sent.set.push(params);
    const { virustotalKey, ...rest } = params;
    saved = { ...saved, ...rest };
    if ("virustotalKey" in params) saved.hasVirustotalKey = virustotalKey !== null;
    return saved;
  };
  ENGINE["scan.test"] = (params) => { sent.test.push(params); return { state: "clean", detail: null, antivirus: "custom" }; };
  const scan = { state: "suspect", detail: "Eicar-Signature", at: NOW, antivirus: "clamav" };
  const original = ENGINE["task.get"];
  const virus = task("virus", "completed", { doneBytes: 100 * MIB, finishedAt: NOW, scan });
  ENGINE["task.get"] = ({ taskId }) => (taskId === "virus" ? { ...virus, ...DETAILS } : original({ taskId }));
  notify("task.added", { task: virus });
  await settle();
  try {
    // Options › Antivirus : Defender caché hors de Windows, « Essayer » sans antivirus grisé.
    $("tb-settings").click();
    await settle();
    $("tab-scan").click();
    await settle();
    assert.ok(calls.includes("scan.get"));
    assert.equal($("scan-antivirus").querySelector('option[value="defender"]').hidden, true);
    assert.equal($("scan-test").disabled, true);
    assert.equal($("scan-custom").hidden, true);
    assert.equal($("scan-vt-state").textContent, "Aucune clé enregistrée.");
    assert.deepEqual(await audit($("panel-scan")), []);
    // Un autre programme : ses champs ; un délai illisible est lié à son champ.
    $("scan-antivirus").value = "custom";
    $("scan-antivirus").dispatchEvent(new window.Event("change"));
    assert.equal($("scan-custom").hidden, false);
    $("scan-program").value = " /usr/bin/av ";
    $("scan-args").value = "--x\n\n {chemin} ";
    $("scan-timeout").value = "0";
    $("scan-enabled").checked = true;
    $("scan-save").click();
    await settle();
    assert.equal(sent.set.length, 0);
    assert.equal(document.activeElement, $("scan-timeout"));
    assert.equal($("scan-timeout").getAttribute("aria-invalid"), "true");
    assert.ok($("scan-timeout").getAttribute("aria-describedby").split(" ").includes("scan-error-text"));
    $("scan-timeout").value = "5";
    $("scan-save").click();
    await settle();
    assert.deepEqual(sent.set.at(-1), { antivirus: "custom", program: "/usr/bin/av", args: ["--x", "{chemin}"], timeoutSeconds: 300, enabled: true });
    assert.equal($("scan-timeout").hasAttribute("aria-invalid"), false);
    // « Essayer » : les valeurs du formulaire, sans `enabled`.
    $("scan-test").click();
    await settle();
    assert.deepEqual(sent.test.at(-1), { antivirus: "custom", program: "/usr/bin/av", args: ["--x", "{chemin}"], timeoutSeconds: 300 });
    assert.match($("scan-status").textContent, /fichier d'essai sain/);
    // Clé VirusTotal : vide refusée, liée au champ ; rangée, puis retirée.
    $("scan-vt-save").click();
    await settle();
    assert.equal(document.activeElement, $("scan-vt-key"));
    $("scan-vt-key").value = " ma-cle ";
    $("scan-vt-save").click();
    await settle();
    assert.deepEqual(sent.set.at(-1), { virustotalKey: "ma-cle" });
    assert.equal($("scan-vt-key").value, "", "jamais gardée dans le champ");
    assert.match($("scan-vt-state").textContent, /Une clé est enregistrée/);
    assert.equal($("scan-vt-remove").disabled, false);
    $("scan-vt-remove").click();
    await settle();
    assert.deepEqual(sent.set.at(-1), { virustotalKey: null });
    await closeAll();

    // Liste : « Suspect » à la place de « Terminé », et la pastille.
    assert.equal(row("virus").querySelector(".state").textContent, "Suspect");
    assert.equal(row("virus").dataset.scan, "suspect");
    // « Ouvrir » : la boîte le refuse et propose le dossier ; rien n'est ouvert.
    row("virus").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("virus").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    const opener = document.querySelector('#menu [data-command="open"]');
    assert.equal(opener.disabled, false);
    const before = calls.length;
    opener.click();
    await settle();
    assert.ok($("suspect-dialog").open);
    assert.equal(calls.slice(before).includes("open_file"), false);
    assert.match($("suspect-text").textContent, /« virus\.iso » a été jugé suspect par l'antivirus \(Eicar-Signature\)/);
    assert.deepEqual(await audit($("suspect-dialog")), []);
    $("suspect-reveal").click();
    await settle();
    assert.ok(calls.slice(before).includes("reveal_file"));
    assert.equal($("suspect-dialog").open, false);
    // Fermée avant l'Explorateur, fenêtre encore active (essai de l'interface du 2026-12-17).
    assert.equal(REVEALS.at(-1), false);

    // Propriétés : le verdict, « Analyser » et « Chercher sur VirusTotal ».
    ENGINE["scan.virustotal"] = () => ({ sha256: "a".repeat(64), found: true, malicious: 2, suspicious: 1, harmless: 0, undetected: 60, lastAnalysis: NOW, link: "https://www.virustotal.com/gui/file/aaa" });
    ENGINE["scan.run"] = () => ({ state: "clean", detail: null, at: NOW, antivirus: "clamav" });
    row("virus").dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-scan").hidden, false);
    assert.match($("d-scan-text").textContent, /^Suspect : Eicar-Signature \(ClamAV, /);
    assert.equal($("d-scan-vt-open").hidden, true);
    $("d-scan-vt").click();
    await settle();
    assert.match($("d-scan-status").textContent, /^VirusTotal : 2 antivirus sur 63 le jugent malveillant, 1 suspect\./);
    assert.equal($("d-scan-vt-open").hidden, false);
    $("d-scan-vt-open").click();
    await settle();
    assert.equal(LIBRARY.pages.at(-1), "https://www.virustotal.com/gui/file/aaa");
    ENGINE["scan.virustotal"] = () => { throw { code: "SCAN_NO_KEY", message: "aucune clé" }; };
    $("d-scan-vt").click();
    await settle();
    assert.equal($("d-scan-status").textContent, "Aucune clé VirusTotal : ajoutez la vôtre dans Options › Antivirus.");
    assert.equal($("d-scan-vt-open").hidden, true);
    $("d-scan-run").click();
    await settle();
    assert.match($("d-scan-status").textContent, /^Analyse terminée : Sain \(ClamAV, /);
    assert.deepEqual(await audit($("details")), []);
  } finally {
    for (const method of ["scan.get", "scan.set", "scan.test", "scan.virustotal", "scan.run"]) delete ENGINE[method];
    ENGINE["task.get"] = original;
    await closeAll();
    notify("task.removed", { taskIds: ["virus"] });
    await settle();
  }
});

test("réglages : export par groupes, import avec aperçu, garde-fous, secrets à saisir, projets en pause (SPEC 7.27)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const sent = [];
  const item = (group, kind, name, action, extra = {}) => ({
    group, kind, name, action, reason: null, detail: null, changes: [], warnings: [], value: null, ...extra,
  });
  const ITEMS = [
    item("engine", "setting", "downloads.dir", "replace", { changes: [{ field: "downloads.dir", from: "/home/essai/Téléchargements", to: "/home/essai/Autre" }] }),
    item("rules", "rule", "Analyse", "add", { warnings: ["COMMAND_DISABLED"], value: { name: "Analyse", enabled: false, match: { extensions: ["exe"] }, actions: { folder: "/home/essai/Démarrage", command: { program: "/usr/bin/av", args: ["{chemin}"] } } } }),
    item("rules", "rule", "Archives", "add", { warnings: ["TRASH_DISABLED"], value: { name: "Archives", enabled: true, match: {}, actions: { extract: { trash: false } } } }),
    item("rules", "project", "Veille", "add", { warnings: ["PAUSED"] }),
    item("accounts", "notify", "Téléphone", "replace", { changes: [{ field: "url", from: "https://ntfy.sh/a", to: "https://ntfy.sh/b" }], warnings: ["NOTIFY_DISABLED", "TOKEN_NEEDED"] }),
    item("accounts", "hostKey", "sftp.exemple.org:22", "skip", { reason: "KEY_DIFFERENT" }),
    item("library", "entry", "debian.iso", "same"),
  ];
  const TO_ENTER = [
    { kind: "proxyPassword" },
    { kind: "notifyToken", name: "Bureau" },
    { kind: "login", site: "https://autre.exemple.org", username: "moi", allowPlain: false, keyPath: null },
  ];
  ENGINE["settings.export"] = (params) => {
    sent.push(["settings.export", params]);
    return { document: { format: "aurodownloader-settings", version: 1, settings: { "downloads.dir": "/x" } } };
  };
  ENGINE["settings.import"] = (params) => {
    sent.push(["settings.import", params]);
    const groups = params.groups ?? ["engine", "rules", "accounts", "library"];
    const items = ITEMS.filter((i) => groups.includes(i.group));
    if (params.apply) items.push(item("rules", "project", "Refusé", "failed", { reason: "INVALID_PARAMS", detail: "dossier invalide" }));
    const toEnter = TO_ENTER.filter((e) => groups.includes(e.kind === "proxyPassword" ? "engine" : "accounts"));
    return { items, toEnter, ignored: 0, applied: params.apply === true };
  };
  try {
    $("tb-settings").click();
    await settle();
    $("tab-general").click();
    await settle();
    assert.ok(!$("settings-file-section").classList.contains("lacks"), "rubrique montrée au bureau");
    assert.equal($("settings-enter-box").hidden, true);

    // Export : au moins un groupe ; les groupes cochés, puis le fichier choisi.
    $("settings-export").click();
    await settle();
    assert.ok($("export-dialog").open);
    assert.deepEqual(await audit($("export-dialog")), []);
    for (const box of document.querySelectorAll('input[name="ex-group"]')) box.checked = false;
    $("ex-save").click();
    await settle();
    assert.equal(sent.length, 0);
    assertAlertIn($("export-dialog"), /au moins un groupe/);
    for (const box of document.querySelectorAll('input[name="ex-group"]')) box.checked = box.value !== "library";
    // Renoncer dans la boîte d'enregistrement : rien n'est fermé.
    $("ex-save").click();
    await settle();
    assert.deepEqual(sent.pop(), ["settings.export", { groups: ["engine", "rules", "accounts"] }]);
    assert.ok($("export-dialog").open);
    SETTINGS_FILE.savePath = "/home/essai/reglages.json";
    $("ex-save").click();
    await settle();
    assert.equal($("export-dialog").open, false);
    const saved = SETTINGS_FILE.saved.at(-1);
    assert.match(saved.name, /^aurodownloader-reglages-\d{4}-\d\d-\d\d\.json$/);
    assert.equal(JSON.parse(saved.text).format, "aurodownloader-settings");
    sent.length = 0;

    // Import : un fichier qui n'est pas du JSON est dit dans la rubrique, sans appel.
    SETTINGS_FILE.pick = "/home/essai/reglages.json";
    SETTINGS_FILE.text = "pas du json";
    $("settings-import").click();
    await settle();
    assert.equal(sent.length, 0);
    assert.equal($("settings-file-error").hidden, false);
    assert.match($("settings-file-error").textContent, /pas du JSON lisible/);
    SETTINGS_FILE.text = JSON.stringify({
      format: "aurodownloader-settings", version: 1, exportedAt: NOW, appVersion: "0.2.6", platform: "windows",
      settings: { "downloads.dir": "/home/essai/Autre" }, rules: [{ name: "Analyse" }], notify: [{ name: "Téléphone" }],
      library: [{ fileName: "debian.iso" }], hostKeys: [],
    });
    $("settings-import").click();
    await settle();
    assert.equal($("settings-file-error").hidden, true);
    assert.deepEqual(sent.pop(), ["settings.import", { document: JSON.parse(SETTINGS_FILE.text) }]);
    assert.ok($("import-dialog").open);
    assert.equal(document.activeElement, $("im-apply"));
    assert.match($("im-source").textContent, /^reglages\.json, exporté le .*, depuis Windows, version 0\.2\.6$/);
    const list = () => $("im-list").textContent;
    assert.match(list(), /Remplacement — Réglage downloads\.dir : \/home\/essai\/Téléchargements → \/home\/essai\/Autre/);
    assert.match(list(), /Ajout — Règle « Analyse » ; commande de fin désactivée, à revoir/);
    assert.match(list(), /programme : \/usr\/bin\/av \{chemin\}/);
    // Les valeurs, pas seulement les noms des champs (audit de la phase 9, P2).
    assert.match(list(), /extensions : exe/);
    assert.match(list(), /dossier : \/home\/essai\/Démarrage/);
    assert.match(list(), /Règle « Archives » ; mise à la corbeille non importée, à cocher à la main/);
    assert.match(list(), /extraire l'archive : oui/);
    assert.match(list(), /adresse : https:\/\/ntfy\.sh\/a → https:\/\/ntfy\.sh\/b/);
    assert.match(list(), /Ajout — Projet « Veille » ; en pause/);
    assert.match(list(), /Notification « Téléphone » \(url\) ; désactivée, à revoir avant de l'activer ; jeton à saisir/);
    assert.match(list(), /Écarté — Clé SSH « sftp\.exemple\.org:22 » ; une autre clé est déjà acceptée/);
    assert.match(list(), /1 élément\(s\) identique\(s\)/);
    assert.equal($("im-group-engine-count").textContent, "(1 changement(s))");
    assert.equal($("im-group-library-count").textContent, "(aucun changement)");
    assert.match($("im-enter").textContent, /Mot de passe du proxy/);
    assert.deepEqual(await audit($("import-dialog")), []);

    // Un groupe décoché : ni ses éléments, ni ses secrets ; puis « Importer ».
    $("im-group-engine").checked = false;
    $("im-group-engine").dispatchEvent(new window.Event("change"));
    assert.doesNotMatch(list(), /downloads\.dir/);
    assert.doesNotMatch($("im-enter").textContent, /proxy/);
    $("im-apply").click();
    await settle();
    assert.deepEqual(sent.pop(), ["settings.import", { document: JSON.parse(SETTINGS_FILE.text), groups: ["rules", "accounts", "library"], apply: true }]);
    assert.ok($("import-dialog").open, "le résultat se lit dans la boîte");
    assert.equal($("im-apply").hidden, true);
    assert.equal($("im-close").textContent, "Fermer");
    assert.equal(document.activeElement, $("im-close"));
    assert.equal($("im-list-title").textContent, "Ce qui a changé");
    assert.equal($("im-group-engine-count").textContent, "(non importé)");
    assert.match(list(), /Refusé — Projet « Refusé » ; dossier invalide/);
    assert.equal($("im-status").textContent, "Import terminé : 3 ajout(s), 1 remplacement(s), 1 refusé(s).");
    assert.deepEqual(await audit($("import-dialog")), []);
    // jsdom ne ferme pas une boîte par son formulaire `method="dialog"` : fermée comme le ferait
    // « Fermer ».
    $("import-dialog").close("cancel");
    await settle();

    // Secrets à saisir : listés dans la rubrique, un bouton pour chacun.
    assert.equal($("settings-enter-box").hidden, false);
    const buttons = [...$("settings-enter").querySelectorAll("button")];
    assert.deepEqual(buttons.map((b) => b.getAttribute("aria-label")), [
      "Saisir : Jeton de la destination « Bureau »",
      "Saisir : Mot de passe de moi sur https://autre.exemple.org",
    ]);
    assert.deepEqual(await audit($("panel-general")), []);
    buttons[1].click();
    await settle();
    assert.equal($("tab-logins").getAttribute("aria-selected"), "true");
    assert.ok($("login-dialog").open);
    assert.equal($("login-site").value, "https://autre.exemple.org");
    assert.equal($("login-user").value, "moi");
    assert.equal($("login-password").required, true, "identifiants à créer, avec leur mot de passe");
    assert.equal($("login-keep-note").hidden, true);
    assert.equal(document.activeElement, $("login-password"));
    $("login-dialog").close();
    await settle();
    assert.equal(document.activeElement, $("logins"), "focus rendu dans la rubrique montrée");
    // « Effacer cette liste ».
    $("tab-general").click();
    await settle();
    $("settings-enter-clear").click();
    await settle();
    assert.equal($("settings-enter-box").hidden, true);
    assert.equal(document.activeElement, $("settings-import"));
    await closeAll();

    // Projets : un projet programmé se met en pause, puis reprend ; le focus reste au bouton.
    listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities: ["media", "linkscan", "crawl", "site", "projects"], scope: "admin" } } });
    await settle();
    // Reconnecté : l'instantané est relu, révision 1 (comme le test des projets).
    rev = 1;
    ENGINE["project.pause"] = (params) => { sent.push(["project.pause", params]); return {}; };
    const veille = {
      projectId: "pause1", name: "Veille", kind: "crawl", pageUrl: "https://exemple.org/veille/", depth: 1, maxPages: 200,
      maxBytes: null, exclude: null, sameFolder: false, ignoreRobots: false,
      filters: { extensions: ["pdf"], regex: null, minSize: null, maxSize: null }, copySite: false, keepTree: false,
      destDir: "/home/essai/Veille", queueId: null, schedule: { every: 7200 }, nextRunAt: NOW + 3600_000,
      taskId: null, lastRunAt: null, lastSkippedAt: null, publicOnly: false, paused: false,
    };
    notify("project.updated", { projectId: "pause1", project: veille });
    await settle();
    $("tb-projects").click();
    await settle();
    const pauseButton = () => $("pj-table").querySelector('tr[data-project="pause1"] button[data-action="pause"]');
    assert.equal(pauseButton().getAttribute("aria-label"), "Mettre en pause Veille");
    pauseButton().focus();
    pauseButton().click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.pause", { projectId: "pause1", paused: true }]);
    notify("project.updated", { projectId: "pause1", project: { ...veille, paused: true, nextRunAt: null } });
    await settle();
    const cells = [...$("pj-table").querySelector('tr[data-project="pause1"]').cells].map((c) => c.textContent);
    assert.match(cells[2], /\(en pause\)$/);
    assert.equal(cells[3], "—");
    assert.equal(pauseButton().getAttribute("aria-label"), "Reprendre Veille");
    assert.equal(document.activeElement, pauseButton());
    assert.deepEqual(await audit($("projects-dialog")), []);
    pauseButton().click();
    await settle();
    assert.deepEqual(sent.pop(), ["project.pause", { projectId: "pause1", paused: false }]);
  } finally {
    await closeAll();
    SETTINGS_FILE.pick = null;
    SETTINGS_FILE.savePath = null;
    notify("project.updated", { projectId: "pause1", project: null });
    await settle();
  }
});

// Extraction d'une archive (phase 10, SPEC §7.28, lot 4).
test("extraction d'une archive : menu, mot de passe refusé, avancement, résultat et corbeille, bombe, annulation, torrent, « Contenu » et bibliothèque (SPEC 7.28)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  // Lue avec `limit` 1 : coupée, ce que la boîte ne doit pas signaler (essai du 2026-12-22).
  const listing = {
    format: "zip", archiveSize: 4096, entryCount: 3, totalSize: 3 * MIB, truncated: true, entries: [],
    listEncrypted: false, multiVolume: false, alerts: { executables: 0, unsafePaths: 0, encrypted: 1, bomb: null },
  };
  const extraction = (over = {}) => ({
    extractId: "x1", taskId: "lot", historyId: null, fileIndex: null, archive: "/home/essai/Téléchargements/lot.zip",
    destDir: "/home/essai/Téléchargements", state: "queued", byRule: false, totalBytes: 3 * MIB, doneBytes: 0,
    path: null, isFile: false, report: null, error: null, createdAt: NOW, finishedAt: null, ...over,
  });
  // À la révision courante, sans l'augmenter (SPEC §6.10).
  const note = (over) => listeners.engine({
    payload: { kind: "message", message: { method: "extract.updated", params: { rev, extraction: extraction(over) } } },
  });
  const asked = { list: [], start: [], cancel: [] };
  let list = () => listing;
  let start = () => extraction();
  ENGINE["archive.list"] = (params) => { asked.list.push(params); return list(params); };
  ENGINE["extract.start"] = (params) => { asked.start.push({ ...params }); return start(params); };
  ENGINE["extract.cancel"] = (params) => { asked.cancel.push(params); return {}; };
  const original = { get: ENGINE["task.get"], list: ENGINE["history.list"] };
  notify("task.added", { task: task("lot", "completed", { fileName: "lot.zip", displayName: "lot.zip", doneBytes: 100 * MIB, finishedAt: NOW }) });
  await settle();
  const dialog = $("extract-dialog");
  const errorOf = (field) => $(field.getAttribute("aria-describedby").split(" ")[0]).textContent;
  const report = () => [...$("xt-report").children].map((li) => li.textContent);
  try {
    // Menu contextuel : liste lue (une entrée), alerte, mot de passe demandé, corbeille proposée.
    row("lot").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("lot").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    const item = document.querySelector('#menu [data-command="extract"]');
    assert.equal(item.textContent, "Extraire l'archive…");
    assert.equal(item.disabled, false);
    item.click();
    await settle();
    assert.ok(dialog.open);
    assert.deepEqual(asked.list.at(-1), { taskId: "lot", limit: 1 });
    assert.equal($("xt-name").textContent, "lot.zip");
    assert.match($("xt-summary").textContent, /^Archive ZIP, 3[,.]0 Mio décompressés\. 1 alerte\(s\) ci-dessous\.$/);
    assert.deepEqual([...$("xt-alerts").children].map((li) => li.textContent), ["1 fichier(s) protégé(s) par mot de passe."]);
    assert.equal($("xt-password-field").hidden, false);
    assert.equal($("xt-confirm-field").hidden, true);
    assert.equal($("xt-trash-field").hidden, false);
    assert.equal(document.activeElement?.id, "xt-password");
    assert.deepEqual(await audit(dialog), []);

    // Mot de passe faux : rien d'envoyé de plus, champ vidé, erreur liée avant le focus.
    start = () => { throw { code: "EXTRACT_BAD_PASSWORD", message: "mot de passe faux" }; };
    $("xt-password").value = "pas-le-bon";
    key($("xt-password"), "Enter");
    await settle();
    assert.ok(dialog.open, "Entrée extrait, ne ferme pas");
    assert.deepEqual(asked.start.at(-1), { taskId: "lot", password: "pas-le-bon" });
    assert.equal($("xt-password").value, "");
    assert.equal($("xt-password").getAttribute("aria-invalid"), "true");
    assert.equal(errorOf($("xt-password")), "Mot de passe faux : rien n'a été extrait.");
    assert.equal(document.activeElement?.id, "xt-password");

    // Juste, corbeille cochée : avancement, puis résultat ; la corbeille arrive après.
    start = () => extraction();
    $("xt-password").value = "secret-auro";
    $("xt-trash").checked = true;
    $("xt-go").click();
    await settle();
    assert.deepEqual(asked.start.at(-1), { taskId: "lot", password: "secret-auro", trash: true });
    assert.equal($("xt-password").value, "", "jamais gardé");
    const alertBox = dialog.querySelector('[data-live="alert"]');
    assert.equal(alertBox.hidden, true, "le refus d'avant n'est plus montré");
    assert.equal(alertBox.textContent, "");
    assert.equal($("xt-form").hidden, true);
    assert.equal($("xt-progress-row").hidden, false);
    assert.equal(document.activeElement?.id, "xt-stop");
    assert.equal($("xt-summary").textContent, "Extraction en attente : deux à la fois au plus.");
    note({ state: "running", doneBytes: MIB });
    await settle();
    assert.equal($("xt-summary").textContent, "Extraction en cours…");
    assert.match($("xt-bytes").textContent, /^1[,.]0 Mio sur 3[,.]0 Mio$/);
    // Une autre extraction : ignorée.
    note({ extractId: "autre", state: "failed", error: { code: "EXTRACT_FAILED", cause: "io", message: "x" } });
    await settle();
    assert.equal($("xt-summary").textContent, "Extraction en cours…");
    const done = {
      state: "done", doneBytes: 3 * MIB, path: "/home/essai/Téléchargements/lot",
      report: { files: 3, dirs: 1, bytes: 3 * MIB, skippedUnsafe: 0, skippedEncrypted: 0, skippedMethod: 0, renamed: 0, executables: 1 },
    };
    note(done);
    await settle();
    assert.match($("xt-summary").textContent, /^Extraction finie : 3 fichier\(s\), 1 dossier\(s\), 3[,.]0 Mio\.$/);
    assert.equal($("xt-path").textContent, "/home/essai/Téléchargements/lot");
    assert.deepEqual(report(), [
      "1 programme(s) ou script(s) : à n'ouvrir que si la source est sûre.", "Mise de l'archive à la corbeille…",
    ]);
    assert.equal($("xt-stop").hidden, true);
    assert.equal(document.activeElement?.id, "xt-reveal");
    assert.deepEqual(await audit(dialog), []);
    note({ ...done, report: { ...done.report, trashed: true } });
    await settle();
    assert.equal(report().at(-1), "Archive mise à la corbeille.");
    assert.equal($("xt-summary").textContent, "Archive mise à la corbeille.");
    // Gardée exprès : entrées laissées de côté, ou fichier changé (audit de la phase 10, Q1, Q5).
    note({ ...done, report: { ...done.report, skippedUnsafe: 2, trashed: false, trashKept: "skipped", trashError: "2 entrée(s) non extraite(s)" } });
    await settle();
    assert.equal(report().at(-1), "Archive gardée : 2 entrée(s) non extraite(s).");
    assert.equal($("xt-summary").textContent, "Archive gardée : 2 entrée(s) non extraite(s).");
    note({ ...done, report: { ...done.report, trashed: false, trashKept: "changed", trashError: "x" } });
    await settle();
    assert.equal(report().at(-1), "Archive gardée : elle a changé depuis le début de l'extraction.");
    const before = calls.length;
    $("xt-reveal").click();
    await settle();
    assert.ok(calls.slice(before).includes("reveal_file"));
    dialog.close();
    await settle();
    assert.equal(document.activeElement, row("lot"), "focus rendu à la ligne");

    // Archive jugée suspecte : le verdict est rappelé en premier, extraire reste permis (Q8) ;
    // une extraction de cette archive déjà en cours : dit en clair (Q6).
    const scanned = (state) => notify("task.updated", {
      taskId: "lot", scan: state && { state, detail: "Essai", at: NOW, antivirus: "clamav" },
    });
    scanned("suspect");
    await settle();
    row("lot").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("lot").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    document.querySelector('#menu [data-command="extract"]').click();
    await settle();
    assert.equal($("xt-alerts").firstElementChild.textContent,
      "Cette archive a été jugée suspecte par l'antivirus : ses fichiers peuvent être dangereux.");
    assert.match($("xt-summary").textContent, /2 alerte\(s\) ci-dessous\.$/);
    assert.equal($("xt-go").disabled, false);
    start = () => { throw { code: "EXTRACT_BUSY", message: "déjà" }; };
    $("xt-go").click();
    await settle();
    assertAlertIn(dialog, /déjà en cours d'extraction/);
    dialog.close();
    scanned(null);
    await settle();

    // Propriétés : bombe signalée, refus sans la case, puis confirmée ; annulation.
    list = () => ({ ...listing, alerts: { encrypted: 0, bomb: "ratio" } });
    start = (params) => {
      if (!params.confirm) throw { code: "EXTRACT_CONFIRM", message: "bombe", data: { bomb: "ratio" } };
      return extraction({ extractId: "x2" });
    };
    row("lot").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-archive-extract").hidden, false);
    $("d-archive-extract").focus();
    $("d-archive-extract").click();
    await settle();
    assert.ok(dialog.open && $("details").open);
    assert.equal($("xt-password-field").hidden, true);
    assert.equal($("xt-confirm-field").hidden, false);
    assert.equal(document.activeElement?.id, "xt-go");
    $("xt-go").click();
    await settle();
    assert.deepEqual(asked.start.at(-1), { taskId: "lot" }, "corbeille décochée à l'ouverture");
    assert.equal(document.activeElement?.id, "xt-confirm");
    assert.match(errorOf($("xt-confirm")), /^Bombe de décompression possible/);
    $("xt-confirm").checked = true;
    $("xt-go").click();
    await settle();
    assert.deepEqual(asked.start.at(-1), { taskId: "lot", confirm: true });
    assert.equal(dialog.querySelector('[data-live="alert"]').hidden, true);
    note({ extractId: "x2", state: "running" });
    await settle();
    $("xt-stop").click();
    await settle();
    assert.deepEqual(asked.cancel.at(-1), { extractId: "x2" });
    note({ extractId: "x2", state: "canceled" });
    await settle();
    assert.equal($("xt-summary").textContent, "Extraction annulée : rien n'a été gardé.");
    assert.equal(document.activeElement?.id, "xt-close");
    dialog.close();
    await settle();
    assert.equal(document.activeElement?.id, "d-archive-extract");
    await closeAll();

    // Torrent : « Extraire… » par fichier reçu en entier, jamais pour un RAR ; sans corbeille.
    list = () => listing;
    start = () => extraction({ extractId: "x3", state: "failed", error: { code: "EXTRACT_FAILED", cause: "disk_full", message: "disque plein" } });
    const torrent = task("lotorrent", "seeding", { kind: "torrent", fileName: "Lot", displayName: "Lot", doneBytes: 100 * MIB });
    ENGINE["task.get"] = (params) => params.taskId === "lotorrent"
      ? { ...torrent, sources: [], files: [
        { index: 0, path: "Lot/lisez-moi.txt", length: 10, doneBytes: 10, selected: true },
        { index: 1, path: "Lot/sources.tar.xz", length: 50, doneBytes: 50, selected: true },
        { index: 2, path: "Lot/extra.rar", length: 50, doneBytes: 50, selected: true },
      ] }
      : original.get(params);
    notify("task.added", { task: torrent });
    await settle();
    row("lotorrent").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-archive").hidden, true);
    const cells = [...$("d-files").tBodies[0].rows].map((r) => r.cells[4]);
    assert.deepEqual(cells.map((c) => c.firstElementChild.hidden), [true, false, false], "« Contenu »");
    assert.deepEqual(cells.map((c) => c.lastElementChild.hidden), [true, false, true], "« Extraire… »");
    const button = cells[1].lastElementChild;
    assert.equal(button.getAttribute("aria-label"), "Extraire Lot/sources.tar.xz");
    assert.deepEqual(await audit($("details")), []);
    button.click();
    await settle();
    assert.deepEqual(asked.list.at(-1), { taskId: "lotorrent", fileIndex: 1, limit: 1 });
    assert.equal($("xt-trash-field").hidden, true, "jamais un fichier d'un torrent");
    // Mot de passe laissé vide : pas envoyé ; échec par manque de place.
    $("xt-go").click();
    await settle();
    assert.deepEqual(asked.start.at(-1), { taskId: "lotorrent", fileIndex: 1 });
    assert.equal($("xt-summary").textContent, "Place insuffisante sur le disque : rien n'a été gardé.");
    assert.ok($("xt-summary").classList.contains("warn"));
    dialog.close();
    await settle();
    assert.equal(document.activeElement, button);
    await closeAll();

    // « Contenu de l'archive » → « Extraire… » : une boîte à la fois, focus rendu à la ligne.
    row("lot").firstElementChild.dispatchEvent(new window.MouseEvent("click", { bubbles: true }));
    row("lot").focus();
    key(document.querySelector("#grid tbody"), "ContextMenu");
    await settle();
    document.querySelector('#menu [data-command="archive"]').click();
    await settle();
    assert.equal($("ar-extract").hidden, false);
    $("ar-extract").click();
    await settle();
    assert.equal($("archive-dialog").open, false);
    assert.ok(dialog.open);
    assert.deepEqual(asked.list.at(-1), { taskId: "lot", limit: 1 });
    dialog.close();
    await settle();
    assert.equal(document.activeElement, row("lot"));

    // Bibliothèque : une archive présente ; pas un RAR ; pas un fichier introuvable.
    const items = [
      libraryEntry({ displayName: "lot.zip", finalPath: "/dl/lot.zip" }),
      libraryEntry({ historyId: "h2", displayName: "vieux.rar", finalPath: "/dl/vieux.rar" }),
      libraryEntry({ historyId: "h3", displayName: "parti.7z", finalPath: "/dl/parti.7z", present: false }),
    ];
    ENGINE["history.list"] = () => ({ items, nextCursor: null });
    $("tb-history").click();
    await settle();
    const picks = () => [...document.querySelectorAll("#h-table button.pick")];
    picks()[0].click();
    await settle();
    assert.equal($("hd-extract").hidden, false);
    assert.equal($("hd-extract").disabled, false);
    $("hd-extract").focus();
    $("hd-extract").click();
    await settle();
    assert.deepEqual(asked.list.at(-1), { historyId: "h1", limit: 1 });
    dialog.close();
    await settle();
    assert.equal(document.activeElement?.id, "hd-extract");
    picks()[1].click();
    await settle();
    assert.equal($("hd-archive").hidden, false);
    assert.equal($("hd-extract").hidden, true, "RAR : seulement listé");
    picks()[2].click();
    await settle();
    assert.equal($("hd-extract").disabled, true, "introuvable");
  } finally {
    delete ENGINE["archive.list"];
    delete ENGINE["extract.start"];
    delete ENGINE["extract.cancel"];
    ENGINE["task.get"] = original.get;
    ENGINE["history.list"] = original.list;
    await closeAll();
    notify("task.removed", { taskIds: ["lot", "lotorrent"] });
    await settle();
  }
});

test("règle qui extrait, dernière extraction dans les Propriétés et la bibliothèque (SPEC 7.28, lot 4b)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const lines = (id) => [...$(id).children].map((li) => li.textContent);
  const extraction = (over = {}) => ({
    extractId: "e1", taskId: "arch", historyId: null, fileIndex: null, archive: "/dl/arch.zip", destDir: "/dl",
    state: "done", byRule: true, totalBytes: 3 * MIB, doneBytes: 3 * MIB, path: "/dl/arch", isFile: false,
    report: { files: 2, dirs: 1, bytes: 3 * MIB, skippedUnsafe: 0, skippedEncrypted: 1, skippedMethod: 0, renamed: 0, executables: 0, trashed: true },
    error: null, createdAt: NOW, finishedAt: NOW, ...over,
  });
  const note = (over) => listeners.engine({
    payload: { kind: "message", message: { method: "extract.updated", params: { rev, extraction: extraction(over) } } },
  });
  const original = { list: ENGINE["rules.list"], get: ENGINE["task.get"], history: ENGINE["history.list"] };
  let saved = [{
    ruleId: "r1", name: "Archives", enabled: true,
    match: { categories: [], extensions: ["zip"], domains: [], urlRegex: null, nameRegex: null },
    actions: { folder: null, rename: null, command: null, extract: { trash: true } },
  }];
  const sent = [];
  ENGINE["rules.list"] = () => ({ rules: saved });
  ENGINE["rules.set"] = (params) => {
    sent.push(params);
    saved = params.rules.map((r, i) => ({ ...r, ruleId: r.ruleId ?? `r${i + 1}` }));
    return { rules: saved };
  };
  try {
    // Options › Règles : l'action se lit dans le résumé, dans l'ordre de la chaîne.
    $("tb-settings").click();
    await settle();
    $("tab-rules").click();
    await settle();
    assert.equal($("rule-summary").textContent, "Si type .zip, alors extraire l'archive, puis la mettre à la corbeille.");
    $("rule-edit").click();
    await settle();
    assert.ok($("rule-dialog").open);
    assert.equal($("rule-extract").checked, true);
    assert.equal($("rule-trash").checked, true);
    assert.equal($("rule-trash").disabled, false);
    assert.match($("rule-args-note").textContent, /\{extrait\}.*AURO_EXTRACTED/);
    assert.deepEqual(await audit($("rule-dialog")), []);
    // Sans extraction, la corbeille ne vaut rien : grisée, et pas envoyée.
    $("rule-extract").checked = false;
    $("rule-extract").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal($("rule-trash").disabled, true);
    $("rule-save").click();
    await settle();
    assert.equal($("rule-dialog").open, false);
    assert.equal(sent.at(-1).rules[0].actions.extract, null);
    assert.equal($("rule-summary").textContent, "Si type .zip, alors rien.");
    // De nouveau : extraire sans corbeille.
    $("rule-edit").click();
    await settle();
    assert.equal($("rule-extract").checked, false);
    assert.equal($("rule-trash").disabled, true);
    $("rule-extract").checked = true;
    $("rule-extract").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal($("rule-trash").disabled, false);
    assert.equal($("rule-trash").checked, false);
    $("rule-save").click();
    await settle();
    assert.deepEqual(sent.at(-1).rules[0].actions.extract, { trash: false });
    assert.equal($("rule-summary").textContent, "Si type .zip, alors extraire l'archive.");
    await closeAll();

    // Propriétés : la dernière extraction (par la règle), puis une annonce qui la remplace.
    const arch = task("arch", "completed", { fileName: "arch.zip", displayName: "arch.zip", doneBytes: 3 * MIB, finishedAt: NOW });
    const plain = task("plain", "completed", { fileName: "plain.zip", displayName: "plain.zip", doneBytes: MIB, finishedAt: NOW });
    ENGINE["task.get"] = ({ taskId }) => (taskId === "arch"
      ? { ...arch, ...DETAILS, present: true, extract: extraction() }
      : taskId === "plain" ? { ...plain, ...DETAILS, present: false, extract: null } : original.get({ taskId }));
    notify("task.added", { task: arch });
    notify("task.added", { task: plain });
    await settle();
    row("plain").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-extract").hidden, true, "jamais extraite : pas de section");
    // Fichier introuvable (mis à la corbeille, déplacé) : boutons grisés, raison dite.
    assert.equal($("d-archive").hidden, false);
    assert.equal($("d-archive-missing").hidden, false);
    assert.equal($("d-archive-show").disabled, true);
    assert.equal($("d-archive-extract").disabled, true);
    assert.deepEqual(await audit($("details")), []);
    await closeAll();
    row("arch").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-extract").hidden, false);
    assert.equal($("d-archive-missing").hidden, true);
    assert.equal($("d-archive-extract").disabled, false);
    const shown = lines("d-extract-lines");
    assert.match(shown[0], /^Extraite par une règle le .+\.$/);
    assert.equal(shown[1], "/dl/arch");
    assert.match(shown[2], /^2 fichier\(s\), 1 dossier\(s\), 3[,.]0 Mio\.$/);
    assert.deepEqual(shown.slice(3), ["1 fichier(s) protégé(s) par mot de passe sauté(s).", "Archive mise à la corbeille."]);
    assert.equal($("d-extract-reveal").hidden, false);
    assert.deepEqual(await audit($("details")), []);
    const before = calls.length;
    $("d-extract-reveal").click();
    await settle();
    assert.ok(calls.slice(before).includes("reveal_file"));
    note({ extractId: "e2", byRule: false, state: "failed", path: null, report: null, error: { code: "EXTRACT_FAILED", cause: "io", message: "accès refusé" } });
    await settle();
    assert.match(lines("d-extract-lines")[0], /^Extraction en échec le .+\.$/);
    assert.equal(lines("d-extract-lines")[1], "Écriture refusée par le système : rien n'a été gardé.");
    assert.equal($("d-extract-reveal").hidden, true);
    await closeAll();

    // Bibliothèque : refus d'une règle (archive chiffrée), puis extraite à la demande.
    const items = [
      libraryEntry({ displayName: "arch.zip", finalPath: "/dl/arch.zip", taskId: "arch",
        extract: extraction({ state: "refused", path: null, report: null, error: { code: "EXTRACT_PASSWORD_NEEDED", cause: null, message: "m" } }) }),
      libraryEntry({ historyId: "h2", displayName: "autre.zip", finalPath: "/dl/autre.zip", extract: null }),
    ];
    ENGINE["history.list"] = () => ({ items, nextCursor: null });
    $("tb-history").click();
    await settle();
    const picks = () => [...document.querySelectorAll("#h-table button.pick")];
    picks()[0].click();
    await settle();
    assert.equal($("hd-extract-box").hidden, false);
    assert.match(lines("hd-extract-lines")[0], /^Pas extraite par la règle le .+\.$/);
    assert.equal(lines("hd-extract-lines")[1], "Archive protégée par mot de passe : rien n'a été extrait.");
    assert.equal($("hd-extract-reveal").hidden, true);
    assert.deepEqual(await audit($("h-details")), []);
    // Une extraction partie de la tâche de l'entrée vaut pour elle (comme history.list).
    note({ extractId: "e3", byRule: false, report: { files: 1, dirs: 0, bytes: MIB } });
    await settle();
    assert.match(lines("hd-extract-lines")[0], /^Extraite le .+\.$/);
    assert.equal(lines("hd-extract-lines")[1], "/dl/arch");
    assert.equal($("hd-extract-reveal").hidden, false);
    const mark = calls.length;
    $("hd-extract-reveal").click();
    await settle();
    assert.ok(calls.slice(mark).includes("reveal_file"));
    picks()[1].click();
    await settle();
    assert.equal($("hd-extract-box").hidden, true, "jamais extraite");
  } finally {
    ENGINE["rules.list"] = original.list;
    delete ENGINE["rules.set"];
    ENGINE["task.get"] = original.get;
    ENGINE["history.list"] = original.history;
    await closeAll();
    notify("task.removed", { taskIds: ["arch", "plain"] });
    await settle();
  }
});

test("rangement selon l'âge : boîte d'une règle, « Garder ce fichier », « Derniers rangements », bilan (SPEC 7.33)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const original = { list: ENGINE["rules.list"], get: ENGINE["task.get"], history: ENGINE["history.list"] };
  const status = async (capabilities) => {
    listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, scope: "admin", capabilities } } });
    await settle();
    // Reconnecté : l'instantané du faux moteur est relu, révision 1.
    rev = 1;
  };
  let saved = [{
    ruleId: "r1", name: "Vieux", enabled: true,
    match: { categories: [], extensions: ["iso"], domains: [], urlRegex: null, nameRegex: null },
    actions: { folder: null, rename: null, command: null, extract: null, age: { days: 30, action: "move", folder: "Archives" } },
  }];
  const file = (over = {}) => ({
    tidyId: "t1", taskId: "vieux", historyId: "h1", ruleId: "r1", ruleName: "Vieux", action: "move", state: "waiting",
    reason: null, name: "vieux.iso", totalBytes: MIB, finishedAt: NOW, dueAt: NOW, actedAt: null, path: "/dl/vieux.iso",
    folder: "/dl/Archives", toPath: null, error: null, ...over,
  });
  let followed = file();
  let kept = true;
  let listed = { waiting: [file()], recent: [] };
  const sent = [];
  ENGINE["rules.list"] = () => ({ rules: saved });
  ENGINE["rules.set"] = (params) => {
    sent.push(params);
    const age = params.rules[0].actions.age;
    if (age && age.days === null) throw new Error("rules[0] : actions.age.days : de 1 à 3650 jours");
    saved = params.rules.map((r, i) => ({ ...r, ruleId: r.ruleId ?? `r${i + 1}` }));
    return { rules: saved };
  };
  ENGINE["tidy.list"] = () => listed;
  ENGINE["tidy.keep"] = (params) => {
    sent.push(params);
    if (kept) followed = file({ state: "kept", reason: "user", dueAt: null, actedAt: NOW });
    return { kept };
  };
  const old = task("vieux", "completed", { fileName: "vieux.iso", displayName: "vieux.iso", doneBytes: MIB, finishedAt: NOW });
  ENGINE["task.get"] = ({ taskId }) => (taskId === "vieux" ? { ...old, ...DETAILS, present: true, tidy: followed } : original.get({ taskId }));
  try {
    await status(["media", "linkscan", "tidy"]);
    $("tb-settings").click();
    await settle();
    $("tab-rules").click();
    await settle();
    assert.equal($("rule-summary").textContent, "Si type .iso, alors après 30 jours, déplacer vers Archives.");
    assert.equal($("tidy-box").hidden, false);
    assert.match($("tidy-waiting").textContent, /^1 fichier\(s\) à ranger, le premier à partir du \d\d\/\d\d\/\d{4}\.$/);
    assert.equal($("tidy-recent").hidden, true);

    // La boîte : champs repris, puis une erreur du moteur liée au bon champ.
    $("rule-edit").click();
    await settle();
    assert.equal($("rule-age").checked, true);
    assert.equal($("rule-age-days").value, "30");
    assert.equal($("rule-age-folder").value, "Archives");
    assert.equal($("rule-age-folder-row").hidden, false);
    assert.deepEqual(await audit($("rule-dialog")), []);
    $("rule-age-days").value = "beaucoup";
    $("rule-save").click();
    await settle();
    assert.ok($("rule-dialog").open);
    assert.equal(document.activeElement?.id, "rule-age-days");
    assert.equal($("rule-age-days").getAttribute("aria-invalid"), "true");
    // La corbeille : plus de dossier, ni montré, ni envoyé.
    $("rule-age-days").value = "90";
    $("rule-age-action").value = "trash";
    $("rule-age-action").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal($("rule-age-folder-row").hidden, true);
    $("rule-save").click();
    await settle();
    assert.equal($("rule-dialog").open, false);
    assert.deepEqual(sent.at(-1).rules[0].actions.age, { days: 90, action: "trash" });
    assert.equal($("rule-summary").textContent, "Si type .iso, alors après 90 jours, mettre à la corbeille.");
    // Désactiver la règle renvoie toute la liste : l'action y reste.
    $("rule-toggle").click();
    await settle();
    assert.deepEqual(sent.at(-1).rules[0].actions.age, { days: 90, action: "trash" });
    // Décochée : champs grisés, action retirée.
    $("rule-edit").click();
    await settle();
    $("rule-age").checked = false;
    $("rule-age").dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.ok($("rule-age-days").disabled && $("rule-age-action").disabled);
    $("rule-save").click();
    await settle();
    assert.equal(sent.at(-1).rules[0].actions.age, null);

    // Un passage finit pendant que les Options sont ouvertes : dit, et la liste est relue.
    const many = Array.from({ length: 22 }, (_, i) => file({ tidyId: `d${i}`, name: `f${i}.iso`, state: "done", dueAt: null, actedAt: NOW, toPath: `/dl/Archives/f${i}.iso` }));
    many[1] = file({ tidyId: "k", name: "k.iso", action: "trash", state: "kept", reason: "trash_refused", error: "refus du système", dueAt: null, actedAt: NOW });
    listed = { waiting: [], recent: many };
    const report = { rev, moved: 21, trashed: 0, kept: 1, refused: 1, postponed: 0, bytes: MIB, names: ["f0.iso"] };
    listeners.engine({ payload: { kind: "message", message: { method: "tidy.done", params: report } } });
    await settle();
    await new Promise((resolve) => setTimeout(resolve, 1000));
    const rows = [...$("tidy-recent").children].map((li) => li.textContent);
    assert.equal(rows.length, 20);
    assert.match(rows[0], /^f0\.iso \(règle « Vieux »\) — Déplacé le .+ : \/dl\/Archives\/f0\.iso$/);
    assert.match(rows[1], /^k\.iso \(règle « Vieux »\) — Laissé en place le .+\. Raison : refusé par la corbeille \(refus du système\)\.$/);
    assert.equal($("tidy-waiting").textContent, "Aucun fichier à ranger.");
    assert.match($("tidy-more").textContent, /^2 autre\(s\)/);
    assert.match($("settings").textContent, /Rangement selon l'âge : 21 déplacé\(s\), 1 refusé\(s\) par la corbeille\./);
    assert.deepEqual(await audit($("settings")), []);
    await closeAll();

    // Propriétés : jour prévu, règle, puis « Garder ce fichier ».
    notify("task.added", { task: old });
    await settle();
    row("vieux").firstElementChild.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
    await settle();
    assert.equal($("d-tidy").hidden, false);
    assert.match($("d-tidy-text").textContent, /^À partir du \d\d\/\d\d\/\d{4} : déplacé vers \/dl\/Archives\.$/);
    assert.equal($("d-tidy-rule").textContent, "Règle : Vieux.");
    assert.deepEqual(await audit($("details")), []);
    // Trop tard : dit, et le bouton reste tant que le moteur dit le fichier suivi.
    kept = false;
    $("d-tidy-keep").click();
    await settle();
    assert.match($("details").textContent, /Trop tard : ce fichier n'est plus suivi/);
    kept = true;
    $("d-tidy-keep").click();
    await settle();
    assert.deepEqual(sent.at(-1), { taskId: "vieux" });
    assert.match($("d-tidy-text").textContent, /^Laissé en place le .+\. Raison : gardé à votre demande\.$/);
    assert.equal($("d-tidy-keep").hidden, true);
    assert.equal(document.activeElement?.id, "d-tidy-text", "le bouton a disparu : le focus passe à la phrase");
    // Un passage pendant que les Propriétés d'une tâche finie sont ouvertes : relue.
    followed = file({ action: "trash", state: "done", dueAt: null, actedAt: NOW, folder: null });
    listeners.engine({ payload: { kind: "message", message: { method: "tidy.done", params: { ...report, moved: 0, trashed: 1, refused: 0 } } } });
    await settle();
    assert.match($("d-tidy-text").textContent, /^Mis à la corbeille le .+\.$/);
    await closeAll();

    // Bibliothèque : la règle qui a mis le fichier à la corbeille.
    ENGINE["history.list"] = () => ({ items: [libraryEntry({ present: false, trashed: { at: NOW, ruleName: "Vieux" } }), libraryEntry({ historyId: "h2", trashed: null })], nextCursor: null });
    $("tb-history").click();
    await settle();
    const picks = () => [...document.querySelectorAll("#h-table button.pick")];
    picks()[0].click();
    await settle();
    assert.match($("hd-trashed").textContent, /^Mis à la corbeille le .+ par la règle « Vieux »\.$/);
    picks()[1].click();
    await settle();
    assert.equal($("hd-trashed").hidden, true);
    // Un passage pendant qu'elle est ouverte : la fiche suit, la note en cours de frappe reste
    // et le focus ne se perd pas (essai du 2026-12-29).
    assert.equal($("hd-open").disabled, false);
    $("hd-note").value = "à relire";
    $("hd-open").focus();
    ENGINE["history.list"] = () => ({ items: [libraryEntry({ present: false, trashed: { at: NOW, ruleName: "Vieux" } }), libraryEntry({ historyId: "h2", present: false, trashed: { at: NOW, ruleName: "Vieux" } })], nextCursor: null });
    listeners.engine({ payload: { kind: "message", message: { method: "tidy.done", params: { ...report, moved: 0, trashed: 1, refused: 0 } } } });
    await settle();
    assert.equal($("hd-trashed").hidden, false);
    assert.equal($("hd-open").disabled, true);
    assert.equal($("hd-note").value, "à relire");
    assert.equal(document.activeElement, picks()[1]);

    // Un moteur plus ancien : pas de section, pas de demande.
    await closeAll();
    await status(["media", "linkscan"]);
    const mark = calls.length;
    $("tb-settings").click();
    await settle();
    assert.equal($("tidy-box").hidden, true);
    assert.ok(!calls.slice(mark).includes("tidy.list"));
  } finally {
    ENGINE["rules.list"] = original.list;
    ENGINE["task.get"] = original.get;
    ENGINE["history.list"] = original.history;
    for (const m of ["rules.set", "tidy.list", "tidy.keep"]) delete ENGINE[m];
    await status(["media", "linkscan", "crawl", "site", "projects"]);
    await closeAll();
    notify("task.removed", { taskIds: ["vieux"] });
    await settle();
  }
});

test("liste de lecture : rangs numérotés, déjà téléchargées décochées, ajout groupé, vidéo seule déjà téléchargée (SPEC 7.29)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const probes = [];
  const batches = [];
  const adds = [];
  const original = ENGINE["task.add"];
  const entry = libraryEntry({ displayName: "Notice.mp4", finalPath: "/dl/Notice.mp4", kind: "media" });
  ENGINE["media.probe"] = (params) => {
    probes.push(params);
    if (params.pageUrl.endsWith("/liste")) {
      return {
        title: "Cours", durationS: null, extractor: "PeerTube", thumbnail: null, formats: [], subtitles: [],
        playlist: {
          title: "Cours", folder: "Cours", truncated: true,
          entries: [1, 2, 3].map((i) => ({ index: i, pageUrl: `https://exemple.org/v/${i}`, title: i === 3 ? null : `Épisode ${i}`, durationS: 60 })),
        },
      };
    }
    return {
      title: "Notice", durationS: 90, extractor: "PeerTube", thumbnail: null, subtitles: [],
      formats: [{ formatId: "400p", height: 400, filesize: 50, vcodec: "h264", acodec: "aac", drm: false, protocol: "https" }],
    };
  };
  ENGINE["history.known"] = ({ urls }) => ({
    known: urls.filter((u) => u.endsWith("/v/2") || u.endsWith("/video")).map((url) => ({ url, entry })),
  });
  ENGINE["task.addBatch"] = ({ items }) => {
    batches.push(items);
    // Premier ajout : la troisième vidéo est arrivée dans la bibliothèque depuis l'analyse.
    const late = batches.length === 1 ? [{ index: 2, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé", entry }] : [];
    return {
      tasks: items.map((_, index) => ({ index, taskId: `v${index}` })).filter((t) => !late.some((e) => e.index === t.index)),
      errors: late,
    };
  };
  ENGINE["task.add"] = (params) => {
    adds.push(params);
    return { taskId: "video" };
  };
  const boxes = () => [...$("v-list-items").querySelectorAll("label.check")];
  try {
    $("tb-video").click();
    await settle();
    const box = $("video-dialog");
    assert.ok(box.open);
    $("v-page").value = "https://exemple.org/liste";
    $("v-probe").click();
    await settle();
    assert.deepEqual(probes.at(-1), { pageUrl: "https://exemple.org/liste", playlist: true });
    assert.equal($("v-list").hidden, false);
    assert.equal($("v-result").hidden, true);
    assert.equal($("v-container-row").hidden, false);
    assert.equal($("v-list-cut").hidden, false, "liste coupée à 200");
    assert.equal($("v-list-folder").textContent, "Cours");
    assert.equal(document.activeElement, $("v-list-quality"));
    assert.deepEqual(boxes().map((b) => b.textContent), [
      "01 Épisode 1 — 1 min 0 s",
      "02 Épisode 2 — 1 min 0 s Déjà téléchargé",
      "03 https://exemple.org/v/3 — 1 min 0 s",
    ]);
    const tick = (i) => boxes()[i].querySelector("input");
    assert.deepEqual([0, 1, 2].map((i) => tick(i).checked), [true, false, true], "la connue décochée");
    assert.equal($("v-list-count").textContent, "2 cochée(s) sur 3, 1 déjà téléchargée(s)");
    assert.deepEqual(await audit(box), []);

    // « Tout cocher » laisse la connue ; recochée à la main, elle s'ajoute sans contrôle.
    $("v-list-none").click();
    assert.equal($("v-start").disabled, true, "rien de coché");
    $("v-list-all").click();
    assert.deepEqual([0, 1, 2].map((i) => tick(i).checked), [true, false, true]);
    tick(1).click();
    assert.equal($("v-list-count").textContent, "3 cochée(s) sur 3, 1 déjà téléchargée(s)");

    // Sous-titres illisibles : refusés, l'erreur liée au champ.
    $("v-list-subs").value = "x".repeat(21);
    $("v-start").click();
    await settle();
    assert.equal(batches.length, 0);
    assert.equal(document.activeElement, $("v-list-subs"));
    assert.equal($("v-list-subs").getAttribute("aria-invalid"), "true");

    $("v-list-subs").value = "fr";
    $("v-list-quality").value = "720";
    $("v-start").click();
    await settle();
    assert.equal(batches.length, 1);
    const format = "bv*[height<=720]+ba/b[height<=720]/wv*+ba/w";
    assert.deepEqual(batches[0], [
      { media: { pageUrl: "https://exemple.org/v/1", title: "01 Épisode 1", format, subtitles: ["fr"] }, startPaused: false, subDir: "Cours", checkDuplicate: true },
      { media: { pageUrl: "https://exemple.org/v/2", title: "02 Épisode 2", format, subtitles: ["fr"] }, startPaused: false, subDir: "Cours" },
      { media: { pageUrl: "https://exemple.org/v/3", format, subtitles: ["fr"] }, startPaused: false, subDir: "Cours", checkDuplicate: true },
    ]);
    // En partie refusé : la boîte reste ouverte, les ajoutées marquées, la dernière décochée.
    assert.ok(box.open);
    assertAlertIn(box, /^2 vidéo\(s\) ajoutée\(s\)\. 1 déjà téléchargée\(s\), décochée\(s\)/);
    assert.deepEqual([0, 1, 2].map((i) => tick(i).disabled), [true, true, false]);
    assert.match(boxes()[0].textContent, /Ajoutée$/);
    assert.match(boxes()[2].textContent, /Déjà téléchargé$/);
    assert.equal(tick(2).checked, false);
    assert.equal($("v-start").disabled, true);
    assert.equal(document.activeElement, $("v-list-all"), "le focus va à la liste");
    tick(2).click();
    $("v-start").click();
    await settle();
    assert.equal(box.open, false, "tout ajouté, boîte fermée");
    assert.deepEqual(batches[1], [{ media: { pageUrl: "https://exemple.org/v/3", format, subtitles: ["fr"] }, startPaused: false, subDir: "Cours" }]);

    // Une vidéo seule déjà téléchargée : une note, et l'ajout se fait sans contrôle.
    $("tb-video").click();
    await settle();
    assert.equal($("v-page").value, "", "boîte remise à zéro");
    $("v-page").value = "https://exemple.org/video";
    $("v-probe").click();
    await settle();
    assert.equal($("v-list").hidden, true);
    assert.equal($("v-result").hidden, false);
    assert.match($("v-status").textContent, /^Déjà téléchargée le .+ : \/dl\/Notice\.mp4\. Elle sera téléchargée de nouveau si vous l'ajoutez\.$/);
    assert.deepEqual(await audit(box), []);
    $("v-start").click();
    await settle();
    assert.equal(box.open, false);
    assert.equal(adds.length, 1);
    assert.equal("checkDuplicate" in adds[0], false, "la note l'a dit : sans contrôle");
  } finally {
    ENGINE["task.add"] = original;
    for (const m of ["media.probe", "history.known", "task.addBatch"]) delete ENGINE[m];
    await closeAll();
  }
});

test("liens : déjà téléchargés marqués et décochés, recochés sans contrôle, arrivés entre-temps (SPEC 7.29)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const batches = [];
  const link = (name) => ({ url: `https://exemple.org/${name}`, name, ext: "zip", kind: "file" });
  ENGINE["linkscan.run"] = () => ({ pageUrl: "https://exemple.org/", links: ["a.zip", "b.zip", "c.zip"].map(link) });
  ENGINE["linkscan.probe"] = ({ urls }) => ({ items: urls.map((url) => ({ url, size: 1000, name: "x", kind: null })) });
  ENGINE["history.known"] = ({ urls }) => ({ known: urls.filter((u) => u.endsWith("/b.zip")).map((url) => ({ url, entry: libraryEntry({ displayName: "b.zip" }) })) });
  ENGINE["task.addBatch"] = ({ items }) => {
    batches.push(items);
    const late = batches.length === 1 ? [{ index: 0, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" }] : [];
    return { tasks: items.map((_, index) => ({ index, taskId: `l${index}` })).filter((t) => t.index !== 0 || !late.length), errors: late };
  };
  try {
    $("tb-links").click();
    await settle();
    $("l-crawl").checked = false;
    $("l-ext").value = "";
    $("l-ext").dispatchEvent(new window.Event("input"));
    $("l-source").value = "https://exemple.org/";
    $("l-scan").click();
    await settle();
    const rows = () => [...$("l-links").tBodies[0].rows];
    const tick = (name) => rows().find((r) => r.cells[1].textContent.startsWith(name)).querySelector("input");
    assert.equal(rows().length, 3);
    assert.equal(tick("b.zip").checked, false);
    assert.equal(tick("b.zip").getAttribute("aria-label"), "Télécharger b.zip (déjà téléchargé)");
    assert.equal(rows()[1].cells[1].textContent, "b.zip Déjà téléchargé");
    // Une phrase à part, après le point de la ligne (essai réel du 2026-12-24).
    assert.match($("l-status").textContent, /[^.]\. 1 déjà téléchargé\(s\), décoché\(s\)\.$/);
    assert.deepEqual(await audit($("links-dialog")), []);
    $("l-check-all").click();
    assert.equal(tick("b.zip").checked, false, "« Tout cocher » laisse les connus");
    tick("b.zip").click();
    $("l-start").click();
    await settle();
    assert.deepEqual(batches[0].map((i) => [i.sources[0].url, i.checkDuplicate ?? false]), [
      ["https://exemple.org/a.zip", true], ["https://exemple.org/b.zip", false], ["https://exemple.org/c.zip", true],
    ]);
    // a.zip arrivé dans la bibliothèque depuis l'analyse : resté, marqué, décoché.
    assert.ok($("links-dialog").open);
    assert.equal($("l-error").textContent, "2 ajouté(s). 1 déjà téléchargé(s), décoché(s) : cochez-les pour les télécharger quand même.");
    assert.equal(rows().length, 1);
    assert.equal(tick("a.zip").checked, false);
    assert.match(rows()[0].cells[1].textContent, /Déjà téléchargé$/);
  } finally {
    for (const m of ["linkscan.run", "linkscan.probe", "history.known", "task.addBatch"]) delete ENGINE[m];
    await closeAll();
  }
});

test("ajout : fichier d'un Metalink déjà téléchargé, décoché, recoché puis ajouté sans contrôle (SPEC 7.29)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const adds = [];
  const file = (index, name) => ({ index, name, path: name, size: 10, checksum: null, urls: [`https://miroir.org/${name}`], droppedUrls: 0 });
  ENGINE["metalink.read"] = () => ({ data: "PG1ldGFsaW5rLz4=", version: "4", files: [file(0, "a.iso"), file(1, "b.iso")], ignored: [] });
  ENGINE["history.known"] = ({ urls }) => ({ known: urls.filter((u) => u.endsWith("/b.iso")).map((url) => ({ url, entry: libraryEntry({ displayName: "b.iso" }) })) });
  ENGINE["metalink.add"] = (params) => {
    adds.push(params);
    return { tasks: params.select.map((index) => ({ index, path: "x", taskId: `m${index}` })), errors: [] };
  };
  try {
    $("tb-add").click();
    await settle();
    const box = $("add-dialog");
    $("urls").value = "https://exemple.org/iso.meta4";
    $("add-start").click();
    await settle();
    assert.ok(box.open, "revenu pour le choix");
    assert.equal(adds.length, 0);
    assertAlertIn(box, /ceux déjà téléchargés sont décochés/);
    const labels = [...$("add-metalinks").querySelectorAll("label.check")];
    assert.deepEqual(labels.map((l) => [l.textContent, l.querySelector("input").checked]), [
      ["a.iso (10 o)", true], ["b.iso (10 o) Déjà téléchargé", false],
    ]);
    assert.deepEqual(await audit(box), []);
    labels[1].querySelector("input").click();
    $("add-start").click();
    await settle();
    assert.equal(box.open, false);
    assert.deepEqual(adds.map((a) => [a.select, a.checkDuplicate ?? false]), [[[0], true], [[1], false]]);
  } finally {
    for (const m of ["metalink.read", "history.known", "metalink.add"]) delete ENGINE[m];
    await closeAll();
  }
});

test("liens envoyés par le navigateur : pris au démarrage et à l'annonce, en-têtes à l'ajout, boîte pleine jamais remplacée (SPEC 7.30)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const takes = [];
  const batches = [];
  const link = (name, referer) => ({ url: `https://exemple.org/${name}`, name, ext: "zip", kind: "file", referer });
  const offers = {
    "": { offerId: "o1", pageUrl: "https://exemple.org/boutique", title: "Boutique", count: 2, selection: false, cut: false, userAgent: "Navigateur/1",
      links: [link("a.zip", "https://exemple.org/boutique"), { url: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=m", name: "m", ext: null, kind: "magnet" }] },
    o2: { offerId: "o2", pageUrl: "https://exemple.org/galerie", title: "Galerie", count: 1, selection: true, cut: true, userAgent: "Navigateur/1",
      links: [link("g.zip", "https://exemple.org/galerie")] },
    o3: { offerId: "o3", pageUrl: "https://exemple.org/autre", count: 1, selection: false, cut: false, links: [link("o.zip")] },
  };
  ENGINE["linkscan.take"] = (params) => {
    takes.push(params);
    const offer = offers[params.offerId ?? ""];
    delete offers[params.offerId ?? ""];
    return offer ? { offer } : {};
  };
  ENGINE["linkscan.run"] = () => ({ pageUrl: "https://exemple.org/", links: [link("r.zip")] });
  ENGINE["linkscan.probe"] = ({ urls }) => ({ items: urls.map((url) => ({ url, size: 1000, name: "x", kind: null })) });
  ENGINE["task.addBatch"] = ({ items }) => {
    batches.push(items);
    return { tasks: items.map((_, index) => ({ index, taskId: `b${index}` })), errors: [] };
  };
  const up = (capabilities) => listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities, scope: "admin" } } });
  const rows = () => [...$("l-links").tBodies[0].rows];
  // Ce que le lecteur d'écran trouve quand le focus arrive dans le champ d'adresse (essai 58).
  const atFocus = [];
  const onFocus = () => atFocus.push([$("l-status").textContent, $("l-source").getAttribute("aria-describedby")]);
  $("l-source").addEventListener("focus", onFocus);
  try {
    // Un moteur sans la capacité : rien n'est demandé.
    up(["media", "linkscan", "crawl"]);
    await settle();
    assert.equal(takes.length, 0);

    // Connexion : l'envoi qui attendait (application lancée par le relais) s'affiche.
    up(["media", "linkscan", "crawl", "browserLinks"]);
    await settle();
    assert.deepEqual(takes, [{}]);
    const box = $("links-dialog");
    assert.ok(box.open);
    assert.equal($("l-source").value, "https://exemple.org/boutique");
    assert.equal($("l-status").textContent, "2 lien(s) envoyé(s) par le navigateur : Boutique");
    // La ligne est déjà là et liée au champ quand il reçoit le focus : lue avec lui.
    assert.equal($("l-source").ownerDocument.activeElement, $("l-source"));
    assert.deepEqual(atFocus.at(-1), ["2 lien(s) envoyé(s) par le navigateur : Boutique", "l-status l-source-note"]);
    $("l-ext").value = "";
    $("l-ext").dispatchEvent(new window.Event("input"));
    $("l-all").checked = true;
    $("l-all").dispatchEvent(new window.Event("change"));
    assert.equal(rows().length, 2);
    assert.deepEqual(await audit(box), []);
    $("l-start").click();
    await settle();
    assert.equal(box.open, false, "tout ajouté");
    assert.equal($("l-source").getAttribute("aria-describedby"), "l-source-note");
    assert.deepEqual(batches[0].map((i) => [i.sources[0].url.slice(0, 26), i.headers ?? null]), [
      ["https://exemple.org/a.zip", { Referer: "https://exemple.org/boutique", "User-Agent": "Navigateur/1" }],
      ["magnet:?xt=urn:btih:012345", null],
    ]);

    // Boîte ouverte qui montre des liens : l'envoi attend sa fermeture, et la boîte le dit.
    $("tb-links").click();
    await settle();
    $("l-crawl").checked = false;
    $("l-source").value = "https://exemple.org/";
    $("l-scan").click();
    await settle();
    assert.equal(rows()[0].cells[1].textContent, "r.zip");
    assert.equal($("l-source").getAttribute("aria-describedby"), "l-source-note", "analyse : la note seule");
    notify("linkscan.offered", { offerId: "o2", pageUrl: "https://exemple.org/galerie", title: "Galerie", count: 1, selection: true, cut: true });
    await settle();
    assert.deepEqual(takes.at(-1), { offerId: "o2" });
    assert.equal(rows()[0].cells[1].textContent, "r.zip", "pas remplacée");
    assert.equal($("l-offer").textContent, "Liens envoyés par le navigateur en attente : ils s'afficheront à la fermeture de cette boîte.");
    box.close();
    await settle();
    assert.ok(box.open, "rouverte pour l'envoi");
    assert.equal(rows()[0].cells[1].textContent, "g.zip");
    assert.equal($("l-offer").textContent, "");
    assert.equal($("l-status").textContent, "1 lien(s) de la sélection envoyé(s) par le navigateur : Galerie. Page trop grande : seule une partie a été lue.");
    box.close();
    await settle();

    // Une autre boîte ouverte : l'envoi attend qu'elle se ferme ; sans titre, l'adresse.
    $("tb-add").click();
    await settle();
    assert.ok($("add-dialog").open);
    notify("linkscan.offered", { offerId: "o3", pageUrl: "https://exemple.org/autre", count: 1, selection: false, cut: false });
    await settle();
    assert.equal(box.open, false);
    $("add-dialog").close();
    await settle();
    assert.ok(box.open);
    assert.equal($("l-status").textContent, "1 lien(s) envoyé(s) par le navigateur : https://exemple.org/autre");
  } finally {
    for (const m of ["linkscan.take", "linkscan.run", "linkscan.probe", "task.addBatch"]) delete ENGINE[m];
    $("l-source").removeEventListener("focus", onFocus);
    await closeAll();
  }
});

test("Lien neuf attendu du navigateur : page d'origine, attente, question (SPEC 7.13 bis)", async () => {
  await closeAll();
  const { document } = window;
  const $ = (id) => document.getElementById(id);
  const up = (capabilities) => listeners.engine({ payload: { kind: "status", state: "up", engine: { engine: { version: "0.1.0" }, capabilities, scope: "admin" } } });
  const said = async (id) => { await settle(); return $(id).textContent; };
  // Annonces dites au retour dans la fenêtre (A28) : le navigateur est devant, puis elle.
  const later = () => new Promise((resolve) => setTimeout(resolve, 1000));
  let front = true;
  document.hasFocus = () => front;
  const back = async () => {
    front = true;
    window.dispatchEvent(new window.Event("focus"));
    await later();
    return $("announce").textContent;
  };
  const taskGet = ENGINE["task.get"];
  const snapshot = ENGINE["sync.snapshot"];
  const until = Date.now() + 600_000;
  const page = "https://exemple.org/fichiers";
  const asked = [];
  let wait = null;
  let pageUrl = page;
  const other = task("autre", "paused", { pauseReason: "user", doneBytes: 0, totalBytes: null });
  let tasks = TASKS;
  ENGINE["sync.snapshot"] = () => ({ ...snapshot(), rev, tasks });
  ENGINE["task.get"] = (params) => ({ ...taskGet(params), pageUrl });
  ENGINE["refresh.get"] = () => ({ wait });
  ENGINE["refresh.start"] = ({ taskId }) => {
    asked.push(["start", taskId]);
    wait = { taskId, pageUrl, until };
    return { wait };
  };
  ENGINE["refresh.cancel"] = ({ taskId }) => {
    asked.push(["cancel", taskId]);
    wait = null;
    notify("refresh.updated", { taskId, state: "cancelled" });
    return { cancelled: true };
  };
  ENGINE["task.resume"] = ({ taskIds }) => { asked.push(["resume", ...taskIds]); return { taskIds, errors: [] }; };
  ENGINE["task.cancel"] = ({ taskIds }) => { asked.push(["forget", ...taskIds]); return { taskIds, errors: [] }; };
  // « Actualiser l'adresse… » par le menu contextuel de la ligne.
  const open = async (id) => {
    row(id).dispatchEvent(new window.MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    await settle();
    document.querySelector('#menu [data-command="refresh"]').click();
    await settle();
    assert.ok($("refresh-dialog").open);
  };
  const mismatch = (extra = {}) => notify("refresh.updated", {
    taskId: "echec", state: "mismatch", addedTaskId: "autre", expectedBytes: 100 * MIB, foundBytes: 3 * MIB, ...extra,
  });
  try {
    // Un moteur plus ancien : la boîte d'avant, rien de plus.
    up(["media"]);
    await settle();
    await open("echec");
    assert.ok($("refresh-page-box").hidden && $("refresh-page-unknown").hidden);
    assert.equal(document.activeElement, $("refresh-url"));
    $("refresh-dialog").close();

    up(["media", "browserRefresh"]);
    await settle();
    assert.ok($("refresh-wait").hidden);

    // Page inconnue : l'adresse se colle. Fini : aucune attente possible.
    pageUrl = null;
    await open("echec");
    assert.ok($("refresh-page-box").hidden);
    assert.equal($("refresh-page-unknown").hidden, false);
    assert.equal(document.activeElement, $("refresh-url"));
    $("refresh-dialog").close();
    pageUrl = page;
    await open("fini");
    assert.ok($("refresh-page-box").hidden && $("refresh-page-unknown").hidden);
    $("refresh-dialog").close();

    // Page connue : l'attente commence, la boîte se ferme, puis la page s'ouvre.
    await open("echec");
    assert.equal($("refresh-page").textContent, page);
    assert.ok($("refresh-open").classList.contains("primary") && !$("refresh-save").classList.contains("primary"));
    assert.equal(document.activeElement, $("refresh-open"));
    assert.deepEqual(await audit($("refresh-dialog")), []);
    LIBRARY.pages.length = 0;
    $("refresh-open").click();
    await settle();
    assert.deepEqual(asked, [["start", "echec"]]);
    assert.deepEqual(LIBRARY.pages, [page]);
    assert.equal($("refresh-dialog").open, false);
    assert.equal($("refresh-wait").hidden, false);
    assert.match($("refresh-wait-text").textContent, /^Lien neuf attendu pour « echec\.iso » jusqu'à .+ : relancez/);
    assert.equal(await back(), $("refresh-wait-text").textContent);
    assert.deepEqual(await audit(document.body), []);

    // Lien illisible : dit, l'attente continue.
    notify("refresh.updated", { taskId: "echec", state: "unreachable" });
    assert.match(await said("refresh-wait-text"), /Le dernier lien n'a pas pu être lu/);

    // Reconnexion : l'attente est relue.
    up(["media", "browserRefresh"]);
    await settle();
    assert.equal($("refresh-wait").hidden, false);

    // Autre fichier : la question attend la fermeture d'une boîte ouverte.
    tasks = [...TASKS, other];
    up(["media", "browserRefresh"]);
    await settle();
    $("tb-add").click();
    await settle();
    mismatch();
    await settle();
    assert.equal($("mismatch-dialog").open, false);
    $("add-dialog").close();
    await settle();
    assert.ok($("mismatch-dialog").open);
    assert.match($("mismatch-text").textContent, /« autre\.iso » \(3.*\), un autre fichier que « echec\.iso » \(100.*\)/);
    assert.match($("mismatch-note").textContent, /reste attendu/);
    assert.deepEqual(await audit($("mismatch-dialog")), []);
    asked.length = 0;
    $("mismatch-dialog").close("download");
    await settle();
    assert.deepEqual(asked, [["resume", "autre"]]);

    // Taille inconnue ; « L'oublier » le retire ; sans réponse, il reste en pause.
    mismatch({ foundBytes: null });
    await settle();
    assert.match($("mismatch-text").textContent, /\(taille inconnue\)/);
    asked.length = 0;
    $("mismatch-dialog").close();
    await settle();
    assert.deepEqual(asked, []);

    // Même taille, autre contenu : le texte le dit, sinon la question n'aurait pas de sens.
    mismatch({ foundBytes: 100 * MIB });
    await settle();
    assert.match($("mismatch-text").textContent, /« autre\.iso », un autre fichier que « echec\.iso » : même taille \(100.*\), mais un contenu différent/);
    $("mismatch-dialog").close();
    await settle();
    mismatch();
    await settle();
    $("mismatch-dialog").close("forget");
    await settle();
    assert.deepEqual(asked, [["forget", "autre"]]);

    // Déjà retiré quand la question vient : rien à demander.
    mismatch({ addedTaskId: "disparu" });
    await settle();
    assert.equal($("mismatch-dialog").open, false);

    // « Ne plus attendre » : la bande disparaît, le focus reste dans la page.
    asked.length = 0;
    $("refresh-wait-cancel").focus();
    $("refresh-wait-cancel").click();
    await settle();
    assert.deepEqual(asked, [["cancel", "echec"]]);
    assert.ok($("refresh-wait").hidden);
    assert.notEqual(document.activeElement, document.body);
    await later();
    assert.equal($("announce").textContent, "Lien neuf : attente arrêtée.");

    // Commencée par la ligne de commande : relue, montrée, puis finie par le lien pris.
    wait = { taskId: "pause", pageUrl: page, until };
    notify("refresh.updated", { taskId: "pause", state: "waiting" });
    assert.match(await said("refresh-wait-text"), /pause\.iso/);
    wait = null;
    front = false;
    notify("refresh.updated", { taskId: "pause", state: "taken" });
    await later();
    assert.notEqual($("announce").textContent, "Lien neuf reçu : « pause.iso » reprend.", "tue derrière le navigateur");
    assert.equal(await back(), "Lien neuf reçu : « pause.iso » reprend.");
    assert.ok($("refresh-wait").hidden);

    // Délai passé : dit en clair.
    await open("echec");
    $("refresh-open").click();
    await settle();
    wait = null;
    notify("refresh.updated", { taskId: "echec", state: "expired" });
    assert.equal(await said("error-text"), "Aucun lien neuf reçu pour « echec.iso » : l'attente est finie.");
    assert.ok($("refresh-wait").hidden);
  } finally {
    ENGINE["task.get"] = taskGet;
    ENGINE["sync.snapshot"] = snapshot;
    delete document.hasFocus;
    for (const m of ["refresh.get", "refresh.start", "refresh.cancel", "task.resume", "task.cancel"]) delete ENGINE[m];
    await closeAll();
    up(["media", "linkscan", "crawl"]);
    await settle();
  }
});
