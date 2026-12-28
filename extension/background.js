// Arrière-plan de l'extension (SPEC 4.5, F-37) : service worker sous Chrome et Edge,
// page d'arrière-plan sous Firefox. Capte les téléchargements selon les réglages
// (`decide.js`) et les confie à AuroDownloader par le relais de messagerie native
// (`auro-relay`). Le téléchargement du navigateur n'est annulé qu'une fois l'ajout
// accepté : si le relais manque ou refuse, le navigateur continue seul ; sauf un fichier
// déjà dans la bibliothèque (F-46, étape 8.4c), annulé et noté pour la fenêtre de l'icône.
// Étape 5d : liens magnet (`content.js`), fichiers `.torrent` lus par l'extension, vidéo
// d'une page (fenêtre `popup.html`, menu contextuel). Détection des vidéos (décisions du
// 2026-12-08) : flux vus dans les requêtes des onglets (`sniff.js`), comptés sur l'icône et
// proposés par sa fenêtre ; toute vidéo part avec les en-têtes de sa page.
// Contenu d'une archive (SPEC §7.25, étape 5c) : entrée du menu sur un lien d'archive, page
// `archive.html` dans un nouvel onglet, lecture par le relais (message `archive`).
// Liens de la page ouverte (SPEC §7.30, phase 10, étape 5) : menus de la page et de la
// sélection, bouton de la fenêtre de l'icône, raccourci ; HTML de la page et de ses cadres lu
// par `chrome.scripting` (`links.js`), envoyé au relais (message `links`), jamais de cookies.
if (typeof importScripts === "function" && !globalThis.AuroDecide) importScripts("decide.js");
if (typeof importScripts === "function" && !globalThis.AuroSniff) importScripts("sniff.js");
if (typeof importScripts === "function" && !globalThis.AuroArchive) importScripts("archive.js");
if (typeof importScripts === "function" && !globalThis.AuroLinks) importScripts("links.js");

const {
  decide,
  settings,
  requestId,
  pageHeaders,
  webPage,
  originPage,
  cookieStore,
  isMagnet,
  givesBackMagnet,
  torrentProblem,
  toBase64,
  MAX_TORRENT_BYTES,
} = globalThis.AuroDecide;
const { streamKind, addStream, shown, pageChanged, streamHeaders } = globalThis.AuroSniff;
const { archiveUrlPatterns } = globalThis.AuroArchive;
const { collect, frameDocuments, fitMessage, linksOutcome } = globalThis.AuroLinks;
const HOST = "org.aurodownloader.relay";
const t = (key, ...subs) => chrome.i18n.getMessage(key, subs) || key;
const freshKey = (kind) => `${kind}-${Date.now()}-${Math.random().toString(36).slice(2)}`;

/// Dernier clic avec Alt dans une page (`content.js`).
let altClickAt = 0;

/// Adresses captées refusées parce qu'elles sont déjà dans la bibliothèque (F-46, SPEC §7.23,
/// étape 8.4c) : gardées pour la fenêtre de l'icône, qui propose « Télécharger quand même ».
/// Les plus récentes seulement ; ni cookies ni en-têtes (relus au moment de l'envoi). Une
/// vidéo (SPEC §7.29) : `kind: "video"`, sa page, et `video` (qualité, sous-titres, titre,
/// flux repéré, page et `Referer` d'un flux).
/// Envoi d'une fenêtre privée (SPEC §7.31) : noté `private`, gardé en mémoire seulement
/// (`chrome.storage.session`, sinon la mémoire de l'arrière-plan), montré seulement dans la
/// fenêtre de l'icône d'une fenêtre privée, oublié avec la session privée (`privateSession`).
const MAX_ALREADY = 10;
const memoryPrivateAlready = [];
const memoryPrivateWindows = [];

async function savedAlready() {
  const { already = [] } = await chrome.storage.local.get("already").catch(() => ({}));
  return Array.isArray(already) ? already : [];
}

async function privateAlready() {
  if (!chrome.storage.session) return memoryPrivateAlready;
  const { alreadyPrivate = [] } = await chrome.storage.session.get("alreadyPrivate").catch(() => ({}));
  return Array.isArray(alreadyPrivate) ? alreadyPrivate : [];
}

async function savePrivateAlready(kept) {
  if (!chrome.storage.session) memoryPrivateAlready.splice(0, memoryPrivateAlready.length, ...kept);
  else await chrome.storage.session.set({ alreadyPrivate: kept }).catch(() => {});
}

/// Les adresses notées, les plus récentes d'abord ; celles d'une fenêtre privée seulement si
/// `incognito` (fenêtre de l'icône d'une fenêtre privée, ou recherche par clé).
async function alreadyList({ incognito = false } = {}) {
  const saved = await savedAlready();
  if (!incognito) return saved;
  await privateSession();
  return [...(await privateAlready()), ...saved].sort((a, b) => (b.at ?? 0) - (a.at ?? 0));
}

async function rememberAlready(entry, privately = false) {
  if (privately) {
    await privateSession();
    const noted = { ...entry, private: true };
    await savePrivateAlready([noted, ...(await privateAlready()).filter((e) => e.url !== entry.url)].slice(0, MAX_ALREADY));
    return;
  }
  const kept = [entry, ...(await savedAlready()).filter((e) => e.url !== entry.url)].slice(0, MAX_ALREADY);
  await chrome.storage.local.set({ already: kept }).catch(() => {});
}

async function forgetAlready(id) {
  const shown = await privateAlready();
  const unseen = shown.filter((e) => e.id !== id);
  if (unseen.length !== shown.length) await savePrivateAlready(unseen);
  const saved = await savedAlready();
  const kept = saved.filter((e) => e.id !== id);
  if (kept.length !== saved.length) await chrome.storage.local.set({ already: kept }).catch(() => {});
}

async function knownPrivateWindows() {
  if (!chrome.storage.session) return memoryPrivateWindows;
  const { privateWindows = [] } = await chrome.storage.session.get("privateWindows").catch(() => ({}));
  return Array.isArray(privateWindows) ? privateWindows : [];
}

async function saveKnownPrivateWindows(ids) {
  if (!chrome.storage.session) memoryPrivateWindows.splice(0, memoryPrivateWindows.length, ...ids);
  else await chrome.storage.session.set({ privateWindows: ids }).catch(() => {});
}

/// Session privée : les fenêtres privées vues depuis son début. Plus aucune fenêtre privée
/// ouverte, ou aucune de celles qu'on connaît (session refaite entre deux regards) : la
/// session est finie, ses adresses notées partent. Edge ne signale pas toujours la fermeture
/// de sa dernière fenêtre InPrivate (`windows.onRemoved`, essai 62 du 2026-12-24) : regardé
/// aussi à chaque lecture et à chaque adresse notée. Dans le doute, oubliées plus tôt.
async function privateSession() {
  const windows = await Promise.resolve(chrome.windows?.getAll?.()).catch(() => null);
  if (!Array.isArray(windows)) return;
  const open = windows.filter((w) => w.incognito).map((w) => w.id);
  const known = await knownPrivateWindows();
  const ended = open.length === 0 || (known.length > 0 && !open.some((id) => known.includes(id)));
  if (ended && (await privateAlready()).length) await savePrivateAlready([]);
  const next = ended ? open : [...new Set([...known, ...open])];
  if (next.length !== known.length || next.some((id, i) => id !== known[i])) await saveKnownPrivateWindows(next);
}

/// Attente du nom choisi par le navigateur, pour le filtre par type.
const NAME_WAIT_MS = 3000;

/// Le téléchargement avec le nom que le navigateur lui a choisi : Chrome et Edge ne le
/// fixent qu'après l'avoir créé (Firefox le donne d'emblée). Attendu `NAME_WAIT_MS` au
/// plus (boîte « Enregistrer sous » restée ouverte…) ; sinon l'élément tel quel, et le
/// filtre se contente de l'adresse et du type annoncé.
function named(item) {
  return new Promise((resolve) => {
    let done = false;
    let timer = 0;
    const finish = (found) => {
      if (done) return;
      done = true;
      chrome.downloads.onChanged.removeListener(listen);
      clearTimeout(timer);
      resolve(found);
    };
    function listen(delta) {
      if (delta.id === item.id && delta.filename?.current) finish({ ...item, filename: delta.filename.current });
    }
    chrome.downloads.onChanged.addListener(listen);
    timer = setTimeout(() => finish(item), NAME_WAIT_MS);
    chrome.downloads.search({ id: item.id }).then(
      ([found]) => { if (found?.filename) finish({ ...item, ...found }); },
      () => {},
    );
  });
}

/// Badge de l'icône, quelques secondes : « ✓ » envoyé, « = » déjà téléchargé, « ! » refusé.
/// Aussi sur l'onglet actif, d'où part l'envoi : le badge propre à l'onglet (nombre de ses flux
/// repérés) passe devant celui de l'icône et le cachait (essai réel du 2026-12-24) ; ce nombre
/// revient ensuite.
function flash(text, color) {
  chrome.action.setBadgeBackgroundColor({ color }).catch(() => {});
  chrome.action.setBadgeText({ text }).catch(() => {});
  setTimeout(() => chrome.action.setBadgeText({ text: "" }).catch(() => {}), 4000);
  Promise.resolve(chrome.tabs.query?.({ active: true, lastFocusedWindow: true }))
    .then((found) => {
      const tabId = found?.[0]?.id;
      if (tabId == null) return;
      chrome.action.setBadgeBackgroundColor({ tabId, color }).catch(() => {});
      chrome.action.setBadgeText({ tabId, text }).catch(() => {});
      setTimeout(() => tabStreams(tabId).then((streams) => streamBadge(tabId, streams)), 4000);
    })
    .catch(() => {});
}

/// Envoie au relais ; un relais absent ou en panne donne une réponse de refus.
async function relay(message) {
  try {
    return await chrome.runtime.sendNativeMessage(HOST, message);
  } catch (e) {
    return { ok: false, code: "RELAY_MISSING", message: String(e?.message ?? e) };
  }
}

/// Garde le résultat du dernier envoi, que les options affichent.
function remember(url, reply) {
  const last = { at: Date.now(), url, ok: reply?.ok === true, code: reply?.code ?? "", message: reply?.message ?? "" };
  chrome.storage.local.set({ last }).catch(() => {});
}

/// Envoie une demande d'ajout au relais, note le résultat et le montre sur l'icône ;
/// rend la réponse. Envoi d'une fenêtre privée (`privately`) : montré seulement, jamais noté
/// (SPEC §7.31).
async function submit(message, shown, privately = false) {
  const reply = await relay(message);
  if (!privately) remember(shown, reply);
  if (reply?.ok) flash("✓", "#2b6cb0");
  // Déjà dans la bibliothèque (F-46) : rien de cassé, la fenêtre de l'icône le dit.
  else if (reply?.code === "ALREADY_DOWNLOADED") flash("=", "#2f6f4f");
  else flash("!", "#b45309");
  return reply;
}

/// Cookies que le navigateur enverrait à `url`, dans le magasin `storeId` ; aucun si
/// l'accès aux sites n'est pas accordé (Firefox le demande à part).
async function cookiesFor(url, storeId) {
  if (!chrome.cookies) return [];
  const query = storeId ? { url, storeId } : { url };
  try {
    return await chrome.cookies.getAll(query);
  } catch {
    // Firefox, isolation par site activée : le domaine de premier niveau est exigé.
    try {
      return await chrome.cookies.getAll({ ...query, firstPartyDomain: null });
    } catch {
      return [];
    }
  }
}

/// Confie une adresse à AuroDownloader, avec les en-têtes de sa page ; rend la réponse du
/// relais. Un lien magnet part seul : ni cookies ni page pour un torrent. La bibliothèque est
/// vérifiée (`checkDuplicate`, F-46), sauf `force` (« Télécharger quand même ») ; une adresse
/// qui y est déjà est notée pour la fenêtre de l'icône. `privately` : envoi d'une fenêtre
/// privée, rien sur le disque (SPEC §7.31). `origin` : page où retrouver un lien neuf (SPEC
/// §7.13 bis), transmise avec l'option des cookies et de la page, jamais d'une fenêtre privée.
async function hand(url, key, { page, origin, storeId, force = false, privately = false } = {}) {
  const check = force ? {} : { checkDuplicate: true };
  let reply;
  if (isMagnet(url)) {
    reply = await submit({ type: "add", url, requestId: key, ...check }, url, privately);
  } else {
    const stored = await chrome.storage.sync.get(null).catch(() => ({}));
    const headers = pageHeaders(stored, {
      url,
      page,
      userAgent: navigator.userAgent,
      cookies: await cookiesFor(url, storeId),
    });
    const from = privately || !settings(stored).sendCookies ? null : webPage(origin);
    const pageUrl = from ? { pageUrl: from.href } : {};
    reply = await submit({ type: "add", url, requestId: key, headers, ...pageUrl, ...check }, url, privately);
  }
  if (reply?.code === "ALREADY_DOWNLOADED") {
    await rememberAlready({ id: key, url, page: page ?? null, origin: origin ?? null, storeId: storeId ?? null, at: Date.now() }, privately);
  }
  return reply;
}

/// Lit un fichier `.torrent` comme le navigateur (ses cookies pour ce site) ; rend ses
/// octets, ou lève une erreur.
async function readTorrent(url) {
  const response = await fetch(url, { credentials: "include", cache: "no-store" });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const announced = Number(response.headers.get("content-length"));
  if (announced > MAX_TORRENT_BYTES) throw new Error("fichier .torrent de plus de 16 Mio");
  const bytes = new Uint8Array(await response.arrayBuffer());
  const problem = torrentProblem(bytes);
  if (problem) throw new Error(problem);
  return bytes;
}

/// Confie un `.torrent` du navigateur : lu ici, envoyé en base64 ; vrai si le moteur en
/// a fait un torrent. `privately` : envoi d'une fenêtre privée, jamais noté.
async function handTorrent(url, key, privately = false) {
  let bytes;
  try {
    bytes = await readTorrent(url);
  } catch (e) {
    const reply = { ok: false, code: "TORRENT_UNREADABLE", message: String(e?.message ?? e) };
    if (!privately) remember(url, reply);
    flash("!", "#b45309");
    return false;
  }
  return (await submit({ type: "add", torrent: toBase64(bytes), requestId: key }, url, privately))?.ok === true;
}

/// D'où viennent les en-têtes d'une vidéo : le magasin de cookies de son onglet ; pour un flux
/// repéré (`stream`), le `Referer` que le navigateur lui a envoyé et sa page. Une vidéo notée
/// déjà téléchargée (`saved`) garde les siens, son onglet a pu se fermer. `privately` : onglet
/// d'une fenêtre privée (SPEC §7.31).
async function videoSource(tabId, url, stream, saved) {
  if (saved) {
    return {
      storeId: saved.storeId ?? undefined,
      referer: saved.referer ?? null,
      page: saved.page ?? undefined,
      privately: saved.privately === true,
    };
  }
  const tab = tabId == null ? null : await chrome.tabs.get(tabId).catch(() => null);
  const storeId = tab?.cookieStoreId ?? (tab?.incognito ? "1" : undefined);
  const found = stream ? (await tabStreams(tabId)).find((s) => s.url === url) : null;
  return {
    storeId,
    referer: found?.referer ?? null,
    page: stream ? (found?.page ?? tab?.url) : undefined,
    privately: tab?.incognito === true,
  };
}

/// En-têtes d'une vidéo (`Referer`, `User-Agent`, `Cookie`), relus à chaque envoi, jamais
/// gardés : pour un flux repéré, son `Referer` et les cookies de son adresse ; pour une page,
/// ses cookies, sans `Referer`.
async function videoHeaders(url, source) {
  const stored = await chrome.storage.sync.get(null).catch(() => ({}));
  return streamHeaders(stored, {
    url,
    referer: source.referer,
    page: source.page,
    userAgent: navigator.userAgent,
    cookies: await cookiesFor(url, source.storeId),
  });
}

/// Décrit la vidéo d'une page ou d'un flux repéré, avec ses en-têtes ; rend la réponse du
/// relais. Une page peut être une liste de lecture (SPEC §7.29) : le relais le dit
/// (`playlist`), la fenêtre de l'icône renvoie vers l'application.
async function probeVideo({ pageUrl, tabId, stream }) {
  const isStream = stream === true;
  const headers = await videoHeaders(pageUrl, await videoSource(tabId, pageUrl, isStream));
  const message = { type: "probe", pageUrl, headers };
  if (!isStream) message.playlist = true;
  return relay(message);
}

/// Ajoute la vidéo d'une page, ou un flux repéré, avec ses en-têtes ; rend la réponse du
/// relais. La bibliothèque est vérifiée (`checkDuplicate`, SPEC §7.29), sauf `force`
/// (« Télécharger quand même ») ; une vidéo qui y est déjà est notée pour la fenêtre de
/// l'icône, avec ses choix.
async function handVideo({ pageUrl, format, subtitles, title, tabId, stream }, { force = false, saved = null } = {}) {
  const key = freshKey("video");
  const message = { type: "video", pageUrl, requestId: key };
  if (format) message.format = format;
  if (subtitles?.length) message.subtitles = subtitles;
  if (title) message.title = title;
  if (!force) message.checkDuplicate = true;
  const source = await videoSource(tabId, pageUrl, stream === true, saved);
  const headers = await videoHeaders(pageUrl, source);
  if (Object.keys(headers).length) message.headers = headers;
  const reply = await submit(message, pageUrl, source.privately);
  if (reply?.code === "ALREADY_DOWNLOADED") {
    await rememberAlready({
      id: key,
      kind: "video",
      url: pageUrl,
      page: null,
      storeId: source.storeId ?? null,
      video: {
        format: format ?? null,
        subtitles: subtitles ?? [],
        title: title ?? null,
        stream: stream === true,
        referer: source.referer ?? null,
        page: source.page ?? null,
      },
      at: Date.now(),
    }, source.privately);
  }
  return reply;
}

/// Liens d'archive ouverts dans `archive.html` (SPEC §7.25, étape 5c) : l'adresse, la page
/// du lien et le magasin de cookies de son onglet, sous une clé tirée au hasard que la page
/// porte dans son adresse (l'adresse du lien n'y figure jamais). Gardés en mémoire du
/// navigateur (`chrome.storage.session`, jamais sur disque), les plus récents seulement ;
/// ni cookies ni en-têtes (relus à chaque lecture et à chaque envoi).
const MAX_ARCHIVES = 20;
const memoryArchives = [];

async function archiveRequests() {
  if (!chrome.storage.session) return memoryArchives;
  const { archives = [] } = await chrome.storage.session.get("archives").catch(() => ({}));
  return Array.isArray(archives) ? archives : [];
}

async function rememberArchive(entry) {
  const kept = [entry, ...(await archiveRequests())].slice(0, MAX_ARCHIVES);
  if (!chrome.storage.session) memoryArchives.splice(0, memoryArchives.length, ...kept);
  else await chrome.storage.session.set({ archives: kept }).catch(() => {});
}

/// Le message vient-il de la page `archive.html` de l'extension (et non d'un script de
/// contenu, qui a aussi un onglet) ?
function fromArchivePage(sender) {
  const page = chrome.runtime.getURL("archive.html");
  return sender?.id === chrome.runtime.id && typeof sender.url === "string" && sender.url.startsWith(page);
}

/// Contenu de l'archive d'une demande, lu par le moteur avec les en-têtes de la page du
/// lien ; rend `{ok, url, …liste}` ou un refus (`GONE` : demande oubliée).
async function listArchive(id) {
  const entry = (await archiveRequests()).find((e) => e.id === id);
  if (!entry) return { ok: false, code: "GONE", message: "" };
  const stored = await chrome.storage.sync.get(null).catch(() => ({}));
  const headers = pageHeaders(stored, {
    url: entry.url,
    page: entry.page ?? undefined,
    userAgent: navigator.userAgent,
    cookies: await cookiesFor(entry.url, entry.storeId ?? undefined),
  });
  const reply = await relay({ type: "archive", url: entry.url, headers });
  return { ...reply, url: entry.url };
}

/// « Télécharger avec AuroDownloader » depuis `archive.html` : le chemin du menu, clé
/// d'idempotence neuve à chaque clic.
async function downloadArchive(id) {
  const entry = (await archiveRequests()).find((e) => e.id === id);
  if (!entry) return { ok: false, code: "GONE", message: "" };
  return hand(entry.url, freshKey("archive"), {
    page: entry.page ?? undefined,
    origin: entry.origin ?? undefined,
    storeId: entry.storeId ?? undefined,
    privately: entry.private === true,
  });
}

/// Le navigateur ouvre-t-il les pages de l'extension dans une fenêtre privée ? Firefox
/// oui ; Chrome et Edge (extension en mode `spanning`) les ouvriraient dans une fenêtre
/// ordinaire.
function opensPrivatePages() {
  return typeof (globalThis.browser ?? chrome).runtime?.getBrowserInfo === "function";
}

/// « Voir le contenu de l'archive » d'un lien : la page `archive.html` dans un nouvel onglet,
/// à côté de celui du lien, dans sa fenêtre. Lien d'un onglet privé sous Chrome et Edge :
/// seulement un message dans cet onglet, et « ! » sur l'icône (décision de l'utilisateur du
/// 2026-12-16) ; jamais son adresse dans une fenêtre ordinaire.
async function openArchive(url, info, tab) {
  if (tab?.incognito && !opensPrivatePages()) {
    flash("!", "#b45309");
    await chrome.tabs.sendMessage(tab.id, { type: "archivePrivate" }, { frameId: 0 }).catch(() => {});
    return;
  }
  const id = freshKey("archive");
  const storeId = tab?.cookieStoreId ?? (tab?.incognito ? "1" : undefined);
  await rememberArchive({
    id,
    url,
    page: info.frameUrl || info.pageUrl || null,
    origin: info.pageUrl || null,
    storeId: storeId ?? null,
    private: tab?.incognito === true,
    at: Date.now(),
  });
  const created = { url: chrome.runtime.getURL(`archive.html?id=${encodeURIComponent(id)}`) };
  if (tab) {
    created.windowId = tab.windowId;
    created.index = tab.index + 1;
    created.openerTabId = tab.id;
  }
  await chrome.tabs.create(created).catch(() => {});
}

/// Pages web seulement : les menus des liens n'apparaissent pas ailleurs.
const WEB_PAGES = ["http://*/*", "https://*/*"];

/// Lit les documents de l'onglet : tous ses cadres, ou la sélection du cadre `frameId` ;
/// `null` si la page ne se lit pas (page du navigateur, boutique d'extensions, PDF).
async function readDocuments(tabId, selection, frameId) {
  const run = (target) => chrome.scripting.executeScript({ target, func: collect, args: [selection] });
  try {
    return frameDocuments(await run(selection ? { tabId, frameIds: [frameId] } : { tabId, allFrames: true }));
  } catch {
    if (selection) return null;
  }
  // Un cadre illisible peut faire tout refuser : la page seule.
  try {
    return frameDocuments(await run({ tabId, frameIds: [0] }));
  } catch {
    return null;
  }
}

/// Résultat d'un envoi de liens : noté pour les options, montré sur l'icône (« ✓ » si
/// l'application l'a reçu ou s'ouvre, « ! » sinon) ; rend la réponse. Onglet privé : montré
/// seulement, jamais noté (le dernier résultat est gardé sur le disque ; essai 57, 2026-12-24).
function noteLinks(tab, reply) {
  const pageUrl = tab?.url ?? "";
  const note = tab?.incognito ? () => {} : remember;
  const outcome = linksOutcome(reply);
  if (outcome === "listening" || outcome === "started") {
    note(pageUrl, reply);
    flash("✓", "#2b6cb0");
  } else {
    const shown = {
      missing: { ok: false, code: "APP_MISSING", message: t("linksOpenApp") },
      none: { ok: false, code: "NO_LINKS", message: t("popupLinksNone") },
    }[outcome];
    note(pageUrl, shown ?? reply);
    flash("!", "#b45309");
  }
  return reply;
}

/// Envoie à AuroDownloader les liens de la page de l'onglet, ou ceux de la sélection du cadre
/// `frameId` (SPEC §7.30) ; rend la réponse du relais, ou un refus de l'extension. Seulement
/// sur un geste de l'utilisateur (menu, bouton, raccourci).
async function sendLinks(tab, { selection = false, frameId = 0 } = {}) {
  const pageUrl = tab?.url ?? "";
  if (tab?.id == null || !/^https?:/i.test(pageUrl) || !chrome.scripting) {
    return noteLinks(tab, { ok: false, code: "PAGE_UNREADABLE", message: t("popupLinksUnreadable") });
  }
  const documents = await readDocuments(tab.id, selection, frameId);
  if (!documents) {
    return noteLinks(tab, { ok: false, code: "PAGE_UNREADABLE", message: t("popupLinksUnreadable") });
  }
  const message = fitMessage(
    {
      type: "links",
      pageUrl,
      title: tab.title || documents[0]?.title || null,
      selection,
      userAgent: navigator.userAgent,
    },
    documents.map(({ url, html }) => ({ url, html })),
  );
  if (!message) return noteLinks(tab, { ok: true, count: 0, cut: false });
  return noteLinks(tab, await relay(message));
}

/// Flux repérés d'un onglet : `chrome.storage.session` (mémoire du navigateur, jamais sur
/// disque), que l'arrière-plan retrouve après une mise en veille (Chrome, Edge) ; sinon la
/// mémoire de l'arrière-plan.
const memoryStreams = new Map();
const session = chrome.storage.session;
const streamKey = (tabId) => `streams-${tabId}`;

async function tabStreams(tabId) {
  if (tabId == null) return [];
  if (!session) return memoryStreams.get(tabId) ?? [];
  const key = streamKey(tabId);
  const value = await session.get(key).catch(() => ({}));
  return Array.isArray(value?.[key]) ? value[key] : [];
}

async function saveStreams(tabId, streams) {
  if (!session) {
    if (streams.length) memoryStreams.set(tabId, streams);
    else memoryStreams.delete(tabId);
  } else if (streams.length) {
    await session.set({ [streamKey(tabId)]: streams }).catch(() => {});
  } else {
    await session.remove(streamKey(tabId)).catch(() => {});
  }
  streamBadge(tabId, streams);
}

/// Badge d'un onglet : le nombre de ses flux repérés montrés, rien s'il n'en a pas.
function streamBadge(tabId, streams) {
  const count = shown(streams).length;
  chrome.action.setBadgeBackgroundColor({ tabId, color: "#2b6cb0" }).catch(() => {});
  chrome.action.setBadgeText({ tabId, text: count ? String(count) : "" }).catch(() => {});
}

/// `Referer` envoyé avec chaque requête d'un onglet, gardé jusqu'à sa réponse (Chrome et
/// Edge ne le montrent qu'avec `extraHeaders`).
const referers = new Map();
const MAX_REFERERS = 500;

/// Les flux d'un onglet se notent un à un : deux réponses proches ne s'écrasent pas.
let streamChain = Promise.resolve();

async function noteStream(details, referer) {
  const found = streamKind(details);
  if (!found) return;
  const stored = await chrome.storage.sync.get(null).catch(() => ({}));
  const s = settings(stored);
  if (!s.sniffVideos) return;
  const tab = await chrome.tabs.get(details.tabId).catch(() => null);
  if (!tab || !/^https?:/i.test(tab.url ?? "")) return;
  // Fenêtre privée : seulement avec « captureIncognito », comme un téléchargement (audit W9).
  if (tab.incognito && !s.captureIncognito) return;
  const kept = (await tabStreams(details.tabId)).filter((x) => !pageChanged(x.page, tab.url));
  const next = addStream(kept, {
    url: details.url,
    kind: found.kind,
    size: found.size,
    frameId: details.frameId ?? 0,
    referer: referer ?? null,
    page: tab.url,
    at: Date.now(),
  });
  if (next) await saveStreams(details.tabId, next);
}

if (chrome.webRequest) {
  const filter = { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "other"] };
  const extra = chrome.webRequest.OnSendHeadersOptions?.EXTRA_HEADERS;
  chrome.webRequest.onSendHeaders.addListener(
    (details) => {
      if (details.tabId < 0) return;
      const referer = details.requestHeaders?.find((h) => h.name?.toLowerCase() === "referer")?.value;
      if (!referer) return;
      if (referers.size >= MAX_REFERERS) referers.delete(referers.keys().next().value);
      referers.set(details.requestId, referer);
    },
    filter,
    extra ? ["requestHeaders", extra] : ["requestHeaders"],
  );
  chrome.webRequest.onHeadersReceived.addListener(
    (details) => {
      const referer = referers.get(details.requestId);
      referers.delete(details.requestId);
      if (details.tabId < 0) return;
      streamChain = streamChain.then(() => noteStream(details, referer)).catch(() => {});
    },
    filter,
    ["responseHeaders"],
  );
}

// Nouvelle page dans l'onglet : ses flux d'avant partent ; un onglet fermé, tous.
chrome.tabs?.onUpdated?.addListener((tabId, change) => {
  if (!change.url) return;
  streamChain = streamChain
    .then(async () => {
      const streams = await tabStreams(tabId);
      const kept = streams.filter((s) => !pageChanged(s.page, change.url));
      if (kept.length !== streams.length) await saveStreams(tabId, kept);
    })
    .catch(() => {});
});
chrome.tabs?.onRemoved?.addListener((tabId) => {
  streamChain = streamChain.then(() => saveStreams(tabId, [])).catch(() => {});
});

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  switch (message?.type) {
    case "altClick":
      altClickAt = Date.now();
      return false;
    // Clic sur un lien magnet (`content.js`) : la page attend la réponse, pour rendre le
    // lien au navigateur si AuroDownloader est injoignable (`givesBackMagnet`).
    case "magnet": {
      if (!isMagnet(message.url)) {
        sendResponse({ ok: false, giveBack: true });
        return false;
      }
      (async () => {
        // Fenêtre privée : capté seulement avec « captureIncognito », comme un
        // téléchargement ; sinon rendu au navigateur (audit W9, décision 8).
        if (sender.tab?.incognito) {
          const stored = await chrome.storage.sync.get(null).catch(() => ({}));
          if (!settings(stored).captureIncognito) return { ok: false, giveBack: true };
        }
        const reply = await hand(message.url, freshKey("magnet"), { privately: sender.tab?.incognito === true });
        return { ok: reply?.ok === true, giveBack: givesBackMagnet(reply) };
      })().then(sendResponse);
      return true;
    }
    // Fenêtre de l'extension (`popup.js`) : description et ajout d'une vidéo, flux
    // repérés de l'onglet.
    case "video": {
      if (sender.tab) return false;
      handVideo(message).then(sendResponse);
      return true;
    }
    case "probe": {
      if (sender.tab) return false;
      probeVideo(message).then(sendResponse);
      return true;
    }
    case "streams": {
      if (sender.tab) return false;
      tabStreams(message.tabId).then((streams) => sendResponse({ ok: true, streams: shown(streams) }));
      return true;
    }
    // Fenêtre de l'icône : les adresses déjà dans la bibliothèque, celles d'une fenêtre privée
    // seulement dans une fenêtre privée (SPEC §7.31) ; « Télécharger quand même » sans
    // vérification, ou l'« Oublier » (F-46).
    case "already": {
      if (sender.tab) return false;
      alreadyList({ incognito: message.incognito === true }).then((items) => sendResponse({ ok: true, items }));
      return true;
    }
    case "force": {
      if (sender.tab) return false;
      (async () => {
        const entry = (await alreadyList({ incognito: true })).find((e) => e.id === message.id);
        if (!entry) return { ok: false, code: "GONE", message: "" };
        const reply = entry.kind === "video"
          ? await handVideo(
            { pageUrl: entry.url, ...entry.video, stream: entry.video?.stream === true },
            {
              force: true,
              saved: {
                storeId: entry.storeId,
                referer: entry.video?.referer,
                page: entry.video?.page,
                privately: entry.private === true,
              },
            },
          )
          : await hand(entry.url, freshKey("force"), {
            page: entry.page ?? undefined,
            origin: entry.origin ?? undefined,
            storeId: entry.storeId ?? undefined,
            force: true,
            privately: entry.private === true,
          });
        if (reply?.ok) await forgetAlready(entry.id);
        return reply;
      })().then(sendResponse);
      return true;
    }
    case "forget": {
      if (sender.tab) return false;
      forgetAlready(message.id).then(() => sendResponse({ ok: true }));
      return true;
    }
    // Fenêtre de l'icône : « Liens de cette page » (SPEC §7.30).
    case "links": {
      if (sender.tab) return false;
      chrome.tabs
        .get(message.tabId)
        .catch(() => null)
        .then((tab) => sendLinks(tab))
        .then(sendResponse);
      return true;
    }
    // Page `archive.html` (étape 5c) : lecture du contenu, puis « Télécharger avec
    // AuroDownloader ».
    case "archiveList": {
      if (!fromArchivePage(sender)) return false;
      listArchive(String(message.id ?? "")).then(sendResponse);
      return true;
    }
    case "archiveDownload": {
      if (!fromArchivePage(sender)) return false;
      downloadArchive(String(message.id ?? "")).then(sendResponse);
      return true;
    }
    default:
      return false;
  }
});

/// Onglets d'où un téléchargement a pu partir : l'actif, puis celui qui l'a ouvert (lien
/// ouvert dans un nouvel onglet, vite refermé) ; `others` : tous les onglets, le plus
/// récemment regardé d'abord.
async function likelyTabs() {
  const query = (filter) => Promise.resolve(chrome.tabs.query(filter)).catch(() => []);
  const [[active], all] = await Promise.all([query({ active: true, lastFocusedWindow: true }), query({})]);
  const others = [...all].sort((a, b) => (b.lastAccessed ?? 0) - (a.lastAccessed ?? 0));
  if (!active) return { near: [], others };
  const opener = active.openerTabId == null ? null : await chrome.tabs.get(active.openerTabId).catch(() => null);
  return { near: [active, opener].filter(Boolean), others };
}

chrome.downloads.onCreated.addListener(async (created) => {
  // Lus d'emblée : l'utilisateur peut changer d'onglet pendant l'attente du nom.
  const tabs = likelyTabs();
  const stored = await chrome.storage.sync.get(null).catch(() => ({}));
  // Instant et clic avec Alt de la création : l'attente du nom n'y change rien.
  const when = { now: Date.now(), altClickAt, selfId: chrome.runtime.id };
  let item = created;
  let verdict = decide(item, stored, when);
  if (verdict.waitName) {
    item = await named(item);
    verdict = decide(item, stored, { ...when, nameAwaited: true });
  }
  if (!verdict.capture) return;
  const url = item.finalUrl || item.url;
  if (verdict.torrent) {
    // Le navigateur attend pendant la lecture ; il reprend si l'ajout échoue. Un
    // `.torrent` déjà fini reste où le navigateur l'a mis.
    await chrome.downloads.pause(item.id).catch(() => {});
    if (await handTorrent(url, requestId(item), item.incognito === true)) {
      const cancelled = await chrome.downloads.cancel(item.id).then(() => true, () => false);
      if (cancelled) await chrome.downloads.erase({ id: item.id }).catch(() => {});
    } else {
      await chrome.downloads.resume(item.id).catch(() => {});
    }
    return;
  }
  const page = item.referrer || undefined;
  const { near, others } = await tabs;
  const reply = await hand(url, requestId(item), {
    page,
    origin: originPage(item, near, others),
    storeId: cookieStore(item),
    privately: item.incognito === true,
  });
  // Confié, ou déjà dans la bibliothèque (décision de l'utilisateur du 2026-12-04 : le
  // navigateur ne le télécharge pas de nouveau ; « Télécharger quand même » dans la fenêtre
  // de l'icône).
  if (reply?.ok || reply?.code === "ALREADY_DOWNLOADED") {
    // Effacée seulement si l'annulation a pris : un téléchargement que le navigateur a
    // déjà fini reste dans sa liste, au lieu d'un fichier en double invisible (audit W8).
    const cancelled = await chrome.downloads.cancel(item.id).then(() => true, () => false);
    if (cancelled) await chrome.downloads.erase({ id: item.id }).catch(() => {});
  }
});

// Menus contextuels : un lien, une image, une vidéo, un son (lien magnet compris) ; la
// vidéo de la page, en meilleure qualité ; le contenu d'un lien d'archive (étape 5c) ; les
// liens de la page ou de la sélection (SPEC §7.30). Recréés à chaque démarrage de l'arrière-plan, et
// pas seulement à l'installation : l'essai sous Edge du 2026-11-10 a montré une extension
// mise à jour sans son entrée vidéo, revenue seulement après un rechargement.
function createMenus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "auro-download",
      title: t("menuDownload"),
      contexts: ["link", "image", "video", "audio"],
    });
    chrome.contextMenus.create({
      id: "auro-video",
      title: t("menuVideo"),
      contexts: ["page", "video"],
      documentUrlPatterns: ["http://*/*", "https://*/*"],
    });
    chrome.contextMenus.create({
      id: "auro-archive",
      title: t("menuArchive"),
      contexts: ["link"],
      targetUrlPatterns: archiveUrlPatterns(),
    });
    chrome.contextMenus.create({
      id: "auro-links-page",
      title: t("menuLinksPage"),
      contexts: ["page", "frame"],
      documentUrlPatterns: WEB_PAGES,
    });
    chrome.contextMenus.create({
      id: "auro-links-selection",
      title: t("menuLinksSelection"),
      contexts: ["selection"],
      documentUrlPatterns: WEB_PAGES,
    });
  });
}
createMenus();

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId === "auro-links-page") {
    sendLinks(tab);
    return;
  }
  if (info.menuItemId === "auro-links-selection") {
    sendLinks(tab, { selection: true, frameId: info.frameId ?? 0 });
    return;
  }
  if (info.menuItemId === "auro-video") {
    const pageUrl = info.pageUrl || tab?.url;
    if (pageUrl && /^https?:/i.test(pageUrl)) handVideo({ pageUrl, tabId: tab?.id });
    return;
  }
  if (info.menuItemId === "auro-archive") {
    const url = info.linkUrl;
    if (url && /^https?:/i.test(url)) openArchive(url, info, tab);
    return;
  }
  if (info.menuItemId !== "auro-download") return;
  const url = info.linkUrl || info.srcUrl;
  if (!url || !(/^https?:/i.test(url) || isMagnet(url))) return;
  const storeId = tab?.cookieStoreId ?? (tab?.incognito ? "1" : undefined);
  hand(url, freshKey("menu"), {
    page: info.frameUrl || info.pageUrl,
    origin: info.pageUrl,
    storeId,
    privately: tab?.incognito === true,
  });
});

// Fenêtre ouverte ou fermée : la session privée suivie (`privateSession`) ; la dernière
// fenêtre privée fermée emporte les adresses notées depuis elle.
chrome.windows?.onCreated?.addListener(() => {
  privateSession();
});
chrome.windows?.onRemoved?.addListener(() => {
  privateSession();
});

// Raccourci « Envoyer les liens de cette page » (Alt+Maj+L proposé, changeable dans les
// réglages des raccourcis du navigateur) : comme le menu de la page.
chrome.commands?.onCommand?.addListener(async (command, tab) => {
  if (command !== "auro-links") return;
  const active = tab ?? (await chrome.tabs.query({ active: true, lastFocusedWindow: true }).catch(() => []))[0];
  sendLinks(active);
});
