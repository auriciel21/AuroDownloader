// Contenu d'une archive dans l'extension (phase 9, SPEC §7.25, étape 5c), sans dépendre du
// navigateur : testé seul (extension/tests). Script classique, chargé par l'arrière-plan
// (`importScripts` sous Chrome et Edge, `background.scripts` sous Firefox) et par
// `archive.html` ; il se range dans `globalThis.AuroArchive`.
// Extensions, lignes, tri, filtre et refus sont ceux de la page de l'application
// (`ui/src/model.js`) : recopiés ici, comparés par les tests.
(() => {
  /// Extensions pour lesquelles le menu propose « Voir le contenu de l'archive » : recopie
  /// d'`ARCHIVE_EXTENSIONS` (`ui/src/model.js`).
  const ARCHIVE_EXTENSIONS = [
    "zip", "7z", "rar", "tar", "tgz", "txz", "tbz2", "tbz", "tzst", "gz", "xz", "bz2", "zst",
    "jar", "apk", "cbz", "cbr",
  ];

  /// Lignes montrées d'un coup, puis à chaque « Afficher plus ».
  const ARCHIVE_PAGE = 500;

  /// Nom de format montré, pour `format` d'`archive.list`.
  const ARCHIVE_FORMATS = {
    zip: "ZIP", "7z": "7z", rar: "RAR", tar: "TAR", gzip: "gzip", xz: "xz", bzip2: "bzip2", zstd: "zstd",
  };

  /// Le nom (ou le chemin) porte une extension d'archive.
  function isArchiveName(name) {
    const base = String(name ?? "").split(/[/\\]/).pop();
    const dot = base.lastIndexOf(".");
    return dot > 0 && ARCHIVE_EXTENSIONS.includes(base.slice(dot + 1).toLowerCase());
  }

  /// Motifs du menu (`targetUrlPatterns`) : le chemin d'une adresse HTTP(S) finit par une
  /// extension d'archive, suivie ou non de paramètres ; en minuscules ou en majuscules (les
  /// motifs distinguent la casse). Le navigateur les compare au chemin suivi des paramètres.
  function archiveUrlPatterns() {
    return ARCHIVE_EXTENSIONS.flatMap((ext) =>
      [ext, ext.toUpperCase()].flatMap((e) => [`*://*/*.${e}`, `*://*/*.${e}?*`]));
  }

  /// Nom du fichier d'une adresse : dernier élément de son chemin, décodé ; `""` sans nom.
  function archiveName(url) {
    try {
      const last = new URL(url).pathname.split("/").pop() ?? "";
      try {
        return decodeURIComponent(last);
      } catch {
        return last;
      }
    } catch {
      return "";
    }
  }

  /// Texte sans casse ni accents : recopie de `fold` (`ui/src/model.js`).
  function fold(text) {
    let out = "";
    for (const c of text) {
      const f = c.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
      out += f.length === c.length ? f : c;
    }
    return out;
  }

  /// Chemin montré d'une entrée : un dossier finit par `/`.
  function archivePath(entry) {
    const path = entry.path ?? "";
    return entry.dir && !/[/\\]$/.test(path) ? `${path}/` : path;
  }

  /// Entrées filtrées (chemin, sans casse ni accents), triées (`name`, `size`, `date` ; null :
  /// ordre de l'archive), puis coupées à `shown`. `matched` : nombre après le filtre.
  function archiveRows(entries, { filter = "", column = null, descending = false } = {}, shown = ARCHIVE_PAGE) {
    const wanted = fold(filter.trim());
    let rows = wanted ? entries.filter((e) => fold(archivePath(e)).includes(wanted)) : [...entries];
    if (column) {
      const byName = (a, b) => archivePath(a).localeCompare(archivePath(b), undefined, { numeric: true, sensitivity: "base" });
      const key = column === "size" ? (e) => e.size : column === "date" ? (e) => e.modified : null;
      const compare = key
        // Inconnu (dossier, date absente) : toujours en bas, quel que soit le sens.
        ? (a, b) => {
          const x = key(a);
          const y = key(b);
          if (x == null || y == null) return x == null && y == null ? byName(a, b) : x == null ? 1 : -1;
          return (descending ? y - x : x - y) || byName(a, b);
        }
        : (a, b) => (descending ? -byName(a, b) : byName(a, b));
      rows.sort(compare);
    }
    return { rows: rows.slice(0, shown), matched: rows.length };
  }

  /// Refus d'`archive.list` montré par un texte de la page (clé de `_locales`), ou null pour
  /// le message du moteur. `info` : ce n'est pas une erreur. Mêmes textes qu'`archiveFailure`
  /// (`ui/src/model.js`), comparés par les tests.
  function archiveFailure(code) {
    switch (code) {
      case "ARCHIVE_AFTER_DOWNLOAD":
        return { info: true, key: "archiveAfterDownload" };
      case "ARCHIVE_UNSUPPORTED":
        return { info: false, key: "archiveUnsupported" };
      case "ARCHIVE_DAMAGED":
        return { info: false, key: "archiveDamaged" };
      case "FILE_MISSING":
        return { info: false, key: "archiveFileMissing" };
      default:
        return null;
    }
  }

  /// Bombe possible : clé du texte selon sa raison.
  const BOMB_KEYS = { ratio: "archiveBombRatio", entryRatio: "archiveBombEntry", freeSpace: "archiveBombSpace" };

  /// Alertes d'une liste, dans l'ordre de gravité de la page : `[clé, substitutions…]`.
  /// `truncated` d'une liste coupée par le relais ajoute le renvoi vers l'application.
  function archiveAlerts(listing) {
    const a = listing.alerts ?? {};
    const out = [];
    if (listing.listEncrypted) out.push(["archiveListEncrypted"]);
    if (a.executables) out.push(["archiveExecutables", a.executables]);
    if (a.unsafePaths) out.push(["archiveUnsafePaths", a.unsafePaths]);
    if (a.bomb) out.push([BOMB_KEYS[a.bomb] ?? BOMB_KEYS.ratio]);
    if (a.encrypted) out.push(["archiveEncrypted", a.encrypted]);
    if (listing.multiVolume) out.push(["archiveMultiVolume"]);
    const got = listing.entries?.length ?? 0;
    if (listing.truncated) {
      out.push(listing.entryCount != null && listing.entryCount > got
        ? ["archiveCut", got, listing.entryCount]
        : ["archiveIncomplete", got]);
      out.push(["archiveSeeAll"]);
    }
    return out;
  }

  globalThis.AuroArchive = {
    ARCHIVE_EXTENSIONS,
    ARCHIVE_PAGE,
    ARCHIVE_FORMATS,
    isArchiveName,
    archiveUrlPatterns,
    archiveName,
    fold,
    archivePath,
    archiveRows,
    archiveFailure,
    archiveAlerts,
  };
})();
