// Révisions et état des tâches (SPEC §6.10).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  TaskStore, inView, category, sortTasks, canCancel, canPause, canRemove, canResume, canRestart,
  canRelocate, canAwaitLink, canSetChecksum, parseChecksum, detailsOutdated, canChooseFiles, isFinishedDownload,
  isMagnet, shareRatio, qualityChoices, exactFormat, formatContent, parseMirrors, canAddMirror, sourceName,
  SOURCE_STATES, MAX_SOURCES, isMetalinkName, isMetalinkUrl, scanRequest, parseSizeText, linkFilter,
  reclassifyLink, DEFAULT_EXCLUDE, CRAWL_TEMPLATES, templateExtensions, matchingTemplate, crawlParams, siteSubDir,
  takeHashToken, sessionError, subDirParts, scopeAllows, pastedToken, isToken, pluginCandidate, pluginLinkName,
  splitListen, joinListen, pageLink, isLoopbackUrl, qrUrls, qrPath, remoteSettled, plannedUrls,
  splitList, splitArgs, ruleFromFields, ruleForSet, ruleSummary, ruleError, moveRule,
  isFileTransferUrl, sshServer, pendingKeyFor, blockedByHostKey, projectParams, projectFields, sizeField,
  scheduleParams, scheduleFields, feedParams, feedFields, feedPass, subtitleLanguages,
  videoQualityFormat, PLAYLIST_MAX, playlistWidth, playlistTitle, playlistItems, offeredLinks,
} from "../src/model.js";

const task = (id, state = "queued", extra = {}) => ({
  taskId: id, state, fileName: `${id}.bin`, doneBytes: 0, totalBytes: 100, pauseReason: null, errorCode: null, ...extra,
});
const snapshot = (rev, tasks) => ({ rev, tasks, queues: [{ queueId: "q", name: "default" }] });

test("les notifications reçues avant l'instantané attendent, les plus anciennes sont écartées", () => {
  const store = new TaskStore();
  store.reset();
  // Arrivent avant la réponse de sync.snapshot.
  store.apply("task.stateChanged", { rev: 5, taskId: "a", from: "queued", to: "active" });
  store.apply("task.added", { rev: 6, task: task("b") });
  store.apply("task.progress", { rev: 6, items: [{ taskId: "a", doneBytes: 40, bps: 10, etaS: 6, connections: 2 }] });
  assert.equal(store.tasks.size, 0, "rien n'est appliqué sans instantané");

  const result = store.load(snapshot(5, [task("a", "active", { doneBytes: 30 })]));
  assert.equal(store.rev, 6);
  assert.deepEqual([...store.tasks.keys()].sort(), ["a", "b"]);
  assert.equal(store.tasks.get("a").doneBytes, 40);
  assert.equal(store.tasks.get("a").connections, 2);
  assert.ok(result.list && !result.resync);
});

test("une révision manquante demande de recharger l'instantané", () => {
  const store = new TaskStore();
  store.load(snapshot(10, [task("a")]));
  assert.ok(!store.apply("task.stateChanged", { rev: 11, taskId: "a", from: "queued", to: "active" }).resync);
  const gap = store.apply("task.stateChanged", { rev: 13, taskId: "a", from: "active", to: "paused", pauseReason: "user" });
  assert.ok(gap.resync);
  assert.equal(store.tasks.get("a").state, "paused", "appliquée quand même");
  assert.equal(store.rev, 13);
});

test("les révisions déjà chargées et l'avancement périmé sont ignorés", () => {
  const store = new TaskStore();
  store.load(snapshot(10, [task("a", "active", { doneBytes: 50 })]));
  const old = store.apply("task.stateChanged", { rev: 10, taskId: "a", from: "queued", to: "active" });
  assert.equal(old.changed.size, 0);
  store.apply("task.progress", { rev: 9, items: [{ taskId: "a", doneBytes: 20 }] });
  assert.equal(store.tasks.get("a").doneBytes, 50, "avancement antérieur à l'instantané");
  store.apply("task.progress", { rev: 10, items: [{ taskId: "a", doneBytes: 60 }, { taskId: "inconnue", doneBytes: 1 }] });
  assert.equal(store.tasks.get("a").doneBytes, 60);
  assert.ok(!store.tasks.has("inconnue"));
});

test("un changement d'état remet à zéro l'avancement et annonce la fin", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "active")]));
  store.apply("task.progress", { rev: 1, items: [{ taskId: "a", doneBytes: 90, bps: 5, etaS: 2, connections: 4 }] });
  const done = store.apply("task.stateChanged", { rev: 2, taskId: "a", from: "active", to: "completed" });
  const a = store.tasks.get("a");
  assert.equal(a.state, "completed");
  assert.equal(a.doneBytes, 100);
  assert.equal(a.bps, 0);
  assert.equal(a.etaS, null);
  assert.ok(done.list, "passe d'un filtre à l'autre");
  assert.deepEqual(done.finished, [{ taskId: "a", to: "completed" }]);
});

test("une commande de fin en échec laisse l'avancement complet", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "active")]));
  // Dernier avancement envoyé avant la fin du transfert.
  store.apply("task.progress", { rev: 1, items: [{ taskId: "a", doneBytes: 64 }] });
  store.apply("task.stateChanged", { rev: 2, taskId: "a", from: "active", to: "post_processing" });
  assert.equal(store.tasks.get("a").doneBytes, 100);
  store.apply("task.stateChanged", {
    rev: 3, taskId: "a", from: "post_processing", to: "failed", errorCode: "POSTPROCESS_FAILED",
  });
  const a = store.tasks.get("a");
  assert.equal(a.doneBytes, 100);
  assert.equal(a.errorCode, "POSTPROCESS_FAILED");

  store.load(snapshot(3, [task("b", "active")]));
  const failed = store.apply("task.stateChanged", { rev: 4, taskId: "b", from: "active", to: "failed", errorCode: "NET_TIMEOUT" });
  assert.equal(store.tasks.get("b").errorCode, "NET_TIMEOUT");
  assert.deepEqual(failed.finished, [{ taskId: "b", to: "failed" }]);
  store.apply("task.stateChanged", { rev: 5, taskId: "b", from: "failed", to: "queued" });
  assert.equal(store.tasks.get("b").errorCode, null, "relancée : plus d'erreur");
});

test("une tâche inconnue, ou des événements perdus, demandent de recharger", () => {
  const store = new TaskStore();
  store.load(snapshot(1, []));
  assert.ok(store.apply("task.stateChanged", { rev: 2, taskId: "x", from: "queued", to: "active" }).resync);
  assert.ok(store.apply("task.updated", { rev: 3, taskId: "x", speedLimitBps: 5 }).resync);
  assert.ok(store.apply("engine.warning", { rev: 3, code: "EVENTS_LOST", message: "" }).resync);
  assert.ok(!store.apply("engine.warning", { rev: 3, code: "AUTRE", message: "" }).resync);
});

test("task.updated ne change que les champs annoncés ; queue.updated suit la file", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "active", { speedLimitBps: null })]));
  store.apply("task.updated", { rev: 2, taskId: "a", speedLimitBps: 1024 });
  assert.equal(store.tasks.get("a").speedLimitBps, 1024);
  assert.equal(store.tasks.get("a").state, "active");
  assert.ok(!("rev" in store.tasks.get("a")));
  store.apply("queue.updated", { rev: 3, queue: { queueId: "q", name: "default", maxActive: 5 } });
  assert.equal(store.queues.get("q").maxActive, 5);
  assert.equal(store.rev, 3);
});

test("un nouvel instantané après reconnexion repart de sa révision, même plus petite", () => {
  const store = new TaskStore();
  store.load(snapshot(40, [task("a")]));
  // Le moteur a redémarré : sa révision repart de 0.
  store.reset();
  store.load(snapshot(2, [task("a", "paused")]));
  assert.equal(store.rev, 2);
  assert.ok(!store.apply("task.stateChanged", { rev: 3, taskId: "a", from: "paused", to: "queued" }).resync);
});

// Audit W13 : l'avancement porte la révision courante (SPEC 6.10) ; plus récent que l'état
// chargé, il révèle des changements d'état manqués : rechargement, sans l'appliquer.
test("un avancement en avance sur la révision est un trou", () => {
  const store = new TaskStore();
  store.load(snapshot(4, [task("a", "active")]));
  const same = store.apply("task.progress", { rev: 4, items: [{ taskId: "a", doneBytes: 10 }] });
  assert.ok(same.changed.has("a") && !same.resync);
  const ahead = store.apply("task.progress", { rev: 6, items: [{ taskId: "a", doneBytes: 99 }] });
  assert.ok(ahead.resync);
  assert.equal(store.tasks.get("a").doneBytes, 10, "non appliqué");
  const old = store.apply("task.progress", { rev: 3, items: [{ taskId: "a", doneBytes: 1 }] });
  assert.ok(!old.resync && !old.changed.size);
});

test("une tâche retirée quitte la liste, dans l'ordre des révisions", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "completed"), task("b", "failed")]));
  const removed = store.apply("task.removed", { rev: 2, taskId: "a" });
  assert.ok(removed.list && !removed.resync);
  assert.deepEqual([...store.tasks.keys()], ["b"]);
  // Déjà absente (instantané plus récent) : sans effet, sans rechargement.
  const again = store.apply("task.removed", { rev: 3, taskId: "a" });
  assert.ok(!again.list && !again.resync);
  assert.equal(store.rev, 3);
  // Une révision sautée reste un trou.
  assert.ok(store.apply("task.removed", { rev: 5, taskId: "b" }).resync);
  assert.equal(store.tasks.size, 0);
});

test("les limites globales viennent de l'instantané, puis de limits.updated", () => {
  const store = new TaskStore();
  store.load({ ...snapshot(4, []), limits: { downloadBps: null, uploadBps: null } });
  assert.deepEqual(store.limits, { downloadBps: null, uploadBps: null });
  const changed = store.apply("limits.updated", { rev: 5, downloadBps: 2048, uploadBps: null });
  assert.ok(changed.limits && !changed.resync);
  assert.deepEqual(store.limits, { downloadBps: 2048, uploadBps: null });
  // Déjà comprise dans un instantané plus récent : ignorée.
  store.load({ ...snapshot(9, []), limits: { downloadBps: 4096, uploadBps: null } });
  assert.ok(!store.apply("limits.updated", { rev: 9, downloadBps: 1, uploadBps: null }).limits);
  assert.equal(store.limits.downloadBps, 4096);
  // Moteur plus ancien : pas de limites dans l'instantané.
  store.load(snapshot(1, []));
  assert.equal(store.limits, null);
});

test("vues de l'arborescence, compteurs et débit", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [
    task("0001", "completed", { fileName: "film.mkv" }), task("0002", "active"), task("0003", "cancelled"),
    task("0004", "failed", { fileName: null, displayName: "notes.PDF" }), task("0005", "paused"),
    task("0006", "retry_wait", { queueId: "q" }),
  ]));
  store.apply("task.progress", { rev: 1, items: [{ taskId: "0002", bps: 300 }] });
  const ids = (view) => store.list(view).map((t) => t.taskId);
  assert.deepEqual(ids("all"), ["0006", "0005", "0004", "0003", "0002", "0001"]);
  assert.deepEqual(ids("incomplete"), ["0006", "0005", "0004", "0002"], "ni terminée ni annulée");
  assert.deepEqual(ids("completed/video"), ["0001"]);
  assert.deepEqual(ids("incomplete/documents"), ["0004"], "nom provisoire avant préparation");
  assert.deepEqual(ids("queue:q"), ["0006"]);
  const counts = store.counts();
  assert.equal(counts.all, 6);
  assert.equal(counts.incomplete, 4);
  assert.equal(counts["completed/video"], 1);
  assert.equal(counts["all/other"], 4);
  assert.equal(counts["queue:q"], 1);
  assert.equal(counts["completed/music"], undefined);
  assert.deepEqual(store.activity(), { active: 1, bps: 300 });
  assert.ok(inView(task("x", "cancelled"), "all") && !inView(task("x", "cancelled"), "incomplete"));
});

test("type de fichier d'après l'extension", () => {
  assert.equal(category("a.ZIP"), "compressed");
  assert.equal(category("a.part1.rar"), "compressed");
  assert.equal(category("a.r01"), "compressed");
  assert.equal(category("a.7z.001"), "compressed");
  assert.equal(category("Blender-3.2.msi"), "programs");
  assert.equal(category("son.flac"), "music");
  assert.equal(category("film.webm"), "video");
  assert.equal(category("lisez-moi"), "other");
  assert.equal(category(".bashrc"), "other");
  assert.equal(category(""), "other");
});

test("tri par colonne, les plus récentes d'abord à égalité", () => {
  const tasks = [
    task("0001", "completed", { fileName: "b10.bin", totalBytes: 10, createdAt: 3 }),
    task("0002", "active", { fileName: "b9.bin", totalBytes: 500, doneBytes: 250, bps: 7, etaS: 30, createdAt: 1 }),
    task("0003", "paused", { fileName: "A.bin", totalBytes: null, createdAt: 2 }),
    task("0004", "active", { fileName: "c.bin", totalBytes: 100, doneBytes: 50, bps: 7, etaS: 5, createdAt: 2 }),
  ];
  const ids = (...args) => sortTasks(tasks, ...args).map((t) => t.taskId);
  assert.deepEqual(ids("name", false), ["0003", "0002", "0001", "0004"], "sans casse, nombres dans l'ordre");
  assert.deepEqual(ids("size", true), ["0002", "0004", "0001", "0003"], "taille inconnue en dernier");
  assert.deepEqual(ids("progress", true), ["0001", "0004", "0002", "0003"]);
  assert.deepEqual(ids("rate", true), ["0004", "0002", "0003", "0001"]);
  assert.deepEqual(ids("eta", false), ["0004", "0002", "0003", "0001"], "sans estimation à la fin");
  assert.deepEqual(ids("state", false), ["0004", "0002", "0003", "0001"]);
  assert.deepEqual(ids("added", true), ["0001", "0004", "0003", "0002"]);
  assert.deepEqual(ids(), ids("added", true), "ordre par défaut");
});

test("la fin d'une tâche est datée à l'arrivée de la notification", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "active", { createdAt: 5 })]));
  const result = store.apply("task.updated", { rev: 2, taskId: "a", fileName: "a.mp4", displayName: "a.mp4", totalBytes: 9 });
  assert.ok(result.list, "le nom change la vue");
  store.apply("task.stateChanged", { rev: 3, taskId: "a", from: "active", to: "completed" }, 1234);
  assert.equal(store.tasks.get("a").finishedAt, 1234);
  store.apply("task.stateChanged", { rev: 4, taskId: "a", from: "completed", to: "queued" }, 2000);
  assert.equal(store.tasks.get("a").finishedAt, null);
  // Moteur antérieur : ni date d'ajout ni date de fin dans l'instantané.
  store.load(snapshot(1, [{ taskId: "b", state: "queued" }]));
  assert.equal(store.tasks.get("b").createdAt, null);
});

test("actions permises par la table des états (SPEC §5.5)", () => {
  assert.ok(canPause("active") && canPause("queued") && canPause("retry_wait") && !canPause("paused"));
  assert.ok(canResume("paused") && canResume("failed") && !canResume("completed"));
  // Une tâche en échec ne peut pas être annulée, seulement relancée.
  assert.ok(!canCancel("failed") && !canCancel("completed") && canCancel("paused"));
  // Seules les tâches finies se retirent ; les autres s'annulent d'abord.
  assert.ok(canRemove("completed") && canRemove("failed") && canRemove("cancelled"));
  assert.ok(!canRemove("paused") && !canRemove("active") && !canRemove("queued"));
  // Retélécharger : tout sauf ce qui tourne ou attend son tour.
  for (const s of ["completed", "failed", "cancelled", "paused", "retry_wait"]) assert.ok(canRestart(s), s);
  assert.ok(!canRestart("active") && !canRestart("queued"));
});

test("retéléchargement : nom, taille et octets effacés, puis en file", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "completed", { totalBytes: 9, doneBytes: 9 })]));
  store.apply("task.updated", { rev: 2, taskId: "a", fileName: null, totalBytes: null, doneBytes: 0, errorCode: null, errorDetail: null });
  const out = store.apply("task.stateChanged", { rev: 3, taskId: "a", from: "completed", to: "queued" });
  const again = store.tasks.get("a");
  assert.equal(again.state, "queued");
  assert.equal(again.fileName, null);
  assert.equal(again.doneBytes, 0);
  assert.equal(again.finishedAt, null);
  assert.ok(out.list);
});

test("planifications, ouverture des files et action de fin (F-16)", () => {
  const store = new TaskStore();
  const night = { scheduleId: "s", name: "Nuit", enabled: true, open: false, nextChangeAt: 5, rules: {} };
  store.load({
    rev: 1,
    tasks: [task("a", "queued", { queueId: "q" }), task("b", "queued", { queueId: "autre" })],
    queues: [{ queueId: "q", name: "default", scheduleId: "s" }, { queueId: "autre", name: "x" }],
    schedules: [night],
    endAction: null,
  });
  assert.ok(store.waitsForWindow("q"));
  assert.ok(!store.waitsForWindow("autre"), "sans planification");

  // La plage s'ouvre : les tâches de la file sont à redessiner.
  const opened = store.apply("schedule.updated", { rev: 2, schedule: { ...night, open: true } });
  assert.ok(opened.planning && !opened.resync);
  assert.deepEqual([...opened.changed], ["a"]);
  assert.ok(!store.waitsForWindow("q"));
  // Désactivée : jamais en attente, même fermée.
  store.apply("schedule.updated", { rev: 3, schedule: { ...night, enabled: false } });
  assert.ok(!store.waitsForWindow("q"));

  // Action de fin annoncée, puis refusée par le système.
  store.apply("engine.endAction", { rev: 4, pending: { queueId: "q", action: "shutdown", at: 9 }, error: null });
  assert.deepEqual(store.endAction, { queueId: "q", action: "shutdown", at: 9 });
  const refused = store.apply("engine.endAction", { rev: 5, pending: null, error: "refusée" });
  assert.equal(store.endAction, null);
  assert.equal(refused.endActionError, "refusée");

  // Supprimée, puis la file la perd.
  store.apply("schedule.removed", { rev: 6, scheduleId: "s" });
  store.apply("queue.updated", { rev: 7, queue: { queueId: "q", name: "default", scheduleId: null } });
  assert.equal(store.scheduleOf("q"), null);
  assert.equal(store.rev, 7, "aucune révision perdue");

  // Moteur antérieur : ni planifications ni action de fin dans l'instantané.
  store.load(snapshot(1, []));
  assert.equal(store.schedules.size, 0);
  assert.equal(store.endAction, null);
});

test("le dossier des téléchargements suit l'instantané puis settings.updated", () => {
  const store = new TaskStore();
  store.load({ ...snapshot(1, []), settings: { "downloads.dir": "/a" } });
  assert.equal(store.settings["downloads.dir"], "/a");
  const result = store.apply("settings.updated", { rev: 2, values: { "downloads.dir": "/b" } });
  assert.ok(result.settings);
  assert.ok(!result.resync);
  assert.equal(store.settings["downloads.dir"], "/b");
  // Une révision déjà connue ne change rien.
  assert.ok(!store.apply("settings.updated", { rev: 2, values: { "downloads.dir": "/c" } }).settings);
  assert.equal(store.settings["downloads.dir"], "/b");
});

test("déplacer et actualiser l'adresse : une tâche qui ne tourne pas, dont le fichier ne bouge pas", () => {
  for (const s of ["queued", "paused", "retry_wait", "failed", "cancelled", "completed"]) {
    assert.ok(canRelocate({ state: s }), s);
  }
  assert.ok(!canRelocate({ state: "active" }));
  // Lien neuf attendu du navigateur (SPEC 7.13 bis) : un fichier HTTP arrêté, pas fini.
  for (const s of ["queued", "retry_wait", "paused", "failed"]) assert.ok(canAwaitLink({ state: s }), s);
  for (const s of ["active", "completed", "cancelled"]) assert.ok(!canAwaitLink({ state: s }), s);
  assert.ok(!canAwaitLink({ state: "failed", kind: "media" }));
  assert.ok(!canRelocate({ state: "completed", moving: true }));
});

test("déplacement : nouvel emplacement suivi, échec d'une copie annoncé sans rester dans la tâche", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "completed", { destDir: "/dl" })]));
  store.apply("task.updated", { rev: 2, taskId: "a", destDir: "/dl", fileName: "a.bin", displayName: "a.bin", moving: true });
  assert.equal(store.tasks.get("a").moving, true);
  const out = store.apply("task.updated", {
    rev: 3, taskId: "a", destDir: "/dl", fileName: "a.bin", displayName: "a.bin", moving: false, moveError: "disque plein",
  });
  assert.deepEqual(out.moveErrors, [{ taskId: "a", error: "disque plein" }]);
  assert.equal(store.tasks.get("a").moving, false);
  assert.ok(!("moveError" in store.tasks.get("a")));
  const moved = store.apply("task.updated", { rev: 4, taskId: "a", destDir: "/autre", fileName: "b.bin", displayName: "b.bin", moving: false });
  assert.deepEqual(moved.moveErrors, []);
  assert.equal(store.tasks.get("a").destDir, "/autre");
  assert.ok(moved.list, "le nom change l'ordre et les vues");
});

test("empreinte (F-11) : lue comme auro --checksum, modifiable tant que le fichier n'est pas fini", () => {
  const sha256 = "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855";
  const sha1 = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
  const md5 = "d41d8cd98f00b204e9800998ecf8427e";
  assert.deepEqual(parseChecksum(` ${sha256} `), { checksum: { algo: "sha256", value: sha256.toLowerCase() } });
  assert.deepEqual(parseChecksum(sha1), { checksum: { algo: "sha1", value: sha1 } });
  assert.deepEqual(parseChecksum(md5).checksum.algo, "md5");
  assert.deepEqual(parseChecksum(`SHA-1:${sha1}`).checksum, { algo: "sha1", value: sha1 });
  assert.deepEqual(parseChecksum(""), { checksum: null });
  assert.deepEqual(parseChecksum("   "), { checksum: null });
  assert.equal(parseChecksum("abcdef").error, "length");
  assert.equal(parseChecksum(`crc32:${md5}`).error, "algo");
  assert.equal(parseChecksum(`sha256:${sha1}`).error, "value");
  assert.equal(parseChecksum(`${md5.slice(1)}g`).error, "value");

  for (const s of ["queued", "active", "paused", "retry_wait", "failed"]) assert.ok(canSetChecksum({ state: s }), s);
  for (const s of ["verifying", "completed", "cancelled"]) assert.ok(!canSetChecksum({ state: s }), s);
  // La vérification s'interrompt et s'annule comme un téléchargement.
  assert.ok(canPause("verifying") && canCancel("verifying") && !canResume("verifying"));
});

test("l'avancement de la vérification de l'empreinte ne survit pas à la vérification", () => {
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "active")]));
  store.apply("task.stateChanged", { rev: 2, taskId: "a", from: "active", to: "verifying" });
  store.apply("task.progress", { rev: 2, items: [{ taskId: "a", doneBytes: 100, verifiedBytes: 40 }] });
  assert.equal(store.tasks.get("a").verifiedBytes, 40);
  store.apply("task.stateChanged", { rev: 3, taskId: "a", from: "verifying", to: "failed", errorCode: "CHECKSUM_MISMATCH" });
  assert.equal(store.tasks.get("a").verifiedBytes, null);
  const changed = store.apply("task.updated", { rev: 4, taskId: "a", checksum: { algo: "md5", value: "0".repeat(32) } });
  assert.ok(changed.changed.has("a"));
  assert.equal(store.tasks.get("a").checksum.algo, "md5");
});

test("historique en CSV (F-35) : champs protégés, dates locales, octets", async () => {
  const { historyCsv, csvField, localStamp } = await import("../src/model.js");
  assert.equal(csvField("a;b", ";"), '"a;b"');
  assert.equal(csvField("a,b", ";"), "a,b");
  assert.equal(csvField('dit "oui"', ","), '"dit ""oui"""');
  assert.equal(csvField(null, ";"), "");
  // Jamais une formule (audit S2).
  assert.equal(csvField('=HYPERLINK("http://x")', ";"), `"'=HYPERLINK(""http://x"")"`);
  for (const lead of ["+1", "-notes.txt", "@SUM(A1)", "\tx"]) {
    assert.equal(csvField(lead, ";"), `'${lead}`, lead);
  }
  assert.equal(csvField("a=b", ";"), "a=b");
  const at = new Date(2026, 10, 8, 9, 5, 7).getTime();
  assert.equal(localStamp(at), "2026-11-08 09:05:07");
  const csv = historyCsv([
    { finishedAt: at, finalState: "completed", totalBytes: 1024, displayName: "a;b.iso",
      sourceHost: "exemple.org", finalPath: "C:\dl\a;b.iso", sha256: "ab" },
    { finishedAt: at, finalState: "cancelled", totalBytes: null, displayName: "c.bin",
      sourceHost: null, finalPath: null, sha256: null },
  ], { headers: ["Date", "État", "Taille", "Nom", "Site", "Chemin", "SHA-256"],
       stateLabel: (s) => ({ completed: "Terminé", cancelled: "Annulé" })[s] });
  assert.ok(csv.startsWith("\ufeffDate;État;"), "marque UTF-8 et en-têtes");
  const lines = csv.slice(1).split("\r\n");
  assert.equal(lines[1], '2026-11-08 09:05:07;Terminé;1024;"a;b.iso";exemple.org;"C:\dl\a;b.iso";ab;;;;');
  assert.equal(lines[2], "2026-11-08 09:05:07;Annulé;;c.bin;;;;;;;");
  assert.equal(lines[3], "", "fin de ligne finale");
});

test("bibliothèque (SPEC 7.23) : filtres, chemins, tags, page source, retéléchargement", async () => {
  const { libraryParams, splitPath, tagsOf, sourcePage, redoParams, otherCopies, historyCsv } = await import("../src/model.js");
  const now = new Date(2026, 11, 3, 15, 30).getTime();
  assert.deepEqual(libraryParams({}, now), {}, "rien : tout");
  assert.deepEqual(
    libraryParams({ query: " garmin ", type: "documents", site: " exemple.org ", size: "medium", state: "completed" }, now),
    { search: "garmin", types: ["documents"], host: "exemple.org", minSize: 1048576, maxSize: 104857599, states: ["completed"] },
  );
  assert.deepEqual(libraryParams({ size: "small" }, now), { maxSize: 1048575 });
  assert.deepEqual(libraryParams({ size: "huge" }, now), { minSize: 1073741824 });
  assert.equal(libraryParams({ days: "1" }, now).after, new Date(2026, 11, 3).getTime(), "depuis minuit");
  assert.equal(libraryParams({ days: "7" }, now).after, now - 7 * 86_400_000);
  assert.deepEqual(splitPath("C:\\dl\\a.iso"), { dir: "C:\\dl", name: "a.iso" });
  assert.deepEqual(splitPath("/home/moi/a.iso"), { dir: "/home/moi", name: "a.iso" });
  assert.deepEqual(splitPath("/a.iso"), { dir: "/", name: "a.iso" });
  assert.deepEqual(tagsOf(" linux, ,iso ,"), ["linux", "iso"]);
  assert.equal(sourcePage({ pageUrl: "https://e.org/p", url: "https://e.org/f" }), "https://e.org/p");
  assert.equal(sourcePage({ pageUrl: null, url: "https://v.org/watch", kind: "media" }), "https://v.org/watch");
  assert.equal(sourcePage({ pageUrl: null, url: "https://e.org/f.iso", kind: "http" }), null);
  assert.equal(sourcePage({ pageUrl: "javascript:alert(1)", url: null }), null, "jamais autre chose qu'une page web");
  assert.deepEqual(redoParams({ url: "https://e.org/f.iso", kind: "http" }, "C:\\dl"), { sources: [{ url: "https://e.org/f.iso" }], destDir: "C:\\dl" });
  assert.deepEqual(redoParams({ url: "https://v.org/watch", kind: "media" }, ""), { media: { pageUrl: "https://v.org/watch" } });
  assert.deepEqual(redoParams({ url: "magnet:?xt=urn:btih:abc", kind: "torrent" }, ""), { sources: [{ url: "magnet:?xt=urn:btih:abc" }] });
  assert.equal(redoParams({ url: "https://e.org/", kind: "site" }, ""), null);
  assert.equal(redoParams({ url: null, kind: "http" }, ""), null);
  // Copies (F-46) : ni l'entrée, ni une entrée au même chemin (audit B3).
  const chosen = { historyId: "b", finalPath: "C:\\dl\\f.iso" };
  const same = [
    { historyId: "a", finalPath: "C:\\dl\\f.iso" },
    chosen,
    { historyId: "c", finalPath: "D:\\copie\\f.iso" },
  ];
  assert.deepEqual(otherCopies(chosen, same).map((h) => h.historyId), ["c"]);
  const csv = historyCsv([{ finishedAt: now, finalState: "completed", totalBytes: 1, displayName: "a",
    sourceHost: "e.org", finalPath: "/a", sha256: "ab", url: "https://e.org/a", pageUrl: "https://e.org/",
    tags: ["x", "y"], note: "n" }], { headers: ["h"], stateLabel: () => "T" });
  assert.ok(csv.includes(';ab;https://e.org/a;https://e.org/;"x, y";n\r\n') || csv.includes(";ab;https://e.org/a;https://e.org/;x, y;n\r\n"), csv);
});

test("le détail d'une tâche lu pendant le téléchargement se relit une fois la tâche finie", () => {
  assert.ok(detailsOutdated(null, "a"), "rien de lu");
  assert.ok(detailsOutdated({ taskId: "b", state: "completed" }, "a"), "autre tâche");
  // Lu pendant le téléchargement, avec des segments en réception : la fin ne doit pas
  // figer cet affichage (segments « Réception des données » sur une tâche terminée).
  assert.ok(detailsOutdated({ taskId: "a", state: "active" }, "a"));
  assert.ok(detailsOutdated({ taskId: "a", state: "verifying" }, "a"));
  for (const state of ["completed", "failed", "cancelled"]) {
    assert.ok(!detailsOutdated({ taskId: "a", state }, "a"), state);
  }
  // Relancée puis de nouveau en échec entre deux lectures (F-12) : l'état est le même,
  // mais il a changé depuis la lecture.
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "failed")]));
  const read = { taskId: "a", state: "failed", stateRev: store.tasks.get("a").stateRev ?? null };
  assert.ok(!detailsOutdated(read, "a", store.tasks.get("a").stateRev));
  store.apply("task.stateChanged", { rev: 2, taskId: "a", from: "failed", to: "queued" });
  store.apply("task.stateChanged", { rev: 3, taskId: "a", from: "verifying", to: "failed" });
  assert.ok(detailsOutdated(read, "a", store.tasks.get("a").stateRev), "relu après la relance");
  assert.ok(!detailsOutdated({ ...read, stateRev: 3 }, "a", store.tasks.get("a").stateRev));
});

test("l'annonce du réseau (Android) avance la révision sans recharger", () => {
  const store = new TaskStore();
  store.load(snapshot(10, [task("a")]));
  assert.ok(!store.apply("engine.network", { rev: 11, usable: false }).resync);
  assert.equal(store.rev, 11);
  const next = store.apply("task.stateChanged", { rev: 12, taskId: "a", from: "queued", to: "active" });
  assert.ok(!next.resync, "pas de trou dans les révisions");
});

test("torrents : partage arrêtable, ni adresse ni empreinte, fichiers à choisir (SPEC §7.16)", () => {
  const torrent = (state) => task("t", state, { kind: "torrent" });
  assert.ok(canPause("seeding"), "arrêter le partage");
  assert.ok(!canRelocate(torrent("paused")) && canRelocate(task("h", "paused")));
  assert.ok(!canSetChecksum(torrent("active")) && canSetChecksum(task("h", "active")));
  assert.ok(!canRelocate(task("v", "paused", { kind: "media" })), "vidéo");
  assert.ok(!canSetChecksum(task("v", "active", { kind: "media" })), "vidéo");
  assert.ok(canChooseFiles(torrent("active")) && canChooseFiles(torrent("paused")));
  assert.ok(!canChooseFiles(torrent("seeding")) && !canChooseFiles(torrent("completed")));
  assert.ok(!canChooseFiles(task("h", "active")), "pas un torrent");
  assert.ok(isFinishedDownload(torrent("seeding")) && isFinishedDownload(task("h", "completed")));
  assert.ok(!isFinishedDownload(torrent("active")));
  assert.ok(isMagnet("magnet:?xt=urn:btih:abc") && isMagnet(" MAGNET:?xt=urn:btih:abc "));
  assert.ok(!isMagnet("https://exemple.org/a.torrent") && !isMagnet("magnet:"));
  assert.equal(shareRatio(torrent("seeding")), null, "envoi inconnu");
  assert.equal(shareRatio({ ...torrent("seeding"), uploadedBytes: 50 }), 0.5);
});

test("annonces numérotées : interface des torrents, outils de la vidéo, avertissements", () => {
  const store = new TaskStore();
  store.load({ ...snapshot(1, []), torrentInterfaceUp: false });
  assert.equal(store.torrentInterfaceUp, false);
  let r = store.apply("engine.torrentInterface", { rev: 2, up: true });
  assert.ok(r.torrentInterface && !r.resync);
  assert.equal(store.torrentInterfaceUp, true);
  r = store.apply("media.tools", { rev: 3, ready: true, installing: false, ytdlp: { version: "1" } });
  assert.ok(r.tools && !r.resync);
  assert.equal(store.tools.ready, true);
  assert.ok(!("rev" in store.tools));
  r = store.apply("engine.warning", { rev: 4, code: "SUBTITLES_MISSING", message: "m", taskId: "a" });
  assert.ok(!r.resync, "un avertissement numéroté ne crée pas de trou");
  assert.deepEqual(r.warnings, [{ code: "SUBTITLES_MISSING", message: "m", taskId: "a" }]);
  // La notification suivante ne voit aucun trou.
  r = store.apply("engine.network", { rev: 5, usable: true });
  assert.ok(!r.resync);
  // Notifications perdues : propre à la connexion, sans révision.
  assert.ok(store.apply("engine.warning", { code: "EVENTS_LOST" }).resync);
  assert.equal(store.rev, 5);
});

test("vidéo : qualités proposées, tailles estimées, DRM écarté, format précis (SPEC §7.17)", () => {
  const probe = {
    formats: [
      { formatId: "a1", vcodec: null, acodec: "mp4a", filesize: 1000 },
      { formatId: "a2", vcodec: null, acodec: "opus", filesize: 1500, filesizeApprox: true },
      { formatId: "v720", vcodec: "avc1", acodec: null, height: 720, filesize: 9000 },
      { formatId: "v1080", vcodec: "avc1", acodec: null, height: 1080, filesize: 20000 },
      { formatId: "hls360", vcodec: "avc1", acodec: "mp4a", height: 360 },
      { formatId: "drm4k", vcodec: "hev1", acodec: null, height: 2160, filesize: 1, drm: true },
    ],
  };
  const choices = qualityChoices(probe);
  assert.deepEqual(choices.map((c) => c.key), ["best", "h1080", "h720", "h360", "audio"]);
  assert.equal(choices[0].format, null, "le sélecteur du moteur");
  assert.deepEqual(choices[0].size, { bytes: 21500, approx: true }, "image et meilleur son");
  assert.equal(choices[2].format, "bv*[height<=720]+ba/b[height<=720]");
  assert.deepEqual(choices[2].size, { bytes: 10500, approx: true });
  assert.equal(choices[3].size, null, "HLS sans taille");
  assert.deepEqual(choices[4], { key: "audio", format: "ba", height: null, size: { bytes: 1500, approx: true } });
  // Une vidéo à format unique, codecs inconnus (PeerTube) : une hauteur, pas de son seul.
  const single = qualityChoices({ formats: [{ formatId: "400p", height: 400, filesize: 50 }] });
  assert.deepEqual(single.map((c) => c.key), ["best", "h400"]);
  assert.deepEqual(single[0].size, { bytes: 50, approx: false });
  assert.deepEqual(qualityChoices({ formats: [] }).map((c) => c.key), ["best"]);
  // Format précis : une image seule reçoit le meilleur son.
  assert.equal(exactFormat(probe.formats[2], probe), "v720+ba");
  assert.equal(exactFormat(probe.formats[4], probe), "hls360");
  assert.equal(exactFormat(probe.formats[0], probe), "a1");
  assert.deepEqual(probe.formats.map(formatContent), ["a", "a", "v", "v", "av", "v"]);
  assert.equal(formatContent({ height: 400 }), "?");
});

test("miroirs (SPEC §7.7) : une seule adresse HTTP, adresses lues ligne par ligne, 16 sources au plus", () => {
  const ref = ["https://a.example/f.iso"];
  assert.deepEqual(parseMirrors("", ref), { mirrors: [] });
  assert.deepEqual(parseMirrors("  \n ", ["https://a/x", "https://b/y"], 1), { mirrors: [] }, "sans miroir, rien à vérifier");
  assert.deepEqual(
    parseMirrors(" https://b.example/f.iso\n\nhttp://c.example/pub/f.iso ", ref),
    { mirrors: ["https://b.example/f.iso", "http://c.example/pub/f.iso"] },
  );
  assert.deepEqual(parseMirrors("https://b/f", ["https://a/f", "https://c/f"]), { error: "many" });
  assert.deepEqual(parseMirrors("https://b/f", ref, 1), { error: "many" });
  assert.deepEqual(parseMirrors("https://b/f", [], 1), { error: "torrent" });
  assert.deepEqual(parseMirrors("https://b/f", ["magnet:?xt=urn:btih:00"]), { error: "torrent" });
  assert.deepEqual(parseMirrors("ftp://b/f", ref), { error: "scheme", url: "ftp://b/f" });
  assert.deepEqual(parseMirrors("magnet:?xt=urn:btih:00", ref), { error: "scheme", url: "magnet:?xt=urn:btih:00" });
  assert.deepEqual(parseMirrors(ref[0], ref), { error: "twice", url: ref[0] });
  assert.deepEqual(parseMirrors("https://b/f https://b/f", ref), { error: "twice", url: "https://b/f" });
  const many = (n) => Array.from({ length: n }, (_, i) => `https://m${i}.example/f.iso`).join("\n");
  assert.equal(parseMirrors(many(MAX_SOURCES - 1), ref).mirrors.length, MAX_SOURCES - 1);
  assert.deepEqual(parseMirrors(many(MAX_SOURCES), ref), { error: "count" });
});

test("miroirs : ajout dans les Propriétés pour un fichier HTTP pas fini, nom de chaque source", () => {
  assert.ok(canAddMirror(task("a", "active")));
  assert.ok(canAddMirror(task("a", "failed", { kind: "http" })));
  for (const state of ["queued", "paused", "retry_wait"]) assert.ok(canAddMirror(task("a", state)), state);
  for (const state of ["completed", "cancelled", "verifying"]) assert.ok(!canAddMirror(task("a", state)), state);
  assert.ok(!canAddMirror(task("a", "paused", { kind: "torrent" })));
  assert.ok(!canAddMirror(task("a", "paused", { kind: "media" })));
  assert.deepEqual(sourceName({ rank: 0 }), ["Principale"]);
  assert.deepEqual(sourceName({ rank: 3 }), ["Miroir {0}", 3]);
  assert.deepEqual(Object.keys(SOURCE_STATES).sort(), ["failed", "ok", "slow", "unknown"]);
});

test("Metalink (F-27) : reconnu par son nom ou son adresse ; ni miroir ni empreinte à côté", () => {
  for (const name of ["lot.meta4", "LOT.METALINK", " a.b.meta4 "]) assert.ok(isMetalinkName(name), name);
  for (const name of ["lot.meta4.txt", "meta4", "lot.torrent", "", null]) assert.ok(!isMetalinkName(name), String(name));
  for (const url of [
    "https://download.example/f.iso.meta4",
    "http://a.example/x/f.metalink?mirrorlist=1",
    "https://a.example/f.META4#top",
  ]) assert.ok(isMetalinkUrl(url), url);
  for (const url of [
    "https://a.example/f.iso",
    "https://a.example/get?file=f.meta4",
    "ftp://a.example/f.meta4",
    "/home/f.meta4",
  ]) assert.ok(!isMetalinkUrl(url), url);
  assert.deepEqual(parseMirrors("https://b/f", [], 0, 1), { error: "metalink" });
  assert.deepEqual(parseMirrors("https://b/f", ["https://a/f.meta4"]), { error: "metalink" });
  assert.deepEqual(parseMirrors("https://b/f", ["https://a/f"], 0, 1), { error: "many" });
  assert.deepEqual(parseMirrors("", [], 0, 2), { mirrors: [] });
});

test("analyse de liens (F-29) : page ou texte, tailles écrites, filtres comme auro links", () => {
  assert.equal(scanRequest("  "), null);
  for (const page of ["https://a.example/", "https://a.example/liste", "http://a.example/dl/index.php?p=2", "https://a.example/x.html#haut"]) {
    assert.deepEqual(scanRequest(` ${page} `), { pageUrl: page }, page);
  }
  // Une adresse de fichier seule, ou plusieurs adresses : un texte dont on relève les liens.
  assert.deepEqual(scanRequest("https://a.example/f.iso"), { text: "https://a.example/f.iso" });
  assert.deepEqual(scanRequest("https://a.example/ https://b.example/"), { text: "https://a.example/ https://b.example/" });
  assert.deepEqual(scanRequest("voir https://a.example/"), { text: "voir https://a.example/" });

  assert.equal(parseSizeText(""), null);
  assert.equal(parseSizeText("800000"), 800000);
  assert.equal(parseSizeText("500K"), 512000);
  assert.equal(parseSizeText("2 Mio"), 2 * 1024 ** 2);
  assert.equal(parseSizeText("1,5G"), 1.5 * 1024 ** 3);
  assert.ok(Number.isNaN(parseSizeText("beaucoup")));

  const iso = { url: "https://a.example/debian-13.iso", ext: "iso", kind: "file" };
  const page = { url: "https://a.example/index.html", ext: "html", kind: "page" };
  const magnet = { url: "magnet:?xt=urn:btih:abc", ext: null, kind: "magnet" };
  const zip = { url: "https://b.example/src.zip", ext: "zip", kind: "file" };
  const plain = linkFilter();
  assert.ok(plain.keep(iso) && plain.keep(magnet) && !plain.keep(page) && !plain.sized);
  assert.ok(linkFilter({ all: true }).keep(page));
  const ext = linkFilter({ extensions: ".ISO, 7z" });
  assert.ok(ext.keep(iso) && !ext.keep(zip) && !ext.keep(magnet));
  const regex = linkFilter({ regex: String.raw`debian-\d+` });
  assert.ok(regex.keep(iso) && !regex.keep(zip));
  assert.ok(!linkFilter({ regex: "DEBIAN" }).keep(iso), "casse comprise, comme la CLI");
  const sized = linkFilter({ min: "10", max: "20" });
  assert.ok(sized.sized && sized.keep(iso, 10) && sized.keep(iso, 20));
  assert.ok(!sized.keep(iso, 9) && !sized.keep(iso, 21) && !sized.keep(iso, null));
  assert.deepEqual(linkFilter({ min: "dix" }), { error: "min" });
  assert.deepEqual(linkFilter({ max: "?" }), { error: "max" });
  assert.equal(linkFilter({ regex: "(" }).error, "regex");
});

test("un lien sans extension que le serveur décrit comme un fichier en devient un", () => {
  const sums = { url: "https://a.example/SHA256SUMS", ext: null, kind: "page" };
  assert.equal(reclassifyLink(sums, "file").kind, "file");
  assert.equal(reclassifyLink(sums, "page").kind, "page");
  assert.equal(reclassifyLink(sums, null).kind, "page");
  const zip = { url: "https://a.example/a.zip", ext: "zip", kind: "file" };
  assert.equal(reclassifyLink(zip, "page"), zip, "un fichier le reste");
});

test("interface distante : jeton de l'ancre, sous-dossier, portées", () => {
  const token = "auro_" + "A".repeat(43);
  assert.equal(takeHashToken(`#token=${token}`), token);
  assert.equal(takeHashToken(`#x=1&token=${token}`), token);
  for (const bad of ["", "#", "#token=", "#token=auro_court", `#token=${token}x`, `#jeton=${token}`]) {
    assert.equal(takeHashToken(bad), null, bad);
  }
  // Ce qu'on colle dans la connexion : le jeton seul, entouré d'espaces, l'adresse, la ligne.
  assert.equal(pastedToken(token), token);
  assert.equal(pastedToken(`  ${token}\n`), token);
  assert.equal(pastedToken(`http://192.168.1.20:7380/#token=${token}`), token);
  assert.equal(pastedToken(`control : http://127.0.0.1:7391/#token=${token}`), token);
  assert.equal(pastedToken("  pas un jeton "), "pas un jeton");
  assert.equal(pastedToken(`${token}x`), `${token}x`);
  assert.ok(isToken(token) && !isToken(`${token}x`) && !isToken("auro_…") && !isToken(""));
  assert.equal(sessionError(401).code, "UNAUTHORIZED");
  assert.equal(sessionError(429).code, "TOO_MANY_ATTEMPTS");
  assert.equal(sessionError(500).code, "ENGINE_DOWN");

  assert.equal(subDirParts(""), "");
  assert.equal(subDirParts("  "), "");
  assert.equal(subDirParts("ISO/Debian"), "ISO/Debian");
  assert.equal(subDirParts("/ISO//Debian/ "), "ISO/Debian");
  assert.equal(subDirParts("ISO\\Debian"), "ISO/Debian");
  assert.equal(subDirParts("../x"), null);
  assert.equal(subDirParts("a/./b"), null);

  assert.ok(scopeAllows("admin", "admin") && scopeAllows("control", "add") && scopeAllows("control", "read"));
  assert.ok(!scopeAllows("control", "admin") && !scopeAllows("read", "add") && !scopeAllows("add", "read"));
  assert.ok(scopeAllows("read", "read") && scopeAllows("add", "add"));
});

test("accès à distance : adresse d'écoute lue et écrite, IPv6 entre crochets", () => {
  assert.deepEqual(splitListen("127.0.0.1:7380"), { host: "127.0.0.1", port: 7380 });
  assert.deepEqual(splitListen("[fd00::20]:443"), { host: "fd00::20", port: 443 });
  assert.equal(splitListen("fd00::20:443"), null);
  assert.equal(splitListen("127.0.0.1:70000"), null);
  assert.equal(splitListen(""), null);
  assert.equal(joinListen("192.168.1.20", 7380), "192.168.1.20:7380");
  assert.equal(joinListen("fd00::20", 7380), "[fd00::20]:7380");
  for (const text of ["10.0.0.5:8080", "[::1]:7380"]) {
    const { host, port } = splitListen(text);
    assert.equal(joinListen(host, port), text);
  }
});

test("accès à distance : lien du QR code, jeton dans l'ancre, adresses du réseau d'abord", () => {
  const token = "auro_" + "a".repeat(43);
  const link = pageLink("https://192.168.1.20:7380", token);
  assert.equal(link, `https://192.168.1.20:7380/#token=${token}`);
  // La page le relit tel quel.
  assert.equal(takeHashToken(new URL(link).hash), token);
  assert.equal(pageLink("https://nas.maison:7380/", token), `https://nas.maison:7380/#token=${token}`);
  assert.ok(isLoopbackUrl("http://127.0.0.1:7380"));
  assert.ok(isLoopbackUrl("https://[::1]:7380"));
  assert.ok(isLoopbackUrl("https://localhost:7380"));
  assert.ok(!isLoopbackUrl("https://192.168.1.20:7380"));
  assert.ok(!isLoopbackUrl("https://[fd00::20]:7380"));
  assert.deepEqual(
    qrUrls(["http://127.0.0.1:7380", "https://192.168.1.20:7380", "https://nas.maison:7380"]),
    ["https://192.168.1.20:7380", "https://nas.maison:7380", "http://127.0.0.1:7380"],
  );
});

test("accès à distance : tracé du QR code, marge de 4 modules", () => {
  assert.equal(qrPath(2, "1001"), "M4 4h1v1h-1zM5 5h1v1h-1z");
  assert.equal(qrPath(1, "0"), "");
});

test("accès à distance : l'écoute suit-elle les réglages ?", () => {
  const settings = { "remote.enabled": true, "remote.listen": "192.168.1.20:7380", "remote.hosts": [], "remote.tlsCert": null };
  const status = { enabled: true, listen: "192.168.1.20:7380", listening: true, hosts: [], tlsCert: null };
  assert.ok(remoteSettled(status, settings));
  // Pas encore déplacée.
  assert.ok(!remoteSettled({ ...status, listen: "127.0.0.1:7380" }, settings));
  // Activée mais fermée, avec la raison : c'est fini aussi.
  assert.ok(remoteSettled({ ...status, listening: false, error: "port occupé" }, settings));
  assert.ok(!remoteSettled({ ...status, listening: false }, settings));
  // Coupée : fini quand l'écoute est fermée.
  const off = { ...settings, "remote.enabled": false };
  assert.ok(remoteSettled({ ...status, enabled: false, listening: false }, off));
  assert.ok(!remoteSettled({ ...status, enabled: false, listening: true }, off));
  assert.ok(!remoteSettled(null, settings));
});

test("accès à distance : adresse de la page avant l'ouverture, d'après les réglages", () => {
  const settings = (listen, hosts = []) => ({ "remote.listen": listen, "remote.hosts": hosts });
  assert.deepEqual(plannedUrls(settings("127.0.0.1:7380"), []), ["http://127.0.0.1:7380"]);
  assert.deepEqual(plannedUrls({}, []), ["http://127.0.0.1:7380"]);
  assert.deepEqual(plannedUrls(settings("192.168.1.20:7391", ["nas.maison"]), []),
    ["https://192.168.1.20:7391", "https://nas.maison:7391"]);
  assert.deepEqual(plannedUrls(settings("[fd00::20]:7380"), []), ["https://[fd00::20]:7380"]);
  const addresses = [{ interface: "Wi-Fi", address: "192.168.1.20" }, { interface: "Wi-Fi", address: "fd00::20" }];
  assert.deepEqual(plannedUrls(settings("0.0.0.0:7380"), addresses), ["https://192.168.1.20:7380"]);
  assert.deepEqual(plannedUrls(settings("[::]:7380"), addresses),
    ["https://192.168.1.20:7380", "https://[fd00::20]:7380"]);
});

test("plugins : pages candidates et noms des liens rendus", () => {
  assert.ok(pluginCandidate("https://fichiers.exemple/f/abc"));
  assert.ok(pluginCandidate("HTTP://fichiers.exemple/"));
  for (const url of ["magnet:?xt=urn:btih:abc", "ftp://a.exemple/f", "https://a.exemple/lot.meta4", "fichiers.exemple/f", "", undefined]) {
    assert.ok(!pluginCandidate(url), String(url));
  }
  assert.equal(pluginLinkName({ url: "https://cdn.exemple/x/f.iso?jeton=1", name: "Debian.iso" }), "Debian.iso");
  assert.equal(pluginLinkName({ url: "https://cdn.exemple/x/f.iso?jeton=1#a", name: null }), "f.iso");
  assert.equal(pluginLinkName({ url: "https://cdn.exemple/", name: "" }), "https://cdn.exemple/");
});

test("rangement selon l'âge : action d'une règle, phrases, raisons traduites (SPEC §7.33)", async () => {
  const { tidySummary, tidyWorthTelling } = await import("../src/model.js");
  const { EN } = await import("../src/i18n.js");
  const { readFileSync } = await import("node:fs");
  // Champs de la boîte : le dossier seulement pour un déplacement ; un nombre illisible part null.
  const age = (f) => ruleFromFields({ age: true, ...f }).actions.age;
  assert.equal(ruleFromFields({ age: false, ageDays: "30", ageFolder: "A" }).actions.age, null);
  assert.deepEqual(age({ ageDays: " 30 ", ageAction: "move", ageFolder: " Archives " }), { days: 30, action: "move", folder: "Archives" });
  assert.deepEqual(age({ ageDays: "90", ageAction: "trash", ageFolder: "Archives" }), { days: 90, action: "trash" });
  for (const ageDays of ["", "1.5", "-3", "abc"]) assert.equal(age({ ageDays, ageAction: "trash" }).days, null, ageDays);
  assert.equal(age({ ageDays: "1", ageAction: "move", ageFolder: " " }).folder, null);
  // Une règle lue du moteur garde l'action quand la liste entière repart (ordre, activation).
  const listed = { ruleId: "r1", name: "V", enabled: true, match: {}, actions: { folder: null, rename: null, hasCommand: false, age: { days: 30, action: "trash", folder: null } } };
  assert.deepEqual(ruleForSet(listed).actions.age, { days: 30, action: "trash", folder: null });
  assert.deepEqual(ruleSummary(listed).then, [["age", { days: 30, action: "trash", folder: null }]]);
  assert.deepEqual(ruleError("rules[0] : actions.age.days : de 1 à 3650 jours"), { field: "rule-age-days", text: "de 1 à 3650 jours" });
  assert.equal(ruleError("rules[2] : actions.age.folder : un dossier est attendu").field, "rule-age-folder");

  const base = { action: "move", state: "waiting", reason: null, dueAt: 5, actedAt: null, folder: "/a", toPath: null, error: null };
  assert.equal(tidySummary(null), null);
  assert.deepEqual(tidySummary(base), { head: "À partir du {0} : déplacé vers {1}.", at: 5, day: true, place: "/a", reason: null, error: null, keepable: true });
  assert.equal(tidySummary({ ...base, folder: null }).head, "À partir du {0} : déplacé dans un autre dossier.");
  assert.equal(tidySummary({ ...base, dueAt: null }).keepable, false);
  assert.equal(tidySummary({ ...base, state: "moving" }).keepable, false);
  const done = tidySummary({ ...base, state: "done", actedAt: 9, toPath: "/a/f" });
  assert.deepEqual([done.head, done.at, done.place, done.keepable], ["Déplacé le {0} : {1}", 9, "/a/f", false]);
  // Chaque raison du protocole a sa phrase ; chaque phrase, sa traduction.
  const doc = JSON.parse(readFileSync(new URL("../../docs/protocol/common.json", import.meta.url))).$defs.tidyFile.description;
  const reasons = ["missing", "moved", "changed", "not_a_file", "suspect", "already_there", "trash_refused", "user", "in_use", "volume", "disk"];
  for (const reason of reasons) {
    assert.ok(doc.includes(reason), reason);
    const s = tidySummary({ ...base, state: "kept", actedAt: 1, reason });
    assert.ok(s.reason in EN, reason);
  }
  for (const state of ["waiting", "moving", "moved", "trashing", "done", "kept"]) {
    for (const action of ["move", "trash"]) {
      for (const over of [{}, { dueAt: null }, { folder: null }, { toPath: "/x" }]) {
        const s = tidySummary({ ...base, state, action, ...over });
        assert.ok(s.head in EN, s.head);
      }
    }
  }
  assert.equal(tidyWorthTelling({ moved: 0, trashed: 0, refused: 0, kept: 4 }), false);
  assert.equal(tidyWorthTelling({ moved: 0, trashed: 0, refused: 1 }), true);
});

test("règles : champs de la boîte, résumé, ordre (SPEC §7.21)", () => {
  assert.deepEqual(splitList(" .ISO, iso;pdf  zip ", { extensions: true }), ["iso", "pdf", "zip"]);
  assert.deepEqual(splitList("Debian.org,\nubuntu.com"), ["debian.org", "ubuntu.com"]);
  assert.deepEqual(splitList(""), []);
  assert.deepEqual(splitArgs("--scan\n\n{chemin}\r\nun argument\n"), ["--scan", "{chemin}", "un argument"]);

  const rule = ruleFromFields({
    name: " Images ", enabled: true, categories: ["images"], extensions: ".iso", domains: "",
    urlRegex: "", nameRegex: " ^photo", folder: " Rangées/Images ", rename: "",
    program: "", args: "ignoré", timeout: "",
  });
  assert.deepEqual(rule, {
    name: "Images", enabled: true,
    match: { categories: ["images"], extensions: ["iso"], domains: [], urlRegex: null, nameRegex: " ^photo" },
    actions: { folder: "Rangées/Images", rename: null, command: null, extract: null, age: null },
  });
  // Extraction (SPEC §7.28, lot 4b) : la corbeille seulement avec elle.
  assert.deepEqual(ruleFromFields({ extract: true }).actions.extract, { trash: false });
  assert.deepEqual(ruleFromFields({ extract: true, trash: true }).actions.extract, { trash: true });
  assert.equal(ruleFromFields({ extract: false, trash: true }).actions.extract, null);
  const withCommand = ruleFromFields({ ruleId: "r1", enabled: false, program: "/usr/bin/clamscan", args: "{chemin}", timeout: "30" });
  assert.equal(withCommand.ruleId, "r1");
  assert.equal(withCommand.enabled, false);
  assert.deepEqual(withCommand.actions.command, { program: "/usr/bin/clamscan", args: ["{chemin}"], timeoutS: 30 });
  assert.equal(ruleFromFields({ program: "/bin/x", timeout: "" }).actions.command.timeoutS, undefined);

  const listed = { ruleId: "r1", name: "N", enabled: true, match: rule.match, actions: { folder: "F", rename: null, hasCommand: true } };
  assert.deepEqual(ruleForSet(listed).actions, { folder: "F", rename: null });
  assert.deepEqual(ruleSummary(listed), {
    when: [["type", ["images", "iso"]], ["name", " ^photo"]],
    then: [["folder", "F"], ["hasCommand", true]],
  });
  assert.deepEqual(ruleSummary({ match: {}, actions: {} }), { when: [], then: [] });
  // L'extraction garde sa place dans la chaîne (avant la commande) ; ruleForSet la rend telle quelle.
  const extracting = { ...listed, actions: { folder: null, rename: null, hasCommand: true, extract: { trash: true } } };
  assert.deepEqual(ruleSummary(extracting).then, [["extract", true], ["hasCommand", true]]);
  assert.deepEqual(ruleSummary({ match: {}, actions: { extract: { trash: false } } }).then, [["extract", false]]);
  assert.deepEqual(ruleForSet(extracting).actions, { folder: null, rename: null, extract: { trash: true } });

  const list = ["a", "b", "c"];
  assert.deepEqual(moveRule(list, 1, -1), ["b", "a", "c"]);
  assert.deepEqual(moveRule(list, 1, 1), ["a", "c", "b"]);
  assert.equal(moveRule(list, 0, -1), list);
  assert.equal(moveRule(list, 2, 1), list);
});

test("une erreur du moteur sur une règle nomme son champ sans chemin technique", () => {
  assert.deepEqual(
    ruleError("rules[0] : actions.folder : un chemin absolu, ou des noms (\"..\" refusé)"),
    { field: "rule-folder", text: "un chemin absolu, ou des noms (\"..\" refusé)" },
  );
  assert.deepEqual(
    ruleError("rules[2] : actions.command.args : trop d'arguments"),
    { field: "rule-args", text: "trop d'arguments" },
  );
  assert.deepEqual(
    ruleError("rules[0] : actions.extract.trash : vrai ou faux"),
    { field: "rule-trash", text: "vrai ou faux" },
  );
  assert.equal(ruleError("rules[0] : actions.extract : un objet").field, "rule-extract");
  // Champ sans case dans la boîte : le message seul.
  assert.deepEqual(
    ruleError("rules[1] : match.categories : type inconnu \"x\""),
    { field: null, text: "type inconnu \"x\"" },
  );
  // Message d'une autre forme : tel quel.
  assert.deepEqual(ruleError("moteur injoignable"), { field: null, text: "moteur injoignable" });
});

test("FTP et SFTP : une source, et le serveur SSH d'une adresse comme le moteur le nomme", () => {
  assert.ok(isFileTransferUrl("ftp://h/f") && isFileTransferUrl("FTPS://h/f") && isFileTransferUrl(" sftp://h/f"));
  assert.ok(!isFileTransferUrl("https://h/f") && !isFileTransferUrl(null));
  assert.deepEqual(parseMirrors("https://m/f", ["ftp://h/f"]), { error: "transfer" });
  assert.ok(!canAddMirror(task("a", "failed"), "sftp://h/f"));
  assert.ok(canAddMirror(task("a", "failed"), "https://h/f"));

  assert.deepEqual(sshServer("sftp://Moi:x@SSH.Exemple.org/f.iso"), { host: "ssh.exemple.org", port: 22 });
  assert.deepEqual(sshServer("sftp://h:2222/~/f"), { host: "h", port: 2222 });
  assert.deepEqual(sshServer("sftp://[::1]:2222/f"), { host: "::1", port: 2222 });
  assert.equal(sshServer("ftp://h/f"), null);
  assert.equal(sshServer("pas une adresse"), null);

  const keys = { items: [], pending: [{ host: "h", port: 2222, algorithm: "ssh-ed25519", fingerprint: "SHA256:a", changed: false }] };
  assert.equal(pendingKeyFor(keys, "sftp://h:2222/f").fingerprint, "SHA256:a");
  assert.equal(pendingKeyFor(keys, "sftp://h/f"), null);
  assert.equal(pendingKeyFor(null, "sftp://h:2222/f"), null);

  assert.ok(blockedByHostKey(task("a", "failed", { errorCode: "HOST_KEY_CHANGED" })));
  assert.ok(!blockedByHostKey(task("a", "failed", { errorCode: "AUTH_FAILED" })));
  assert.ok(!blockedByHostKey(task("a", "queued", { errorCode: "HOST_KEY_UNKNOWN" })));
});

test("exploration d'un site : modèles, paramètres et arborescence (SPEC 7.18 bis)", () => {
  // Les modèles d'IDM : « … du site » à la profondeur 5, « … d'un niveau en dessous » à 1.
  assert.equal(CRAWL_TEMPLATES.images.depth, 5);
  assert.equal(CRAWL_TEMPLATES.audio.depth, 1);
  const images = templateExtensions("images").split(", ");
  assert.ok(images.includes("jpg") && images.includes("png") && !images.includes("pdf"));
  const files = templateExtensions("files").split(", ");
  assert.ok(files.includes("zip") && files.includes("pdf") && files.includes("mp4") && !files.includes("jpg"));
  assert.equal(templateExtensions("inconnu"), "");
  assert.equal(matchingTemplate(1, templateExtensions("documents")), "documents");
  assert.equal(matchingTemplate(2, templateExtensions("documents")), "");
  assert.equal(matchingTemplate(5, templateExtensions("video").replaceAll(", ", ",")), "video");
  assert.equal(matchingTemplate(1, "pdf"), "");

  const fields = { depth: "2", maxPages: "50", exclude: DEFAULT_EXCLUDE, sameFolder: true, ignoreRobots: false };
  assert.deepEqual(crawlParams("https://a.example/", fields).params, {
    pageUrl: "https://a.example/", depth: 2, maxPages: 50, exclude: DEFAULT_EXCLUDE, sameFolder: true, ignoreRobots: false,
  });
  for (const depth of ["0", "6", "1.5", ""]) assert.equal(crawlParams("u", { ...fields, depth }).error, "depth");
  for (const maxPages of ["0", "2001", "x"]) assert.equal(crawlParams("u", { ...fields, maxPages }).error, "maxPages");
  assert.equal(crawlParams("u", { ...fields, exclude: "(" }).error, "exclude");
  assert.equal(crawlParams("u", { ...fields, exclude: "  " }).params.exclude, "");

  assert.equal(siteSubDir("", "exemple.org/docs"), "exemple.org/docs");
  assert.equal(siteSubDir("ISO", "exemple.org/a"), "ISO/exemple.org/a");
  assert.equal(siteSubDir("a/b/c", "h/1/2/3/4/5/6"), "a/b/c/h/1/2/3/4");
  assert.equal(siteSubDir(undefined, ""), "");
});

// ---------- Projets (F-44, SPEC §7.18 quater, étape C3) ----------

const PROJECT_FIELDS = {
  name: " Docs ", source: "https://exemple.org/docs/", depth: "2", maxPages: "50", exclude: "(?i)logout",
  sameFolder: true, ignoreRobots: false, extensions: ".PDF, zip pdf", min: "1M", max: "", regex: "rapport",
  copySite: false, keepTree: true, mode: "time", time: "03:30", days: [5, 1, 3, 1],
};

test("projets : les champs de la boîte « Liens » font les paramètres de project.set", () => {
  assert.deepEqual(projectParams(PROJECT_FIELDS), { params: {
    name: "Docs", pageUrl: "https://exemple.org/docs/", depth: 2, maxPages: 50, exclude: "(?i)logout",
    sameFolder: true, ignoreRobots: false,
    filters: { extensions: ["pdf", "zip"], regex: "rapport", minSize: 1024 * 1024, maxSize: null },
    copySite: false, keepTree: true, schedule: { time: "03:30", days: [1, 3, 5] }, newOnly: false,
  } });
  // Une copie garde toujours l'arborescence ; sans programme, à la main ; « nouveaux
  // seulement » ne vaut que pour des fichiers seuls.
  const copy = projectParams({ ...PROJECT_FIELDS, copySite: true, mode: "manual", newOnly: true }).params;
  assert.equal(copy.keepTree, false);
  assert.equal(copy.schedule, null);
  assert.equal(copy.newOnly, false);
  const watched = projectParams({ ...PROJECT_FIELDS, mode: "every", every: "2", unit: "hours", newOnly: true }).params;
  assert.deepEqual(watched.schedule, { every: 120 });
  assert.equal(watched.newOnly, true);
  // Modifié : son identifiant, et ce que la boîte ne montre pas ; sous-dossier de la page.
  const kept = projectParams({ ...PROJECT_FIELDS, subDir: "a\\b" }, { projectId: "p1", destDir: "/d", queueId: null, maxBytes: 5 }).params;
  assert.equal(kept.projectId, "p1");
  assert.equal(kept.destDir, "/d");
  assert.equal(kept.maxBytes, 5);
  assert.ok(!("queueId" in kept));
  assert.equal(kept.subDir, "a/b");
  assert.ok(!("subDir" in projectParams({ ...PROJECT_FIELDS, subDir: "" }).params));
});

test("projets : champs refusés", () => {
  const error = (extra) => projectParams({ ...PROJECT_FIELDS, ...extra }).error;
  assert.equal(error({ name: "  " }), "name");
  assert.equal(error({ name: "x".repeat(101) }), "name");
  assert.equal(error({ name: "é".repeat(100) }), undefined);
  assert.equal(error({ source: "https://exemple.org/a.zip" }), "page");
  assert.equal(error({ source: "deux https://a.org/ https://b.org/" }), "page");
  assert.equal(error({ depth: "6" }), "depth");
  assert.equal(error({ min: "beaucoup" }), "min");
  assert.equal(error({ max: "1 Q" }), "max");
  assert.equal(error({ regex: "(" }), "regex");
  assert.equal(error({ regex: "(?i)rapport" }), undefined, "syntaxe du moteur");
  assert.equal(error({ time: "" }), "time");
  assert.equal(error({ time: "25:00" }), "time");
  assert.equal(error({ mode: "manual", time: "" }), undefined);
  assert.equal(error({ mode: "every", every: "10", unit: "minutes" }), "every");
  assert.equal(error({ subDir: "a/../b" }), "subDir");
});

test("projets : un projet enregistré remplit la boîte, et ses champs le redonnent", () => {
  const project = {
    projectId: "p1", name: "Docs", pageUrl: "https://exemple.org/docs/", depth: 2, maxPages: 50,
    maxBytes: 1024 ** 3, exclude: null, sameFolder: true, ignoreRobots: false,
    filters: { extensions: ["pdf", "zip"], regex: null, minSize: 3 * 1024 ** 3, maxSize: 1500 },
    copySite: false, keepTree: true, destDir: null, queueId: null, schedule: null,
  };
  const fields = projectFields(project);
  assert.equal(fields.extensions, "pdf, zip");
  assert.equal(fields.min, "3G");
  assert.equal(fields.max, "1500");
  assert.equal(fields.mode, "manual");
  assert.deepEqual(fields.days, [1, 2, 3, 4, 5, 6, 7]);
  assert.equal(fields.newOnly, false);
  const back = projectParams(fields, project).params;
  assert.deepEqual(back.filters, project.filters);
  assert.equal(back.exclude, "");
  assert.equal(back.projectId, "p1");
  assert.equal(sizeField(null), "");
  assert.equal(sizeField(2048), "2K");
  assert.equal(sizeField(5 * 1024 ** 4), "5T");
});

// Surveillance et flux (F-47, étape 8.5c).
test("programme : à la main, à heure fixe, à intervalle (15 minutes à 7 jours)", () => {
  assert.deepEqual(scheduleParams({ mode: "manual", time: "" }), { schedule: null });
  assert.deepEqual(scheduleParams({ mode: "time", time: "07:15:00", days: [7, 1, 1] }), { schedule: { time: "07:15", days: [1, 7] } });
  assert.deepEqual(scheduleParams({ mode: "every", every: "15", unit: "minutes" }), { schedule: { every: 15 } });
  assert.deepEqual(scheduleParams({ mode: "every", every: " 168 ", unit: "hours" }), { schedule: { every: 10080 } });
  for (const [every, unit] of [["14", "minutes"], ["169", "hours"], ["0", "hours"], ["1.5", "hours"], ["", "hours"], ["-1", "minutes"]]) {
    assert.deepEqual(scheduleParams({ mode: "every", every, unit }), { error: "every" }, `${every} ${unit}`);
  }
  // Un intervalle en heures rondes s'écrit en heures ; sinon en minutes.
  assert.deepEqual(scheduleFields({ every: 120 }), { mode: "every", time: "03:00", days: [1, 2, 3, 4, 5, 6, 7], every: "2", unit: "hours" });
  assert.equal(scheduleFields({ every: 90 }).every, "90");
  assert.equal(scheduleFields({ every: 90 }).unit, "minutes");
  assert.deepEqual(scheduleFields({ time: "03:30", days: [1] }).mode, "time");
  // Sans programme : à la main, une heure proposée pour l'intervalle.
  assert.deepEqual(scheduleFields(null), { mode: "manual", time: "03:00", days: [1, 2, 3, 4, 5, 6, 7], every: "1", unit: "hours" });
  // Un projet à intervalle le reste quand on le modifie (il passait à l'heure fixe).
  const project = { name: "Veille", pageUrl: "https://exemple.org/", depth: 1, maxPages: 200, filters: {}, schedule: { every: 45 }, newOnly: true };
  const back = projectParams(projectFields(project)).params;
  assert.deepEqual(back.schedule, { every: 45 });
  assert.equal(back.newOnly, true);
});

test("flux : les champs de la boîte « Flux » font les paramètres de project.set", () => {
  const fields = { name: " Podcast ", url: " https://exemple.org/flux.xml ", first: "3", extensions: "MP3, .ogg", mode: "every", every: "1", unit: "hours" };
  assert.deepEqual(feedParams(fields), { params: {
    name: "Podcast", kind: "feed", pageUrl: "https://exemple.org/flux.xml", firstItems: 3,
    filters: { extensions: ["mp3", "ogg"], regex: null, minSize: null, maxSize: null },
    copySite: false, schedule: { every: 60 },
  } });
  // Modifié : son identifiant, son dossier, et les filtres que la boîte ne montre pas.
  const kept = feedParams({ ...fields, subDir: "Podcasts" }, {
    projectId: "p2", destDir: "/d", queueId: null, filters: { extensions: ["mp3"], regex: "ep", minSize: 5, maxSize: null },
  }).params;
  assert.equal(kept.projectId, "p2");
  assert.equal(kept.destDir, "/d");
  assert.ok(!("queueId" in kept));
  assert.deepEqual(kept.filters, { extensions: ["mp3", "ogg"], regex: "ep", minSize: 5, maxSize: null });
  assert.equal(kept.subDir, "Podcasts");
  const error = (extra) => feedParams({ ...fields, ...extra }).error;
  assert.equal(error({ name: "" }), "name");
  assert.equal(error({ url: "flux.xml" }), "url");
  assert.equal(error({ url: "ftp://exemple.org/flux.xml" }), "url");
  assert.equal(error({ url: "http://exemple.org" }), undefined);
  assert.equal(error({ first: "101" }), "first");
  assert.equal(error({ first: "-1" }), "first");
  assert.equal(error({ first: "0" }), undefined);
  assert.equal(error({ every: "5", unit: "minutes" }), "every");
  assert.equal(error({ subDir: ".." }), "subDir");
});

test("flux : un nouveau flux est lu toutes les heures ; un flux enregistré remplit la boîte", () => {
  assert.deepEqual(feedFields(null), {
    name: "", url: "", first: "5", extensions: "", take: "files", quality: "best", subtitles: "", title: "",
    mode: "every", time: "03:00", days: [1, 2, 3, 4, 5, 6, 7], every: "1", unit: "hours",
  });
  const feed = { name: "Podcast", kind: "feed", pageUrl: "https://exemple.org/flux.xml", firstItems: 0, filters: { extensions: ["mp3"] }, schedule: null };
  const fields = feedFields(feed);
  assert.equal(fields.first, "0");
  assert.equal(fields.extensions, "mp3");
  assert.equal(fields.mode, "manual");
  assert.deepEqual(feedParams(fields).params.schedule, null);
});

test("abonnement vidéo : qualité, sous-titres et titre font les paramètres ; les filtres de fichiers partent", () => {
  const fields = {
    name: "Chaîne", url: "https://exemple.org/c/chaine", first: "3", extensions: "mp3", take: "videos",
    quality: "720", subtitles: "fr, pt-BR fr", title: " épisode ", mode: "manual",
  };
  const { params } = feedParams(fields, { filters: { extensions: ["mp3"], regex: "ep", minSize: 5, maxSize: null } });
  assert.equal(params.feedMode, "videos");
  assert.deepEqual(params.video, { quality: "720", subtitles: ["fr", "pt-BR"] });
  assert.equal(params.titleFilter, "épisode");
  assert.deepEqual(params.filters, { extensions: [], regex: null, minSize: null, maxSize: null });
  assert.equal(feedParams({ ...fields, title: "  " }).params.titleFilter, null);
  assert.equal(feedParams({ ...fields, quality: "360" }).params.video.quality, "best");
  const error = (extra) => feedParams({ ...fields, ...extra }).error;
  assert.equal(error({ first: "11" }), "videoFirst");
  assert.equal(error({ first: "10" }), undefined);
  assert.equal(error({ subtitles: "fr, f r" }), undefined, "espace : deux langues");
  assert.equal(error({ subtitles: "fr/en" }), "subtitles");
  assert.equal(error({ subtitles: Array.from({ length: 21 }, (_, i) => `l${i}`).join(",") }), "subtitles");
  // Fichiers joints : ni mode ni réglages de vidéo envoyés.
  const files = feedParams({ ...fields, take: "files", first: "50" }).params;
  assert.ok(!("feedMode" in files) && !("video" in files) && !("titleFilter" in files));
  assert.deepEqual(files.filters.extensions, ["mp3"]);
  // Un abonnement enregistré remplit la boîte, et revient tel quel.
  const saved = { name: "Chaîne", kind: "feed", pageUrl: "https://exemple.org/flux.xml", firstItems: 2, filters: {},
    feedMode: "videos", video: { quality: "audio", subtitles: ["fr", "en"] }, titleFilter: "ép", schedule: null };
  const back = feedFields(saved);
  assert.deepEqual([back.take, back.quality, back.subtitles, back.title], ["videos", "audio", "fr, en", "ép"]);
  assert.deepEqual(feedParams(back).params.video, saved.video);
  assert.equal(feedFields({ ...saved, feedMode: "files" }).take, "files");
  assert.deepEqual(subtitleLanguages(""), []);
  assert.equal(subtitleLanguages("x".repeat(21)), null);
});

test("listes de lecture : rangs numérotés, qualité commune, pages connues sans contrôle", () => {
  assert.equal(PLAYLIST_MAX, 200);
  assert.equal(videoQualityFormat("best"), null);
  assert.equal(videoQualityFormat("audio"), "ba/w");
  assert.equal(videoQualityFormat("720"), "bv*[height<=720]+ba/b[height<=720]/wv*+ba/w");
  assert.equal(videoQualityFormat("360"), null, "plafond inconnu : la meilleure");
  const entry = (index, title = `Épisode ${index}`) => ({ index, pageUrl: `https://exemple.org/v/${index}`, title, durationS: 60 });
  assert.equal(playlistWidth([entry(1), entry(9)]), 2);
  assert.equal(playlistWidth([entry(1), entry(120)]), 3);
  assert.equal(playlistWidth([]), 2);
  assert.equal(playlistTitle(entry(7), 3), "007 Épisode 7");
  assert.equal(playlistTitle({ index: 7, pageUrl: "https://exemple.org/v/7", title: null }, 2), null);

  const list = { title: "Cours", folder: "Cours", entries: [entry(1), entry(2), entry(3, null)] };
  const known = new Set(["https://exemple.org/v/2"]);
  const items = playlistItems(list, {
    chosen: new Set([2, 3]), known, quality: "480", container: "mkv", subtitles: ["fr"], startPaused: true, subDir: "Vidéos",
  });
  assert.deepEqual(items.map((i) => i.entry.index), [2, 3]);
  assert.deepEqual(items[0].item, {
    media: { pageUrl: "https://exemple.org/v/2", title: "02 Épisode 2", format: videoQualityFormat("480"), container: "mkv", subtitles: ["fr"] },
    startPaused: true,
    subDir: "Vidéos/Cours",
  }, "recochée : ajoutée sans contrôle");
  assert.deepEqual(items[1].item, {
    media: { pageUrl: "https://exemple.org/v/3", format: videoQualityFormat("480"), container: "mkv", subtitles: ["fr"] },
    startPaused: true,
    subDir: "Vidéos/Cours",
    checkDuplicate: true,
  }, "sans titre : yt-dlp nomme le fichier");
  const plain = playlistItems(list, { chosen: new Set([1]), quality: "best" });
  assert.deepEqual(plain[0].item, {
    media: { pageUrl: "https://exemple.org/v/1", title: "01 Épisode 1" }, startPaused: false, subDir: "Cours", checkDuplicate: true,
  });
});

test("flux : dernière lecture, en cours, en échec ou ses éléments nouveaux", () => {
  assert.equal(feedPass({ kind: "feed", lastRunAt: null, feed: null }), null);
  assert.deepEqual(feedPass({ lastRunAt: 10, feed: null }), { reading: true });
  assert.deepEqual(feedPass({ lastRunAt: 10, feed: { checkedAt: 5, found: 2, error: null } }), { reading: true });
  assert.deepEqual(feedPass({ lastRunAt: 10, feed: { checkedAt: 12, found: 2, error: null } }), { found: 2 });
  assert.deepEqual(feedPass({ lastRunAt: 10, feed: { checkedAt: 12, found: 0, error: "le serveur a répondu 404" } }), { error: "le serveur a répondu 404" });
});

test("projets : instantané, project.updated, mode de la copie d'un projet", () => {
  const store = new TaskStore();
  const docs = { projectId: "p1", name: "Docs", copySite: false, taskId: "t1" };
  store.load({ ...snapshot(1, [task("t1", "completed", { kind: "site" })]), projects: [docs] });
  assert.deepEqual(store.projectList(), [docs]);
  assert.equal(store.siteMode(store.tasks.get("t1")), "files");
  // Un projet de plus : la liste par nom ; un projet supprimé : sa copie redevient une copie.
  const r = store.apply("project.updated", { rev: 2, projectId: "p0", project: { projectId: "p0", name: "Archives", copySite: true, taskId: null } });
  assert.equal(r.projects, true);
  assert.deepEqual(store.projectList().map((p) => p.name), ["Archives", "Docs"]);
  const removed = store.apply("project.updated", { rev: 3, projectId: "p1", project: null });
  assert.ok(removed.changed.has("t1"), "la ligne de sa copie change de nom");
  assert.equal(store.siteMode(store.tasks.get("t1")), "copy");
  // L'avancement dit le mode, avant le projet.
  store.apply("task.progress", { rev: 3, items: [{ taskId: "t1", site: { mode: "files" } }] });
  assert.equal(store.siteMode(store.tasks.get("t1")), "files");
  // Une notification sautée fait relire l'instantané, comme les autres.
  assert.equal(store.apply("project.updated", { rev: 5, projectId: "p0", project: null }).resync, true);
});

test("recherche de la liste (étape 8.3c) : nom ou dossier, sans casse ni accents", async () => {
  const { fold, matchesSearch } = await import("../src/model.js");
  assert.equal(fold("Déjà Été"), "deja ete");
  assert.equal(fold("İstanbul"), "istanbul");
  const t = { fileName: "Rapport annuel.PDF", displayName: "rapport", destDir: "C:\Users\moi\Téléchargements" };
  assert.equal(matchesSearch(t, ""), true);
  assert.equal(matchesSearch(t, "   "), true);
  assert.equal(matchesSearch(t, " ANNUEL "), true);
  assert.equal(matchesSearch(t, "telechargements"), true, "dossier, sans accents");
  assert.equal(matchesSearch(t, "rapport.pdf"), false);
  assert.equal(matchesSearch({ displayName: "file.iso" }, "file"), true, "avant la préparation");
  const store = new TaskStore();
  store.load(snapshot(1, [task("a", "completed"), task("b"), task("c")]));
  assert.deepEqual(store.list("all", "name", false, "B.BIN").map((x) => x.taskId), ["b"]);
  assert.deepEqual(store.list("completed", "name", false, "b.bin").map((x) => x.taskId), [], "dans la vue choisie");
});

test("bibliothèque : le filtre des doublons (F-46)", async () => {
  const { libraryParams } = await import("../src/model.js");
  assert.deepEqual(libraryParams({ duplicates: true }, 0), { duplicates: true });
  assert.deepEqual(libraryParams({ duplicates: false }, 0), {});
});

test("notifications : paramètres de notify.set et erreur liée au champ (SPEC 7.24)", async () => {
  const { notifyParams, notifyError, NOTIFY_EVENTS, NOTIFY_DEFAULT_EVENTS } = await import("../src/model.js");
  assert.deepEqual(NOTIFY_DEFAULT_EVENTS.filter((e) => !NOTIFY_EVENTS.includes(e)), []);
  const fields = {
    name: " Téléphone ", kind: "ntfy", url: " https://ntfy.sh/auro-essai ", token: "",
    dropToken: false, events: ["diskFull", "completed"], discreet: true, enabled: true, language: "en",
  };
  // Nouvelle : sans jeton, rien d'envoyé pour lui ; événements dans l'ordre du protocole.
  assert.deepEqual(notifyParams(fields), {
    name: "Téléphone", kind: "ntfy", url: "https://ntfy.sh/auro-essai",
    events: ["completed", "diskFull"], discreet: true, enabled: true, language: "en",
  });
  // Modifiée : jeton vide gardé, « Retirer » l'efface, un jeton collé perd ses blancs.
  const editing = { targetId: "t1", hasToken: true };
  assert.equal("token" in notifyParams(fields, editing), false);
  assert.equal(notifyParams(fields, editing).targetId, "t1");
  assert.equal(notifyParams({ ...fields, dropToken: true }, editing).token, null);
  assert.equal(notifyParams({ ...fields, token: " tk_abc \n" }, editing).token, "tk_abc");
  assert.equal("token" in notifyParams({ ...fields, dropToken: true }, { targetId: "t2", hasToken: false }), false);
  assert.equal(notifyParams({ ...fields, language: "de" }).language, "fr");
  // Messages du moteur : le champ qu'ils visent.
  assert.equal(notifyError("une destination s'appelle déjà « A »").field, "notify-name");
  assert.equal(notifyError("nom de la destination : de 1 à 100 caractères").field, "notify-name");
  assert.equal(notifyError("adresse : http:// ou https:// attendu").field, "notify-url");
  // Tel que le moteur l'écrit (essai de l'interface du 2026-12-15) : préfixe retiré.
  assert.deepEqual(
    notifyError("demande invalide : ntfy : adresse du sujet attendue (https://ntfy.sh/mon-sujet ; lettres, chiffres, - et _)"),
    { field: "notify-url", text: "ntfy : adresse du sujet attendue (https://ntfy.sh/mon-sujet ; lettres, chiffres, - et _)" },
  );
  assert.equal(notifyError("demande invalide : une destination s'appelle déjà « A »").field, "notify-name");
  assert.equal(notifyError("ntfy : adresse du sujet attendue").field, "notify-url");
  assert.equal(notifyError("un jeton ne part en http:// que vers le réseau local : utiliser https://").field, "notify-url");
  assert.equal(notifyError("Gotify : jeton d'application obligatoire").field, "notify-token");
  assert.equal(notifyError("jeton : de 1 à 1024 caractères ASCII visibles, sans espace").field, "notify-token");
  assert.equal(notifyError("adresse interdite", "ADDRESS_FORBIDDEN").field, "notify-url");
  assert.deepEqual(notifyError("10 destinations au plus"), { field: null, text: "10 destinations au plus" });
});

// Contenu d'une archive (phase 9, SPEC §7.25, étape 5b).
test("contenu d'une archive : noms proposés, adresse d'« Ajouter », filtre, tri et pages de 500", async () => {
  const {
    isArchiveName, archiveAddress, archivePath, archiveRows, archiveFailure, ARCHIVE_PAGE, ARCHIVE_EXTENSIONS,
  } = await import("../src/model.js");
  const { EN } = await import("../src/i18n.js");
  // Extensions décidées le 2026-12-15, sans casse, sur le dernier composant d'un chemin.
  for (const name of ["a.zip", "B.7Z", "c.tar.gz", "d.tgz", "e.tar.zst", "f.part1.rar", "g.jar", "h.apk", "i.cbz", "j.cbr", "k.txz", "l.tbz2"]) {
    assert.ok(isArchiveName(name), name);
  }
  for (const name of ["a.iso", "b.docx", "c.exe", ".zip", "zip", "", null, undefined, "dossier.zip/fichier.txt", "x.7z.001"]) {
    assert.equal(isArchiveName(name), false, String(name));
  }
  assert.ok(isArchiveName("/home/moi/Téléchargements/a.ZIP"));
  assert.ok(isArchiveName("C:\\Users\\moi\\a.rar"));
  assert.equal(ARCHIVE_EXTENSIONS.length, 17);
  // « Ajouter » : une seule adresse lisible par le moteur.
  assert.equal(archiveAddress("  https://exemple.org/a.zip \n"), "https://exemple.org/a.zip");
  assert.equal(archiveAddress("sftp://hote/a.7z"), "sftp://hote/a.7z");
  assert.equal(archiveAddress("FTPS://hote/a.7z"), "FTPS://hote/a.7z");
  assert.equal(archiveAddress("https://a.org/x.zip\nhttps://b.org/y.zip"), null);
  assert.equal(archiveAddress("magnet:?xt=urn:btih:abc"), null);
  assert.equal(archiveAddress("fichier.zip"), null);
  assert.equal(archiveAddress(""), null);
  assert.equal(archiveAddress("https://"), null);
  // Un dossier finit par « / ».
  assert.equal(archivePath({ path: "docs", dir: true }), "docs/");
  assert.equal(archivePath({ path: "docs/", dir: true }), "docs/");
  assert.equal(archivePath({ path: "a.txt", dir: false }), "a.txt");
  const entries = [
    { path: "Zèbre.txt", dir: false, size: 10, modified: 3000 },
    { path: "docs", dir: true, size: null, modified: null },
    { path: "docs/Été 2.pdf", dir: false, size: 500, modified: 1000 },
    { path: "docs/été 10.pdf", dir: false, size: 50, modified: 2000 },
    { path: "lien", dir: false, size: null, modified: 4000 },
  ];
  const paths = (r) => r.rows.map((e) => e.path);
  // Sans tri : l'ordre de l'archive.
  assert.deepEqual(paths(archiveRows(entries)), entries.map((e) => e.path));
  // Filtre sans casse ni accents.
  const ete = archiveRows(entries, { filter: "  ETE " });
  assert.deepEqual(paths(ete), ["docs/Été 2.pdf", "docs/été 10.pdf"]);
  assert.equal(ete.matched, 2);
  // Nom : ordre naturel des nombres ; sens inverse.
  assert.deepEqual(paths(archiveRows(entries, { column: "name" })), ["docs", "docs/Été 2.pdf", "docs/été 10.pdf", "lien", "Zèbre.txt"]);
  assert.deepEqual(paths(archiveRows(entries, { column: "name", descending: true })), ["Zèbre.txt", "lien", "docs/été 10.pdf", "docs/Été 2.pdf", "docs"]);
  // Taille et date : inconnues toujours en bas, dans les deux sens.
  assert.deepEqual(paths(archiveRows(entries, { column: "size", descending: true })), ["docs/Été 2.pdf", "docs/été 10.pdf", "Zèbre.txt", "docs", "lien"]);
  assert.deepEqual(paths(archiveRows(entries, { column: "size" })), ["Zèbre.txt", "docs/été 10.pdf", "docs/Été 2.pdf", "docs", "lien"]);
  assert.deepEqual(paths(archiveRows(entries, { column: "date", descending: true })), ["lien", "Zèbre.txt", "docs/été 10.pdf", "docs/Été 2.pdf", "docs"]);
  // L'entrée reçue n'est pas réordonnée.
  assert.equal(entries[0].path, "Zèbre.txt");
  // Par 500, après le filtre ; `matched` compte tout.
  const many = Array.from({ length: 1234 }, (_, i) => ({ path: `f${i}.txt`, dir: false, size: i, modified: null }));
  assert.equal(ARCHIVE_PAGE, 500);
  const first = archiveRows(many);
  assert.equal(first.rows.length, 500);
  assert.equal(first.matched, 1234);
  assert.equal(archiveRows(many, {}, 1500).rows.length, 1234);
  // f12, f120 à f129, f1200 à f1233.
  assert.equal(archiveRows(many, { filter: "f12" }).matched, 1 + 10 + 34);
  // Refus montrés dans la boîte, traduits ; « après le téléchargement » n'est pas une erreur.
  assert.equal(archiveFailure("ARCHIVE_AFTER_DOWNLOAD").info, true);
  for (const code of ["ARCHIVE_UNSUPPORTED", "ARCHIVE_DAMAGED", "FILE_MISSING"]) {
    assert.equal(archiveFailure(code).info, false, code);
  }
  for (const code of ["ARCHIVE_AFTER_DOWNLOAD", "ARCHIVE_UNSUPPORTED", "ARCHIVE_DAMAGED", "FILE_MISSING"]) {
    assert.ok(archiveFailure(code).text in EN, code);
  }
  assert.equal(archiveFailure("SOURCE_UNREACHABLE"), null);
  assert.equal(archiveFailure(undefined), null);
});

// Extraction d'une archive (phase 10, SPEC §7.28, lot 4).
test("extraction : noms extraits, champs de la boîte, paramètres, refus, échecs et bilan", async () => {
  const {
    isExtractableName, extractFields, extractParams, extractRefusal, extractFailure, extractReport,
    readsWhole,
  } = await import("../src/model.js");
  const { EN } = await import("../src/i18n.js");
  for (const name of ["a.zip", "b.7z", "c.tar.gz", "d.tgz", "e.iso.xz", "f.jar", "g.apk", "h.cbz", "C:\\x\\i.ZIP"]) {
    assert.ok(isExtractableName(name), name);
  }
  // RAR : seulement listé ; et tout ce qui n'est pas un nom d'archive.
  for (const name of ["a.rar", "b.part1.rar", "c.CBR", "d.iso", "e.docx", "", null, undefined]) {
    assert.equal(isExtractableName(name), false, String(name));
  }
  // Liste lue en entier (TAR compressé, fichier compressé seul) : l'attente le dit.
  for (const name of ["a.tar.gz", "b.TGZ", "c.tar.bz2", "d.tbz2", "e.tar.xz", "f.iso.zst", "C:\\x\\g.tar.gz"]) {
    assert.ok(readsWhole(name), name);
  }
  for (const name of ["a.zip", "b.7z", "c.tar", "d.rar", "gz", ".gz", "", null, undefined]) {
    assert.equal(readsWhole(name), false, String(name));
  }
  // Champs : mot de passe (liste ou fichiers chiffrés), bombe, corbeille (hôte local, pas un torrent).
  const plain = { listEncrypted: false, alerts: { encrypted: 0, executables: 2 } };
  assert.deepEqual(extractFields(plain), { password: false, confirm: false, trash: false });
  assert.deepEqual(extractFields(plain, { trash: true }), { password: false, confirm: false, trash: true });
  assert.deepEqual(extractFields(plain, { trash: true, torrent: true }), { password: false, confirm: false, trash: false });
  assert.equal(extractFields({ listEncrypted: true, alerts: {} }).password, true);
  assert.equal(extractFields({ alerts: { encrypted: 3 } }).password, true);
  assert.equal(extractFields({ alerts: { bomb: "freeSpace" } }).confirm, true);
  assert.deepEqual(extractFields(undefined), { password: false, confirm: false, trash: false });
  // Paramètres : la source, puis seulement ce qui sert ; un mot de passe vide n'est pas envoyé.
  assert.deepEqual(extractParams({ taskId: "t" }), { taskId: "t" });
  assert.deepEqual(extractParams({ taskId: "t", fileIndex: 2 }, { password: "", trash: false, confirm: false }),
    { taskId: "t", fileIndex: 2 });
  assert.deepEqual(extractParams({ historyId: "h" }, { password: "secret", trash: true, confirm: true }),
    { historyId: "h", password: "secret", trash: true, confirm: true });
  const source = { taskId: "t" };
  extractParams(source, { password: "x" });
  assert.deepEqual(source, { taskId: "t" }, "la source n'est pas modifiée");
  // Refus : le champ concerné ; ceux de la liste repris ; les autres sans texte propre.
  assert.equal(extractRefusal("EXTRACT_PASSWORD_NEEDED").field, "password");
  assert.equal(extractRefusal("EXTRACT_BAD_PASSWORD").field, "password");
  assert.equal(extractRefusal("EXTRACT_CONFIRM").field, "confirm");
  assert.deepEqual(extractRefusal("ARCHIVE_DAMAGED"), { field: null, text: "Archive abîmée : sa structure est illisible." });
  assert.equal(extractRefusal("INVALID_STATE"), null);
  // Échecs d'une extraction : par cause ; sinon par code ; sinon rien (message du moteur).
  for (const cause of ["damaged", "size", "disk_full", "entries", "io"]) {
    const text = extractFailure({ code: "EXTRACT_FAILED", cause });
    assert.ok(text in EN, cause);
  }
  assert.equal(extractFailure({ code: "EXTRACT_FAILED", cause: "autre" }), null);
  assert.equal(extractFailure({ code: "EXTRACT_BAD_PASSWORD" }), "Mot de passe faux : rien n'a été extrait.");
  assert.equal(extractFailure({ code: "INTERNAL_ERROR" }), null);
  assert.equal(extractFailure(null), null);
  for (const code of ["EXTRACT_PASSWORD_NEEDED", "EXTRACT_BAD_PASSWORD", "EXTRACT_CONFIRM"]) {
    assert.ok(extractRefusal(code).text in EN, code);
  }
  // Bilan : nombres non nuls, dans l'ordre ; phrases traduites.
  const report = { files: 3, dirs: 1, bytes: 10, skippedUnsafe: 0, skippedEncrypted: 2, skippedMethod: 0, renamed: 1, executables: 4 };
  assert.deepEqual(extractReport(report).map((r) => [r.key, r.count]), [["skippedEncrypted", 2], ["renamed", 1], ["executables", 4]]);
  for (const { text } of extractReport({ skippedUnsafe: 1, skippedEncrypted: 1, skippedMethod: 1, renamed: 1, executables: 1 })) {
    assert.ok(text in EN, text);
  }
  assert.deepEqual(extractReport(undefined), []);
});

test("dernière extraction : résumé pour les Propriétés et la bibliothèque (lot 4b)", async () => {
  const { extractionSummary } = await import("../src/model.js");
  const { EN } = await import("../src/i18n.js");
  assert.equal(extractionSummary(null), null);
  assert.equal(extractionSummary({}), null);
  const base = { extractId: "x", taskId: "t", historyId: null, byRule: false, createdAt: 1000, finishedAt: 2000, path: null, report: null, error: null };
  const done = extractionSummary({
    ...base, state: "done", path: "/d/a",
    report: { files: 3, dirs: 1, bytes: 10, skippedUnsafe: 0, skippedEncrypted: 2, skippedMethod: 0, renamed: 0, executables: 0, trashed: true },
  });
  assert.equal(done.head, "Extraite le {0}.");
  assert.equal(done.at, 2000);
  assert.equal(done.path, "/d/a");
  assert.deepEqual(done.counts, { files: 3, dirs: 1, bytes: 10 });
  assert.deepEqual(done.notes.map((n) => n.key), ["skippedEncrypted"]);
  assert.deepEqual(done.trash, { text: "Archive mise à la corbeille.", args: [] });
  assert.equal(extractionSummary({ ...base, state: "done", byRule: true, report: {} }).head, "Extraite par une règle le {0}.");
  // Corbeille refusée : la raison du système, gardée.
  const kept = extractionSummary({ ...base, state: "done", report: { trashError: "trop grand" } });
  assert.deepEqual(kept.trash, { text: "Archive gardée : la corbeille l'a refusée ({0}).", args: ["trop grand"] });
  // Gardée exprès : entrées laissées de côté, ou fichier changé (audit de la phase 10, Q1, Q5).
  const skipped = extractionSummary({
    ...base, state: "done",
    report: { skippedUnsafe: 1, skippedEncrypted: 2, trashed: false, trashKept: "skipped", trashError: "3 entrée(s) non extraite(s)" },
  });
  assert.deepEqual(skipped.trash, { text: "Archive gardée : {0} entrée(s) non extraite(s).", args: [3] });
  const changed = extractionSummary({ ...base, state: "done", report: { trashed: false, trashKept: "changed", trashError: "x" } });
  assert.equal(changed.trash.text, "Archive gardée : elle a changé depuis le début de l'extraction.");
  assert.equal(extractionSummary({ ...base, state: "done", report: {} }).trash, null);
  for (const s of [done, kept, skipped, changed]) assert.ok(s.trash.text in EN, s.trash.text);
  // Échec : la cause traduite, sinon le message du moteur ; jamais de chemin ni de bilan.
  const failed = extractionSummary({ ...base, state: "failed", path: "/d/a", error: { code: "EXTRACT_FAILED", cause: "damaged", message: "m" } });
  assert.equal(failed.reason, "Archive abîmée : extraction arrêtée, rien n'a été gardé.");
  assert.deepEqual([failed.message, failed.path, failed.counts, failed.notes], [null, null, null, []]);
  const odd = extractionSummary({ ...base, state: "failed", error: { code: "AUTRE", cause: null, message: "texte du moteur" } });
  assert.deepEqual([odd.reason, odd.message], [null, "texte du moteur"]);
  // Refus d'une règle : rien à cocher ni à taper, une phrase à part.
  const bomb = extractionSummary({ ...base, state: "refused", byRule: true, error: { code: "EXTRACT_CONFIRM", cause: "ratio", message: "m" } });
  assert.equal(bomb.head, "Pas extraite par la règle le {0}.");
  assert.equal(bomb.reason, "Bombe de décompression possible : rien n'a été extrait.");
  assert.equal(extractionSummary({ ...base, state: "refused", error: { code: "EXTRACT_PASSWORD_NEEDED" } }).reason,
    "Archive protégée par mot de passe : rien n'a été extrait.");
  // En cours : la date de création, pas encore de fin.
  const running = extractionSummary({ ...base, state: "running", finishedAt: null });
  assert.deepEqual([running.head, running.at], ["Extraction en cours.", 1000]);
  // Toutes les phrases sont traduites.
  for (const state of ["queued", "running", "committing", "done", "failed", "canceled", "interrupted", "refused"]) {
    for (const byRule of [false, true]) {
      const s = extractionSummary({ ...base, state, byRule, error: { code: "EXTRACT_CONFIRM" } });
      assert.ok(s.head in EN, s.head);
      if (s.reason) assert.ok(s.reason in EN, s.reason);
    }
  }
});

test("antivirus : champs, paramètres de scan.set et scan.test, suspect, erreurs de VirusTotal (SPEC 7.26)", async () => {
  const { scanFields, scanParams, isSuspect, VIRUSTOTAL_ERRORS, NOTIFY_EVENTS } = await import("../src/model.js");
  const { EN } = await import("../src/i18n.js");
  assert.deepEqual(scanFields(null), { antivirus: "", program: "", args: "", minutes: 10, enabled: false });
  const saved = { enabled: true, antivirus: "custom", program: "/usr/bin/av", args: ["--x", "{chemin}"], timeoutSeconds: 900, hasVirustotalKey: true };
  const fields = scanFields(saved);
  assert.deepEqual(fields, { antivirus: "custom", program: "/usr/bin/av", args: "--x\n{chemin}", minutes: 15, enabled: true });
  assert.deepEqual(scanParams(fields), { antivirus: "custom", program: "/usr/bin/av", args: ["--x", "{chemin}"], timeoutSeconds: 900, enabled: true });
  assert.deepEqual(scanParams(fields, { withEnabled: false }), { antivirus: "custom", program: "/usr/bin/av", args: ["--x", "{chemin}"], timeoutSeconds: 900 });
  // Programme et arguments seulement pour un autre programme ; aucun antivirus : pas d'analyse.
  assert.deepEqual(scanParams({ ...fields, antivirus: "clamav" }), { antivirus: "clamav", program: null, args: [], timeoutSeconds: 900, enabled: true });
  assert.deepEqual(scanParams({ ...fields, antivirus: "" }), { antivirus: null, program: null, args: [], timeoutSeconds: 900, enabled: false });
  assert.deepEqual(scanParams({ ...fields, args: " a \r\n\r\n b" }).args, ["a", "b"]);
  for (const minutes of ["0", "121", "1.5", "", "abc"]) assert.equal(scanParams({ ...fields, minutes }), null, minutes);
  assert.equal(scanParams({ ...fields, minutes: "120" }).timeoutSeconds, 7200);
  assert.equal(isSuspect({ scan: { state: "suspect" } }), true);
  assert.equal(isSuspect({ scan: { state: "clean" } }), false);
  assert.equal(isSuspect({ scan: null }), false);
  assert.equal(isSuspect(null), false);
  for (const text of Object.values(VIRUSTOTAL_ERRORS)) assert.ok(text in EN, text);
  // Événements des notifications : ceux du protocole (notify.set), dans le même ordre.
  const schema = JSON.parse(readFileSync(new URL("../../docs/protocol/methods/notify.set.json", import.meta.url), "utf8"));
  assert.deepEqual(NOTIFY_EVENTS, schema.$defs.params.properties.events.items.enum);
});

// Export et import des réglages (phase 9, SPEC 7.27, étape 7, lot 2).
test("réglages : nom du fichier, lecture, groupes, aperçu rangé, secrets encore à saisir", async () => {
  const { settingsFileName, readSettingsDocument, settingsGroupsOf, importGroups, toEnterGroup, plainValue, pendingSecrets,
    importDetails, detailValue, extractValue } =
    await import("../src/model.js");
  assert.equal(settingsFileName(new Date(2026, 0, 5, 23, 59)), "aurodownloader-reglages-2026-01-05.json");
  assert.deepEqual(readSettingsDocument("pas du json"), { error: "Ce fichier n'est pas du JSON lisible." });
  assert.deepEqual(readSettingsDocument("[1]"), { error: "Ce fichier n'est pas un export des réglages d'AuroDownloader." });
  assert.deepEqual(readSettingsDocument('{"format":"autre"}'), { error: "Ce fichier n'est pas un export des réglages d'AuroDownloader." });
  const doc = { format: "aurodownloader-settings", version: 9, queues: [], projects: [], hostKeys: [] };
  assert.deepEqual(readSettingsDocument(JSON.stringify(doc)), { document: doc }, "la version se juge au moteur");
  assert.deepEqual(settingsGroupsOf(doc), [], "sections vides : groupes cachés");
  assert.deepEqual(settingsGroupsOf({ settings: {}, library: [] }), []);
  const filled = { ...doc, queues: [{ name: "Lente" }], projects: [{ name: "Docs" }], hostKeys: [], library: [{ fileName: "a.iso" }] };
  assert.deepEqual(settingsGroupsOf(filled), ["engine", "rules", "library"]);
  assert.deepEqual(settingsGroupsOf({ settings: { "downloads.dir": "/x" }, notify: [{ name: "Téléphone" }] }), ["engine", "accounts"]);

  const item = (group, kind, action, value = null) => ({ group, kind, name: kind, action, reason: null, detail: null, changes: [], warnings: [], value });
  const groups = importGroups({
    items: [
      item("engine", "setting", "same"),
      item("engine", "scan", "replace", { antivirus: "custom", program: "/opt/av", args: ["-q", "{chemin}"] }),
      item("engine", "scan", "skip", { antivirus: "custom", program: "/opt/av", args: [] }),
      item("rules", "rule", "add", { actions: { command: { program: "C:\\av.exe", args: [] } } }),
      item("rules", "rule", "add", { actions: { folder: "Docs" } }),
    ],
  });
  assert.deepEqual(groups.map((g) => [g.group, g.rows.length, g.same, g.changes]), [["engine", 2, 1, 1], ["rules", 2, 0, 2]]);
  assert.equal(groups[0].rows[0].program, "/opt/av -q {chemin}");
  assert.equal(groups[0].rows[1].program, null, "un élément écarté n'est pas lancé : pas de programme");
  assert.equal(groups[1].rows[0].program, "C:\\av.exe");
  assert.equal(groups[1].rows[1].program, null);
  assert.deepEqual(importGroups({ items: [] }), []);

  assert.equal(toEnterGroup({ kind: "proxyPassword" }), "engine");
  assert.equal(toEnterGroup({ kind: "virustotalKey" }), "engine");
  assert.equal(toEnterGroup({ kind: "login" }), "accounts");
  assert.equal(plainValue(null, "aucun"), "aucun");
  assert.equal(plainValue("/x", "aucun"), "/x");
  assert.equal(plainValue(3, "aucun"), "3");
  assert.equal(plainValue(["a"], "aucun"), '["a"]');

  // Audit de la phase 9, P2 : les valeurs, pas seulement les noms des champs.
  const row = (kind, action, extra) => ({ kind, name: kind, action, changes: [], value: null, ...extra });
  assert.deepEqual(importDetails(row("proxy", "replace", {
    changes: [{ field: "url", from: "socks5://ici:1080", to: "http://ailleurs:3128" }, { field: "mode", from: "none", to: "manual" }],
  })), [
    { field: "url", from: "socks5://ici:1080", to: "http://ailleurs:3128" },
    { field: "mode", from: "none", to: "manual" },
  ]);
  // Un objet remplacé se déplie ; la commande se montre à part.
  assert.deepEqual(importDetails(row("rule", "replace", {
    changes: [{
      field: "actions",
      from: { folder: "Images", rename: null, command: null },
      to: { folder: "C:\\Démarrage", rename: null, command: { program: "x", args: [] } },
    }],
  })), [{ field: "actions.folder", from: "Images", to: "C:\\Démarrage" }]);
  // Un ajout montre ce qui agit sur la machine ; vide et nul omis.
  assert.deepEqual(importDetails(row("rule", "add", {
    value: { name: "R", match: { categories: [], extensions: ["exe"], domains: [], nameRegex: null, urlRegex: null },
      actions: { folder: "/démarrage", rename: null, command: null } },
  })), [{ field: "match.extensions", to: ["exe"] }, { field: "actions.folder", to: "/démarrage" }]);
  assert.deepEqual(importDetails(row("notify", "add", { value: { kind: "webhook", url: "https://h/n" } })),
    [{ field: "kind", to: "webhook" }, { field: "url", to: "https://h/n" }]);
  assert.deepEqual(importDetails(row("project", "add", { value: { pageUrl: "https://h/", destDir: "/d", depth: 2 } })),
    [{ field: "pageUrl", to: "https://h/" }, { field: "destDir", to: "/d" }]);
  // L'extraction d'une règle d'un bloc, et en clair (audit de la phase 10, Q3).
  assert.deepEqual(importDetails(row("rule", "add", { value: { match: {}, actions: { extract: { trash: false } } } })),
    [{ field: "actions.extract", to: { trash: false } }]);
  assert.deepEqual(importDetails(row("rule", "replace", {
    changes: [{ field: "actions", from: { extract: { trash: true } }, to: { extract: null } }],
  })), [{ field: "actions.extract", from: { trash: true }, to: null }]);
  assert.deepEqual([null, { trash: false }, { trash: true }].map(extractValue), ["non", "oui", "oui, puis la mettre à la corbeille"]);
  // Rien pour un réglage simple (sa ligne dit tout), un écarté, un refusé, un identique.
  assert.deepEqual(importDetails(row("setting", "replace", { changes: [{ field: "x", from: 1, to: 2 }] })), []);
  for (const action of ["skip", "failed", "same"]) {
    assert.deepEqual(importDetails(row("rule", action, { value: { actions: { folder: "/d" } } })), []);
  }
  assert.equal(detailValue(["exe", "msi"], "aucun"), "exe, msi");
  assert.equal(detailValue([], "aucun"), "aucun");
  assert.equal(detailValue(null, "aucun"), "aucun");

  const toEnter = [
    { kind: "proxyPassword" },
    { kind: "virustotalKey" },
    { kind: "notifyToken", name: "Téléphone" },
    { kind: "notifyToken", name: "Gotify" },
    { kind: "login", site: "https://a.exemple.org", username: "moi", allowPlain: false, keyPath: null },
  ];
  assert.deepEqual(pendingSecrets(toEnter), toEnter, "rien de chargé : tout reste à saisir");
  assert.deepEqual(pendingSecrets(toEnter, {
    proxy: { hasPassword: true },
    scan: { hasVirustotalKey: false },
    targets: [{ name: "Téléphone", hasToken: true }, { name: "Autre", hasToken: true }],
    logins: [{ site: "https://a.exemple.org", username: "moi" }],
  }).map((e) => e.name ?? e.kind), ["virustotalKey", "Gotify"]);
});

test("liens envoyés par le navigateur : Referer de chaque lien, User-Agent, rien pour un lien magnet (SPEC 7.30)", () => {
  const offer = {
    userAgent: "Mozilla/5.0",
    links: [
      { url: "https://exemple.org/a.zip", name: "a.zip", ext: "zip", kind: "file", referer: "https://exemple.org/page" },
      { url: "https://cdn.net/b.iso", name: "b.iso", ext: "iso", kind: "file", referer: "https://exemple.org/" },
      { url: "http://exemple.org/c", name: "c", ext: null, kind: "page" },
      { url: "magnet:?xt=urn:btih:0123", name: "m", ext: null, kind: "magnet" },
    ],
  };
  assert.deepEqual(offeredLinks(offer), [
    { url: "https://exemple.org/a.zip", name: "a.zip", ext: "zip", kind: "file", headers: { Referer: "https://exemple.org/page", "User-Agent": "Mozilla/5.0" } },
    { url: "https://cdn.net/b.iso", name: "b.iso", ext: "iso", kind: "file", headers: { Referer: "https://exemple.org/", "User-Agent": "Mozilla/5.0" } },
    { url: "http://exemple.org/c", name: "c", ext: null, kind: "page", headers: { "User-Agent": "Mozilla/5.0" } },
    { url: "magnet:?xt=urn:btih:0123", name: "m", ext: null, kind: "magnet" },
  ]);
  // Sans User-Agent ni Referer : pas d'en-têtes du tout.
  assert.deepEqual(offeredLinks({ links: [{ url: "https://e.org/x", name: "x", kind: "page" }] }), [
    { url: "https://e.org/x", name: "x", ext: null, kind: "page" },
  ]);
  assert.deepEqual(offeredLinks(null), []);
});
