// Décision de capture (extension/decide.js), sans navigateur : node --test extension/tests/
const test = require("node:test");
const assert = require("node:assert/strict");
require("../decide.js");

const { decide, settings, requestId, ALT_WINDOW_MS, refererFor, cookieHeader, pageHeaders, cookieStore } =
  globalThis.AuroDecide;
const MiB = 1024 * 1024;
const item = (extra = {}) => ({
  id: 7,
  url: "https://exemple.org/fichier.iso",
  totalBytes: 50 * MiB,
  state: "in_progress",
  incognito: false,
  startTime: "2026-11-07T10:00:00.000Z",
  ...extra,
});

test("par défaut, tout ce qui dépasse 1 Mio est capturé", () => {
  assert.equal(decide(item(), {}).capture, true);
  assert.equal(decide(item({ totalBytes: 512 * 1024 }), {}).reason, "trop petit");
  // Taille inconnue : capturé, le moteur la trouvera.
  assert.equal(decide(item({ totalBytes: -1, fileSize: 0 }), {}).capture, true);
  assert.equal(decide(item({ totalBytes: 512 * 1024 }), { minSizeMiB: 0 }).capture, true);
});

test("ce qui reste au navigateur", () => {
  const now = 1_000_000;
  const cases = [
    [item(), { capture: false }, {}, "capture désactivée"],
    [item({ url: "blob:https://exemple.org/1" }), {}, {}, "adresse non HTTP"],
    [item({ url: "data:text/plain,x" }), {}, {}, "adresse non HTTP"],
    [item({ incognito: true }), {}, {}, "navigation privée"],
    [item(), {}, { now, altClickAt: now - 500 }, "clic avec Alt"],
    [item({ byExtensionId: "moi" }), {}, { selfId: "moi" }, "rendu au navigateur"],
    [item({ state: "complete" }), {}, {}, "déjà fini"],
    [item({ url: "https://cdn.exemple.org/a.iso" }), { excludedSites: ["exemple.org"] }, {}, "site exclu"],
    [item(), { excludedSites: ["*.exemple.org"] }, {}, "site exclu"],
    [item(), { excludedSites: ["https://exemple.org/page"] }, {}, "site exclu"],
  ];
  for (const [it, stored, opts, reason] of cases) {
    const verdict = decide(it, stored, opts);
    assert.equal(verdict.capture, false, reason);
    assert.equal(verdict.reason, reason);
  }
  // Le clic avec Alt ne vaut qu'un moment ; un site voisin n'est pas exclu.
  assert.equal(decide(item(), {}, { now, altClickAt: now - ALT_WINDOW_MS }).capture, true);
  assert.equal(decide(item(), { excludedSites: ["autre-exemple.org"] }).capture, true);
  assert.equal(decide(item({ url: "https://pasexemple.org/a" }), { excludedSites: ["exemple.org"] }).capture, true);
  assert.equal(decide(item({ incognito: true }), { captureIncognito: true }).capture, true);
  // L'adresse finale (après redirection) compte.
  assert.equal(decide(item({ finalUrl: "https://dl.exemple.org/x" }), { excludedSites: ["dl.exemple.org"] }).capture, false);
});

test("sites protégés du navigateur : laissés au navigateur, quels que soient les réglages", () => {
  const protectedCases = [
    // Fichier signé pris dans le Developer Hub de Mozilla (essai du 2026-12-07).
    item({ url: "https://addons.mozilla.org/firefox/downloads/file/1/auro.xpi" }),
    // Sous-domaine, et redirection vers le CDN de la boutique.
    item({ url: "https://discovery.addons.mozilla.org/x.xpi" }),
    item({ finalUrl: "https://addons.cdn.mozilla.net/user-media/addons/a.xpi" }),
    // Lancé depuis une page protégée vers un autre hôte.
    item({ referrer: "https://addons.mozilla.org/fr/developers/addon/auro/versions" }),
    item({ url: "https://chromewebstore.google.com/detail/x/crx" }),
    item({ url: "https://microsoftedge.microsoft.com/addons/detail/x" }),
    item({ url: "https://support.mozilla.org/media/a.pdf" }),
  ];
  for (const it of protectedCases) {
    const verdict = decide(it, { minSizeMiB: 0 });
    assert.equal(verdict.capture, false, it.url);
    assert.equal(verdict.reason, "site protégé du navigateur");
  }
  // Un .torrent d'un site protégé n'y fait pas exception.
  assert.equal(decide(item({ url: "https://addons.mozilla.org/a.torrent" }), {}).capture, false);
  // Voisins non protégés : capturés (mozilla.org lui-même, google.com, un nom qui finit pareil).
  for (const url of [
    "https://ftp.mozilla.org/pub/firefox/a.exe",
    "https://www.mozilla.org/a.zip",
    "https://dl.google.com/a.exe",
    "https://notaddons.mozilla.org.exemple.com/a.iso",
    "https://faux-addons.mozilla.org/a.iso",
  ]) {
    assert.equal(decide(item({ url, referrer: "https://exemple.org/" }), {}).capture, true, url);
  }
  // Page d'origine absente ou illisible : sans effet.
  assert.equal(decide(item({ referrer: "" }), {}).capture, true);
  assert.equal(decide(item({ referrer: "pas une adresse" }), {}).capture, true);
});

test("réglages abîmés : valeurs par défaut", () => {
  const s = settings({ minSizeMiB: "beaucoup", excludedSites: "exemple.org", capture: "oui" });
  assert.equal(s.minSizeMiB, 1);
  assert.deepEqual(s.excludedSites, []);
  assert.equal(s.capture, true);
});

test("une demande garde la même clé pour le même téléchargement", () => {
  assert.equal(requestId(item()), requestId(item()));
  assert.notEqual(requestId(item()), requestId(item({ id: 8 })));
});

test("Referer : ce que le navigateur enverrait lui-même", () => {
  const page = "https://exemple.org/page?q=1#ancre";
  assert.equal(refererFor(page, "https://exemple.org/f.iso"), "https://exemple.org/page?q=1");
  // Autre origine : l'origine seule.
  assert.equal(refererFor(page, "https://cdn.exemple.org/f.iso"), "https://exemple.org/");
  // De HTTPS vers HTTP : rien.
  assert.equal(refererFor(page, "http://exemple.org/f.iso"), null);
  assert.equal(refererFor("http://exemple.org/p", "https://exemple.org/f"), "http://exemple.org/");
  // Identifiants retirés ; pages non HTTP et adresses illisibles ignorées.
  assert.equal(refererFor("https://moi:secret@exemple.org/p", "https://exemple.org/f"), "https://exemple.org/p");
  assert.equal(refererFor("about:blank", "https://exemple.org/f"), null);
  assert.equal(refererFor("pas une adresse", "https://exemple.org/f"), null);
});

test("en-tête Cookie : chemins les plus longs d'abord", () => {
  const cookies = [
    { name: "a", value: "1", path: "/" },
    { name: "b", value: "2", path: "/telechargements" },
    { name: "", value: "nu", path: "/t" },
  ];
  assert.equal(cookieHeader(cookies), "b=2; nu; a=1");
  assert.equal(cookieHeader([]), "");
  assert.equal(cookieHeader(undefined), "");
});

test("en-têtes transmis, sauf si l'option est coupée", () => {
  const page = {
    url: "https://cdn.exemple.org/f.iso",
    page: "https://exemple.org/p",
    userAgent: "Navigateur/1",
    cookies: [{ name: "s", value: "1", path: "/" }],
  };
  assert.deepEqual(pageHeaders({}, page), {
    Referer: "https://exemple.org/",
    "User-Agent": "Navigateur/1",
    Cookie: "s=1",
  });
  assert.deepEqual(pageHeaders({}, { url: page.url, cookies: [] }), {});
  assert.deepEqual(pageHeaders({ sendCookies: false }, page), {});
  assert.equal(settings({}).sendCookies, true);
});

test("page d'origine : entière du même site, sinon l'onglet de ce site, jamais un autre", () => {
  const { originPage } = globalThis.AuroDecide;
  const file = "https://cdn.exemple.net/a.iso";
  const tab = (url, extra = {}) => ({ url, incognito: false, ...extra });
  const page = "https://site.org/fichiers?id=4";
  const cases = [
    // Page annoncée entière : elle seule compte.
    [{ url: "https://site.org/a.iso", referrer: `${page}#bas` }, [tab("https://site.org/autre")], page],
    // Accueil seul (fichier d'un autre site) : l'onglet de ce site, l'actif puis son ouvreur.
    [{ url: file, referrer: "https://site.org/" }, [tab(`${page}#bas`)], page],
    [{ url: file, referrer: "https://site.org/" }, [tab("about:blank"), tab(page)], page],
    [{ url: file, referrer: "https://site.org/" }, [tab("https://banque.example/compte")], null],
    [{ url: file, referrer: "https://site.org/" }, [], null],
    // Rien d'annoncé : l'onglet du site du fichier, pas l'adresse du fichier elle-même.
    [{ url: "https://site.org/a.iso" }, [tab(page)], page],
    [{ url: "https://site.org/a.iso" }, [tab("https://site.org/a.iso")], null],
    [{ url: file }, [tab(page)], null],
    // Une fenêtre privée et une fenêtre ordinaire ne se mêlent pas.
    [{ url: file, referrer: "https://site.org/" }, [tab(page, { incognito: true })], null],
    [{ url: file, referrer: "https://moi:secret@site.org/x" }, [], "https://site.org/x"],
    [{ url: "blob:https://site.org/1", referrer: "about:client" }, [tab(page)], null],
  ];
  for (const [item, tabs, expected] of cases) assert.equal(originPage(item, tabs), expected, JSON.stringify([item, tabs]));
});

test("magasin de cookies d'un téléchargement", () => {
  assert.equal(cookieStore(item({ cookieStoreId: "firefox-container-2" })), "firefox-container-2");
  assert.equal(cookieStore(item({ incognito: true })), "1");
  assert.equal(cookieStore(item()), undefined);
});

// Étape 5d : fichiers .torrent et liens magnet.
test("un fichier .torrent est capturé comme torrent, quelle que soit sa taille", () => {
  const { isTorrentDownload } = globalThis.AuroDecide;
  const small = { totalBytes: 20 * 1024 };
  for (const it of [
    item({ ...small, mime: "application/x-bittorrent" }),
    item({ ...small, mime: "application/x-bittorrent; charset=binary" }),
    item({ ...small, filename: "C:\Users\moi\Downloads\debian.iso.torrent" }),
    item({ ...small, url: "https://exemple.org/debian-13.iso.torrent?x=1" }),
    item({ ...small, url: "https://exemple.org/dl?id=4", finalUrl: "https://cdn.exemple.org/a.TORRENT" }),
  ]) {
    assert.ok(isTorrentDownload(it), JSON.stringify(it));
    assert.deepEqual(decide(it, {}), { capture: true, reason: "", torrent: true });
  }
  assert.equal(isTorrentDownload(item()), false);
  assert.equal(isTorrentDownload(item({ url: "https://exemple.org/torrent/page.html" })), false);
  // Les autres règles passent avant : site exclu, Alt, navigation privée, capture coupée.
  const torrent = item({ ...small, mime: "application/x-bittorrent" });
  assert.equal(decide(torrent, { excludedSites: ["exemple.org"] }).reason, "site exclu");
  assert.equal(decide(torrent, { capture: false }).capture, false);
  assert.equal(decide({ ...torrent, incognito: true }, {}).reason, "navigation privée");
  const now = 5_000_000;
  assert.equal(decide(torrent, {}, { now, altClickAt: now - 10 }).reason, "clic avec Alt");
});

test("contenu d'un .torrent vérifié avant l'envoi, puis en base64", () => {
  const { torrentProblem, toBase64, MAX_TORRENT_BYTES } = globalThis.AuroDecide;
  const bytes = new TextEncoder().encode("d4:infod4:name1:xee");
  assert.equal(torrentProblem(bytes), null);
  assert.equal(toBase64(bytes), Buffer.from(bytes).toString("base64"));
  assert.ok(torrentProblem(new Uint8Array(0)));
  assert.ok(torrentProblem(new TextEncoder().encode("<!doctype html>")));
  assert.ok(torrentProblem(new Uint8Array(MAX_TORRENT_BYTES + 1).fill(0x64)));
  // Gros contenu : par morceaux, identique au base64 de Node.
  const big = new Uint8Array(3 * 1024 * 1024 + 7).map((_, i) => (i * 31) % 256);
  assert.equal(toBase64(big), Buffer.from(big).toString("base64"));
});

test("liens magnet : reconnus, option active par défaut", () => {
  const { isMagnet } = globalThis.AuroDecide;
  assert.ok(isMagnet("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"));
  assert.ok(isMagnet("MAGNET:?dn=x"));
  assert.equal(isMagnet("https://exemple.org/magnet:?x"), false);
  assert.equal(isMagnet(undefined), false);
  assert.equal(settings({}).captureMagnet, true);
  assert.equal(settings({ captureMagnet: false }).captureMagnet, false);
});

test("lien magnet refusé : rendu au navigateur seulement si AuroDownloader est injoignable", () => {
  const { givesBackMagnet } = globalThis.AuroDecide;
  assert.equal(givesBackMagnet({ ok: true, taskId: "t" }), false);
  assert.equal(givesBackMagnet({ ok: false, code: "RELAY_MISSING" }), true);
  assert.equal(givesBackMagnet({ ok: false, code: "ENGINE_UNAVAILABLE" }), true);
  // Refus du moteur : torrent déjà dans la liste, lien invalide.
  assert.equal(givesBackMagnet({ ok: false, code: "INVALID_PARAMS" }), false);
  assert.equal(givesBackMagnet({ ok: false, code: "BAD_MESSAGE" }), false);
});

// Filtre par type (décision de l'utilisateur du 2026-12-02).
test("filtre par type : désactivé par défaut, réglages nettoyés", () => {
  const s = settings({});
  assert.equal(s.typeMode, "all");
  assert.deepEqual(s.typeCategories, []);
  assert.deepEqual(s.typeExtensions, []);
  const odd = settings({ typeMode: "parfois", typeCategories: ["video", "other", "x"], typeExtensions: [" .ISO", "*.Zip", "tar.gz", "a/b", "", "iso"] });
  assert.equal(odd.typeMode, "all");
  assert.deepEqual(odd.typeCategories, ["video"]);
  assert.deepEqual(odd.typeExtensions, ["iso", "zip", "tar.gz"]);
  assert.deepEqual(globalThis.AuroDecide.normalizeExtensions("dmg, apk;  .deb"), ["dmg", "apk", "deb"]);
});

test("types identiques à ceux de l'application de bureau", async () => {
  const path = require("node:path");
  const { pathToFileURL } = require("node:url");
  const model = await import(pathToFileURL(path.join(__dirname, "../../ui/src/model.js")).href);
  const { CATEGORIES, category } = globalThis.AuroDecide;
  assert.deepEqual(CATEGORIES, model.CATEGORIES);
  const names = ["a.ZIP", "b.7z.001", "c.r00", "d.pdf", "e.jpeg", "f.flac", "g.iso", "h.mkv", "i.bin", "sans", ".cache", "j.tar.gz", "k.webm"];
  for (const name of names) assert.equal(category(name), model.category(name), name);
});

test("filtre par type : seulement les types choisis", () => {
  const only = { typeMode: "only", typeCategories: ["video", "compressed"], typeExtensions: ["dmg"] };
  const named = (filename, extra = {}) => item({ filename, ...extra });
  assert.equal(decide(named("/home/moi/film.MKV"), only).capture, true);
  assert.equal(decide(named(String.raw`C:\Users\moi\Téléchargements\a.b\archive.7z.001`), only).capture, true);
  assert.equal(decide(named("/tmp/app.dmg"), only).capture, true);
  assert.equal(decide(named("/tmp/livre.pdf"), only).reason, "type non choisi");
  // Type inconnu : laissé au navigateur avec « seulement ».
  assert.equal(decide(named("/tmp/donnees.bin"), only).reason, "type non choisi");
  // Aucun type choisi : rien n'est confié, hormis un .torrent.
  const none = { typeMode: "only" };
  assert.equal(decide(named("/tmp/film.mkv"), none).capture, false);
  assert.equal(decide(item({ url: "https://exemple.org/a.torrent", totalBytes: 2000 }), none).torrent, true);
});

test("filtre par type : tous sauf les types choisis", () => {
  const except = { typeMode: "except", typeCategories: ["documents"], typeExtensions: ["tar.gz"] };
  const named = (filename) => item({ filename });
  assert.equal(decide(named("/tmp/livre.PDF"), except).reason, "type exclu");
  assert.equal(decide(named("/tmp/src.tar.gz"), except).reason, "type exclu");
  // `.gz` seul reste une archive, non exclue.
  assert.equal(decide(named("/tmp/journal.gz"), except).capture, true);
  // Type inconnu : confié avec « tous sauf ».
  assert.equal(decide(named("/tmp/donnees.bin"), except).capture, true);
  // La taille minimale s'applique d'abord.
  assert.equal(decide(item({ filename: "/tmp/a.iso", totalBytes: 1000 }), except).reason, "trop petit");
});

test("filtre par type : nom attendu (Chrome, Edge), puis adresse et type annoncé", () => {
  const only = { typeMode: "only", typeCategories: ["video"] };
  // Sans nom choisi : l'arrière-plan l'attend d'abord.
  const first = decide(item({ url: "https://exemple.org/get.php?id=3" }), only);
  assert.equal(first.waitName, true);
  assert.equal(first.capture, false);
  // Rien d'autre ne l'attend : filtre inactif, ou déjà refusé pour une autre raison.
  assert.equal(decide(item(), {}).waitName, undefined);
  assert.equal(decide(item({ totalBytes: 10 }), only).waitName, undefined);
  // Nom toujours inconnu après l'attente : le chemin de l'adresse, puis le type annoncé.
  const after = { nameAwaited: true };
  assert.equal(decide(item({ url: "https://exemple.org/v/film%20libre.mp4?t=1" }), only, after).capture, true);
  assert.equal(decide(item({ url: "https://exemple.org/get.php?id=3", mime: "video/webm" }), only, after).capture, true);
  assert.equal(decide(item({ url: "https://exemple.org/get.php?id=3", mime: "application/octet-stream" }), only, after).reason, "type non choisi");
  // Le nom choisi l'emporte sur l'adresse.
  assert.equal(decide(item({ url: "https://exemple.org/film.mp4", filename: "/tmp/notice.pdf" }), only).reason, "type non choisi");
});

test("type annoncé par le serveur", () => {
  const { mimeCategory } = globalThis.AuroDecide;
  const cases = {
    "video/mp4": "video",
    "audio/flac; charset=binary": "music",
    "image/webp": "images",
    "application/zip": "compressed",
    "application/x-7z-compressed": "compressed",
    "application/x-msdownload": "programs",
    "application/vnd.android.package-archive": "programs",
    "application/x-iso9660-image": "programs",
    "application/pdf": "documents",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document": "documents",
    "text/csv": "documents",
    "application/octet-stream": "other",
    "": "other",
  };
  for (const [mime, cat] of Object.entries(cases)) assert.equal(mimeCategory(mime), cat, mime);
});
