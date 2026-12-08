// Détection des vidéos d'un onglet (décisions de l'utilisateur du 2026-12-08, SPEC 7.17) :
// les flux vus dans les requêtes de l'onglet (`webRequest`, en lecture seule), à la manière
// d'IDM, sans dépendre du navigateur (testé par extension/tests). Script classique : chargé
// par `importScripts` (Chrome, Edge) ou par la liste `background.scripts` (Firefox), il se
// range dans `globalThis.AuroSniff`.
(() => {
  /// Taille minimale d'un fichier vidéo ou son direct montré : les petits extraits et les
  /// publicités courtes sont écartés.
  const MIN_FILE_BYTES = 1024 * 1024;

  /// Flux gardés au plus par onglet.
  const MAX_STREAMS = 20;

  const HLS_TYPES = ["application/vnd.apple.mpegurl", "application/x-mpegurl", "audio/mpegurl", "audio/x-mpegurl"];
  const DASH_TYPES = ["application/dash+xml"];
  /// Morceaux d'un flux (HLS, DASH) : jamais montrés seuls.
  const SEGMENT_TYPES = ["video/mp2t", "video/iso.segment", "audio/iso.segment"];
  const SEGMENT_EXTENSIONS = ["ts", "m4s", "m4f", "cmfv", "cmfa", "aac"];

  /// Valeur d'un en-tête de réponse (`{name, value}` de `webRequest`), casse ignorée.
  function header(headers, name) {
    const found = (headers ?? []).find((h) => h.name?.toLowerCase() === name);
    return found?.value ?? null;
  }

  /// Extension du chemin d'une adresse, en minuscules ; `""` sans.
  function pathExtension(url) {
    try {
      const last = new URL(url).pathname.split("/").pop() ?? "";
      const dot = last.lastIndexOf(".");
      return dot > 0 ? last.slice(dot + 1).toLowerCase() : "";
    } catch {
      return "";
    }
  }

  /// Taille entière d'une réponse : le total de `Content-Range` (réponse partielle), sinon
  /// `Content-Length` d'une réponse entière ; `null` si inconnue.
  function totalSize(details) {
    const range = header(details.responseHeaders, "content-range");
    const total = range?.match(/\/(\d+)\s*$/)?.[1];
    if (total) return Number(total);
    const length = header(details.responseHeaders, "content-length");
    if (details.statusCode === 200 && length && /^\d+$/.test(length.trim())) return Number(length);
    return null;
  }

  /// Ce qu'une réponse vue dans un onglet est : `{kind: "hls" | "dash" | "file", size}`, ou
  /// `null` (rien à montrer). Les listes HLS et DASH, quel que soit le type de la requête ;
  /// un fichier vidéo ou son seulement lu par un lecteur (`media`), de `MIN_FILE_BYTES` au
  /// moins : les morceaux que les lecteurs modernes chargent un à un passent par des
  /// requêtes `xmlhttprequest`, jamais montrées comme fichiers.
  function streamKind(details) {
    if (!details || details.tabId == null || details.tabId < 0) return null;
    if ((details.method ?? "GET") !== "GET") return null;
    if (details.statusCode !== 200 && details.statusCode !== 206) return null;
    if (!/^https?:/i.test(details.url ?? "")) return null;
    const mime = (header(details.responseHeaders, "content-type") ?? "").split(";")[0].trim().toLowerCase();
    const ext = pathExtension(details.url);
    if (HLS_TYPES.includes(mime) || ext === "m3u8") return { kind: "hls", size: null };
    if (DASH_TYPES.includes(mime) || ext === "mpd") return { kind: "dash", size: null };
    if (details.type !== "media") return null;
    if (SEGMENT_TYPES.includes(mime) || SEGMENT_EXTENSIONS.includes(ext)) return null;
    if (!mime.startsWith("video/") && !mime.startsWith("audio/")) return null;
    const size = totalSize(details);
    if (size != null && size < MIN_FILE_BYTES) return null;
    return { kind: "file", size };
  }

  /// Ajoute le flux `found` (adresse, sorte, taille, cadre, `Referer` envoyé) aux flux
  /// `streams` d'un onglet ; rend la nouvelle liste, ou `null` si rien ne change. Une même
  /// adresse n'est notée qu'une fois (un fichier lu par plages revient à chaque saut). Dans
  /// un même cadre, seule la première liste HLS ou DASH est montrée : les suivantes sont ses
  /// variantes (qualités, son à part), que yt-dlp proposera dans le choix de la qualité.
  function addStream(streams, found) {
    const list = streams ?? [];
    if (list.some((s) => s.url === found.url)) return null;
    if (list.length >= MAX_STREAMS) return null;
    const manifest = found.kind === "hls" || found.kind === "dash";
    const hidden = manifest && list.some((s) => s.frameId === found.frameId && (s.kind === "hls" || s.kind === "dash"));
    return [...list, { ...found, hidden }];
  }

  /// Flux montrés d'un onglet.
  function shown(streams) {
    return (streams ?? []).filter((s) => !s.hidden);
  }

  /// Une nouvelle page dans l'onglet : l'adresse change, hors de la seule ancre (`#…`).
  function pageChanged(before, after) {
    const strip = (url) => String(url ?? "").split("#")[0];
    return strip(before) !== strip(after);
  }

  /// Nom montré d'un flux : le dernier segment de son chemin, sinon son hôte.
  function streamName(url) {
    try {
      const parsed = new URL(url);
      const last = parsed.pathname.split("/").filter(Boolean).pop() ?? "";
      return decodeURIComponent(last) || parsed.hostname;
    } catch {
      return String(url);
    }
  }

  /// En-têtes d'un flux repéré, transmis au moteur (`Referer`, `User-Agent`, `Cookie`) : le
  /// `Referer` que le navigateur a envoyé avec la requête du flux, sinon celui qu'il aurait
  /// envoyé depuis la page ; rien de tout cela si l'option des cookies est coupée.
  function streamHeaders(stored, { url, referer, page, userAgent, cookies }, decide = globalThis.AuroDecide) {
    if (!decide.settings(stored).sendCookies) return {};
    const headers = decide.pageHeaders(stored, { url, page, userAgent, cookies });
    if (referer) headers.Referer = referer;
    return headers;
  }

  globalThis.AuroSniff = {
    MIN_FILE_BYTES,
    MAX_STREAMS,
    streamKind,
    totalSize,
    addStream,
    shown,
    pageChanged,
    streamName,
    streamHeaders,
  };
})();
