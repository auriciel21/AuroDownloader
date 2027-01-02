// Recherche à syntaxe (phase 9, SPEC 7.23) : le lecteur de la page face au jeu d'exemples
// commun avec le moteur, et la recherche de la liste.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const { parseSearch, matchesSearch, searchPhrase, MAX_SEARCH_TERMS, asksFiles, fileHits, insideOf, insideText, insideLines } = await import("../src/model.js");

test("le lecteur de la page lit chaque exemple commun comme le moteur", () => {
  const url = new URL("../../crates/engine/src/search/examples.json", import.meta.url);
  const { examples } = JSON.parse(readFileSync(url, "utf8"));
  assert.ok(examples.length > 50);
  for (const { input, terms } of examples) {
    assert.deepEqual(parseSearch(input), terms, `texte saisi : ${JSON.stringify(input)}`);
  }
});

test("un texte quelconque se lit sans échec, en 32 termes au plus", () => {
  const alphabet = ['-', '"', ":", " ", ",", ".", "<", ">", "=", "0", "9", "k", "G", "i", "o", "é", "\t", "a", "z"];
  let seed = 7;
  const next = () => (seed = (seed * 1103515245 + 12345) % 2147483648);
  for (let n = 0; n < 2000; n++) {
    let text = "";
    const len = next() % 300;
    for (let k = 0; k < len; k++) text += alphabet[next() % alphabet.length];
    const terms = parseSearch(text);
    assert.ok(terms.length <= MAX_SEARCH_TERMS, text);
    for (const term of terms) if ("text" in term) assert.ok(term.text.length > 0, text);
  }
  assert.deepEqual(parseSearch(undefined), []);
});

test("recherche de la liste : chaque mot-clé sur les tâches", () => {
  const now = new Date(2026, 11, 14, 12).getTime();
  const tasks = {
    iso: { taskId: "iso", fileName: "Debian 13.iso", destDir: "C:\\Téléchargements", host: "cdimage.debian.org",
      totalBytes: 700 * 1024 ** 2, state: "active", createdAt: now - 3_600_000 },
    pdf: { taskId: "pdf", fileName: "Rapport annuel.pdf", destDir: "/home/moi", host: "exemple.org",
      totalBytes: 2 * 1024 ** 2, state: "completed", createdAt: new Date(2026, 0, 3).getTime(),
      finishedAt: new Date(2026, 0, 4).getTime(), scan: { state: "suspect", detail: "Eicar", at: 1, antivirus: "clamav" } },
    dup: { taskId: "dup", fileName: "copie.mkv", destDir: "/v", host: "video.exemple.net", totalBytes: null,
      state: "paused", pauseReason: "duplicate", createdAt: now - 40 * 86_400_000 },
    mag: { taskId: "mag", displayName: "ubuntu", destDir: "/t", host: null, totalBytes: 5 * 1024 ** 3,
      state: "seeding", createdAt: now - 86_400_000, scan: { state: "clean", detail: null, at: 1, antivirus: "defender" } },
  };
  const find = (text) => Object.values(tasks).filter((t) => matchesSearch(t, text, now)).map((t) => t.taskId);
  assert.deepEqual(find(""), ["iso", "pdf", "dup", "mag"]);
  assert.deepEqual(find("debian telechargements"), ["iso"], "mots en ET, sans accents, dossier compris");
  assert.deepEqual(find("debian -iso"), []);
  assert.deepEqual(find('"rapport annuel"'), ["pdf"]);
  assert.deepEqual(find("site:debian.org"), ["iso"], "sous-domaine");
  assert.deepEqual(find("site:exemple.org,ubuntu.com"), ["pdf"], "exemple.net n'est pas exemple.org");
  assert.deepEqual(find("-site:exemple.org"), ["iso", "dup", "mag"], "sans hôte : gardé par l'exclusion");
  assert.deepEqual(find("tag:linux"), [], "les tâches n'ont pas de tags");
  assert.deepEqual(find("-tag:linux"), ["iso", "pdf", "dup", "mag"]);
  assert.deepEqual(find("type:programme"), ["iso"]);
  assert.deepEqual(find("ext:PDF,mkv"), ["pdf", "dup"]);
  assert.deepEqual(find(">1G"), ["mag"]);
  assert.deepEqual(find("<1G"), ["iso", "pdf"], "taille inconnue écartée");
  assert.deepEqual(find("-<1G"), ["mag"], "taille inconnue écartée, même exclue");
  assert.deepEqual(find("depuis:7j"), ["iso", "mag"], "date d'ajout d'une tâche en cours");
  assert.deepEqual(find("avant:2026-01-05"), ["pdf"], "date de fin d'une tâche finie");
  assert.deepEqual(find("depuis:2026-01-04 avant:2026-01-04"), []);
  assert.deepEqual(find("état:actif,partage"), ["iso", "mag"]);
  assert.deepEqual(find("etat:termine"), ["pdf"]);
  assert.deepEqual(find("doublon"), ["dup"]);
  assert.deepEqual(find("-doublon ext:mkv"), []);
  // Analyse antivirus (SPEC 7.26) : une analyse en cours n'a pas encore de verdict.
  assert.deepEqual(find("analyse:suspect"), ["pdf"]);
  assert.deepEqual(find("analyse:sain,suspect"), ["pdf", "mag"]);
  assert.deepEqual(find("analyse:aucune"), ["iso", "dup"]);
  assert.deepEqual(find("-scan:none"), ["pdf", "mag"]);
  tasks.iso.scan = { state: "pending", detail: null, at: null, antivirus: "clamav" };
  assert.deepEqual(find("analyse:aucune"), ["iso", "dup"], "en cours");
  delete tasks.iso.scan;
  assert.deepEqual(find("foo:bar"), [], "mot-clé inconnu : du texte");
  assert.deepEqual(find("ubuntu"), ["mag"], "nom provisoire avant la préparation");
});

test("un nom cherché tel quel, en phrase", () => {
  assert.equal(searchPhrase("-a b.iso"), '"-a b.iso"');
  assert.deepEqual(parseSearch(searchPhrase("site:x.iso")), [{ text: "site:x.iso" }]);
  assert.equal(searchPhrase('a"b'), 'a"b');
  assert.equal(searchPhrase(""), "");
});

test("fichiers contenus : réponse du moteur jointe aux termes de la page (SPEC 7.37)", () => {
  const t = (text, ...args) => text.replace(/\{(\d)\}/g, (_, i) => args[i]);
  const tasks = [
    { taskId: "tor", kind: "torrent", fileName: "Dossier partagé", destDir: "/dl", state: "active" },
    { taskId: "one", kind: "torrent", fileName: "notice.iso", destDir: "/dl", state: "active" },
    { taskId: "web", kind: "http", fileName: "Notice seule.pdf", destDir: "/dl", state: "completed" },
    { taskId: "site", kind: "site", fileName: "notice.example", destDir: "/dl", state: "completed" },
  ];
  const hit = (taskId, ...names) => ({ taskId, count: names.length, names: names.slice(0, 3) });
  const find = (text, terms) => {
    const found = terms && fileHits({ terms });
    return tasks.filter((task) => matchesSearch(task, text, Date.now(), found)).map((task) => task.taskId);
  };
  const notice = { index: 0, tasks: [hit("one", "notice.iso"), hit("tor", "docs/Notice.pdf")] };

  assert.deepEqual(find("notice", [notice]), ["tor", "one", "web", "site"]);
  assert.deepEqual(find("notice"), ["one", "web", "site"], "sans réponse du moteur : comme avant");
  assert.deepEqual(find("fichier:notice", [notice]), ["tor", "one", "web"], "le nom d'une copie n'est pas celui d'un fichier");
  assert.deepEqual(find("fichier:notice"), ["web"]);
  assert.deepEqual(find("-fichier:notice", [notice]), ["site"]);
  assert.deepEqual(find("-notice", [notice]), ["tor"], "un mot exclu ne regarde que la tâche");
  // Chaque réponse va à son terme.
  assert.deepEqual(find("ext:pdf notice", [notice]), ["web"]);
  assert.deepEqual(find("partage notice", [{ ...notice, index: 1 }]), ["tor"]);

  assert.equal(asksFiles(parseSearch("-mot ext:iso >1G")), false);
  assert.equal(asksFiles(parseSearch("mot")), true);
  assert.equal(asksFiles(parseSearch("-fichier:mot")), true);

  // Ce que montre la ligne : le terme le plus précis, jamais un mot que la tâche a déjà.
  const show = (task, text, terms) => insideText(insideOf(task, parseSearch(text), fileHits({ terms })), t);
  const many = { index: 1, tasks: [hit("tor", "a.pdf", "b.pdf", "c.pdf", "d.pdf")] };
  assert.equal(show(tasks[0], "notice pdf", [notice, many]), "Contient : Notice.pdf");
  assert.equal(show(tasks[0], "fichier:pdf", [{ ...many, index: 0 }]), "Contient : a.pdf et 3 autres");
  assert.equal(show(tasks[0], "partage", [{ index: 0, tasks: [hit("tor", "partage/x")] }]), "");
  assert.equal(show(tasks[1], "fichier:notice", [notice]), "", "torrent d'un seul fichier : déjà son nom");
  assert.equal(show(tasks[2], "notice", [notice]), "");
  assert.equal(insideText({ count: 2, names: ["a", "b"] }, t), "Contient : a et 1 autre");
  assert.deepEqual(insideLines(hit("tor", "x/a", "b", "c", "d"), t), ["x/a", "b", "c", "et 1 autre"]);
  assert.deepEqual(insideLines(null, t), []);
});
