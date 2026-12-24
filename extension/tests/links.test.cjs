// Liens de la page ouverte (extension/links.js, SPEC §7.30), sans navigateur : documents
// relevés dans un cadre (jsdom), ordre des cadres, limites du moteur et du relais.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { createRequire } = require("node:module");
const { JSDOM } = createRequire(path.join(__dirname, "..", "..", "ui", "package.json"))("jsdom");

globalThis.TextEncoder ??= require("node:util").TextEncoder;
require("../links.js");
const {
  MAX_DOCUMENT,
  MAX_TOTAL,
  MAX_DOCUMENTS,
  MAX_MESSAGE,
  collect,
  frameDocuments,
  byteLength,
  cutToBytes,
  fitMessage,
  linksOutcome,
} = globalThis.AuroLinks;

/// `collect` lancée dans un document, comme `chrome.scripting.executeScript` le fait : le
/// texte de la fonction seul, sans rien de ce module.
function inPage(html, url, select, selection) {
  const dom = new JSDOM(html, { url, runScripts: "outside-only" });
  const { window } = dom;
  if (select) select(window.document, window);
  return window.eval(`(${collect.toString()})(${JSON.stringify(selection)})`);
}

const BASE = { type: "links", pageUrl: "https://exemple.org/p", title: "Page", selection: false, userAgent: "essai" };

test("la page telle que le navigateur la montre, avec sa base", () => {
  const found = inPage(
    "<html><head><title>Liste</title><base href='/fichiers/'></head><body><a href='a.zip'>a</a></body></html>",
    "https://exemple.org/p?x=1",
    (doc) => {
      // Lien ajouté par JavaScript : le moteur ne le verrait pas dans le HTML servi.
      const link = doc.createElement("a");
      link.href = "b.pdf";
      doc.body.append(link);
    },
    false,
  );
  assert.equal(found.url, "https://exemple.org/p?x=1");
  assert.equal(found.title, "Liste");
  assert.ok(found.html.startsWith('<base href="https://exemple.org/fichiers/">'), found.html);
  assert.match(found.html, /href="b\.pdf"/);
  assert.match(found.html, /href="a\.zip"/);
});

test("un document sans adresse web n'a pas de base ajoutée", () => {
  const found = inPage("<a href='x.zip'>x</a>", "about:blank", null, false);
  assert.ok(!found.html.includes("<base"), found.html);
});

test("une adresse de base aux caractères spéciaux reste un attribut", () => {
  const found = inPage("<p>rien</p>", 'https://exemple.org/a"b<c&d', null, false);
  assert.ok(found.html.startsWith('<base href="https://exemple.org/a%22b%3Cc&amp;d">'), found.html);
});

test("la sélection : son fragment, et le lien qui la contient", () => {
  const html = "<p id='p'><a href='/un.zip'>un</a> et <a href='/deux.zip'>deux</a></p><p><a id='seul' href='/trois.iso'>trois fichiers</a></p><a href='/hors.zip'>hors</a>";
  const both = inPage(html, "https://exemple.org/d/", (doc, window) => {
    const range = doc.createRange();
    range.selectNodeContents(doc.getElementById("p"));
    window.getSelection().addRange(range);
  }, true);
  assert.match(both.html, /un\.zip/);
  assert.match(both.html, /deux\.zip/);
  assert.ok(!both.html.includes("hors.zip"));
  assert.ok(both.html.startsWith('<base href="https://exemple.org/d/">'));
  // Quelques mots dans un seul lien : le fragment n'a que du texte, le lien est ajouté.
  const inside = inPage(html, "https://exemple.org/d/", (doc, window) => {
    const text = doc.getElementById("seul").firstChild;
    const range = doc.createRange();
    range.setStart(text, 0);
    range.setEnd(text, 5);
    window.getSelection().addRange(range);
  }, true);
  assert.match(inside.html, /trois\.iso/);
  assert.ok(!inside.html.includes("un.zip"));
});

test("sans sélection, rien", () => {
  assert.equal(inPage("<a href='/a.zip'>a</a>", "https://exemple.org/", null, true), null);
});

test("documents des cadres : la page d'abord, puis l'ordre des cadres ; les illisibles laissés", () => {
  const doc = (url) => ({ url, html: `<a href="${url}">x</a>`, title: url });
  const found = frameDocuments([
    { frameId: 7, result: doc("https://c.exemple/") },
    { frameId: 3, result: doc("https://b.exemple/") },
    { frameId: 9, result: null },
    { frameId: 4, error: { message: "refusé" } },
    { frameId: 0, result: doc("https://exemple.org/") },
    { frameId: 5, result: { url: "data:text/html," + "x".repeat(9000), html: "<p></p>" } },
  ]);
  assert.deepEqual(found.map((d) => d.url), ["https://exemple.org/", "https://b.exemple/", "about:blank", "https://c.exemple/"]);
  assert.deepEqual(frameDocuments(undefined), []);
});

test("coupe en octets sans couper un caractère", () => {
  assert.equal(cutToBytes("abc", 10), "abc");
  assert.equal(cutToBytes("éé", 3), "é");
  assert.equal(cutToBytes("a😀b", 4), "a");
  assert.equal(cutToBytes("a😀b", 5), "a😀");
  assert.equal(cutToBytes("abc", 0), "");
});

test("un envoi ordinaire part tel quel", () => {
  const docs = [{ url: "https://exemple.org/p", html: "<a href='a.zip'>a</a>" }, { url: "about:blank", html: "<a href='b'>b</a>" }];
  const message = fitMessage(BASE, docs);
  assert.deepEqual(message, { ...BASE, documents: docs, cut: false });
  assert.equal(fitMessage(BASE, []), null);
});

test("limites du moteur : 4 Mio par document, 16 Mio et 64 documents en tout", () => {
  const big = "a".repeat(MAX_DOCUMENT + 10);
  const one = fitMessage(BASE, [{ url: "https://exemple.org/p", html: big }]);
  assert.equal(one.cut, true);
  assert.equal(one.documents[0].html.length, MAX_DOCUMENT);
  const five = fitMessage(BASE, Array.from({ length: 5 }, () => ({ url: "https://exemple.org/p", html: "b".repeat(MAX_DOCUMENT) })));
  assert.equal(five.cut, true);
  assert.equal(five.documents.length, MAX_TOTAL / MAX_DOCUMENT);
  const many = fitMessage(BASE, Array.from({ length: MAX_DOCUMENTS + 3 }, (_, i) => ({ url: `https://exemple.org/${i}`, html: "<p></p>" })));
  assert.equal(many.cut, true);
  assert.equal(many.documents.length, MAX_DOCUMENTS);
});

test("un texte qui grossit une fois échappé tient sous la limite du relais", () => {
  // Des guillemets doublent en JSON, des caractères de contrôle sextuplent : 16 Mio deviendraient
  // plus que les 24 Mio que le relais accepte.
  const quotes = '"'.repeat(MAX_DOCUMENT);
  const controls = "\u0001".repeat(MAX_DOCUMENT);
  const docs = [quotes, controls, quotes, controls].map((html, i) => ({ url: `https://exemple.org/${i}`, html }));
  const message = fitMessage(BASE, docs);
  assert.equal(message.cut, true);
  const size = byteLength(JSON.stringify(message));
  assert.ok(size <= MAX_MESSAGE, `${size} octets`);
  assert.ok(size > MAX_MESSAGE - 64 * 1024, `place laissée : ${MAX_MESSAGE - size} octets`);
  assert.ok(message.documents.length >= 2);
});

test("ce que dit la réponse du relais", () => {
  assert.equal(linksOutcome({ ok: true, count: 3, app: "listening" }), "listening");
  assert.equal(linksOutcome({ ok: true, count: 3, app: "started" }), "started");
  assert.equal(linksOutcome({ ok: true, count: 3, app: "missing" }), "missing");
  assert.equal(linksOutcome({ ok: true, count: 3, app: "failed" }), "missing");
  assert.equal(linksOutcome({ ok: true, count: 0, cut: false }), "none");
  assert.equal(linksOutcome({ ok: false, code: "RELAY_MISSING" }), "refused");
  assert.equal(linksOutcome(undefined), "refused");
});

test("la fonction injectée ne dépend de rien d'autre que son document", () => {
  // `executeScript` n'envoie que le texte de la fonction : aucun nom de ce module dedans.
  const source = collect.toString();
  for (const name of ["MAX_", "AuroLinks", "encoder", "cutToBytes", "fitMessage"]) {
    assert.ok(!source.includes(name), name);
  }
  assert.ok(fs.existsSync(path.join(__dirname, "..", "links.js")));
});
