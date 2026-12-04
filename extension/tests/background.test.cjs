// Arrière-plan de l'extension (`background.js`) avec un faux `chrome` qui note les appels :
// téléchargement capté, confié au relais, puis annulé et effacé du navigateur.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, "..", name), "utf8");

/// Un arrière-plan chargé ; `cancelFails` : le navigateur refuse l'annulation (téléchargement
/// déjà fini) ; `found` : ce que `downloads.search` rend (Chrome : pas encore de nom).
/// `reply` : réponse du relais, ou fonction du message envoyé qui la rend.
function background({ cancelFails = false, stored = {}, found = [], reply = { ok: true, taskId: "t1" } } = {}) {
  const calls = [];
  // `chrome.storage.local` : gardé en mémoire, relu par `get`.
  const local = {};
  let onCreated;
  let onMessage;
  const changeListeners = new Set();
  const timers = [];
  const note = (name, value) => (...args) => {
    calls.push([name, ...args]);
    return Promise.resolve(value);
  };
  const chrome = {
    runtime: {
      id: "auro",
      onMessage: { addListener: (fn) => { onMessage = fn; } },
      sendNativeMessage: (host, message) => {
        calls.push(["relay", message, host]);
        return Promise.resolve(typeof reply === "function" ? reply(message) : reply);
      },
    },
    i18n: { getMessage: () => "" },
    action: { setBadgeBackgroundColor: note("badge"), setBadgeText: note("badge") },
    storage: {
      sync: { get: () => Promise.resolve(stored) },
      local: {
        set: (values) => {
          calls.push(["store", values]);
          Object.assign(local, JSON.parse(JSON.stringify(values)));
          return Promise.resolve();
        },
        get: (key) => Promise.resolve(key in local ? { [key]: local[key] } : {}),
      },
    },
    cookies: { getAll: () => Promise.resolve([]) },
    contextMenus: { removeAll() {}, create() {}, onClicked: { addListener() {} } },
    downloads: {
      onCreated: { addListener: (fn) => { onCreated = fn; } },
      onChanged: {
        addListener: (fn) => changeListeners.add(fn),
        removeListener: (fn) => changeListeners.delete(fn),
      },
      search: note("search", found),
      pause: note("pause"),
      resume: note("resume"),
      cancel: (...args) => {
        calls.push(["cancel", ...args]);
        return cancelFails ? Promise.reject(new Error("déjà fini")) : Promise.resolve();
      },
      erase: note("erase"),
    },
  };
  const context = vm.createContext({
    chrome,
    navigator: { userAgent: "essai" },
    setTimeout: (fn, ms) => timers.push({ fn, ms }),
    clearTimeout: () => {},
    console,
    URL,
  });
  context.globalThis = context;
  vm.runInContext(read("decide.js"), context);
  vm.runInContext(read("background.js"), context);
  /// Message d'un script de contenu ; rend la réponse.
  const message = (msg, sender) =>
    new Promise((resolve) => {
      if (!onMessage(msg, sender, resolve)) resolve(undefined);
    });
  return {
    calls,
    local,
    created: (item) => onCreated(item),
    message,
    /// Changement d'un téléchargement annoncé par le navigateur.
    changed: (delta) => [...changeListeners].forEach((fn) => fn(delta)),
    /// Fait passer les minuteries de ce délai.
    elapse: (ms) => timers.filter((t) => t.ms === ms).forEach((t) => t.fn()),
    listening: () => changeListeners.size,
  };
}

/// Laisse tourner les promesses en attente.
const settle = () => new Promise((resolve) => setImmediate(resolve));

const ITEM = {
  id: 7,
  url: "https://exemple.org/gros.iso",
  state: "in_progress",
  totalBytes: 500 * 1024 * 1024,
  referrer: "https://exemple.org/",
};

test("un téléchargement confié est annulé puis effacé du navigateur", async () => {
  const bg = background();
  await bg.created(ITEM);
  const names = bg.calls.map((c) => c[0]).filter((n) => ["relay", "cancel", "erase"].includes(n));
  assert.deepEqual(names, ["relay", "cancel", "erase"]);
});

// Audit W8 : une annulation refusée (le navigateur a déjà fini) laisse son entrée, au lieu
// d'un fichier en double que l'utilisateur ne voit plus dans le navigateur.
test("une annulation refusée laisse l'entrée du navigateur", async () => {
  const bg = background({ cancelFails: true });
  await bg.created(ITEM);
  const names = bg.calls.map((c) => c[0]);
  assert.ok(names.includes("cancel"), names.join(" "));
  assert.ok(!names.includes("erase"), names.join(" "));
});

// Audit W9 (décision 8) : un lien magnet cliqué dans une fenêtre privée suit
// « captureIncognito », comme un téléchargement ; sinon il est rendu au navigateur.
test("lien magnet d'une fenêtre privée : selon captureIncognito", async () => {
  const magnet = { type: "magnet", url: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567" };
  const relayed = (bg) => bg.calls.filter((c) => c[0] === "relay").length;
  // Objets du contexte de l'arrière-plan : comparés par leur contenu.
  const plain = (v) => JSON.parse(JSON.stringify(v));

  const off = background();
  assert.deepEqual(plain(await off.message(magnet, { tab: { incognito: true } })), { ok: false, giveBack: true });
  assert.equal(relayed(off), 0, "rien n'est confié au moteur");

  const normal = background();
  assert.deepEqual(plain(await normal.message(magnet, { tab: { incognito: false } })), { ok: true, giveBack: false });
  assert.equal(relayed(normal), 1);

  const on = background({ stored: { captureIncognito: true } });
  assert.deepEqual(plain(await on.message(magnet, { tab: { incognito: true } })), { ok: true, giveBack: false });
  assert.equal(relayed(on), 1);
});

// Filtre par type (décision du 2026-12-02) : Chrome et Edge ne donnent le nom choisi
// qu'après la création ; l'arrière-plan l'attend avant de trier.
const relayed = (bg) => bg.calls.filter((c) => c[0] === "relay").length;
const ONLY_VIDEO = { typeMode: "only", typeCategories: ["video"] };
const NAMELESS = { ...ITEM, url: "https://exemple.org/get.php?id=3" };

test("filtre par type : nom attendu puis trié (Chrome, Edge)", async () => {
  const bg = background({ stored: ONLY_VIDEO });
  const done = bg.created(NAMELESS);
  await settle();
  assert.equal(relayed(bg), 0, "rien avant le nom");
  assert.equal(bg.listening(), 1);
  bg.changed({ id: 8, filename: { current: "/tmp/autre.mkv" } });
  bg.changed({ id: 7, filename: { current: String.raw`C:\Users\moi\Downloads\film.mkv` } });
  await done;
  assert.equal(relayed(bg), 1);
  assert.equal(bg.listening(), 0, "écoute retirée");

  const pdf = background({ stored: ONLY_VIDEO });
  const left = pdf.created(NAMELESS);
  await settle();
  pdf.changed({ id: 7, filename: { current: "/tmp/notice.pdf" } });
  await left;
  assert.equal(relayed(pdf), 0, "type non choisi : laissé au navigateur");
});

test("filtre par type : nom déjà connu, ou jamais venu", async () => {
  // Firefox : le nom est là dès la création, rien n'est attendu.
  const firefox = background({ stored: ONLY_VIDEO });
  await firefox.created({ ...NAMELESS, filename: "/home/moi/film.webm" });
  assert.equal(relayed(firefox), 1);
  assert.ok(!firefox.calls.some((c) => c[0] === "search"));

  // Nom fixé avant que l'écoute ne commence : rendu par `downloads.search`.
  const early = background({ stored: ONLY_VIDEO, found: [{ id: 7, filename: "/tmp/film.mp4", state: "in_progress" }] });
  await early.created(NAMELESS);
  assert.equal(relayed(early), 1);

  // Jamais venu (« Enregistrer sous » ouvert) : le type annoncé par le serveur décide.
  const late = background({ stored: ONLY_VIDEO });
  const done = late.created({ ...NAMELESS, mime: "video/mp4" });
  await settle();
  late.elapse(3000);
  await done;
  assert.equal(relayed(late), 1);
  assert.equal(late.listening(), 0);
});

// Déjà dans la bibliothèque (F-46, étape 8.4c ; décisions de l'utilisateur du 2026-12-04) :
// le téléchargement du navigateur est annulé, l'adresse notée pour la fenêtre de l'icône ;
// « Télécharger quand même » la confie sans vérification, puis l'oublie.
test("déjà dans la bibliothèque : annulé, noté, puis téléchargé quand même ou oublié", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé : gros.iso" };
  const bg = background({ reply: (m) => (m.checkDuplicate ? ALREADY : { ok: true, taskId: "t2" }) });
  await bg.created(ITEM);
  const sent = bg.calls.filter((c) => c[0] === "relay").map((c) => c[1]);
  assert.equal(sent.length, 1);
  assert.equal(sent[0].checkDuplicate, true, "vérification demandée");
  const names = bg.calls.map((c) => c[0]);
  assert.ok(names.includes("cancel") && names.includes("erase"), names.join(" "));
  assert.ok(bg.calls.some((c) => c[0] === "badge" && c[1]?.text === "="), "badge « = »");
  assert.equal(bg.local.already.length, 1);
  assert.equal(bg.local.already[0].url, ITEM.url);
  assert.equal(bg.local.already[0].page, ITEM.referrer);
  const id = bg.local.already[0].id;

  // « Télécharger quand même » : sans vérification, avec les en-têtes de la page ; oublié.
  const plain = (v) => JSON.parse(JSON.stringify(v));
  assert.deepEqual(plain(await bg.message({ type: "force", id }, {})), { ok: true, taskId: "t2" });
  const forced = bg.calls.filter((c) => c[0] === "relay").at(-1)[1];
  assert.equal(forced.url, ITEM.url);
  assert.equal("checkDuplicate" in forced, false);
  assert.equal(forced.headers.Referer, ITEM.referrer);
  assert.notEqual(forced.requestId, id, "nouvelle clé d'idempotence");
  assert.deepEqual(bg.local.already, []);
  assert.equal((await bg.message({ type: "force", id }, {})).code, "GONE");

  // « Oublier », et rien pour une page (seule la fenêtre de l'icône le demande).
  await bg.created({ ...ITEM, id: 8, url: "https://exemple.org/autre.iso" });
  const other = bg.local.already[0].id;
  assert.equal(await bg.message({ type: "forget", id: other }, { tab: { id: 1 } }), undefined);
  assert.equal(bg.local.already.length, 1);
  await bg.message({ type: "forget", id: other }, {});
  assert.deepEqual(bg.local.already, []);
});

// Un refus ordinaire laisse toujours le navigateur télécharger.
test("un autre refus laisse le téléchargement au navigateur", async () => {
  const bg = background({ reply: { ok: false, code: "URL_INVALID", message: "adresse" } });
  await bg.created(ITEM);
  const names = bg.calls.map((c) => c[0]);
  assert.ok(!names.includes("cancel"), names.join(" "));
  assert.equal(bg.local.already, undefined);
});
