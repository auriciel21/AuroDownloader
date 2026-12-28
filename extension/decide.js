// Décision de capture d'un téléchargement (SPEC 4.5, F-37), sans dépendre du navigateur :
// testée seule (extension/tests). Script classique : chargé par `importScripts` (Chrome,
// Edge) ou par la liste `background.scripts` (Firefox), il se range dans
// `globalThis.AuroDecide`.
(() => {
  /// Réglages par défaut (décision du 2026-11-07) : tout au-dessus de 1 Mio est capturé.
  const DEFAULTS = Object.freeze({
    capture: true,
    minSizeMiB: 1,
    excludedSites: [],
    captureIncognito: false,
    // Cookies, page d'origine et navigateur transmis avec l'adresse (SPEC 4.5) : un
    // téléchargement qui demande d'être connecté réussit aussi dans AuroDownloader.
    sendCookies: true,
    // Clic sur un lien magnet confié à AuroDownloader (étape 5d, décision du 2026-11-10).
    captureMagnet: true,
    // Vidéos repérées dans les requêtes des onglets (`sniff.js`, décisions du 2026-12-08).
    sniffVideos: true,
    // Filtre par type (décision de l'utilisateur du 2026-12-02) : `all` (tous les types),
    // `only` (seulement les catégories et extensions choisies), `except` (tous sauf elles).
    typeMode: "all",
    typeCategories: [],
    typeExtensions: [],
  });

  const TYPE_MODES = ["all", "only", "except"];

  /// Types de fichier, d'après l'extension du nom : recopiés de `ui/src/model.js`
  /// (`CATEGORIES`, `EXTENSIONS`, `category`), comparés par les tests.
  const CATEGORIES = ["compressed", "documents", "images", "music", "programs", "video", "other"];
  const EXTENSIONS = {
    compressed: "7z ace arj bz2 cab gz lz lzma rar tar tbz2 tgz txz xz z zip zst",
    documents: "chm csv djvu doc docx epub md mobi odp ods odt pdf pps ppt pptx rtf txt xls xlsx",
    images: "avif bmp gif heic ico jpeg jpg png psd svg tif tiff webp",
    music: "aac aif aiff alac ape flac m4a mid mp3 mpa oga opus ra wav wma",
    programs: "apk appimage appx bat deb dmg exe flatpak img iso jar msi msix msu pkg rpm run sh snap",
    video: "3gp asf avi flv m2ts m4v mkv mov mp4 mpe mpeg mpg ogv qt rm rmvb ts vob webm wmv",
  };
  const CATEGORY_OF = new Map(
    Object.entries(EXTENSIONS).flatMap(([cat, list]) => list.split(" ").map((ext) => [ext, cat])),
  );
  /// Catégories que l'utilisateur peut cocher (« other » n'en est pas une).
  const CHOOSABLE = CATEGORIES.filter((c) => c !== "other");

  /// Type d'un fichier d'après son extension ; les archives découpées (`.r00`, `.7z.001`)
  /// sont des archives.
  function category(name) {
    const dot = name.lastIndexOf(".");
    if (dot <= 0) return "other";
    const ext = name.slice(dot + 1).toLowerCase();
    if (/^(r|z)\d\d$|^\d{3}$/.test(ext)) return "compressed";
    return CATEGORY_OF.get(ext) ?? "other";
  }

  /// Type annoncé par le serveur, quand le nom ne dit rien (`download.php`, sans extension).
  function mimeCategory(mime) {
    const m = String(mime ?? "").toLowerCase().split(";")[0].trim();
    if (!m || m === "application/octet-stream") return "other";
    if (m.startsWith("video/")) return "video";
    if (m.startsWith("audio/")) return "music";
    if (m.startsWith("image/")) return "images";
    if (/^application\/(zip|x-zip-compressed|x-7z-compressed|x-rar-compressed|vnd\.rar|gzip|x-gzip|x-tar|x-bzip2|x-xz|zstd|x-compressed)$/.test(m)) {
      return "compressed";
    }
    if (/^application\/(x-msdownload|x-msi|x-ms-installer|x-msdos-program|vnd\.microsoft\.portable-executable|vnd\.android\.package-archive|x-debian-package|vnd\.debian\.binary-package|x-rpm|x-redhat-package-manager|x-apple-diskimage|x-iso9660-image|java-archive|x-java-archive)$/.test(m)) {
      return "programs";
    }
    if (
      m === "application/pdf" || m === "application/epub+zip" || m === "application/rtf" || m === "application/msword"
      || m.startsWith("text/") || m.startsWith("application/vnd.openxmlformats-officedocument.")
      || m.startsWith("application/vnd.oasis.opendocument.") || m.startsWith("application/vnd.ms-")
    ) {
      return "documents";
    }
    return "other";
  }

  /// Extensions écrites par l'utilisateur : `.ISO`, `*.zip`, `tar.gz` → `iso`, `zip`, `tar.gz`.
  function normalizeExtensions(list) {
    const items = Array.isArray(list) ? list : String(list ?? "").split(/[\s,;]+/);
    const seen = new Set();
    for (const item of items) {
      const ext = String(item).trim().toLowerCase().replace(/^\*?\.+/, "");
      if (ext && /^[^\\/:]+$/.test(ext)) seen.add(ext);
    }
    return [...seen];
  }

  /// Dernier élément d'un chemin (Firefox donne le chemin complet du fichier).
  function baseName(path) {
    return String(path ?? "").split(/[\\/]/).pop() ?? "";
  }

  /// Nom du fichier d'un téléchargement : celui que le navigateur a choisi, sinon le
  /// dernier élément du chemin de son adresse.
  function fileNameOf(item) {
    const chosen = baseName(item.filename);
    if (chosen) return chosen;
    try {
      const path = new URL(item.finalUrl || item.url || "").pathname;
      return decodeURIComponent(baseName(path));
    } catch {
      return "";
    }
  }

  /// Le téléchargement est-il d'un type choisi (catégorie cochée ou extension écrite) ?
  function typeChosen(item, s) {
    const name = fileNameOf(item).toLowerCase();
    if (s.typeExtensions.some((ext) => name.endsWith(`.${ext}`))) return true;
    let cat = category(name);
    if (cat === "other") cat = mimeCategory(item.mime);
    return s.typeCategories.includes(cat);
  }

  /// Plus gros fichier `.torrent` lu et envoyé : celui du moteur, comparé par les tests de
  /// l'application de bureau (`opened.rs`, audit C29).
  const MAX_TORRENT_BYTES = 16 * 1024 * 1024;

  /// Délai pendant lequel un clic avec Alt laisse le téléchargement au navigateur.
  const ALT_WINDOW_MS = 3000;

  /// Réglages lus, complétés et nettoyés.
  function settings(stored) {
    const s = { ...DEFAULTS, ...(stored ?? {}) };
    const size = Number(s.minSizeMiB);
    return {
      capture: s.capture !== false,
      minSizeMiB: Number.isFinite(size) && size >= 0 ? size : DEFAULTS.minSizeMiB,
      excludedSites: (Array.isArray(s.excludedSites) ? s.excludedSites : [])
        .map((site) => String(site).trim().toLowerCase())
        .filter(Boolean),
      captureIncognito: s.captureIncognito === true,
      sendCookies: s.sendCookies !== false,
      captureMagnet: s.captureMagnet !== false,
      sniffVideos: s.sniffVideos !== false,
      typeMode: TYPE_MODES.includes(s.typeMode) ? s.typeMode : "all",
      typeCategories: (Array.isArray(s.typeCategories) ? s.typeCategories : []).filter((c) => CHOOSABLE.includes(c)),
      typeExtensions: normalizeExtensions(s.typeExtensions),
    };
  }

  /// Hôte d'une adresse, en minuscules ; `null` si elle n'en a pas.
  function host(url) {
    try {
      return new URL(url).hostname.toLowerCase() || null;
    } catch {
      return null;
    }
  }

  /// Le site exclu couvre cet hôte : lui-même ou un de ses sous-domaines.
  function covers(site, hostname) {
    const bare = site.replace(/^\*\./, "").replace(/^https?:\/\//, "").replace(/\/.*$/, "");
    return hostname === bare || hostname.endsWith(`.${bare}`);
  }

  /// Sites protégés par les navigateurs (décision du 2026-12-11) : leurs téléchargements
  /// demandent la session du navigateur, qu'une extension ne voit pas ou ne doit pas
  /// transmettre ; ils restent au navigateur. Domaines restreints par défaut de Firefox
  /// (`extensions.webextensions.restrictedDomains`), boutiques de Chrome et d'Edge ; leurs
  /// sous-domaines aussi.
  const PROTECTED_SITES = Object.freeze([
    "addons.mozilla.org",
    "addons.cdn.mozilla.net",
    "accounts.firefox.com",
    "accounts-static.cdn.mozilla.net",
    "content.cdn.mozilla.net",
    "install.mozilla.org",
    "support.mozilla.org",
    "sync.services.mozilla.com",
    "chromewebstore.google.com",
    "chrome.google.com",
    "microsoftedge.microsoft.com",
  ]);

  /// Le téléchargement vient-il d'un site protégé : son adresse, avant ou après
  /// redirection, ou la page qui l'a lancé ?
  function fromProtectedSite(item) {
    return [item.url, item.finalUrl, item.referrer].some((address) => {
      const hostname = address ? host(address) : null;
      return hostname !== null && PROTECTED_SITES.some((site) => covers(site, hostname));
    });
  }

  /// Faut-il prendre ce téléchargement au navigateur ? Renvoie `{capture, reason}`.
  /// `item` : ce que l'API `downloads` décrit (`url`, `finalUrl`, `totalBytes`,
  /// `fileSize`, `incognito`, `byExtensionId`, `state`) ; `altClickAt` : instant du
  /// dernier clic avec Alt dans une page, en millisecondes ; `nameAwaited` : le nom choisi
  /// par le navigateur a déjà été attendu (Chrome et Edge ne le connaissent pas encore à la
  /// création du téléchargement). Renvoie `waitName: true` quand le filtre par type a
  /// besoin de ce nom : l'arrière-plan l'attend, puis redemande.
  function decide(item, stored, { now = Date.now(), altClickAt = 0, selfId = null, nameAwaited = false } = {}) {
    const s = settings(stored);
    const url = item.finalUrl || item.url || "";
    if (!s.capture) return { capture: false, reason: "capture désactivée" };
    if (selfId && item.byExtensionId === selfId) return { capture: false, reason: "rendu au navigateur" };
    if (item.state && item.state !== "in_progress") return { capture: false, reason: "déjà fini" };
    if (!/^https?:/i.test(url)) return { capture: false, reason: "adresse non HTTP" };
    if (fromProtectedSite(item)) return { capture: false, reason: "site protégé du navigateur" };
    if (item.incognito && !s.captureIncognito) return { capture: false, reason: "navigation privée" };
    if (now - altClickAt >= 0 && now - altClickAt < ALT_WINDOW_MS) {
      return { capture: false, reason: "clic avec Alt" };
    }
    const hostname = host(url);
    if (hostname && s.excludedSites.some((site) => covers(site, hostname))) {
      return { capture: false, reason: "site exclu" };
    }
    // Fichier `.torrent` (étape 5d) : lu par l'extension et confié au moteur comme
    // torrent, quelle que soit la taille minimale.
    if (isTorrentDownload(item)) return { capture: true, reason: "", torrent: true };
    // Taille inconnue (0 ou -1) : capturé, le moteur la découvrira.
    const size = Math.max(Number(item.totalBytes) || 0, Number(item.fileSize) || 0);
    if (size > 0 && size < s.minSizeMiB * 1024 * 1024) return { capture: false, reason: "trop petit" };
    if (s.typeMode !== "all") {
      if (!baseName(item.filename) && !nameAwaited) return { capture: false, reason: "nom attendu", waitName: true };
      const chosen = typeChosen(item, s);
      if (s.typeMode === "only" && !chosen) return { capture: false, reason: "type non choisi" };
      if (s.typeMode === "except" && chosen) return { capture: false, reason: "type exclu" };
    }
    return { capture: true, reason: "" };
  }

  /// Un téléchargement est-il un fichier `.torrent` ? Par son type, son nom ou, faute de
  /// mieux (Chrome ne connaît pas encore le nom à la création), le chemin de son adresse.
  function isTorrentDownload(item) {
    const mime = String(item.mime ?? "").toLowerCase().split(";")[0].trim();
    if (mime === "application/x-bittorrent") return true;
    if (/\.torrent$/i.test(String(item.filename ?? ""))) return true;
    try {
      return /\.torrent$/i.test(new URL(item.finalUrl || item.url || "").pathname);
    } catch {
      return false;
    }
  }

  /// Lien magnet (BitTorrent ou autre : le moteur trie).
  function isMagnet(url) {
    return /^magnet:\?/i.test(String(url ?? ""));
  }

  /// Un lien magnet refusé retourne-t-il au navigateur (programme associé du système) ?
  /// Seulement si AuroDownloader est injoignable ; un refus du moteur (torrent déjà dans la
  /// liste, lien invalide) reste un refus, signalé sur l'icône (décision du 2026-11-10).
  function givesBackMagnet(reply) {
    if (reply?.ok) return false;
    return reply?.code === "RELAY_MISSING" || reply?.code === "ENGINE_UNAVAILABLE";
  }

  /// Contenu lu d'un `.torrent`, vérifié avant l'envoi : pas vide, pas trop gros, et un
  /// dictionnaire bencode (premier octet `d`) ; une page d'erreur HTML est écartée.
  /// Renvoie un message d'erreur, ou `null` s'il convient.
  function torrentProblem(bytes) {
    if (!bytes || bytes.length === 0) return "fichier vide";
    if (bytes.length > MAX_TORRENT_BYTES) return "fichier .torrent de plus de 16 Mio";
    if (bytes[0] !== 0x64) return "ce n'est pas un fichier .torrent";
    return null;
  }

  /// Octets en base64, par morceaux (un `.torrent` peut faire 16 Mio).
  function toBase64(bytes) {
    let text = "";
    const CHUNK = 0x8000;
    for (let i = 0; i < bytes.length; i += CHUNK) {
      text += String.fromCharCode.apply(null, bytes.subarray(i, i + CHUNK));
    }
    return btoa(text);
  }

  /// Clé d'idempotence d'une demande : un nouvel essai pour le même téléchargement du
  /// navigateur ne crée pas de doublon dans le moteur.
  function requestId(item) {
    return `browser-${item.id}-${item.startTime ?? ""}`;
  }

  /// `Referer` que le navigateur lui-même enverrait (politique par défaut,
  /// `strict-origin-when-cross-origin`) : l'adresse entière vers la même origine,
  /// l'origine seule vers une autre, rien de HTTPS vers HTTP ; `null` sans page.
  function refererFor(page, target) {
    let from;
    let to;
    try {
      from = new URL(page);
      to = new URL(target);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(from.protocol)) return null;
    if (from.protocol === "https:" && to.protocol === "http:") return null;
    if (from.origin === to.origin) {
      from.hash = "";
      from.username = "";
      from.password = "";
      return from.href;
    }
    return `${from.origin}/`;
  }

  /// En-tête `Cookie` tel que le navigateur le formerait : les chemins les plus longs
  /// d'abord (RFC 6265, 5.4) ; `""` sans cookie.
  function cookieHeader(cookies) {
    return [...(cookies ?? [])]
      .sort((a, b) => (b.path?.length ?? 0) - (a.path?.length ?? 0))
      .map((c) => (c.name ? `${c.name}=${c.value}` : c.value))
      .join("; ");
  }

  /// En-têtes transmis au moteur avec l'adresse `url` : `Referer` (page d'origine),
  /// `User-Agent` et `Cookie` ; rien de tout cela si l'option est coupée.
  function pageHeaders(stored, { url, page, userAgent, cookies }) {
    if (!settings(stored).sendCookies) return {};
    const headers = {};
    const referer = page ? refererFor(page, url) : null;
    if (referer) headers.Referer = referer;
    if (userAgent) headers["User-Agent"] = userAgent;
    const cookie = cookieHeader(cookies);
    if (cookie) headers.Cookie = cookie;
    return headers;
  }

  /// L'adresse d'une page web, sans ancre, nom ni mot de passe ; `null` pour toute autre.
  function webPage(address) {
    let url;
    try {
      url = new URL(address);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(url.protocol)) return null;
    url.hash = "";
    url.username = "";
    url.password = "";
    return url;
  }

  /// Page d'origine d'un téléchargement capté (SPEC §7.13 bis), où retrouver un lien neuf ;
  /// `null` : inconnue. Le navigateur ne la dit entière que pour son propre site ; vers un
  /// autre, seulement l'accueil : l'onglet d'où part le téléchargement (`tabs`, l'actif puis
  /// celui qui l'a ouvert) la donne s'il est bien de ce site. Sans page annoncée, l'onglet doit
  /// être du site du fichier. Sinon, et seulement pour une page annoncée, un autre onglet
  /// ouvert de son site (`others`, le plus récemment regardé d'abord) : l'onglet actif n'est pas
  /// toujours celui de la page (volet latéral, essai 64 du 2026-12-28). Un onglet d'un autre
  /// site n'est jamais transmis.
  function originPage(item, tabs, others = []) {
    const referrer = webPage(item.referrer);
    if (referrer && referrer.pathname + referrer.search !== "/") return referrer.href;
    const from = referrer ?? webPage(item.url);
    if (!from) return null;
    const files = [item.url, item.finalUrl].map((address) => webPage(address)?.href);
    for (const tab of [...(tabs ?? []), ...(referrer ? others : [])]) {
      if (!tab || Boolean(tab.incognito) !== Boolean(item.incognito)) continue;
      const page = webPage(tab.url);
      if (page?.origin === from.origin && !files.includes(page.href)) return page.href;
    }
    return null;
  }

  /// Magasin de cookies d'un téléchargement : celui que Firefox indique (conteneur,
  /// navigation privée), sinon celui de la navigation privée de Chrome et Edge (« 1 »),
  /// sinon le magasin par défaut (`undefined`).
  function cookieStore(item) {
    if (item.cookieStoreId) return item.cookieStoreId;
    return item.incognito ? "1" : undefined;
  }

  globalThis.AuroDecide = {
    DEFAULTS,
    CATEGORIES,
    CHOOSABLE,
    ALT_WINDOW_MS,
    MAX_TORRENT_BYTES,
    PROTECTED_SITES,
    settings,
    decide,
    category,
    mimeCategory,
    fileNameOf,
    normalizeExtensions,
    isTorrentDownload,
    isMagnet,
    givesBackMagnet,
    torrentProblem,
    toBase64,
    requestId,
    host,
    refererFor,
    webPage,
    originPage,
    cookieHeader,
    pageHeaders,
    cookieStore,
  };

})();
