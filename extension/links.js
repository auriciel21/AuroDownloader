// Liens de la page ouverte envoyés à AuroDownloader (SPEC §7.30, phase 10, étape 5) :
// fonctions pures, testées par `tests/links.test.cjs`. `collect` est injectée dans les cadres
// de l'onglet par `chrome.scripting.executeScript` : elle ne se sert que de son document.
// Décisions de l'utilisateur du 2026-12-24 : la page et tous ses cadres, ou la sélection ;
// jamais de cookies (la page en `Referer` et le `User-Agent` sont ajoutés par le moteur).
(function (root) {
  /// Limites du moteur (`linkscan::offer`) : au-delà, il coupe de lui-même ; les appliquer
  /// ici évite d'envoyer ce qu'il laisserait.
  const MAX_DOCUMENT = 4 << 20;
  const MAX_TOTAL = 16 << 20;
  const MAX_DOCUMENTS = 64;
  /// Message entier, une fois écrit en JSON : sous la limite d'entrée du relais (24 Mio moins
  /// 64 Kio, `relay::MAX_INCOMING`), avec une marge. Un message plus long ferait fermer le
  /// relais, et l'envoi échouerait sans rien dire.
  const MAX_MESSAGE = 20 << 20;
  /// Adresse d'un document plus longue (`data:`…) : remplacée par `about:blank`, que le moteur
  /// lit comme l'adresse de la page.
  const MAX_URL = 8192;

  /// Injectée dans un cadre : son HTML tel que le navigateur le montre (construit par
  /// JavaScript), ou le fragment de la sélection (`selection`), précédé d'une balise
  /// `<base href>` qui garde la base des liens relatifs (cadre `srcdoc`, fragment) ; `null` sans
  /// sélection.
  function collect(selection) {
    const attr = (text) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
    const base = /^https?:/i.test(document.baseURI) ? `<base href="${attr(document.baseURI)}">` : "";
    if (!selection) {
      return { url: document.URL, title: document.title, html: base + (document.documentElement?.outerHTML ?? "") };
    }
    const chosen = getSelection();
    if (!chosen || chosen.isCollapsed || !chosen.rangeCount) return null;
    const box = document.createElement("div");
    for (let i = 0; i < chosen.rangeCount; i++) {
      const range = chosen.getRangeAt(i);
      box.append(range.cloneContents());
      // Sélection prise dans un seul lien : son fragment n'a que du texte ; le lien lui-même.
      const inside = range.commonAncestorContainer;
      const element = inside.nodeType === 1 ? inside : inside.parentElement;
      const link = element?.closest?.("a[href], area[href]");
      if (link) box.append(link.cloneNode(true));
    }
    return { url: document.URL, title: document.title, html: base + box.innerHTML };
  }

  /// Documents rendus par `executeScript` : la page d'abord, puis ses cadres dans l'ordre de
  /// leur numéro ; un cadre illisible ou sans sélection est laissé.
  function frameDocuments(results) {
    return (Array.isArray(results) ? results : [])
      .filter((r) => r && r.result && typeof r.result.html === "string" && typeof r.result.url === "string")
      .sort((a, b) => (a.frameId === 0 ? -1 : b.frameId === 0 ? 1 : (a.frameId ?? 0) - (b.frameId ?? 0)))
      .map((r) => ({
        url: r.result.url.length > MAX_URL ? "about:blank" : r.result.url,
        html: r.result.html,
        title: r.result.title,
      }));
  }

  let encoder = null;
  /// Octets d'un texte en UTF-8.
  function byteLength(text) {
    encoder ??= new TextEncoder();
    return encoder.encode(text).length;
  }

  /// Le début de `text` qui tient en `limit` octets UTF-8, sans couper un caractère.
  function cutToBytes(text, limit) {
    if (limit <= 0) return "";
    if (text.length * 3 <= limit) return text;
    encoder ??= new TextEncoder();
    const { read } = encoder.encodeInto(text, new Uint8Array(limit));
    return text.slice(0, read);
  }

  /// Le message `links` du relais : `base` (type, page, titre, sélection, `User-Agent`) et les
  /// documents qui tiennent dans les limites du moteur et du relais, mesurés une fois écrits
  /// en JSON ; `cut` dès qu'un document ou une part est laissé. `null` : aucun document.
  function fitMessage(base, documents) {
    const all = Array.isArray(documents) ? documents : [];
    let cut = all.length > MAX_DOCUMENTS;
    let total = 0;
    let size = byteLength(JSON.stringify({ ...base, documents: [], cut: true }));
    const kept = [];
    for (const doc of all.slice(0, MAX_DOCUMENTS)) {
      const room = Math.min(MAX_DOCUMENT, MAX_TOTAL - total);
      if (room <= 0) {
        cut = true;
        break;
      }
      let html = cutToBytes(doc.html, room);
      if (html.length < doc.html.length) cut = true;
      const shell = byteLength(JSON.stringify({ url: doc.url, html: "" })) + 1;
      let cost = shell + byteLength(JSON.stringify(html)) - 2;
      if (size + cost > MAX_MESSAGE) {
        // Texte qui grossit une fois échappé (guillemets, caractères de contrôle) : raccourci
        // jusqu'à tenir dans la place qui reste ; plus rien après lui.
        cut = true;
        const left = MAX_MESSAGE - size - shell;
        let raw = byteLength(html);
        while (html && size + cost > MAX_MESSAGE) {
          raw = Math.floor((raw * left) / Math.max(cost - shell, 1)) - 1;
          html = cutToBytes(html, raw);
          cost = shell + byteLength(JSON.stringify(html)) - 2;
        }
        if (html) kept.push({ url: doc.url, html });
        break;
      }
      kept.push({ url: doc.url, html });
      size += cost;
      total += byteLength(html);
    }
    if (!kept.length) return null;
    return { ...base, documents: kept, cut };
  }

  /// Ce que dit la réponse du relais : `listening` (l'application l'a reçu), `started` (elle
  /// s'ouvre), `missing` (elle n'a pas pu s'ouvrir : les liens l'attendent 10 minutes),
  /// `none` (aucun lien trouvé), `refused` (relais absent, page refusée…).
  function linksOutcome(reply) {
    if (!reply?.ok) return "refused";
    if (!reply.count) return "none";
    if (reply.app === "listening" || reply.app === "started") return reply.app;
    return "missing";
  }

  root.AuroLinks = {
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
  };
})(globalThis);
