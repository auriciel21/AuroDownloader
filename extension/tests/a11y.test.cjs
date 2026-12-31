// Accessibilité de l'extension (WCAG 2.2 AA, N-09) : fenêtre de l'icône et options, avec
// leurs scripts et un faux `chrome.*` (messages réels de _locales), contrôlées par axe-core
// dans jsdom ; contrastes des couleurs d'options.css, thèmes clair et sombre.
// axe-core et jsdom sont les dépendances de développement de la page (cd ui && npm ci).
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { createRequire } = require("node:module");

const fromUi = createRequire(path.join(__dirname, "..", "..", "ui", "package.json"));
const axe = fromUi("axe-core");
const { JSDOM } = fromUi("jsdom");
const { plainTextCanvas } = require("../../ui/tests/text-canvas.cjs");

const dir = path.join(__dirname, "..");
const read = (name) => fs.readFileSync(path.join(dir, name), "utf8");

const OPTIONS = {
  runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] },
  rules: { "color-contrast": { enabled: false } },
  resultTypes: ["violations", "incomplete"],
};

function messages(lang) {
  return JSON.parse(read(path.join("_locales", lang, "messages.json")));
}

/** Un `chrome.*` d'essai : messages de la langue, réglages vides, relais qui répond `reply`
 * (la fenêtre de l'icône le reçoit par l'arrière-plan, message `probe`), flux repérés de
 * l'onglet `streams`. */
function fakeChrome(lang, nativeReply, local = {}, streams = [], onVideo = null) {
  const catalog = messages(lang);
  return {
    i18n: {
      getMessage: (key, subs = []) => (catalog[key]?.message ?? "").replace(/\$(\d)/g, (_, n) => subs[n - 1] ?? ""),
      getUILanguage: () => lang,
    },
    storage: {
      sync: { get: async () => ({}), set: async () => {} },
      local: { get: async () => ({ last: { at: 0, ok: true, url: "https://exemple.org/f.iso" }, ...local }) },
    },
    runtime: {
      sendNativeMessage: async () => nativeReply,
      sendMessage: async (message) => {
        if (message?.type === "probe") return nativeReply;
        if (message?.type === "streams") return { ok: true, streams };
        // « Déjà téléchargés » (F-46), lus par l'arrière-plan (SPEC 7.31).
        if (message?.type === "already") return { ok: true, items: local.already ?? [] };
        // Page `archive.html` (étape 5c) : le contenu lu, puis l'ajout.
        if (message?.type === "archiveList") return nativeReply;
        // Ajout d'une vidéo (SPEC 7.29) : la réponse de l'arrière-plan, qui note un refus.
        if (message?.type === "video" && onVideo) return onVideo(message, local);
        // « Liens de cette page » (SPEC 7.30) : l'application s'ouvre, page coupée.
        if (message?.type === "links") return { ok: true, count: 3, cut: true, app: "started" };
        return { ok: true };
      },
      openOptionsPage: () => {},
    },
    tabs: { query: async () => [{ id: 3, title: "Leçon", url: "https://video.exemple.org/v/1" }] },
    permissions: { contains: async () => false, request: async () => false },
  };
}

async function open(page, scripts, lang, nativeReply, local, streams, onVideo) {
  const dom = new JSDOM(read(page), { runScripts: "outside-only", pretendToBeVisual: true, url: "https://extension.invalid/" });
  const { window } = dom;
  window.document.elementFromPoint = () => null;
  window.document.elementsFromPoint = () => [];
  // Pas de canvas dans jsdom : contexte 2D minimal pour la règle des libellés (text-canvas.cjs).
  plainTextCanvas(window);
  window.HTMLElement.prototype.scrollIntoView ??= () => {};
  window.chrome = fakeChrome(lang, nativeReply, local, streams, onVideo);
  for (const script of scripts) window.eval(read(script));
  for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 10));
  window.eval(axe.source);
  return window;
}

async function audit(window) {
  const result = await window.axe.run(window.document, OPTIONS);
  const found = Array.from(result.violations).flatMap((v) =>
    Array.from(v.nodes).map((n) => `${v.id} (${v.impact}) : ${Array.from(n.target).join(" ")} — ${n.failureSummary.split("\n").slice(1).join(" ").trim()}`));
  const skipped = Array.from(result.incomplete).filter((r) => r.error).map((r) => `${r.id} sautée : ${r.error.message}`);
  return [...found, ...skipped];
}

const VIDEO = {
  ok: true,
  title: "Une vidéo libre",
  durationS: 125,
  formats: [
    { formatId: "v720", vcodec: "avc1", acodec: "mp4a", height: 720, filesize: 9_000_000 },
    { formatId: "a1", vcodec: null, acodec: "mp4a", filesize: 1_000_000 },
  ],
  subtitles: ["fr", "en"],
};

for (const lang of ["fr", "en"]) {
  test(`fenêtre de l'icône, vidéo décrite (${lang})`, async () => {
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO);
    assert.equal(window.document.getElementById("choice").hidden, false, "choix montré");
    assert.equal(window.document.documentElement.lang, lang);
    assert.deepEqual(await audit(window), []);
  });

  // Déjà dans la bibliothèque (F-46, étape 8.4c) : la liste, ses boutons nommés.
  test(`fenêtre de l'icône, déjà téléchargés (${lang})`, async () => {
    const already = [
      { id: "dl-1", url: "https://exemple.org/pub/notice%20v2.pdf", page: null, storeId: null, at: 0 },
      { id: "dl-2", url: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=debian.iso", page: null, storeId: null, at: 0 },
    ];
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO, { already });
    const doc = window.document;
    assert.equal(doc.getElementById("already-box").hidden, false);
    const names = [...doc.querySelectorAll("#already .name")].map((n) => n.textContent);
    assert.deepEqual(names, ["notice v2.pdf", "debian.iso"]);
    const labels = [...doc.querySelectorAll("#already button")].map((b) => b.getAttribute("aria-label"));
    const m = messages(lang);
    assert.equal(labels[0], m.popupForceLabel.message.replace("$1", "notice v2.pdf"));
    assert.equal(labels[1], m.popupForgetLabel.message.replace("$1", "notice v2.pdf"));
    assert.deepEqual(await audit(window), []);
  });

  test(`fenêtre de l'icône, relais absent (${lang})`, async () => {
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, { ok: false, code: "RELAY_MISSING" });
    assert.equal(window.document.getElementById("retry").hidden, false, "« Réessayer » montré");
    assert.deepEqual(await audit(window), []);
  });

  // Détection des vidéos (2026-12-08) : les flux repérés de l'onglet, chacun avec son
  // bouton nommé, le premier au focus ; un clic décrit le flux et montre ses qualités.
  test(`fenêtre de l'icône, flux repérés (${lang})`, async () => {
    const streams = [
      { url: "https://cdn.exemple.org/v/master.m3u8?t=1", kind: "hls", size: null, frameId: 0 },
      { url: "https://media.exemple.org/film.mp4", kind: "file", size: 52_428_800, frameId: 0 },
    ];
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO, {}, streams);
    const doc = window.document;
    const m = messages(lang);
    assert.equal(doc.getElementById("streams-box").hidden, false);
    assert.equal(doc.getElementById("choice").hidden, true, "rien de décrit avant le choix");
    const names = [...doc.querySelectorAll("#streams .name")].map((n) => n.textContent);
    assert.deepEqual(names, ["master.m3u8", "film.mp4"]);
    const buttons = [...doc.querySelectorAll("#streams button")];
    assert.equal(buttons[0].getAttribute("aria-label"), m.popupStreamChooseLabel.message.replace("$1", "master.m3u8"));
    assert.equal(doc.activeElement, buttons[0]);
    assert.deepEqual(await audit(window), []);
    buttons[0].click();
    for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 10));
    assert.equal(doc.getElementById("choice").hidden, false, "qualités du flux montrées");
    assert.equal(doc.getElementById("title").textContent, "Leçon");
    assert.deepEqual(await audit(window), []);
  });

  // Listes de lecture (SPEC 7.29) : seulement dites, rien à choisir dans la fenêtre.
  test(`fenêtre de l'icône, liste de lecture (${lang})`, async () => {
    const playlist = { ok: true, playlist: { title: "Cours libre", count: 200, truncated: true } };
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, playlist);
    const doc = window.document;
    assert.equal(doc.getElementById("choice").hidden, true);
    assert.equal(doc.getElementById("retry").hidden, true);
    const expected = messages(lang).popupPlaylist.message.replace("$1", "Cours libre").replace("$2", "200+");
    assert.equal(doc.getElementById("status").textContent, expected);
    assert.deepEqual(await audit(window), []);
  });

  // Une vidéo déjà téléchargée (SPEC 7.29) : rangée dans « Déjà téléchargés », sous son titre,
  // le focus sur « Télécharger quand même ».
  test(`fenêtre de l'icône, vidéo déjà téléchargée (${lang})`, async () => {
    const onVideo = (message, local) => {
      local.already = [{ id: "v-1", kind: "video", url: message.pageUrl, page: null, storeId: null,
        video: { format: message.format, subtitles: message.subtitles, title: message.title, stream: false, referer: null, page: null }, at: 0 }];
      return { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
    };
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO, {}, [], onVideo);
    const doc = window.document;
    doc.getElementById("choice").dispatchEvent(new window.Event("submit", { cancelable: true }));
    for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 10));
    const m = messages(lang);
    assert.equal(doc.getElementById("status").textContent, m.popupVideoAlready.message);
    assert.equal(doc.getElementById("choice").hidden, true);
    assert.equal(doc.getElementById("already-box").hidden, false);
    assert.deepEqual([...doc.querySelectorAll("#already .name")].map((n) => n.textContent), ["Une vidéo libre"]);
    assert.equal(doc.activeElement.getAttribute("aria-label"), m.popupForceLabel.message.replace("$1", "Une vidéo libre"));
    assert.deepEqual(await audit(window), []);
  });

  // Boutiques (SPEC 7.34) : rappel des droits lu avec « Télécharger » ; réglages qui mènent à la
  // page de confidentialité.
  test(`rappel des droits et page de confidentialité (${lang})`, async () => {
    const m = messages(lang);
    const popup = (await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO)).document;
    assert.equal(popup.getElementById("choice").hidden, false);
    const rights = popup.getElementById(popup.getElementById("download").getAttribute("aria-describedby"));
    assert.equal(rights.textContent, m.popupRights.message);
    const window = await open("options.html", ["decide.js", "options.js"], lang);
    const link = window.document.getElementById("privacy");
    assert.equal(link.href, m.privacyUrl.message);
    assert.equal(link.textContent, m.privacyLink.message);
    assert.deepEqual(await audit(window), []);
  });

  // « Liens de cette page » (SPEC 7.30) : résultat dans sa ligne annoncée, créée d'avance.
  test(`fenêtre de l'icône, liens de cette page (${lang})`, async () => {
    const window = await open("popup.html", ["video.js", "sniff.js", "links.js", "popup.js"], lang, VIDEO);
    const doc = window.document;
    const m = messages(lang);
    const button = doc.getElementById("send-links");
    assert.equal(button.textContent, m.popupLinks.message);
    assert.equal(doc.getElementById("links-status").getAttribute("role"), "status");
    button.click();
    for (let i = 0; i < 5; i++) await new Promise((resolve) => setTimeout(resolve, 10));
    assert.equal(
      doc.getElementById("links-status").textContent,
      `${m.popupLinksStarted.message.replace("$1", "3")} ${m.popupLinksCut.message}`,
    );
    assert.equal(button.disabled, false);
    assert.deepEqual(await audit(window), []);
  });

  test(`options (${lang})`, async () => {
    const window = await open("options.html", ["decide.js", "options.js"], lang, { ok: true, version: "0.1.0" });
    assert.equal(window.document.getElementById("access").hidden, false, "accès aux sites à accorder");
    assert.deepEqual(await audit(window), []);
  });
}

// Filtre par type : types choisis grisés avec « Tous les types », puis rendus avec
// « Seulement », et l'avertissement « aucun type » dans sa zone annoncée.
for (const lang of ["fr", "en"]) {
  test(`options, filtre par type (${lang})`, async () => {
    const window = await open("options.html", ["decide.js", "options.js"], lang, { ok: true });
    const doc = window.document;
    assert.equal(doc.getElementById("typeChoice").disabled, true, "grisés avec « Tous les types »");
    assert.equal(doc.getElementById("typesNone").textContent, "");
    const only = doc.querySelector('input[name="typeMode"][value="only"]');
    only.checked = true;
    only.dispatchEvent(new window.Event("change", { bubbles: true }));
    assert.equal(doc.getElementById("typeChoice").disabled, false);
    assert.equal(doc.getElementById("typesNone").textContent, messages(lang).optTypesNone.message);
    assert.deepEqual(await audit(window), []);
  });
}

// Contenu d'une archive (étape 5c) : résumé, alertes, tableau trié et filtré, bouton nommé.
const LISTING = {
  ok: true,
  url: "https://exemple.org/pub/sources%20v2.zip?v=1",
  format: "zip",
  archiveSize: 3000,
  entryCount: 2500,
  totalSize: 9000,
  truncated: true,
  alerts: { executables: 1, unsafePaths: 1 },
  entries: [
    { path: "doc", dir: true },
    { path: "doc/Été.txt", size: 2048, modified: Date.UTC(2026, 0, 2) },
    { path: "outil.exe", size: 4096, executable: true },
    { path: "../hors", size: 1, unsafePath: true },
    ...Array.from({ length: 600 }, (_, i) => ({ path: `f${i}.bin`, size: i })),
  ],
};
const ARCHIVE_SCRIPTS = ["video.js", "archive.js", "archive-page.js"];

for (const lang of ["fr", "en"]) {
  test(`contenu d'une archive (${lang})`, async () => {
    const window = await open("archive.html", ARCHIVE_SCRIPTS, lang, LISTING);
    const doc = window.document;
    const m = messages(lang);
    assert.equal(doc.documentElement.lang, lang);
    assert.equal(doc.getElementById("name").textContent, "sources v2.zip");
    assert.match(doc.title, /^sources v2\.zip — /);
    assert.equal(doc.getElementById("body").hidden, false);
    assert.equal(doc.getElementById("download").hidden, false);
    assert.equal(doc.getElementById("download").textContent, m.menuDownload.message);
    const alerts = [...doc.querySelectorAll("#alerts li")].map((li) => li.textContent);
    assert.equal(alerts.length, 4, "programmes, chemins, liste coupée, renvoi");
    assert.equal(alerts[3], m.archiveSeeAll.message);
    assert.ok(doc.getElementById("summary").textContent.includes(m.archiveAlertsBelow.message.split("$2")[1].trim()));
    assert.equal(doc.querySelectorAll("#table tbody tr").length, 500);
    assert.equal(doc.getElementById("more").hidden, false);
    assert.deepEqual(await audit(window), []);

    // Tri par taille : décroissant d'abord, `aria-sort` sur la colonne.
    const sizeHead = doc.querySelector('th[data-sort="size"]');
    sizeHead.firstElementChild.click();
    assert.equal(sizeHead.getAttribute("aria-sort"), "descending");
    assert.equal(doc.querySelector("#table tbody td.path").firstChild.textContent, "outil.exe");
    // Filtre sans accents : une ligne, comptée.
    const filter = doc.getElementById("filter");
    filter.value = "ete";
    filter.dispatchEvent(new window.Event("input"));
    assert.equal(doc.querySelectorAll("#table tbody tr").length, 1);
    // Sens du tri dit par la ligne polie (NVDA ne relit pas l'en-tête sous le focus).
    assert.equal(doc.getElementById("count").textContent,
      m.archiveMatchedDown.message.replace("$1", "1").replace("$2", "604").replace("$3", m.archiveSizeColumn.message));
    assert.equal(doc.getElementById("more").hidden, true);
    assert.deepEqual(await audit(window), []);
  });

  test(`contenu d'une archive lisible après le téléchargement (${lang})`, async () => {
    const window = await open("archive.html", ARCHIVE_SCRIPTS, lang,
      { ok: false, code: "ARCHIVE_AFTER_DOWNLOAD", message: "", url: LISTING.url });
    const doc = window.document;
    assert.equal(doc.getElementById("summary").textContent, messages(lang).archiveAfterDownload.message);
    assert.equal(doc.getElementById("body").hidden, true);
    assert.equal(doc.getElementById("download").hidden, false, "téléchargement proposé");
    assert.equal(doc.getElementById("retry").hidden, true);
    assert.deepEqual(await audit(window), []);
  });

  test(`contenu d'une archive, relais absent (${lang})`, async () => {
    const window = await open("archive.html", ARCHIVE_SCRIPTS, lang, { ok: false, code: "RELAY_MISSING", url: LISTING.url });
    const doc = window.document;
    assert.equal(doc.getElementById("summary").textContent, messages(lang).popupRelayMissing.message);
    assert.equal(doc.getElementById("retry").hidden, false);
    assert.equal(doc.getElementById("download").hidden, true);
    assert.deepEqual(await audit(window), []);
  });
}

test("l'audit voit un défaut glissé", async () => {
  const window = await open("options.html", ["decide.js", "options.js"], "fr", { ok: true });
  window.document.querySelector("main").insertAdjacentHTML("beforeend", "<button></button>");
  assert.ok((await audit(window)).some((v) => v.startsWith("button-name")));
});

// Contrastes d'options.css (aussi les couleurs de la fenêtre de l'icône).
const css = read("options.css");
function tokens(start) {
  const open = css.indexOf("{", start);
  let depth = 0;
  let end = open;
  for (; end < css.length; end++) {
    if (css[end] === "{") depth++;
    if (css[end] === "}" && --depth === 0) break;
  }
  return Object.fromEntries([...css.slice(open, end).matchAll(/--([a-z-]+):\s*(#[0-9a-f]{6})\s*;/gi)].map((m) => [m[1], m[2]]));
}
function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function ratio(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
const light = tokens(css.indexOf(":root"));
const dark = { ...light, ...tokens(css.indexOf(":root", css.indexOf("@media (prefers-color-scheme: dark)"))) };
const PAIRS = [
  ["text", "bg", 4.5, "texte"],
  ["muted", "bg", 4.5, "aides et états"],
  ["accent", "bg", 4.5, "lien « Options »"],
  ["bg", "accent", 4.5, "bouton « Télécharger »"],
  ["accent", "bg", 3, "contour du focus"],
  ["control", "bg", 3, "bords des champs et boutons"],
  ["warn", "bg", 4.5, "alertes et marques du contenu d'une archive"],
];
for (const [theme, colors] of [["clair", light], ["sombre", dark]]) {
  test(`contrastes d'options.css, thème ${theme}`, () => {
    const bad = PAIRS.filter(([fg, bg, min]) => !(colors[fg] && colors[bg]) || ratio(colors[fg], colors[bg]) < min)
      .map(([fg, bg, min, where]) => `${fg} sur ${bg} (${where}) : ${colors[fg] && colors[bg] ? ratio(colors[fg], colors[bg]).toFixed(2) : "absente"} < ${min}`);
    assert.deepEqual(bad, []);
  });
}
