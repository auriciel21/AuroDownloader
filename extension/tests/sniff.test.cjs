// Détection des vidéos d'un onglet (extension/sniff.js), sans navigateur :
// node --test extension/tests/
const test = require("node:test");
const assert = require("node:assert/strict");
require("../decide.js");
require("../sniff.js");

const { streamKind, totalSize, addStream, shown, pageChanged, streamName, streamHeaders, MIN_FILE_BYTES, MAX_STREAMS } =
  globalThis.AuroSniff;

const response = (url, { type = "xmlhttprequest", mime, status = 200, headers = [], tabId = 3, method = "GET" } = {}) => ({
  tabId,
  url,
  type,
  method,
  statusCode: status,
  responseHeaders: [...(mime ? [{ name: "content-type", value: mime }] : []), ...headers],
});

test("listes HLS et DASH, par leur type ou leur extension, quel que soit le type de requête", () => {
  for (const [url, mime, kind] of [
    ["https://v.example/a/master.m3u8?t=1", null, "hls"],
    ["https://v.example/a/play", "application/vnd.apple.mpegurl; charset=utf-8", "hls"],
    ["https://v.example/a/play", "application/x-mpegURL", "hls"],
    ["https://v.example/a/manifest.mpd", null, "dash"],
    ["https://v.example/a/manifest", "application/dash+xml", "dash"],
  ]) {
    assert.deepEqual(streamKind(response(url, { mime })), { kind, size: null }, url);
    assert.deepEqual(streamKind(response(url, { mime, type: "media" })), { kind, size: null }, url);
  }
});

test("un fichier vidéo ou son seulement lu par un lecteur, assez gros, hors morceaux", () => {
  const big = [{ name: "Content-Length", value: String(MIN_FILE_BYTES) }];
  assert.deepEqual(streamKind(response("https://v.example/film.mp4", { type: "media", mime: "video/mp4", headers: big })), {
    kind: "file",
    size: MIN_FILE_BYTES,
  });
  // Taille inconnue : gardé.
  assert.deepEqual(streamKind(response("https://v.example/son", { type: "media", mime: "audio/ogg" })), {
    kind: "file",
    size: null,
  });
  // Réponse partielle : le total de Content-Range.
  const partial = response("https://v.example/film.webm", {
    type: "media",
    mime: "video/webm",
    status: 206,
    headers: [
      { name: "Content-Range", value: "bytes 0-99/734003200" },
      { name: "Content-Length", value: "100" },
    ],
  });
  assert.deepEqual(streamKind(partial), { kind: "file", size: 734003200 });
  assert.equal(totalSize(partial), 734003200);
  for (const details of [
    // Petit extrait.
    response("https://v.example/pub.mp4", { type: "media", mime: "video/mp4", headers: [{ name: "Content-Length", value: "5000" }] }),
    // Morceau chargé par un lecteur moderne (xmlhttprequest), ou morceau HLS ou DASH.
    response("https://v.example/frag.mp4", { mime: "video/mp4", headers: big }),
    response("https://v.example/seg-3.ts", { type: "media", mime: "video/mp2t", headers: big }),
    response("https://v.example/seg-3.m4s", { type: "media", mime: "video/mp4", headers: big }),
    // Autre chose qu'une vidéo, une page, une image.
    response("https://v.example/page", { type: "media", mime: "text/html" }),
    response("https://v.example/a.jpg", { type: "media", mime: "image/jpeg" }),
    // Échec, autre méthode, hors onglet, autre protocole.
    response("https://v.example/a.m3u8", { status: 403 }),
    response("https://v.example/a.m3u8", { method: "POST" }),
    response("https://v.example/a.m3u8", { tabId: -1 }),
    response("blob:https://v.example/1234", { type: "media", mime: "video/mp4" }),
  ]) {
    assert.equal(streamKind(details), null, `${details.url} ${details.statusCode}`);
  }
  assert.equal(streamKind(null), null);
});

test("une adresse une fois ; seule la première liste d'un cadre est montrée", () => {
  const at = (url, kind, frameId = 0) => ({ url, kind, size: null, frameId });
  let list = addStream([], at("https://v.example/master.m3u8", "hls"));
  assert.equal(addStream(list, at("https://v.example/master.m3u8", "hls")), null);
  list = addStream(list, at("https://v.example/720.m3u8", "hls"));
  list = addStream(list, at("https://v.example/audio.m3u8", "hls"));
  list = addStream(list, at("https://pub.example/ad.m3u8", "hls", 2));
  list = addStream(list, at("https://v.example/film.mp4", "file"));
  assert.deepEqual(
    shown(list).map((s) => s.url),
    ["https://v.example/master.m3u8", "https://pub.example/ad.m3u8", "https://v.example/film.mp4"],
  );
  // Au plus MAX_STREAMS par onglet.
  let full = [];
  for (let i = 0; i < MAX_STREAMS; i += 1) full = addStream(full, at(`https://v.example/${i}.mp4`, "file"));
  assert.equal(full.length, MAX_STREAMS);
  assert.equal(addStream(full, at("https://v.example/encore.mp4", "file")), null);
  assert.deepEqual(shown(undefined), []);
});

test("nouvelle page, nom montré", () => {
  assert.equal(pageChanged("https://a.example/x", "https://a.example/x#t=3"), false);
  assert.equal(pageChanged("https://a.example/x?p=1", "https://a.example/x?p=2"), true);
  assert.equal(pageChanged(undefined, "https://a.example/"), true);
  assert.equal(streamName("https://v.example/hls/le%C3%A7on/master.m3u8?t=1"), "master.m3u8");
  assert.equal(streamName("https://v.example/"), "v.example");
  assert.equal(streamName("pas une adresse"), "pas une adresse");
});

test("en-têtes d'un flux : le Referer envoyé passe avant celui de la page", () => {
  const input = {
    url: "https://cdn.example/v/master.m3u8",
    referer: "https://cours.example/lecon/3",
    page: "https://cours.example/lecon/3",
    userAgent: "UA/1",
    cookies: [{ name: "session", value: "abc", path: "/" }],
  };
  assert.deepEqual(streamHeaders({}, input), {
    Referer: "https://cours.example/lecon/3",
    "User-Agent": "UA/1",
    Cookie: "session=abc",
  });
  // Sans Referer noté : celui que le navigateur enverrait depuis la page (l'origine seule
  // vers un autre site).
  assert.deepEqual(streamHeaders({}, { ...input, referer: null, cookies: [] }), {
    Referer: "https://cours.example/",
    "User-Agent": "UA/1",
  });
  assert.deepEqual(streamHeaders({ sendCookies: false }, input), {});
});
