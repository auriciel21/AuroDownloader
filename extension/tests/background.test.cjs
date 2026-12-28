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
/// `reply` : réponse du relais, ou fonction du message envoyé qui la rend. `frames` :
/// documents rendus par `chrome.scripting.executeScript` (fonction de l'injection ; sans
/// elle, la page ne se lit pas). `windows` : fenêtres ouvertes (`chrome.windows.getAll`).
function background({
  cancelFails = false,
  stored = {},
  found = [],
  reply = { ok: true, taskId: "t1" },
  tabs = {},
  cookies = [],
  firefox = false,
  frames = null,
  windows = [],
} = {}) {
  const calls = [];
  // Détection des vidéos : requêtes des onglets, onglets, mémoire de session.
  const web = {};
  const tabListeners = {};
  const sessionStore = {};
  // `chrome.storage.local` : gardé en mémoire, relu par `get`.
  const local = {};
  let onCreated;
  let onMessage;
  // Menus contextuels créés, et leur clic.
  const menus = [];
  let onMenu;
  let onCommand;
  let onWindowRemoved;
  let onWindowCreated;
  const changeListeners = new Set();
  const timers = [];
  const note = (name, value) => (...args) => {
    calls.push([name, ...args]);
    return Promise.resolve(value);
  };
  const chrome = {
    runtime: {
      id: "auro",
      getURL: (file) => `chrome-extension://auro/${file}`,
      // Firefox seulement : ouvre les pages de l'extension dans une fenêtre privée.
      ...(firefox ? { getBrowserInfo: () => Promise.resolve({ name: "Firefox" }) } : {}),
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
      session: {
        set: (values) => {
          Object.assign(sessionStore, JSON.parse(JSON.stringify(values)));
          return Promise.resolve();
        },
        get: (key) => Promise.resolve(key in sessionStore ? { [key]: sessionStore[key] } : {}),
        remove: (key) => {
          delete sessionStore[key];
          return Promise.resolve();
        },
      },
    },
    cookies: {
      getAll: (query) => {
        calls.push(["cookies", query]);
        return Promise.resolve(cookies);
      },
    },
    webRequest: {
      OnSendHeadersOptions: { EXTRA_HEADERS: "extraHeaders" },
      onSendHeaders: { addListener: (fn, filter, options) => { web.sent = fn; web.sentOptions = options; } },
      onHeadersReceived: { addListener: (fn) => { web.received = fn; } },
    },
    tabs: {
      get: (id) => (tabs[id] ? Promise.resolve(tabs[id]) : Promise.reject(new Error("pas d'onglet"))),
      query: ({ active } = {}) => Promise.resolve(Object.values(tabs).filter((tab) => !active || tab.active)),
      onUpdated: { addListener: (fn) => { tabListeners.updated = fn; } },
      onRemoved: { addListener: (fn) => { tabListeners.removed = fn; } },
      create: note("tabCreate"),
      sendMessage: note("tabMessage"),
    },
    // Liens de la page ouverte (SPEC 7.30).
    scripting: {
      executeScript: (injection) => {
        calls.push(["script", JSON.parse(JSON.stringify(injection.target)), [...injection.args]]);
        if (!frames) return Promise.reject(new Error("page illisible"));
        return Promise.resolve().then(() => frames(injection));
      },
    },
    commands: { onCommand: { addListener: (fn) => { onCommand = fn; } } },
    // Navigation privée (SPEC 7.31) : fenêtres ouvertes, fermeture d'une fenêtre.
    windows: {
      getAll: () => Promise.resolve(windows),
      onRemoved: { addListener: (fn) => { onWindowRemoved = fn; } },
      onCreated: { addListener: (fn) => { onWindowCreated = fn; } },
    },
    contextMenus: {
      removeAll: (done) => done?.(),
      create: (menu) => menus.push(menu),
      onClicked: { addListener: (fn) => { onMenu = fn; } },
    },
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
    TextEncoder,
  });
  context.globalThis = context;
  vm.runInContext(read("decide.js"), context);
  vm.runInContext(read("sniff.js"), context);
  vm.runInContext(read("archive.js"), context);
  vm.runInContext(read("links.js"), context);
  vm.runInContext(read("background.js"), context);
  /// Message d'un script de contenu ; rend la réponse.
  const message = (msg, sender) =>
    new Promise((resolve) => {
      if (!onMessage(msg, sender, resolve)) resolve(undefined);
    });
  return {
    calls,
    local,
    /// `chrome.storage.session` (mémoire du navigateur).
    session: sessionStore,
    windows,
    /// Fermeture d'une fenêtre annoncée par le navigateur.
    windowClosed: (id) => onWindowRemoved(id),
    /// Ouverture d'une fenêtre annoncée par le navigateur.
    windowOpened: (win) => onWindowCreated(win),
    menus,
    /// Clic sur une entrée du menu contextuel.
    menu: (info, tab) => onMenu(info, tab),
    /// Raccourci du navigateur.
    command: (name, tab) => onCommand(name, tab),
    created: (item) => onCreated(item),
    message,
    /// Changement d'un téléchargement annoncé par le navigateur.
    changed: (delta) => [...changeListeners].forEach((fn) => fn(delta)),
    /// Fait passer les minuteries de ce délai.
    elapse: (ms) => timers.filter((t) => t.ms === ms).forEach((t) => t.fn()),
    listening: () => changeListeners.size,
    /// Une requête d'un onglet : son envoi (avec `Referer`), puis sa réponse.
    request: (details, referer) => {
      if (referer) web.sent({ ...details, requestHeaders: [{ name: "Referer", value: referer }] });
      web.received(details);
    },
    sentOptions: () => web.sentOptions,
    navigated: (tabId, url) => tabListeners.updated(tabId, { url }),
    closed: (tabId) => tabListeners.removed(tabId),
    /// Texte du badge d'un onglet, le dernier posé.
    badge: (tabId) =>
      calls.filter((c) => c[0] === "badge" && c[1]?.tabId === tabId && "text" in c[1]).map((c) => c[1].text).pop(),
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

// Lien expiré (SPEC 7.13 bis) : la page entière, que le navigateur ne dit pas vers un autre
// site ; ni d'une fenêtre privée, ni quand l'option de la page est coupée.
test("la page d'origine part avec le téléchargement", async () => {
  const page = "https://site.org/fichiers?id=4";
  const item = { ...ITEM, url: "https://cdn.exemple.net/a.iso", referrer: "https://site.org/" };
  const tabs = { 1: { id: 1, active: true, url: "about:blank", openerTabId: 2 }, 2: { id: 2, url: `${page}#bas` } };
  const sent = (bg) => bg.calls.filter((c) => c[0] === "relay").at(-1)[1];

  let bg = background({ tabs });
  await bg.created(item);
  assert.equal(sent(bg).pageUrl, page);
  assert.equal(sent(bg).headers.Referer, "https://site.org/", "l'en-tête reste celui du navigateur");

  // Onglet d'un autre site : rien.
  bg = background({ tabs: { 1: { id: 1, active: true, url: "https://banque.example/compte" } } });
  await bg.created(item);
  assert.equal("pageUrl" in sent(bg), false);

  // Actif ailleurs (volet, autre fenêtre) : l'onglet du site annoncé, le plus récent.
  bg = background({
    tabs: {
      1: { id: 1, active: true, url: "https://volet.example/" },
      3: { id: 3, url: "https://site.org/ancienne", lastAccessed: 10 },
      4: { id: 4, url: page, lastAccessed: 20 },
    },
  });
  await bg.created(item);
  assert.equal(sent(bg).pageUrl, page);
  // Sans page annoncée, un onglet en arrière-plan n'est jamais deviné.
  await bg.created({ ...item, id: 9, url: "https://site.org/b.iso", referrer: undefined });
  assert.equal("pageUrl" in sent(bg), false);

  bg = background({ tabs, stored: { sendCookies: false } });
  await bg.created(item);
  assert.equal("pageUrl" in sent(bg), false, "option coupée");

  const hidden = Object.fromEntries(Object.entries(tabs).map(([id, tab]) => [id, { ...tab, incognito: true }]));
  bg = background({ tabs: hidden, stored: { captureIncognito: true } });
  await bg.created({ ...item, incognito: true });
  assert.equal("pageUrl" in sent(bg), false, "fenêtre privée");

  // Menu d'un lien : la page, même quand le lien est dans un de ses cadres.
  bg = background();
  bg.menu({ menuItemId: "auro-download", linkUrl: item.url, pageUrl: page, frameUrl: "https://cadre.example/f" }, { id: 2 });
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(sent(bg).pageUrl, page);
  assert.equal(sent(bg).headers.Referer, "https://cadre.example/");

  // Déjà téléchargé, puis « Télécharger quand même » : la même page.
  bg = background({ tabs, reply: (m) => (m.checkDuplicate ? { ok: false, code: "ALREADY_DOWNLOADED" } : { ok: true }) });
  await bg.created(item);
  await bg.message({ type: "force", id: bg.local.already[0].id }, {});
  assert.equal(sent(bg).pageUrl, page);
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

// Détection des vidéos (décisions de l'utilisateur du 2026-12-08).
const PAGE = "https://cours.example/lecon/3";
const TAB = { id: 3, url: PAGE, title: "Leçon 3", incognito: false };
const response = (url, { type = "xmlhttprequest", mime, status = 200, headers = [], frameId = 0 } = {}) => ({
  requestId: `r-${url}`,
  tabId: 3,
  frameId,
  url,
  type,
  method: "GET",
  statusCode: status,
  responseHeaders: [...(mime ? [{ name: "Content-Type", value: mime }] : []), ...headers],
});

test("les flux d'un onglet sont comptés sur l'icône, leurs variantes et morceaux écartés", async () => {
  const bg = background({ tabs: { 3: TAB } });
  assert.deepEqual([...bg.sentOptions()], ["requestHeaders", "extraHeaders"]);
  bg.request(response("https://cdn.example/v/master.m3u8", { mime: "application/vnd.apple.mpegurl" }), PAGE);
  bg.request(response("https://cdn.example/v/720p.m3u8"), PAGE);
  bg.request(response("https://cdn.example/v/seg-1.ts", { mime: "video/mp2t" }));
  bg.request(response("https://cdn.example/v/frag.mp4", { mime: "video/mp4", headers: [{ name: "Content-Length", value: "9000000" }] }));
  bg.request(
    response("https://media.example/film.mp4", {
      type: "media",
      mime: "video/mp4",
      status: 206,
      headers: [{ name: "Content-Range", value: "bytes 0-1023/52428800" }],
    }),
  );
  // Le même fichier, lu à une autre plage : noté une fois.
  bg.request(response("https://media.example/film.mp4", { type: "media", mime: "video/mp4", status: 206 }));
  await settle();
  await settle();
  assert.equal(bg.badge(3), "2");
  const streams = await bg.message({ type: "streams", tabId: 3 }, {});
  const plain = JSON.parse(JSON.stringify(streams.streams));
  assert.deepEqual(
    plain.map((s) => [s.url, s.kind, s.size, s.referer]),
    [
      ["https://cdn.example/v/master.m3u8", "hls", null, PAGE],
      ["https://media.example/film.mp4", "file", 52428800, null],
    ],
  );
  // Un script de page ne lit pas la liste.
  assert.equal(await bg.message({ type: "streams", tabId: 3 }, { tab: TAB }), undefined);

  // Nouvelle page : les flux d'avant partent.
  bg.navigated(3, "https://cours.example/lecon/4");
  await settle();
  await settle();
  assert.equal(bg.badge(3), "");
  // Une ancre seule ne change pas de page.
  bg.request(response("https://cdn.example/v/master.m3u8", { mime: "application/vnd.apple.mpegurl" }));
  await settle();
  await settle();
  bg.navigated(3, `${PAGE}#t=30`);
  await settle();
  await settle();
  assert.equal(bg.badge(3), "1");
});

test("rien n'est repéré sans l'option, ni en fenêtre privée sans captureIncognito", async () => {
  const hls = response("https://cdn.example/v/master.m3u8");
  const off = background({ tabs: { 3: TAB }, stored: { sniffVideos: false } });
  off.request(hls);
  await settle();
  await settle();
  assert.equal(off.badge(3), undefined);

  const privateTab = { ...TAB, incognito: true };
  const hidden = background({ tabs: { 3: privateTab } });
  hidden.request(hls);
  await settle();
  await settle();
  assert.equal(hidden.badge(3), undefined);

  const allowed = background({ tabs: { 3: privateTab }, stored: { captureIncognito: true } });
  allowed.request(hls);
  await settle();
  await settle();
  assert.equal(allowed.badge(3), "1");
});

test("un flux repéré part avec le Referer envoyé, le navigateur et ses cookies", async () => {
  const bg = background({
    tabs: { 3: TAB },
    cookies: [{ name: "session", value: "abc", path: "/" }],
    reply: (message) => (message.type === "probe" ? { ok: true, title: "master", formats: [] } : { ok: true, taskId: "t9" }),
  });
  const url = "https://cdn.example/v/master.m3u8";
  bg.request(response(url, { mime: "application/vnd.apple.mpegurl" }), PAGE);
  await settle();
  await settle();
  const probe = await bg.message({ type: "probe", pageUrl: url, tabId: 3, stream: true }, {});
  assert.equal(probe.ok, true);
  const added = await bg.message(
    { type: "video", pageUrl: url, tabId: 3, stream: true, format: "bv*+ba/b", title: "Leçon 3" },
    {},
  );
  assert.equal(added.ok, true);
  const sent = bg.calls.filter((c) => c[0] === "relay").map((c) => JSON.parse(JSON.stringify(c[1])));
  const headers = { Referer: PAGE, "User-Agent": "essai", Cookie: "session=abc" };
  assert.deepEqual(sent[0], { type: "probe", pageUrl: url, headers });
  assert.equal(sent[1].type, "video");
  assert.equal(sent[1].title, "Leçon 3");
  assert.deepEqual(sent[1].headers, headers);

  // La vidéo d'une page : ses cookies, sans Referer.
  await bg.message({ type: "probe", pageUrl: PAGE, tabId: 3, stream: false }, {});
  const page = JSON.parse(JSON.stringify(bg.calls.filter((c) => c[0] === "relay").pop()[1]));
  assert.deepEqual(page.headers, { "User-Agent": "essai", Cookie: "session=abc" });

  // Option des cookies coupée : rien de la page.
  const bare = background({ tabs: { 3: TAB }, stored: { sendCookies: false }, cookies: [{ name: "s", value: "1" }] });
  await bare.message({ type: "probe", pageUrl: PAGE, tabId: 3, stream: false }, {});
  const none = JSON.parse(JSON.stringify(bare.calls.filter((c) => c[0] === "relay").pop()[1]));
  assert.deepEqual(none.headers, {});
});

// Listes de lecture et « déjà téléchargé » (SPEC 7.29) : la vidéo de la fenêtre de l'icône et
// Le résultat d'un envoi se voit aussi sur l'onglet actif, dont le badge (nombre de flux
// repérés) passe devant celui de l'icône ; ce nombre revient ensuite (essai réel du 2026-12-24).
test("le résultat d'un envoi passe devant le nombre de flux de l'onglet actif", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const bg = background({
    tabs: { 3: { ...TAB, active: true }, 4: { ...TAB, id: 4 } },
    reply: (m) => (m.checkDuplicate ? ALREADY : { ok: true, taskId: "t9" }),
  });
  bg.request(response("https://cdn.example/v/master.m3u8", { mime: "application/vnd.apple.mpegurl" }), PAGE);
  await settle();
  await settle();
  assert.equal(bg.badge(3), "1");
  await bg.message({ type: "video", pageUrl: PAGE, tabId: 3 }, {});
  await settle();
  assert.equal(bg.badge(3), "=");
  assert.equal(bg.badge(4), undefined, "seulement l'onglet actif");
  bg.elapse(4000);
  await settle();
  assert.equal(bg.badge(3), "1");
  // « Télécharger quand même » depuis « Déjà téléchargés ».
  await bg.message({ type: "force", id: bg.local.already[0].id }, {});
  await settle();
  assert.equal(bg.badge(3), "✓");
});

// du menu passe `checkDuplicate` ; un refus est noté avec ses choix, sans cookies, puis
// téléchargé quand même, ses en-têtes relus.
test("une vidéo déjà téléchargée est notée avec ses choix, puis téléchargée quand même", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const bg = background({
    tabs: { 3: TAB },
    cookies: [{ name: "session", value: "abc", path: "/" }],
    reply: (m) => (m.type === "video" && m.checkDuplicate ? ALREADY : { ok: true, taskId: "t9" }),
  });
  const url = "https://cdn.example/v/master.m3u8";
  bg.request(response(url, { mime: "application/vnd.apple.mpegurl" }), PAGE);
  await settle();
  await settle();
  const sent = () => bg.calls.filter((c) => c[0] === "relay").map((c) => JSON.parse(JSON.stringify(c[1])));

  // Une page demande à savoir si c'est une liste de lecture ; un flux, non.
  await bg.message({ type: "probe", pageUrl: PAGE, tabId: 3, stream: false }, {});
  assert.equal(sent().at(-1).playlist, true);
  await bg.message({ type: "probe", pageUrl: url, tabId: 3, stream: true }, {});
  assert.equal("playlist" in sent().at(-1), false);

  const refused = await bg.message(
    { type: "video", pageUrl: url, tabId: 3, stream: true, format: "ba", subtitles: ["fr"], title: "Leçon 3" },
    {},
  );
  assert.equal(refused.code, "ALREADY_DOWNLOADED");
  assert.equal(sent().at(-1).checkDuplicate, true);
  assert.ok(bg.calls.some((c) => c[0] === "badge" && c[1]?.text === "="), "badge « = »");
  const [entry] = bg.local.already;
  assert.equal(entry.kind, "video");
  assert.equal(entry.url, url);
  assert.deepEqual(entry.video, { format: "ba", subtitles: ["fr"], title: "Leçon 3", stream: true, referer: PAGE, page: PAGE });
  assert.ok(!JSON.stringify(bg.local.already).includes("abc"), "ni cookies ni en-têtes gardés");

  // L'onglet fermé : « Télécharger quand même » garde le Referer noté, relit les cookies.
  bg.closed(3);
  await settle();
  assert.deepEqual(JSON.parse(JSON.stringify(await bg.message({ type: "force", id: entry.id }, {}))), { ok: true, taskId: "t9" });
  const forced = sent().at(-1);
  assert.equal(forced.type, "video");
  assert.equal("checkDuplicate" in forced, false);
  assert.deepEqual([forced.pageUrl, forced.format, forced.subtitles, forced.title], [url, "ba", ["fr"], "Leçon 3"]);
  assert.deepEqual(forced.headers, { Referer: PAGE, "User-Agent": "essai", Cookie: "session=abc" });
  assert.deepEqual(bg.local.already, []);

  // « Meilleure qualité » du menu : vérifiée aussi.
  bg.menu({ menuItemId: "auro-video", pageUrl: PAGE }, TAB);
  for (let i = 0; i < 5; i++) await settle();
  assert.equal(sent().at(-1).checkDuplicate, true);
  assert.equal(bg.local.already[0].url, PAGE);
  assert.equal(bg.local.already[0].video.stream, false);
});

test("un onglet fermé oublie ses flux", async () => {
  const bg = background({ tabs: { 3: TAB } });
  bg.request(response("https://cdn.example/v/master.m3u8"));
  await settle();
  await settle();
  assert.equal(bg.badge(3), "1");
  bg.closed(3);
  await settle();
  const streams = await bg.message({ type: "streams", tabId: 3 }, {});
  assert.equal(streams.streams.length, 0);
});

// Contenu d'une archive (SPEC §7.25, étape 5c) : entrée du menu, page `archive.html`, lecture
// et téléchargement par le relais avec les en-têtes de la page du lien.
const ARCHIVE_URL = "https://exemple.org/pub/sources.zip?v=2";
const ARCHIVE_TAB = { id: 4, index: 2, windowId: 9, incognito: false, url: PAGE };
const FROM_PAGE = { id: "auro", url: "chrome-extension://auro/archive.html?id=x", tab: { id: 5 } };

/// Clique « Voir le contenu de l'archive » et rend la clé portée par la page ouverte.
async function openArchivePage(bg, tab = ARCHIVE_TAB) {
  bg.menu({ menuItemId: "auro-archive", linkUrl: ARCHIVE_URL, pageUrl: PAGE }, tab);
  await settle();
  await settle();
  const created = bg.calls.filter((c) => c[0] === "tabCreate").pop()?.[1];
  return created ? { created, id: new URL(created.url).searchParams.get("id") } : null;
}

test("l'entrée du menu ne vise que les liens d'archive", () => {
  const bg = background();
  const menu = bg.menus.find((m) => m.id === "auro-archive");
  assert.deepEqual([...menu.contexts], ["link"]);
  assert.ok(menu.targetUrlPatterns.includes("*://*/*.zip"));
  assert.ok(menu.targetUrlPatterns.includes("*://*/*.ZIP?*"));
});

test("le contenu d'une archive s'ouvre à côté du lien et se lit avec les en-têtes de sa page", async () => {
  const listing = { ok: true, format: "zip", entryCount: 1, entries: [{ path: "a.txt", size: 1 }] };
  const bg = background({
    cookies: [{ name: "session", value: "abc", path: "/" }],
    reply: (message) => (message.type === "archive" ? listing : { ok: true, taskId: "t9" }),
  });
  const { created, id } = await openArchivePage(bg);
  assert.equal(created.windowId, 9);
  assert.equal(created.index, 3);
  assert.equal(created.openerTabId, 4);
  assert.ok(created.url.startsWith("chrome-extension://auro/archive.html?id=archive-"));
  assert.ok(!created.url.includes("exemple.org"), "l'adresse du lien n'est pas dans celle de la page");

  const got = await bg.message({ type: "archiveList", id }, FROM_PAGE);
  assert.equal(got.ok, true);
  assert.equal(got.url, ARCHIVE_URL);
  assert.equal(got.entryCount, 1);
  const sent = JSON.parse(JSON.stringify(bg.calls.filter((c) => c[0] === "relay").pop()[1]));
  assert.deepEqual(sent, {
    type: "archive",
    url: ARCHIVE_URL,
    // Lien vers un autre site : l'origine de la page seule, comme le navigateur.
    headers: { Referer: "https://cours.example/", "User-Agent": "essai", Cookie: "session=abc" },
  });

  // Un script de contenu (une page web) n'y a pas accès, même avec la bonne clé.
  assert.equal(await bg.message({ type: "archiveList", id }, { id: "auro", url: PAGE, tab: { id: 4 } }), undefined);
  // Clé inconnue : demande oubliée.
  assert.equal((await bg.message({ type: "archiveList", id: "autre" }, FROM_PAGE)).code, "GONE");

  // « Télécharger avec AuroDownloader » : le chemin du menu, une clé neuve à chaque clic.
  const first = await bg.message({ type: "archiveDownload", id }, FROM_PAGE);
  const second = await bg.message({ type: "archiveDownload", id }, FROM_PAGE);
  assert.equal(first.ok, true);
  assert.equal(second.ok, true);
  const adds = bg.calls.filter((c) => c[0] === "relay" && c[1].type === "add").map((c) => JSON.parse(JSON.stringify(c[1])));
  assert.equal(adds.length, 2);
  assert.equal(adds[0].url, ARCHIVE_URL);
  assert.equal(adds[0].checkDuplicate, true);
  assert.deepEqual(adds[0].headers, { Referer: "https://cours.example/", "User-Agent": "essai", Cookie: "session=abc" });
  assert.notEqual(adds[0].requestId, adds[1].requestId);
});

test("un lien d'archive d'un onglet privé n'ouvre rien sous Chrome et Edge", async () => {
  const bg = background();
  const opened = await openArchivePage(bg, { ...ARCHIVE_TAB, incognito: true });
  assert.equal(opened, null, "aucune page ouverte");
  const told = bg.calls.find((c) => c[0] === "tabMessage");
  assert.deepEqual(JSON.parse(JSON.stringify(told.slice(1))), [4, { type: "archivePrivate" }, { frameId: 0 }]);
  assert.ok(bg.calls.some((c) => c[0] === "badge" && c[1].text === "!"));
  assert.equal(JSON.parse(JSON.stringify(bg.calls.filter((c) => c[0] === "store"))).length, 0);
});

test("sous Firefox, un lien d'archive privé s'ouvre dans sa fenêtre privée, avec ses cookies", async () => {
  const bg = background({ firefox: true });
  const { created, id } = await openArchivePage(bg, { ...ARCHIVE_TAB, incognito: true, cookieStoreId: "firefox-private" });
  assert.equal(created.windowId, 9);
  assert.equal(bg.calls.filter((c) => c[0] === "tabMessage").length, 0);
  await bg.message({ type: "archiveList", id }, FROM_PAGE);
  assert.ok(bg.calls.some((c) => c[0] === "relay" && c[1].type === "archive"));
  const query = bg.calls.filter((c) => c[0] === "cookies").pop()[1];
  assert.deepEqual(JSON.parse(JSON.stringify(query)), { url: ARCHIVE_URL, storeId: "firefox-private" });
});

// Liens de la page ouverte (SPEC 7.30) : la page et ses cadres lus par `executeScript`,
// envoyés au relais sans cookies ; menus, raccourci, fenêtre de l'icône.
const PAGE_TAB = { id: 4, url: "https://exemple.org/liste", title: "Liste", active: true };
const pageFrames = (injection) => {
  if (injection.target.frameIds?.[0] === 2) {
    return [{ frameId: 2, result: { url: "https://cadre.exemple/", title: "", html: "<a href=sel.zip>s</a>" } }];
  }
  return [
    { frameId: 2, result: { url: "https://cadre.exemple/", title: "", html: "<a href=c.zip>c</a>" } },
    { frameId: 0, result: { url: "https://exemple.org/liste", title: "Liste", html: "<a href=a.zip>a</a>" } },
  ];
};
const sentLinks = (bg) => bg.calls.filter((c) => c[0] === "relay" && c[1].type === "links").map((c) => JSON.parse(JSON.stringify(c[1])));

test("les menus des liens : la page et la sélection, pages web seulement", () => {
  const bg = background();
  const page = bg.menus.find((m) => m.id === "auro-links-page");
  const selection = bg.menus.find((m) => m.id === "auro-links-selection");
  assert.deepEqual([...page.contexts], ["page", "frame"]);
  assert.deepEqual([...selection.contexts], ["selection"]);
  for (const menu of [page, selection]) assert.deepEqual([...menu.documentUrlPatterns], ["http://*/*", "https://*/*"]);
});

test("le menu de la page envoie la page et ses cadres, sans cookies ; ✓ si l'application les reçoit", async () => {
  const bg = background({
    frames: pageFrames,
    tabs: { 4: PAGE_TAB },
    reply: { ok: true, count: 2, cut: false, app: "listening" },
  });
  bg.menu({ menuItemId: "auro-links-page", pageUrl: PAGE_TAB.url, frameId: 0 }, PAGE_TAB);
  await settle();
  await settle();
  const script = bg.calls.find((c) => c[0] === "script");
  assert.deepEqual(script[1], { tabId: 4, allFrames: true });
  assert.deepEqual([...script[2]], [false]);
  const [message] = sentLinks(bg);
  assert.equal(message.pageUrl, "https://exemple.org/liste");
  assert.equal(message.title, "Liste");
  assert.equal(message.selection, false);
  assert.equal(message.userAgent, "essai");
  assert.equal(message.cut, false);
  assert.deepEqual(message.documents.map((d) => d.url), ["https://exemple.org/liste", "https://cadre.exemple/"]);
  assert.ok(!("headers" in message), "jamais d'en-têtes ni de cookies");
  assert.equal(bg.calls.filter((c) => c[0] === "cookies").length, 0);
  assert.equal(bg.badge(4), "✓");
  assert.equal(bg.local.last.ok, true);
});

test("le menu de la sélection ne lit que son cadre", async () => {
  const bg = background({ frames: pageFrames, tabs: { 4: PAGE_TAB }, reply: { ok: true, count: 1, cut: false, app: "started" } });
  bg.menu({ menuItemId: "auro-links-selection", pageUrl: PAGE_TAB.url, frameId: 2, selectionText: "s" }, PAGE_TAB);
  await settle();
  await settle();
  const script = bg.calls.find((c) => c[0] === "script");
  assert.deepEqual(script[1], { tabId: 4, frameIds: [2] });
  assert.deepEqual([...script[2]], [true]);
  const [message] = sentLinks(bg);
  assert.equal(message.selection, true);
  assert.equal(message.pageUrl, "https://exemple.org/liste");
  assert.deepEqual(message.documents.map((d) => d.url), ["https://cadre.exemple/"]);
  assert.equal(bg.badge(4), "✓");
});

test("un cadre illisible : la page seule ; une page illisible : « ! » et rien n'est envoyé", async () => {
  const fallback = background({
    tabs: { 4: PAGE_TAB },
    frames: (injection) => {
      if (injection.target.allFrames) throw new Error("cadre refusé");
      return [{ frameId: 0, result: { url: PAGE_TAB.url, title: "Liste", html: "<a href=a.zip>a</a>" } }];
    },
    reply: { ok: true, count: 1, cut: false, app: "listening" },
  });
  fallback.menu({ menuItemId: "auro-links-page" }, PAGE_TAB);
  for (let i = 0; i < 4; i++) await settle();
  assert.deepEqual(fallback.calls.filter((c) => c[0] === "script").map((c) => c[1]), [
    { tabId: 4, allFrames: true },
    { tabId: 4, frameIds: [0] },
  ]);
  assert.equal(sentLinks(fallback).length, 1);

  const unreadable = background({ tabs: { 4: PAGE_TAB } });
  unreadable.menu({ menuItemId: "auro-links-page" }, PAGE_TAB);
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(sentLinks(unreadable).length, 0);
  assert.equal(unreadable.badge(4), "!");
  assert.equal(unreadable.local.last.code, "PAGE_UNREADABLE");

  const browserPage = background({ frames: pageFrames, tabs: { 5: { id: 5, url: "about:addons", active: true } } });
  browserPage.menu({ menuItemId: "auro-links-page" }, { id: 5, url: "about:addons" });
  await settle();
  assert.equal(browserPage.calls.filter((c) => c[0] === "script").length, 0);
  assert.equal(sentLinks(browserPage).length, 0);
});

test("application introuvable, ou aucun lien : « ! » et le dernier résultat le dit", async () => {
  const missing = background({ frames: pageFrames, tabs: { 4: PAGE_TAB }, reply: { ok: true, count: 2, cut: false, app: "missing" } });
  missing.menu({ menuItemId: "auro-links-page" }, PAGE_TAB);
  for (let i = 0; i < 3; i++) await settle();
  assert.equal(missing.badge(4), "!");
  assert.equal(missing.local.last.code, "APP_MISSING");

  const none = background({ frames: pageFrames, tabs: { 4: PAGE_TAB }, reply: { ok: true, count: 0, cut: false } });
  none.menu({ menuItemId: "auro-links-page" }, PAGE_TAB);
  for (let i = 0; i < 3; i++) await settle();
  assert.equal(none.badge(4), "!");
  assert.equal(none.local.last.code, "NO_LINKS");
});

test("le raccourci et la fenêtre de l'icône envoient la page de l'onglet", async () => {
  const bg = background({ frames: pageFrames, tabs: { 4: PAGE_TAB }, reply: { ok: true, count: 2, cut: false, app: "listening" } });
  bg.command("autre", PAGE_TAB);
  bg.command("auro-links", undefined);
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(sentLinks(bg).length, 1, "onglet actif quand le navigateur ne le donne pas");
  const reply = await bg.message({ type: "links", tabId: 4 }, {});
  assert.deepEqual({ ...reply }, { ok: true, count: 2, cut: false, app: "listening" });
  assert.equal(sentLinks(bg).length, 2);
  // Un script de contenu n'envoie rien.
  assert.equal(await bg.message({ type: "links", tabId: 4 }, { tab: { id: 4 } }), undefined);
  assert.equal(sentLinks(bg).length, 2);
});

test("un envoi d'un onglet privé est montré sur l'icône, jamais noté", async () => {
  const privateTab = { ...PAGE_TAB, incognito: true };
  const bg = background({ frames: pageFrames, tabs: { 4: privateTab }, reply: { ok: true, count: 2, cut: false, app: "listening" } });
  bg.menu({ menuItemId: "auro-links-page" }, privateTab);
  for (let i = 0; i < 3; i++) await settle();
  assert.equal(sentLinks(bg).length, 1);
  assert.equal(bg.badge(4), "✓");
  assert.equal(bg.local.last, undefined, "rien d'une page privée sur le disque");
  assert.equal(bg.calls.filter((c) => c[0] === "store").length, 0);
});

// Navigation privée (SPEC 7.31, décision de l'utilisateur du 2026-12-24 : en mémoire
// seulement) : ni « dernier envoi » ni adresse notée sur le disque ; une adresse déjà
// téléchargée gardée dans `chrome.storage.session`, montrée seulement dans une fenêtre privée.
const stores = (bg) => bg.calls.filter((c) => c[0] === "store").length;
const plainOf = (v) => JSON.parse(JSON.stringify(v));

test("une fenêtre privée ne laisse rien sur le disque : capté, lien magnet, menu, torrent", async () => {
  const bg = background({ stored: { captureIncognito: true } });
  await bg.created({ ...ITEM, incognito: true });
  assert.equal(bg.calls.filter((c) => c[0] === "relay").length, 1, "confié");
  assert.ok(bg.calls.some((c) => c[0] === "badge" && c[1]?.text === "✓"), "badge « ✓ »");
  const magnet = { type: "magnet", url: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567" };
  assert.equal((await bg.message(magnet, { tab: { id: 2, incognito: true } })).ok, true);
  bg.menu({ menuItemId: "auro-download", linkUrl: "https://exemple.org/b.zip", pageUrl: PAGE }, { id: 2, incognito: true });
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(bg.calls.filter((c) => c[0] === "relay").length, 3);
  // `.torrent` illisible (pas de `fetch` ici) : « ! », rendu au navigateur, rien de noté.
  await bg.created({ ...ITEM, id: 9, url: "https://exemple.org/f.torrent", filename: "f.torrent", incognito: true });
  assert.ok(bg.calls.some((c) => c[0] === "resume"), "rendu au navigateur");
  assert.equal(stores(bg), 0, "rien sur le disque");
  assert.equal(bg.local.last, undefined);

  // Une fenêtre ordinaire note toujours le dernier envoi.
  await bg.created({ ...ITEM, id: 10, url: "https://exemple.org/c.iso" });
  assert.equal(bg.local.last.url, "https://exemple.org/c.iso");
});

test("déjà téléchargé en fenêtre privée : gardé en mémoire, montré dans une fenêtre privée seulement", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const bg = background({
    stored: { captureIncognito: true },
    reply: (m) => (m.checkDuplicate ? ALREADY : { ok: true, taskId: "t3" }),
    windows: [{ id: 2, incognito: true }],
  });
  await bg.created({ ...ITEM, url: "https://exemple.org/ordinaire.iso" });
  await bg.created({ ...ITEM, id: 8, incognito: true });
  assert.equal(bg.local.already.length, 1, "seule l'adresse ordinaire sur le disque");
  assert.equal(bg.local.already[0].url, "https://exemple.org/ordinaire.iso");
  const [kept] = bg.session.alreadyPrivate;
  assert.equal(kept.url, ITEM.url);
  assert.equal(kept.private, true);

  // Fenêtre de l'icône : l'adresse privée seulement dans une fenêtre privée ; un script de
  // contenu ne lit rien.
  const ordinary = await bg.message({ type: "already", incognito: false }, {});
  assert.deepEqual(plainOf(ordinary.items).map((e) => e.url), ["https://exemple.org/ordinaire.iso"]);
  const inPrivate = await bg.message({ type: "already", incognito: true }, {});
  assert.deepEqual(plainOf(inPrivate.items).map((e) => e.url).sort(), [ITEM.url, "https://exemple.org/ordinaire.iso"].sort());
  assert.equal(await bg.message({ type: "already", incognito: true }, { tab: { id: 1 } }), undefined);

  // « Télécharger quand même » : sans vérification, avec la page ; toujours rien sur le disque.
  const before = stores(bg);
  assert.deepEqual(plainOf(await bg.message({ type: "force", id: kept.id }, {})), { ok: true, taskId: "t3" });
  const forced = bg.calls.filter((c) => c[0] === "relay").at(-1)[1];
  assert.equal("checkDuplicate" in forced, false);
  assert.equal(forced.headers.Referer, ITEM.referrer);
  assert.equal(stores(bg), before, "ni dernier envoi ni liste réécrite");
  assert.deepEqual(bg.session.alreadyPrivate, []);
  assert.equal(bg.local.already.length, 1);

  // « Oublier » une adresse privée.
  await bg.created({ ...ITEM, id: 11, url: "https://exemple.org/p2.iso", incognito: true });
  const other = bg.session.alreadyPrivate[0].id;
  await bg.message({ type: "forget", id: other }, {});
  assert.deepEqual(bg.session.alreadyPrivate, []);
  assert.equal(stores(bg), before);
});

test("une vidéo d'un onglet privé déjà téléchargée est gardée en mémoire, jamais sur le disque", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const privateTab = { ...TAB, incognito: true };
  const bg = background({
    tabs: { 3: privateTab },
    reply: (m) => (m.type === "video" && m.checkDuplicate ? ALREADY : { ok: true, taskId: "t4" }),
    windows: [{ id: 2, incognito: true }],
  });
  const refused = await bg.message({ type: "video", pageUrl: PAGE, tabId: 3, format: "bv*+ba/b" }, {});
  assert.equal(refused.code, "ALREADY_DOWNLOADED");
  const [entry] = bg.session.alreadyPrivate;
  assert.equal(entry.kind, "video");
  assert.equal(entry.private, true);
  assert.equal(bg.local.already, undefined);
  bg.closed(3);
  await settle();
  assert.equal((await bg.message({ type: "force", id: entry.id }, {})).ok, true);
  assert.equal("checkDuplicate" in bg.calls.filter((c) => c[0] === "relay").at(-1)[1], false);
  assert.deepEqual(bg.session.alreadyPrivate, []);
  // Le menu « meilleure qualité » d'un onglet privé : pareil.
  bg.menu({ menuItemId: "auro-video", pageUrl: PAGE }, privateTab);
  for (let i = 0; i < 5; i++) await settle();
  assert.equal(bg.session.alreadyPrivate.length, 1);
  assert.equal(stores(bg), 0);
});

test("sous Firefox, une archive d'une fenêtre privée se télécharge sans rien noter sur le disque", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  let refuse = false;
  const bg = background({ firefox: true, reply: () => (refuse ? ALREADY : { ok: true, taskId: "t5" }) });
  const { id } = await openArchivePage(bg, { ...ARCHIVE_TAB, incognito: true, cookieStoreId: "firefox-private" });
  assert.equal((await bg.message({ type: "archiveDownload", id }, FROM_PAGE)).ok, true);
  refuse = true;
  await bg.message({ type: "archiveDownload", id }, FROM_PAGE);
  assert.equal(bg.session.alreadyPrivate.length, 1);
  assert.equal(stores(bg), 0);
});

test("la dernière fenêtre privée fermée emporte les adresses notées depuis elle", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const windows = [{ id: 1, incognito: false }, { id: 2, incognito: true }, { id: 3, incognito: true }];
  const bg = background({ stored: { captureIncognito: true }, reply: ALREADY, windows });
  await bg.created({ ...ITEM, incognito: true });
  await bg.created({ ...ITEM, id: 8, url: "https://exemple.org/ordinaire.iso" });
  windows.splice(2, 1);
  bg.windowClosed(3);
  for (let i = 0; i < 3; i++) await settle();
  assert.equal(bg.session.alreadyPrivate.length, 1, "une fenêtre privée reste ouverte");
  windows.splice(1, 1);
  bg.windowClosed(2);
  for (let i = 0; i < 3; i++) await settle();
  assert.deepEqual(bg.session.alreadyPrivate, []);
  assert.equal(bg.local.already.length, 1, "l'adresse ordinaire reste");
});

// Essai 62 sous Edge (2026-12-24) : la fermeture de la dernière fenêtre InPrivate n'est pas
// toujours annoncée ; une nouvelle session privée ne montre pas les adresses de l'ancienne.
test("une nouvelle session privée ne montre pas les adresses de l'ancienne, même sans annonce", async () => {
  const ALREADY = { ok: false, code: "ALREADY_DOWNLOADED", message: "déjà téléchargé" };
  const windows = [{ id: 1, incognito: false }, { id: 2, incognito: true }];
  const bg = background({ stored: { captureIncognito: true }, reply: ALREADY, windows });
  await bg.created({ ...ITEM, incognito: true });
  const shown = async () => plainOf((await bg.message({ type: "already", incognito: true }, {})).items).map((e) => e.url);
  assert.deepEqual(await shown(), [ITEM.url]);

  // Une seconde fenêtre privée annoncée, la première fermée sans annonce : même session.
  windows.push({ id: 3, incognito: true });
  bg.windowOpened({ id: 3, incognito: true });
  for (let i = 0; i < 3; i++) await settle();
  windows.splice(1, 1);
  assert.deepEqual(await shown(), [ITEM.url]);

  // Toutes fermées puis une nouvelle ouverte, rien d'annoncé : session nouvelle, oubliées.
  windows.splice(1, 1, { id: 7, incognito: true });
  assert.deepEqual(await shown(), []);
  assert.deepEqual(bg.session.alreadyPrivate, []);
  // Ce qui se note ensuite appartient à la nouvelle session.
  await bg.created({ ...ITEM, id: 12, url: "https://exemple.org/neuf.iso", incognito: true });
  assert.deepEqual(await shown(), ["https://exemple.org/neuf.iso"]);
});
