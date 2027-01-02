// État des tâches tenu à jour par `sync.snapshot` et les notifications du moteur
// (SPEC §6.5, §6.10). Sans lien avec la page : testé seul (ui/tests).
//
// Règles de la SPEC §6.10 :
// - s'abonner, puis charger l'instantané ; ignorer les notifications de révision
//   inférieure ou égale à la sienne ;
// - `rev` augmente de 1 à chaque changement (tâches et files, les deux sujets suivis) :
//   un trou signale une notification perdue, il faut recharger l'instantané ;
// - l'avancement porte la révision courante sans l'augmenter.

/// Branches de l'arborescence : tout, pas encore terminé, terminé.
export const GROUPS = ["all", "incomplete", "completed"];

/// Types de fichier, d'après l'extension du nom ; « other » pour le reste.
export const CATEGORIES = ["compressed", "documents", "images", "music", "programs", "video", "other"];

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

/// Nom affiché d'une tâche : celui du fichier, ou le nom provisoire avant préparation.
export const taskFileName = (task) => task.fileName || task.displayName || "";

/// Texte comparé sans casse ni accents, de même longueur que l'original (positions
/// identiques) : « Empreinte » trouve « empreinte », « deja » trouve « déjà ».
export function fold(text) {
  let out = "";
  for (const c of text) {
    const f = c.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    out += f.length === c.length ? f : c;
  }
  return out;
}

// ---------- Recherche à syntaxe (phase 9, SPEC §7.23) ----------
//
// Même lecteur que le moteur (`crates/engine/src/search.rs`), vérifié par le même jeu
// d'exemples (`crates/engine/src/search/examples.json`) : toute règle changée ici se recopie
// là-bas. La lecture n'échoue jamais : un mot-clé illisible est cherché comme du texte.

/// Plus grand nombre de termes lus ; les suivants sont ignorés.
export const MAX_SEARCH_TERMS = 32;
/// Plus grande taille ou durée lisible (entier exact en JavaScript).
const MAX_SAFE = 9007199254740992;

const isSearchSpace = (c) => c === " " || c === "\t" || c === "\n" || c === "\r" || c === "\u00a0" || c === "\u3000";

function trimSearchSpaces(text) {
  const chars = [...text];
  let start = 0;
  let end = chars.length;
  while (start < end && isSearchSpace(chars[start])) start++;
  while (end > start && isSearchSpace(chars[end - 1])) end--;
  return chars.slice(start, end).join("");
}

const SEARCH_TYPES = new Map(Object.entries({
  video: "video", videos: "video",
  music: "music", musique: "music", musiques: "music", audio: "music",
  documents: "documents", document: "documents",
  compressed: "compressed", archive: "compressed", archives: "compressed",
  images: "images", image: "images",
  programs: "programs", program: "programs", programme: "programs", programmes: "programs",
  other: "other", others: "other", autre: "other", autres: "other",
}));

const SEARCH_STATES = new Map(Object.entries({
  completed: "completed", termine: "completed", terminee: "completed", termines: "completed",
  terminees: "completed", fini: "completed", finis: "completed",
  failed: "failed", echec: "failed", echecs: "failed", erreur: "failed", erreurs: "failed",
  cancelled: "cancelled", canceled: "cancelled", annule: "cancelled", annulee: "cancelled",
  annules: "cancelled", annulees: "cancelled",
  queued: "queued", attente: "queued",
  active: "active", actif: "active", actifs: "active", actives: "active",
  paused: "paused", pause: "paused",
  seeding: "seeding", partage: "seeding",
}));

const SEARCH_SCANS = new Map(Object.entries({
  clean: "clean", sain: "clean", saine: "clean", sains: "clean", saines: "clean",
  suspect: "suspect", suspects: "suspect", suspecte: "suspect", suspectes: "suspect",
  error: "error", errors: "error", erreur: "error", erreurs: "error",
  none: "none", aucune: "none", aucun: "none",
}));

const DUPLICATE_WORDS = ["doublon", "doublons", "duplicate", "duplicates"];

/// Termes du texte saisi, `MAX_SEARCH_TERMS` au plus : `{text}`, `{site: []}`, `{tag: []}`,
/// `{type: []}`, `{ext: []}`, `{size, bytes}`, `{since: {date | days}}`,
/// `{before: {date | days}}`, `{state: []}`, `{scan: []}`, `{duplicate: true}` ;
/// `not: true` : exclu.
export function parseSearch(text) {
  const chars = [...(text ?? "")];
  const terms = [];
  const push = (not, what) => terms.push(not ? { ...what, not: true } : what);
  let i = 0;
  while (i < chars.length && terms.length < MAX_SEARCH_TERMS) {
    if (isSearchSpace(chars[i])) {
      i++;
      continue;
    }
    let not = false;
    if (chars[i] === "-" && i + 1 < chars.length && !isSearchSpace(chars[i + 1])) {
      not = true;
      i++;
    }
    if (chars[i] === '"') {
      // Phrase : jusqu'au guillemet suivant, ou jusqu'à la fin.
      i++;
      const start = i;
      while (i < chars.length && chars[i] !== '"') i++;
      const phrase = fold(trimSearchSpaces(chars.slice(start, i).join("")));
      i++;
      if (phrase) push(not, { text: phrase });
      continue;
    }
    // Mot : jusqu'à un espace hors guillemets ; les guillemets du mot sont retirés, le
    // premier deux-points hors guillemets sépare le mot-clé.
    let word = "";
    let colon = -1;
    let quoted = false;
    let inQuotes = false;
    while (i < chars.length && (inQuotes || !isSearchSpace(chars[i]))) {
      const c = chars[i++];
      if (c === '"') {
        inQuotes = !inQuotes;
        quoted = true;
        continue;
      }
      if (c === ":" && colon < 0 && !inQuotes) colon = word.length;
      word += c;
    }
    if (!word) continue;
    push(not, readSearchWord(word, colon, quoted) ?? { text: fold(word) });
  }
  return terms;
}

function readSearchWord(word, colon, quoted) {
  if (colon > 0) {
    const value = word.slice(colon + 1);
    const list = (key, read) => {
      const items = searchValues(value, read);
      return items ? { [key]: items } : null;
    };
    const when = (key) => {
      const w = readSearchWhen(value);
      return w ? { [key]: w } : null;
    };
    switch (fold(word.slice(0, colon))) {
      case "site": return list("site", noLeadingDot);
      case "tag": return list("tag", (v) => v);
      case "type": return list("type", (v) => SEARCH_TYPES.get(v));
      case "ext": return list("ext", noLeadingDot);
      case "fichier": case "file": return list("file", (v) => v);
      case "depuis": case "since": return when("since");
      case "avant": case "before": return when("before");
      case "etat": case "state": return list("state", (v) => SEARCH_STATES.get(v));
      case "analyse": case "scan": return list("scan", (v) => SEARCH_SCANS.get(v));
      default: return null;
    }
  }
  if (word.startsWith("<") || word.startsWith(">")) return readSearchSize(word);
  if (!quoted && DUPLICATE_WORDS.includes(fold(word))) return { duplicate: true };
  return null;
}

/// Valeur sans ses points de tête ; `.` seul est illisible.
function noLeadingDot(value) {
  const v = value.replace(/^\.+/, "");
  return v || null;
}

/// Valeurs séparées par des virgules, chacune passée par `fold` puis lue ; aucune vide
/// gardée, et rien de lu si l'une est illisible.
function searchValues(value, read) {
  const out = [];
  for (const raw of value.split(",")) {
    const item = fold(trimSearchSpaces(raw));
    if (!item) continue;
    const got = read(item);
    if (got == null) return null;
    if (!out.includes(got)) out.push(got);
  }
  return out.length ? out : null;
}

/// `>4G`, `>=1.5G`, `<100M`, `<=2Mio` : unités binaires, décimale par point ou virgule.
function readSearchSize(word) {
  const op = [">=", "<=", ">", "<"].find((o) => word.startsWith(o));
  const rest = word.slice(op.length).replace(/[A-Z]/g, (c) => c.toLowerCase());
  const m = /^([0-9]+(?:[.,][0-9]+)?)(?:([kmgt])i?)?[ob]?$/.exec(rest);
  if (!m) return null;
  const power = m[2] ? "kmgt".indexOf(m[2]) + 1 : 0;
  const bytes = Math.floor(Number(m[1].replace(",", ".")) * 1024 ** power);
  return bytes <= MAX_SAFE ? { size: op, bytes } : null;
}

/// `2026`, `2026-03`, `2026-03-01`, ou `30j` (`d`), `2s` (`w`), `6m`, `1a` (`y`).
function readSearchWhen(value) {
  const v = fold(value);
  if (/[a-zA-Z]$/.test(v)) {
    const m = /^([0-9]{1,5})([jdswmay])$/.exec(v);
    if (!m) return null;
    const per = { j: 1, d: 1, s: 7, w: 7, m: 30, a: 365, y: 365 }[m[2]];
    return { days: Number(m[1]) * per };
  }
  const m = /^([0-9]{4})(?:-([0-9]{1,2})(?:-([0-9]{1,2}))?)?$/.exec(v);
  if (!m) return null;
  const year = Number(m[1]);
  if (year < 1970) return null;
  let date = m[1];
  if (m[2] !== undefined) {
    const month = Number(m[2]);
    if (month < 1 || month > 12) return null;
    date += `-${String(month).padStart(2, "0")}`;
    if (m[3] !== undefined) {
      const day = Number(m[3]);
      // Jour 0 du mois suivant : le dernier de celui-ci.
      if (day < 1 || day > new Date(Date.UTC(year, month, 0)).getUTCDate()) return null;
      date += `-${String(day).padStart(2, "0")}`;
    }
  }
  return { date };
}

/// Un nom cherché tel quel, en phrase : « -a.iso » ou « site:x » ne sont pas lus comme des
/// mots-clés ; un nom avec un guillemet reste tel quel.
export function searchPhrase(text) {
  return text && !text.includes('"') ? `"${text}"` : text;
}

/// Début d'une date de la recherche (heure locale du navigateur), ou maintenant moins tant
/// de jours, en millisecondes.
function searchMoment(when, now) {
  if (when.days !== undefined) return now - when.days * 86_400_000;
  const [y, m = 1, d = 1] = when.date.split("-").map(Number);
  return new Date(y, m - 1, d).getTime();
}

/// Groupe d'état d'une tâche, comme `état:` le nomme.
const STATE_GROUP = {
  queued: "queued", retry_wait: "queued",
  active: "active", verifying: "active", post_processing: "active",
  paused: "paused", seeding: "seeding",
  completed: "completed", failed: "failed", cancelled: "cancelled",
};

const hasText = (task, text) =>
  [taskFileName(task), task.displayName ?? "", task.destDir ?? ""].some((s) => fold(s).includes(text));

/// Une tâche répond-elle à un terme ? `null` : impossible à dire (taille inconnue), écartée
/// même exclue, comme dans la bibliothèque. `inside` : les tâches dont un fichier contenu y
/// répond, d'après le moteur (SPEC §7.37).
function taskMeets(task, term, now, inside) {
  const name = taskFileName(task);
  if (term.text !== undefined) {
    // Un mot exclu ne regarde que la tâche elle-même.
    return hasText(task, term.text) || (!term.not && inside?.has(task.taskId) === true);
  }
  if (term.file) {
    return inside?.has(task.taskId) === true
      // Un seul fichier : son nom. Torrents et copies de sites : le moteur seul le sait.
      || (task.kind !== "torrent" && task.kind !== "site" && term.file.some((f) => fold(name).includes(f)));
  }
  if (term.site) {
    const host = (task.host ?? "").toLowerCase();
    return term.site.some((h) => host === h || host.endsWith(`.${h}`));
  }
  // Les tâches n'ont pas de tags (la bibliothèque, si).
  if (term.tag) return false;
  if (term.type) return term.type.includes(category(name));
  if (term.ext) return term.ext.some((e) => fold(name).endsWith(`.${e}`));
  if (term.size) {
    if (task.totalBytes == null) return null;
    const b = task.totalBytes;
    return { ">": b > term.bytes, ">=": b >= term.bytes, "<": b < term.bytes, "<=": b <= term.bytes }[term.size];
  }
  if (term.since || term.before) {
    // Date de fin d'une tâche finie, sinon date d'ajout.
    const at = task.finishedAt ?? task.createdAt;
    if (at == null) return null;
    return term.since ? at >= searchMoment(term.since, now) : at < searchMoment(term.before, now);
  }
  if (term.state) return term.state.includes(STATE_GROUP[task.state]);
  if (term.duplicate) return task.state === "paused" && task.pauseReason === "duplicate";
  // Verdict de l'analyse antivirus (SPEC §7.26) ; une analyse en cours n'en a pas encore.
  if (term.scan) {
    const state = task.scan?.state;
    return term.scan.includes(state && state !== "pending" ? state : "none");
  }
  return false;
}

/// La tâche répond à la recherche de la liste (Ctrl+F, étape 8.3c ; syntaxe depuis la
/// phase 9) : chaque terme, sans casse ni accents (texte dans son nom ou son dossier) ; un
/// texte vide garde tout. `query` : le texte saisi, ou ses termes déjà lus (`parseSearch`) ;
/// `found` : ce que le moteur a trouvé dans les fichiers contenus (`fileHits`).
export function matchesSearch(task, query, now = Date.now(), found = null) {
  const terms = Array.isArray(query) ? query : parseSearch(query);
  return terms.every((term, i) => {
    const meets = taskMeets(task, term, now, found?.get(i));
    return meets !== null && meets !== Boolean(term.not);
  });
}

/// La recherche porte-t-elle sur les fichiers contenus (SPEC §7.37) ? Sinon, rien à demander.
export const asksFiles = (terms) => terms.some((term) => term.file || (term.text !== undefined && !term.not));

/// Réponse de `task.findFiles`, par rang de terme puis par tâche.
export const fileHits = (result) =>
  new Map((result?.terms ?? []).map((hit) => [hit.index, new Map(hit.tasks.map((h) => [h.taskId, h]))]));

/// Les fichiers contenus qui font trouver une tâche : ceux du terme le plus précis, sans ceux
/// d'un mot que la tâche a déjà dans son nom ou son dossier. `null` : rien à montrer.
export function insideOf(task, terms, found) {
  let best = null;
  terms.forEach((term, i) => {
    const hit = found?.get(i)?.get(task.taskId);
    if (!hit || term.not || (term.text !== undefined && hasText(task, term.text))) return;
    if (!best || hit.count < best.count) best = hit;
  });
  // Torrent d'un seul fichier : déjà son nom.
  return best?.count === 1 && best.names[0] === taskFileName(task) ? null : best;
}

/// « Contient : notice.pdf et 3 autres » : le nom du premier fichier trouvé, sans ses dossiers.
export function insideText(inside, t) {
  if (!inside) return "";
  const name = inside.names[0].split("/").pop();
  const more = inside.count - 1;
  if (!more) return t("Contient : {0}", name);
  return more === 1 ? t("Contient : {0} et 1 autre", name) : t("Contient : {0} et {1} autres", name, more);
}

/// Chemins des fichiers trouvés, trois au plus, et ceux qui ne sont pas montrés.
export function insideLines(inside, t) {
  if (!inside) return [];
  const more = inside.count - inside.names.length;
  return [...inside.names, ...(more === 1 ? [t("et 1 autre")] : more > 1 ? [t("et {0} autres", more)] : [])];
}

/// Type d'un fichier d'après son extension ; les archives découpées (`.r00`, `.7z.001`)
/// sont des archives.
export function category(name) {
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return "other";
  const ext = name.slice(dot + 1).toLowerCase();
  if (/^(r|z)\d\d$|^\d{3}$/.test(ext)) return "compressed";
  return CATEGORY_OF.get(ext) ?? "other";
}

/// La tâche est dans cette branche : les tâches annulées ne sont que sous « tout ».
export function inGroup(task, group) {
  if (group === "completed") return task.state === "completed";
  if (group === "incomplete") return task.state !== "completed" && task.state !== "cancelled";
  return true;
}

/// Vue de l'arborescence : `all`, `incomplete/video`, `queue:<id>` (le travail restant
/// d'une file).
export function inView(task, view) {
  if (view.startsWith("queue:")) return task.queueId === view.slice(6) && inGroup(task, "incomplete");
  const [group, cat] = view.split("/");
  return inGroup(task, group) && (!cat || category(taskFileName(task)) === cat);
}

/// Colonnes du tableau, dans l'ordre d'affichage.
export const COLUMNS = ["name", "size", "progress", "state", "eta", "rate", "added"];

/// Colonnes dont la valeur change avec l'avancement : la liste se retrie à chaque lot.
export const LIVE_COLUMNS = new Set(["progress", "eta", "rate", "size"]);

const STATE_ORDER = ["active", "retry_wait", "queued", "verifying", "post_processing", "seeding",
  "paused", "failed", "completed", "cancelled"];

function fraction(task) {
  if (task.state === "completed") return 1;
  return task.totalBytes > 0 ? Math.min(task.doneBytes ?? 0, task.totalBytes) / task.totalBytes : -1;
}

const KEYS = {
  name: (task) => taskFileName(task),
  size: (task) => task.totalBytes ?? -1,
  progress: fraction,
  state: (task) => STATE_ORDER.indexOf(task.state),
  // Sans estimation, à la fin dans l'ordre croissant.
  eta: (task) => (task.state === "active" && task.etaS != null ? task.etaS : Infinity),
  rate: (task) => task.bps ?? 0,
  added: (task) => task.createdAt ?? 0,
};

const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/// Trie les tâches selon une colonne ; à égalité, les plus récentes d'abord
/// (identifiants UUID v7, ordonnés dans le temps).
export function sortTasks(tasks, column = "added", descending = true) {
  const key = KEYS[column] ?? KEYS.added;
  const sign = descending ? -1 : 1;
  const compare = column === "name"
    ? (a, b) => byName.compare(a, b)
    : (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  return tasks
    .map((task) => ({ task, value: key(task) }))
    .sort((a, b) => sign * compare(a.value, b.value)
      || (a.task.taskId < b.task.taskId ? 1 : a.task.taskId > b.task.taskId ? -1 : 0))
    .map(({ task }) => task);
}

// Actions permises par la table des états (SPEC §5.5).
// `verifying` : le calcul de l'empreinte s'interrompt, et reprend depuis le début (F-11).
// `seeding` : arrêter un torrent qui partage le termine (SPEC §7.16), ses fichiers restent.
export const canPause = (state) => ["queued", "active", "retry_wait", "verifying", "seeding"].includes(state);
export const canResume = (state) => ["paused", "failed"].includes(state);
export const canCancel = (state) =>
  ["queued", "active", "paused", "retry_wait", "verifying", "seeding"].includes(state);
// Retrait de la liste (`task.remove`) : tâches finies seulement.
export const canRemove = (state) => ["completed", "failed", "cancelled"].includes(state);
/// Détail d'une tâche (`task.get` avec segments) à relire : sauf s'il a été lu une fois la
/// tâche finie. Un détail lu pendant le téléchargement montre encore des segments en
/// réception, même si la tâche s'est terminée depuis. `stateRev` : révision du dernier
/// changement d'état connu de la tâche ; un détail lu à une autre se relit (tâche relancée
/// qui a fini de nouveau entre deux lectures).
export const detailsOutdated = (details, taskId, stateRev = null) =>
  details?.taskId !== taskId
  || (details.stateRev ?? null) !== (stateRev ?? null)
  || !["completed", "failed", "cancelled"].includes(details.state);
// Retéléchargement depuis le début (`task.restart`) : tout ce qui ne tourne pas ni n'attend
// son tour.
export const canRestart = (state) => ["completed", "failed", "cancelled", "paused", "retry_wait"].includes(state);
/// « Déplacer/Renommer » et « Actualiser l'adresse » (SPEC §7.12 et §7.13) : une tâche qui ne
/// tourne pas, et dont le fichier n'est pas déjà en cours de déplacement.
/// Seulement un fichier HTTP : un torrent n'a ni adresse à actualiser, ni nom ou dossier à
/// changer (SPEC §6.5) ; une vidéo non plus (sous-titres, adresse de la page, SPEC §7.17).
export const canRelocate = (task) =>
  (task.kind ?? "http") === "http" && !task.moving
  && ["queued", "paused", "retry_wait", "failed", "cancelled", "completed"].includes(task.state);
/// Lien neuf attendu du navigateur (SPEC §7.13 bis) : un fichier HTTP arrêté, ni fini ni annulé.
export const canAwaitLink = (task) =>
  canRelocate(task) && ["queued", "retry_wait", "paused", "failed"].includes(task.state);
/// Empreinte attendue (F-11) : modifiable tant que le fichier n'est ni terminé, ni annulé, ni en
/// cours de vérification. Un torrent vérifie ses morceaux lui-même ; une vidéo est assemblée
/// sur place, sans empreinte publiée.
export const canSetChecksum = (task) =>
  (task.kind ?? "http") === "http" && ["queued", "active", "paused", "retry_wait", "failed"].includes(task.state);
/// Fichiers d'un torrent à choisir (`task.setFiles`, SPEC §6.5) : pas une fois reçu ni annulé.
export const canChooseFiles = (task) =>
  task.kind === "torrent" && ["queued", "active", "paused", "retry_wait", "failed"].includes(task.state);
/// Un torrent qui partage a fini de recevoir : supprimé, il garde ses fichiers sauf demande,
/// comme un téléchargement terminé.
export const isFinishedDownload = (task) => task.state === "completed" || task.state === "seeding";

/// Lien magnet (BitTorrent).
export const isMagnet = (text) => /^magnet:\?/i.test(text.trim());

/// Ratio de partage d'un torrent : octets envoyés sur sa taille ; `null` s'il est inconnu.
export function shareRatio(task) {
  if (task.uploadedBytes == null || !(task.totalBytes > 0)) return null;
  return task.uploadedBytes / task.totalBytes;
}

const HEX_LENGTHS = { 64: "sha256", 40: "sha1", 32: "md5" };

/// Empreinte écrite par l'utilisateur : « sha256:… », « sha1:… », « md5:… », ou la valeur
/// seule, dont la longueur donne l'algorithme (comme `auro --checksum`). Rend
/// `{ checksum: {algo, value} }`, `{ checksum: null }` pour un champ vide, ou `{ error }`.
export function parseChecksum(text) {
  let value = (text ?? "").trim();
  if (!value) return { checksum: null };
  let algo = null;
  const colon = value.indexOf(":");
  if (colon >= 0) {
    algo = value.slice(0, colon).trim().toLowerCase().replace("-", "");
    value = value.slice(colon + 1).trim();
    if (!Object.values(HEX_LENGTHS).includes(algo)) return { error: "algo" };
  }
  algo ??= HEX_LENGTHS[value.length] ?? null;
  if (!algo) return { error: "length" };
  const length = Number(Object.keys(HEX_LENGTHS).find((n) => HEX_LENGTHS[n] === algo));
  if (value.length !== length || !/^[0-9a-fA-F]+$/.test(value)) return { error: "value" };
  return { checksum: { algo, value: value.toLowerCase() } };
}

/// Nom affiché d'un algorithme d'empreinte.
export const ALGO_LABELS = { sha256: "SHA-256", sha1: "SHA-1", md5: "MD5" };

/// Sources d'une tâche HTTP, la référence comprise (SPEC §7.7).
export const MAX_SOURCES = 16;

/// Nom de fichier Metalink (F-27, SPEC §7.7) : `.meta4` ou `.metalink`.
export const isMetalinkName = (name) => /\.(meta4|metalink)$/i.test((name ?? "").trim());

/// Adresse HTTP(S) d'un fichier Metalink : son chemin finit par `.meta4` ou `.metalink`
/// (paramètres et ancre exclus). Le moteur la lit lui-même (`metalink.read`).
export const isMetalinkUrl = (text) =>
  /^https?:\/\/[^?#\s]*\.(meta4|metalink)([?#]\S*)?$/i.test((text ?? "").trim());

/// Adresse qu'un plugin d'hébergeur pourrait lire (SPEC §7.20) : une page HTTP(S), pas un
/// Metalink. Le moteur dit lui-même quel plugin la prend en charge (`plugin.match`).
export const pluginCandidate = (url) => /^https?:\/\//i.test(url ?? "") && !isMetalinkUrl(url);

/// Nom d'un lien rendu par un plugin : le sien, sinon la fin de son adresse, sinon l'adresse.
export const pluginLinkName = (link) =>
  link.name || link.url.split(/[?#]/)[0].split("/").pop() || link.url;

/// Adresse HTTP ou HTTPS : la seule que prend un miroir.
const isWebUrl = (text) => /^https?:\/\/\S+$/i.test(text);

/// Miroirs écrits dans la boîte « Ajouter » (SPEC §7.7), un par ligne, pour les adresses de
/// la première zone : ils ne valent que pour une seule adresse HTTP. Rend `{ mirrors }`
/// (liste vide sans miroir) ou `{ error }` : `many` (plusieurs adresses ou fichiers),
/// `torrent`, `metalink` (il donne ses miroirs lui-même), `transfer` (adresse FTP ou SFTP), `scheme` (pas une adresse HTTP), `twice` (adresse donnée deux fois), `count`
/// (plus de 16 sources) ; `url` est alors l'adresse en cause.
export function parseMirrors(text, urls, torrents = 0, metalinks = 0) {
  const mirrors = (text ?? "").split(/\s+/).filter(Boolean);
  if (!mirrors.length) return { mirrors };
  if (urls.length + torrents + metalinks > 1) return { error: "many" };
  if (metalinks > 0 || urls.some(isMetalinkUrl)) return { error: "metalink" };
  if (torrents > 0 || urls.some(isMagnet)) return { error: "torrent" };
  if (urls.some(isFileTransferUrl)) return { error: "transfer" };
  const bad = mirrors.find((m) => !isWebUrl(m));
  if (bad) return { error: "scheme", url: bad };
  const seen = new Set(urls);
  for (const m of mirrors) {
    if (seen.has(m)) return { error: "twice", url: m };
    seen.add(m);
  }
  if (urls.length + mirrors.length > MAX_SOURCES) return { error: "count" };
  return { mirrors };
}

/// Miroir à ajouter dans les Propriétés (`task.addSource`) : un fichier HTTP pas encore fini
/// ni annulé ; une vidéo ou un torrent n'a qu'une source, une adresse FTP ou SFTP (`url`, celle
/// de la tâche) aussi (SPEC §7.22).
export const canAddMirror = (task, url) =>
  (task.kind ?? "http") === "http" &&
  !isFileTransferUrl(url) &&
  ["queued", "active", "paused", "retry_wait", "failed"].includes(task.state);

/// Adresse FTP, FTPS ou SFTP (F-08, SPEC §7.22) : une seule source, sans miroir.
export const isFileTransferUrl = (url) => /^(ftp|ftps|sftp):\/\//i.test((url ?? "").trim());

/// Serveur SSH d'une adresse `sftp://` : `{host, port}` (22 par défaut), nommé comme le
/// moteur le nomme (minuscules, IPv6 sans crochets) ; `null` pour une autre adresse.
export function sshServer(url) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (parsed.protocol !== "sftp:" || !parsed.hostname) return null;
  const host = parsed.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  return { host, port: parsed.port ? Number(parsed.port) : 22 };
}

/// Clé en attente (`pending` de `hostkey.list`) du serveur de l'adresse `url`, ou `null`.
export function pendingKeyFor(keys, url) {
  const server = sshServer(url);
  if (!server) return null;
  return (keys?.pending ?? []).find((k) => k.host === server.host && k.port === server.port) ?? null;
}

/// Une tâche arrêtée par la clé de son serveur SSH, inconnue ou changée.
export const blockedByHostKey = (task) =>
  task.state === "failed" && (task.errorCode === "HOST_KEY_UNKNOWN" || task.errorCode === "HOST_KEY_CHANGED");

/// Nom court d'une source : « principale » pour la référence, sinon « miroir N » (son rang).
/// Rend la clé du texte et son numéro, à traduire par l'appelant.
export const sourceName = (source) => (source.rank === 0 ? ["Principale"] : ["Miroir {0}", source.rank]);

/// Textes des états d'une source (SPEC §6.5), comme ceux de la CLI.
export const SOURCE_STATES = {
  unknown: "À vérifier",
  ok: "Bonne",
  slow: "Lente",
  failed: "Écartée",
};

/// Ce qu'un changement demande à l'affichage.
function outcome() {
  return {
    /// Tâches à redessiner.
    changed: new Set(),
    /// L'ordre ou le contenu de la liste peut avoir changé.
    list: false,
    /// Une notification a été perdue : recharger l'instantané.
    resync: false,
    /// Tâches terminées ou en échec, à annoncer : `{taskId, to}`.
    finished: [],
    /// Les limites globales ont changé.
    limits: false,
    /// Les réglages du moteur (dossier des téléchargements) ont changé.
    settings: false,
    /// Les planifications, les files ou l'action de fin annoncée ont changé.
    planning: false,
    /// Le refus d'une action de fin par le système, à montrer.
    endActionError: null,
    /// Déplacements vers un autre volume qui ont échoué, à montrer : `{taskId, error}`.
    moveErrors: [],
    /// Avertissements du moteur, à montrer : `{code, message, taskId}` (SPEC §6.5).
    warnings: [],
    /// L'interface réseau des torrents est apparue ou a disparu (SPEC §7.16).
    torrentInterface: false,
    /// L'état des outils de la vidéo a changé (SPEC §7.17).
    tools: false,
    /// Les projets enregistrés ont changé (SPEC §7.18 quater).
    projects: false,
  };
}

function merge(into, other) {
  for (const id of other.changed) into.changed.add(id);
  into.list ||= other.list;
  into.resync ||= other.resync;
  into.limits ||= other.limits;
  into.settings ||= other.settings;
  into.planning ||= other.planning;
  into.endActionError ??= other.endActionError;
  into.finished.push(...other.finished);
  into.moveErrors.push(...other.moveErrors);
  into.warnings.push(...other.warnings);
  into.torrentInterface ||= other.torrentInterface;
  into.tools ||= other.tools;
  into.projects ||= other.projects;
}

/// Tâche telle que la liste la garde : l'avancement manque à l'instantané.
function fresh(task) {
  return { bps: 0, etaS: null, connections: 0, createdAt: null, finishedAt: null, ...task };
}

const FINAL = new Set(["completed", "failed", "cancelled"]);
/// États où le transfert est fini : le fichier a tous ses octets.
const TRANSFERRED = new Set(["verifying", "post_processing", "seeding", "completed"]);

export class TaskStore {
  constructor() {
    this.tasks = new Map();
    this.queues = new Map();
    /// Limites globales (`limits.get`) ; `null` avant le premier instantané.
    this.limits = null;
    /// Réglages du moteur (`settings.get`), par clé.
    this.settings = {};
    /// Planifications (F-16), par identifiant, avec leur ouverture.
    this.schedules = new Map();
    /// Projets enregistrés (F-44, SPEC §7.18 quater), par identifiant.
    this.projects = new Map();
    /// Action de fin annoncée (`{queueId, action, at}`), ou `null`.
    this.endAction = null;
    /// L'interface réseau des torrents est là, ou aucune n'est demandée (SPEC §7.16).
    this.torrentInterfaceUp = true;
    /// État des outils de la vidéo (`media.tools`), une fois annoncé ; `null` avant.
    this.tools = null;
    /// Révision de l'état chargé ; `null` tant qu'un instantané est attendu.
    this.rev = null;
    /// Notifications reçues en attendant l'instantané.
    this.waiting = [];
  }

  /// Un instantané va être demandé (connexion nouvelle ou rechargement) : les
  /// notifications sont gardées de côté jusqu'à son arrivée. Les tâches restent affichées.
  reset() {
    this.rev = null;
    this.waiting = [];
  }

  /// Charge l'instantané, puis les notifications plus récentes reçues entre-temps.
  load(snapshot) {
    this.tasks = new Map(snapshot.tasks.map((t) => [t.taskId, fresh(t)]));
    this.queues = new Map(snapshot.queues.map((q) => [q.queueId, q]));
    this.limits = snapshot.limits ?? null;
    this.settings = { ...snapshot.settings };
    this.schedules = new Map((snapshot.schedules ?? []).map((s) => [s.scheduleId, s]));
    this.projects = new Map((snapshot.projects ?? []).map((p) => [p.projectId, p]));
    this.endAction = snapshot.endAction ?? null;
    this.torrentInterfaceUp = snapshot.torrentInterfaceUp ?? true;
    this.rev = snapshot.rev;
    const result = outcome();
    result.list = true;
    result.limits = true;
    result.settings = true;
    result.planning = true;
    result.torrentInterface = true;
    result.projects = true;
    for (const id of this.tasks.keys()) result.changed.add(id);
    const waiting = this.waiting;
    this.waiting = [];
    for (const { method, params, now } of waiting) merge(result, this.apply(method, params, now));
    return result;
  }

  /// Applique une notification du moteur ; `now` date la fin d'une tâche, que
  /// `task.stateChanged` ne porte pas (l'instantané suivant donne celle du moteur).
  apply(method, params, now = Date.now()) {
    const result = outcome();
    if (this.rev === null) {
      this.waiting.push({ method, params, now });
      return result;
    }
    switch (method) {
      case "task.progress":
        // Antérieur à l'état chargé : périmé.
        if (params.rev < this.rev) return result;
        // Postérieur : l'avancement porte la révision courante sans l'augmenter (SPEC §6.10),
        // donc des changements d'état ont manqué. Un trou, comme une révision sautée (W13).
        if (params.rev > this.rev) {
          result.resync = true;
          return result;
        }
        for (const item of params.items) {
          const task = this.tasks.get(item.taskId);
          if (!task) continue;
          Object.assign(task, item);
          result.changed.add(item.taskId);
        }
        return result;
      case "engine.warning":
        // Notifications perdues : propre à la connexion, sans révision.
        if (params.code === "EVENTS_LOST") {
          result.resync = true;
          return result;
        }
        // Les autres (yt-dlp mis à jour, sous-titres manquants…) sont numérotées.
        break;
      case "task.added":
      case "task.stateChanged":
      case "task.updated":
      case "task.removed":
      case "queue.updated":
      case "limits.updated":
      case "settings.updated":
      case "schedule.updated":
      case "schedule.removed":
      case "project.updated":
      case "engine.endAction":
      // Réseau utilisable ou non (SPEC §7.15, application Android) : numérotée, sans effet ici.
      case "engine.network":
      case "engine.torrentInterface":
      case "media.tools":
        break;
      default:
        return result;
    }
    // Déjà compris dans l'état chargé.
    if (params.rev <= this.rev) return result;
    if (params.rev > this.rev + 1) result.resync = true;
    this.rev = params.rev;
    switch (method) {
      case "task.added":
        this.tasks.set(params.task.taskId, fresh(params.task));
        result.changed.add(params.task.taskId);
        result.list = true;
        break;
      case "task.stateChanged": {
        const task = this.tasks.get(params.taskId);
        if (!task) {
          result.resync = true;
          break;
        }
        task.state = params.to;
        // Révision de ce changement : le détail lu avant se relit (`detailsOutdated`).
        task.stateRev = params.rev;
        task.pauseReason = params.pauseReason ?? null;
        task.errorCode = params.errorCode ?? null;
        if (params.to !== "active") {
          task.bps = 0;
          task.etaS = null;
          task.connections = 0;
        }
        // Octets lus par la vérification de l'empreinte : seulement pendant celle-ci.
        if (params.to !== "verifying") task.verifiedBytes = null;
        // Tous les octets sont là : le dernier `task.progress` a pu partir avant la fin du
        // transfert, et une commande de fin en échec garde le fichier complet (§7.21).
        if (TRANSFERRED.has(params.to) && task.totalBytes > 0) task.doneBytes = task.totalBytes;
        task.finishedAt = FINAL.has(params.to) ? now : null;
        result.changed.add(params.taskId);
        // Change de branche, ou de place dans un tri par état.
        result.list = true;
        if (params.to === "completed" || params.to === "failed") {
          result.finished.push({ taskId: params.taskId, to: params.to });
        }
        break;
      }
      case "task.updated": {
        const task = this.tasks.get(params.taskId);
        if (!task) {
          result.resync = true;
          break;
        }
        const { rev: _rev, taskId: _id, moveError, ...fields } = params;
        Object.assign(task, fields);
        // Échec d'une copie vers un autre volume : annoncé, pas gardé dans la tâche.
        if (moveError) result.moveErrors.push({ taskId: params.taskId, error: moveError });
        result.changed.add(params.taskId);
        // Un nom change le type de fichier, donc les vues, et l'ordre par nom.
        result.list = "fileName" in fields || "displayName" in fields || "totalBytes" in fields;
        break;
      }
      case "task.removed":
        // Déjà absente : rien à redessiner, rien de perdu.
        if (this.tasks.delete(params.taskId)) result.list = true;
        break;
      case "queue.updated":
        this.queues.set(params.queue.queueId, params.queue);
        result.planning = true;
        // L'ouverture de la file change l'état affiché de ses tâches en attente.
        this.touchQueue(params.queue.queueId, result);
        break;
      case "schedule.updated":
        this.schedules.set(params.schedule.scheduleId, params.schedule);
        result.planning = true;
        for (const q of this.queues.values()) {
          if (q.scheduleId === params.schedule.scheduleId) this.touchQueue(q.queueId, result);
        }
        break;
      case "schedule.removed":
        this.schedules.delete(params.scheduleId);
        result.planning = true;
        break;
      case "project.updated": {
        // Sa tâche peut changer de nom affiché (« Fichiers : … ») : la liste se redessine.
        const before = this.projects.get(params.projectId)?.taskId;
        if (params.project) this.projects.set(params.projectId, params.project);
        else this.projects.delete(params.projectId);
        result.projects = true;
        for (const id of [before, params.project?.taskId]) {
          if (id && this.tasks.has(id)) result.changed.add(id);
        }
        break;
      }
      case "engine.endAction":
        this.endAction = params.pending ?? null;
        result.endActionError = params.error ?? null;
        result.planning = true;
        break;
      case "limits.updated": {
        const { rev: _rev, ...limits } = params;
        this.limits = limits;
        result.limits = true;
        break;
      }
      case "settings.updated":
        Object.assign(this.settings, params.values);
        result.settings = true;
        break;
      case "engine.torrentInterface":
        this.torrentInterfaceUp = params.up !== false;
        result.torrentInterface = true;
        break;
      case "media.tools": {
        const { rev: _rev, ...tools } = params;
        this.tools = tools;
        result.tools = true;
        break;
      }
      case "engine.warning":
        result.warnings.push({ code: params.code, message: params.message, taskId: params.taskId ?? null });
        break;
    }
    return result;
  }

  /// Redessine les tâches d'une file.
  touchQueue(queueId, result) {
    for (const task of this.tasks.values()) {
      if (task.queueId === queueId) result.changed.add(task.taskId);
    }
  }

  /// Projet dont `taskId` est la tâche, ou `null`.
  projectOfTask(taskId) {
    for (const p of this.projects.values()) if (p.taskId === taskId) return p;
    return null;
  }

  /// Mode d'une copie de site : `files` (fichiers seuls) ou `copy` ; d'après son
  /// avancement, sinon son projet (l'instantané ne le dit pas).
  siteMode(task) {
    if (task.site?.mode) return task.site.mode;
    return this.projectOfTask(task.taskId)?.copySite === false ? "files" : "copy";
  }

  /// Projets, par nom.
  projectList() {
    return [...this.projects.values()].sort((a, b) => a.name.localeCompare(b.name));
  }

  /// Planification d'une file, ou `null`.
  scheduleOf(queueId) {
    const id = this.queues.get(queueId)?.scheduleId;
    return id ? this.schedules.get(id) ?? null : null;
  }

  /// La file attend sa plage horaire : planifiée, activée et fermée.
  waitsForWindow(queueId) {
    const s = this.scheduleOf(queueId);
    return Boolean(s && s.enabled && !s.open);
  }

  /// Tâches d'une vue de l'arborescence, triées ; `query` : recherche de la liste.
  list(view, column = "added", descending = true, query = "", found = null) {
    const terms = parseSearch(query);
    const now = Date.now();
    const shown = [...this.tasks.values()].filter((t) => inView(t, view) && matchesSearch(t, terms, now, found));
    return sortTasks(shown, column, descending);
  }

  /// Nombre de tâches de chaque vue : branches, branches par type, files.
  counts() {
    const counts = {};
    const add = (view) => { counts[view] = (counts[view] ?? 0) + 1; };
    for (const task of this.tasks.values()) {
      const cat = category(taskFileName(task));
      for (const group of GROUPS) {
        if (!inGroup(task, group)) continue;
        add(group);
        add(`${group}/${cat}`);
      }
      if (inGroup(task, "incomplete")) add(`queue:${task.queueId}`);
    }
    return counts;
  }

  /// Débit total et nombre de tâches en cours de transfert.
  activity() {
    let bps = 0;
    let active = 0;
    for (const task of this.tasks.values()) {
      if (task.state !== "active") continue;
      active++;
      bps += task.bps ?? 0;
    }
    return { active, bps };
  }
}

// ---------- Historique (F-35) ----------

/// Champ CSV (RFC 4180) : entre guillemets s'il contient le séparateur, un guillemet ou un
/// saut de ligne, les guillemets doublés. Un texte qui commence par `=`, `+`, `-`, `@`, une
/// tabulation ou un retour chariot prend une apostrophe devant : le tableur le lit comme du
/// texte, pas comme une formule (audit S2, décision de l'utilisateur du 2026-12-05 ; un nom
/// de fichier vient du serveur, une note d'un jeton).
export function csvField(text, sep) {
  let s = text == null ? "" : String(text);
  if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`;
  return s.includes(sep) || /["\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

/// Date et heure locales « 2026-11-08 10:30:12 » : se trie comme du texte, et les tableurs
/// la reconnaissent.
export function localStamp(ms) {
  const d = new Date(ms);
  const two = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} `
    + `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
}

/// Historique en CSV : en-têtes `headers` (déjà traduits), une ligne par entrée ; tailles en
/// octets, états par `stateLabel`. Le point-virgule par défaut est celui qu'attendent les
/// tableurs réglés en français ; la marque d'ordre des octets leur fait lire l'UTF-8.
export function historyCsv(items, { headers, stateLabel, sep = ";" }) {
  const line = (fields) => fields.map((f) => csvField(f, sep)).join(sep);
  const lines = [line(headers)];
  for (const h of items) {
    // Bibliothèque (SPEC §7.23) : adresse, page source, tags et note à la suite.
    lines.push(line([
      localStamp(h.finishedAt), stateLabel(h.finalState), h.totalBytes ?? "", h.displayName,
      h.sourceHost ?? "", h.finalPath ?? "", h.sha256 ?? "", h.url ?? "", h.pageUrl ?? "",
      (h.tags ?? []).join(", "), h.note ?? "",
    ]));
  }
  return `\ufeff${lines.join("\r\n")}\r\n`;
}

// ---------- Bibliothèque (SPEC §7.23) ----------

const MIB = 1024 * 1024;

/// Tailles proposées par le filtre de la bibliothèque : bornes de `history.list`.
const LIBRARY_SIZES = {
  small: { maxSize: MIB - 1 },
  medium: { minSize: MIB, maxSize: 100 * MIB - 1 },
  large: { minSize: 100 * MIB, maxSize: 1024 * MIB - 1 },
  huge: { minSize: 1024 * MIB },
};

/// Paramètres de `history.list` pour la recherche et les filtres de la boîte
/// « Bibliothèque » : `type`, `site`, `size` (clé de LIBRARY_SIZES), `days` (« 1 » :
/// depuis minuit, heure locale ; sinon autant de jours en arrière) et `state`, vides pour
/// tous. `now` : l'heure, en millisecondes.
export function libraryParams({ query = "", type = "", site = "", size = "", days = "", state = "", duplicates = false }, now) {
  const params = {};
  // Texte à syntaxe, lu par le moteur (phase 9, SPEC §7.23).
  if (query.trim()) params.search = query.trim();
  if (type) params.types = [type];
  if (site.trim()) params.host = site.trim();
  Object.assign(params, LIBRARY_SIZES[size] ?? {});
  const n = Number(days);
  if (n === 1) {
    const midnight = new Date(now);
    midnight.setHours(0, 0, 0, 0);
    params.after = midnight.getTime();
  } else if (n > 1) {
    params.after = now - n * 86_400_000;
  }
  if (state) params.states = [state];
  // Doublons (F-46) : entrées dont la SHA-256 se répète.
  if (duplicates) params.duplicates = true;
  return params;
}

/// Dossier et nom d'un chemin (barres des deux systèmes).
export function splitPath(path) {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return cut < 0 ? { dir: "", name: path } : { dir: path.slice(0, cut) || path.slice(0, 1), name: path.slice(cut + 1) };
}

/// Tags saisis, séparés par des virgules : bords retirés, vides ignorés (le moteur
/// nettoie le reste).
export function tagsOf(text) {
  return text.split(",").map((t) => t.trim()).filter(Boolean);
}

/// Page source d'une entrée à ouvrir dans le navigateur : celle donnée à l'ajout, sinon
/// l'adresse d'une vidéo ou d'une copie de site, qui est une page ; jamais autre chose
/// qu'une adresse web.
export function sourcePage(entry) {
  const page = entry.pageUrl ?? (["media", "site"].includes(entry.kind) ? entry.url : null);
  return page && /^https?:\/\//i.test(page) ? page : null;
}

/// Autres copies d'une entrée parmi celles de même SHA-256 (F-46) : ni elle-même, ni une
/// entrée au même chemin (le même fichier, retéléchargé au même endroit : audit B3).
export function otherCopies(entry, items) {
  return items.filter((h) => h.historyId !== entry.historyId && h.finalPath !== entry.finalPath);
}

/// Paramètres de `task.add` pour retélécharger une entrée comme elle l'a été (une vidéo par
/// sa page), dans son dossier si `dir` ; `null` si impossible (sans adresse, copie de site).
export function redoParams(entry, dir) {
  if (!entry.url || entry.kind === "site") return null;
  const params = entry.kind === "media"
    ? { media: { pageUrl: entry.url } }
    : { sources: [{ url: entry.url }] };
  if (dir) params.destDir = dir;
  return params;
}

// ---------- Vidéo (SPEC §7.17) ----------

/// Un format a de l'image (codec connu, ou codecs inconnus mais une hauteur : yt-dlp le
/// prend pour complet).
const hasVideo = (f) => Boolean(f.vcodec) || (!f.vcodec && !f.acodec && f.height > 0);
/// Un format n'a que du son.
const audioOnly = (f) => !f.vcodec && Boolean(f.acodec);

/// Taille d'un format : `{bytes, approx}`, ou `null` si inconnue.
const sizeOf = (f) => (f.filesize > 0 ? { bytes: f.filesize, approx: Boolean(f.filesizeApprox) } : null);

function addSizes(a, b) {
  if (!a) return null;
  if (!b) return a;
  return { bytes: a.bytes + b.bytes, approx: a.approx || b.approx };
}

/// Qualités proposées après l'analyse d'une page (`media.probe`) : « meilleure », chaque
/// hauteur d'image (de la plus grande à la plus petite), puis « son seul » s'il existe.
/// Chacune porte son sélecteur de yt-dlp (`null` : celui du moteur) et une taille estimée
/// (image et meilleur son), ou `null`. Les formats protégés (DRM) sont écartés.
export function qualityChoices(probe) {
  const formats = (probe?.formats ?? []).filter((f) => !f.drm);
  const audios = formats.filter(audioOnly);
  const bestAudio = audios.map(sizeOf).filter(Boolean).sort((a, b) => b.bytes - a.bytes)[0] ?? null;
  const heights = [...new Set(formats.filter((f) => hasVideo(f) && f.height > 0).map((f) => f.height))]
    .sort((a, b) => b - a);
  const sizeAt = (height) => {
    const sizes = formats
      .filter((f) => hasVideo(f) && f.height === height)
      .map((f) => {
        const own = sizeOf(f);
        // Image seule : le son s'y ajoute.
        return f.vcodec && !f.acodec ? addSizes(own, bestAudio) : own;
      })
      .filter(Boolean)
      .sort((a, b) => b.bytes - a.bytes);
    return sizes[0] ?? null;
  };
  const choices = [{ key: "best", format: null, height: null, size: heights.length ? sizeAt(heights[0]) : null }];
  for (const height of heights) {
    choices.push({
      key: `h${height}`,
      format: `bv*[height<=${height}]+ba/b[height<=${height}]`,
      height,
      size: sizeAt(height),
    });
  }
  if (audios.length) choices.push({ key: "audio", format: "ba", height: null, size: bestAudio });
  return choices;
}

/// Sélecteur d'un format précis choisi dans le détail : une image seule reçoit le meilleur
/// son, s'il y en a un à part.
export function exactFormat(format, probe) {
  const withAudio = format.vcodec && !format.acodec && (probe?.formats ?? []).some((f) => !f.drm && audioOnly(f));
  return withAudio ? `${format.formatId}+ba` : format.formatId;
}

/// Ce que contient un format, pour l'affichage : `av`, `v`, `a`, ou `?` (codecs inconnus).
export function formatContent(f) {
  if (f.vcodec && f.acodec) return "av";
  if (f.vcodec) return "v";
  if (f.acodec) return "a";
  return "?";
}

// ---------- Analyse de liens (F-29, F-31, SPEC §7.18) ----------

/// Extensions des pages web, comme celles du moteur : un lien vers elles n'est pas un fichier.
// Recopiées du moteur (`linkscan::PAGE_EXTENSIONS`), comparées par ses tests (audit C28).
const PAGE_EXTENSIONS = new Set(["htm", "html", "xhtml", "shtml", "php", "php3", "php5", "asp", "aspx", "jsp", "jspx", "cgi", "pl", "cfm", "do", "action", "py"]);

/// Ce que demande la zone « Analyser des liens » : une seule adresse HTTP(S) qui n'a pas
/// l'air d'un fichier est une page à lire (`{pageUrl}`) ; tout le reste est un texte dont
/// on relève les adresses (`{text}`) ; `null` si la zone est vide.
export function scanRequest(value) {
  const text = (value ?? "").trim();
  if (!text) return null;
  if (/^https?:\/\/\S+$/i.test(text)) {
    const path = text.split(/[?#]/)[0].replace(/^https?:\/\/[^/]*/i, "");
    const last = path.split("/").pop() ?? "";
    const dot = last.lastIndexOf(".");
    const ext = dot > 0 ? last.slice(dot + 1).toLowerCase() : "";
    if (!ext || PAGE_EXTENSIONS.has(ext) || !/^[a-z0-9]{1,10}$/.test(ext)) return { pageUrl: text };
  }
  return { text };
}

/// Une taille écrite : « 800000 », « 500K », « 2M », « 1,5G » (unités binaires, comme la
/// CLI) ; `null` pour un champ vide, `NaN` si elle est illisible.
export function parseSizeText(text) {
  const value = (text ?? "").trim();
  if (!value) return null;
  const match = /^(\d+(?:[.,]\d+)?)\s*([kmgt]?)(?:i?o|i?b)?$/i.exec(value);
  if (!match) return NaN;
  const factor = { "": 1, k: 1024, m: 1024 ** 2, g: 1024 ** 3, t: 1024 ** 4 }[match[2].toLowerCase()];
  return Math.round(Number(match[1].replace(",", ".")) * factor);
}

/// Filtres de l'analyse de liens, lus des champs de la boîte : rend `{ keep(link, size) }`, ou
/// `{ error }` (`min`, `max` : taille illisible ; `regex` : expression illisible, avec
/// `message`). Mêmes règles que `auro links` : pages masquées sauf `all`, extensions sans
/// point ni casse, expression cherchée dans l'adresse (casse comprise), et un filtre de
/// taille écarte un lien de taille inconnue.
export function linkFilter({ extensions = "", min = "", max = "", regex = "", all = false } = {}) {
  const exts = extensions.split(/[\s,;]+/).map((e) => e.trim().replace(/^\./, "").toLowerCase()).filter(Boolean);
  const minSize = parseSizeText(min);
  const maxSize = parseSizeText(max);
  if (Number.isNaN(minSize)) return { error: "min" };
  if (Number.isNaN(maxSize)) return { error: "max" };
  let pattern = null;
  if (regex.trim()) {
    try {
      pattern = new RegExp(regex.trim());
    } catch (e) {
      return { error: "regex", message: e.message };
    }
  }
  const sized = minSize !== null || maxSize !== null;
  return {
    sized,
    keep(link, size) {
      if (!all && link.kind === "page") return false;
      if (exts.length && !exts.includes(link.ext ?? "")) return false;
      if (pattern && !pattern.test(link.url)) return false;
      if (!sized) return true;
      if (size == null) return false;
      return (minSize === null || size >= minSize) && (maxSize === null || size <= maxSize);
    },
  };
}

// ---------- Exploration d'un site (F-42, SPEC §7.18 bis) ----------

/// Pages à ne pas ouvrir, par défaut (décision de l'utilisateur du 2026-11-26), comme
/// `linkscan::crawl::DEFAULT_EXCLUDE` (comparées par un test).
export const DEFAULT_EXCLUDE = "(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]";

/// Modèles de la boîte, à la manière d'IDM : profondeur et types de fichiers (le champ
/// « Extensions ») ; le moteur n'en sait rien. « … du site » : profondeur 5 ; « … d'un
/// niveau en dessous » : 1. La limite de pages n'est jamais changée.
export const CRAWL_TEMPLATES = {
  images: { depth: 5, categories: ["images"] },
  audio: { depth: 1, categories: ["music"] },
  video: { depth: 5, categories: ["video"] },
  files: { depth: 5, categories: ["compressed", "documents", "music", "programs", "video"] },
  documents: { depth: 1, categories: ["documents"] },
};

/// Extensions d'un modèle, pour le champ « Extensions » : « jpg, png, … ».
export function templateExtensions(key) {
  const template = CRAWL_TEMPLATES[key];
  if (!template) return "";
  return template.categories.flatMap((c) => EXTENSIONS[c].split(" ")).join(", ");
}

/// Le modèle que décrivent une profondeur et un champ « Extensions » ; `""` (personnalisé)
/// si aucun.
export function matchingTemplate(depth, extensions) {
  const wanted = extensions.split(/[\s,;]+/).filter(Boolean).join(", ");
  for (const key of Object.keys(CRAWL_TEMPLATES)) {
    if (CRAWL_TEMPLATES[key].depth === depth && templateExtensions(key) === wanted) return key;
  }
  return "";
}

/// Paramètres de `linkscan.crawl` lus des champs : `{params}`, ou `{error}` (`depth`,
/// `maxPages`, `exclude` : valeur refusée, avec `message` pour l'expression).
export function crawlParams(pageUrl, { depth, maxPages, exclude, sameFolder, ignoreRobots }) {
  const d = Number(depth);
  if (!Number.isInteger(d) || d < 1 || d > 5) return { error: "depth" };
  const n = Number(maxPages);
  if (!Number.isInteger(n) || n < 1 || n > 2000) return { error: "maxPages" };
  const pattern = (exclude ?? "").trim();
  if (pattern) {
    // Syntaxe du moteur (Rust) : `(?i)` en tête, que JavaScript n'écrit pas ainsi.
    try {
      new RegExp(pattern.replace(/^\(\?i\)/, ""));
    } catch (e) {
      return { error: "exclude", message: e.message };
    }
  }
  return { params: { pageUrl, depth: d, maxPages: n, exclude: pattern, sameFolder: !!sameFolder, ignoreRobots: !!ignoreRobots } };
}

/// Sous-dossier d'un lien qui garde l'arborescence du site : le sous-dossier choisi, puis
/// son `sitePath` ; 8 parties au plus (celles de `subDir`).
export function siteSubDir(subDir, sitePath) {
  const parts = [...(subDir ?? "").split("/"), ...(sitePath ?? "").split("/")]
    .map((p) => p.trim())
    .filter(Boolean);
  return parts.slice(0, 8).join("/");
}

// ---------- Projets enregistrés (F-44, SPEC §7.18 quater) ----------

/// Nom d'un projet : 100 caractères au plus (`scheduler::projects`).
export const MAX_PROJECT_NAME = 100;

/// Une expression régulière du moteur (Rust) vérifiée par JavaScript : `(?i)` en tête, que
/// JavaScript n'écrit pas ainsi, est retiré ; rend le message d'erreur, ou `null`.
function engineRegexError(pattern) {
  try {
    new RegExp(pattern.replace(/^\(\?i\)/, ""));
    return null;
  } catch (e) {
    return e.message;
  }
}

/// Intervalle d'un projet, en minutes (F-47) : de 15 minutes à 7 jours (`store::projects`).
export const MIN_EVERY = 15;
export const MAX_EVERY = 7 * 24 * 60;

/// Programme d'un projet lu de ses champs (décision du 2026-12-04, étape 8.5c) : `mode`
/// (`manual`, `time` ou `every`), `time` et `days` (heure fixe), `every` et `unit`
/// (`minutes` ou `hours`). `{schedule}` (`null` : à la main), ou `{error}` (`time`, `every`).
export function scheduleParams(f) {
  if (f.mode === "time") {
    if (!/^([01]\d|2[0-3]):[0-5]\d/.test(f.time ?? "")) return { error: "time" };
    const days = [...new Set(f.days ?? [])].filter((d) => Number.isInteger(d) && d >= 1 && d <= 7).sort();
    return { schedule: { time: f.time.slice(0, 5), days } };
  }
  if (f.mode === "every") {
    const text = String(f.every ?? "").trim();
    if (!/^\d{1,6}$/.test(text)) return { error: "every" };
    const minutes = Number(text) * (f.unit === "hours" ? 60 : 1);
    if (minutes < MIN_EVERY || minutes > MAX_EVERY) return { error: "every" };
    return { schedule: { every: minutes } };
  }
  return { schedule: null };
}

/// Champs du programme d'un projet enregistré. Sans intervalle, `every` (en minutes) est
/// celui que les champs proposent ; un intervalle en heures rondes s'écrit en heures.
export function scheduleFields(schedule, every = 60) {
  const minutes = schedule?.every ?? every;
  const hours = minutes % 60 === 0;
  return {
    mode: !schedule ? "manual" : schedule.every ? "every" : "time",
    time: schedule?.time ?? "03:00",
    days: schedule?.days ?? [1, 2, 3, 4, 5, 6, 7],
    every: String(hours ? minutes / 60 : minutes),
    unit: hours ? "hours" : "minutes",
  };
}

/// Paramètres de `project.set` lus des champs de la boîte « Liens » en mode projet :
/// `{params}`, ou `{error}` (`name`, `page`, `depth`, `maxPages`, `exclude`, `min`, `max`,
/// `regex`, `time`, `every`, `subDir` ; `message` pour une expression). `keep` : ce que la
/// boîte ne montre pas et qu'un projet modifié garde (`destDir`, `queueId`, `maxBytes`).
/// « Nouveaux fichiers seulement » ne vaut que pour des fichiers seuls (F-47).
export function projectParams(f, keep = {}) {
  const name = (f.name ?? "").trim();
  if (!name || [...name].length > MAX_PROJECT_NAME) return { error: "name" };
  const request = scanRequest(f.source);
  if (!request?.pageUrl) return { error: "page" };
  const crawl = crawlParams(request.pageUrl, f);
  if (crawl.error) return crawl;
  const minSize = parseSizeText(f.min);
  const maxSize = parseSizeText(f.max);
  if (Number.isNaN(minSize)) return { error: "min" };
  if (Number.isNaN(maxSize)) return { error: "max" };
  const regex = (f.regex ?? "").trim();
  const message = regex ? engineRegexError(regex) : null;
  if (message !== null) return { error: "regex", message };
  const { schedule, error } = scheduleParams(f);
  if (error) return { error };
  const params = {
    name,
    ...crawl.params,
    filters: { extensions: splitList(f.extensions, { extensions: true }), regex: regex || null, minSize, maxSize },
    copySite: !!f.copySite,
    keepTree: !f.copySite && !!f.keepTree,
    schedule,
    newOnly: !f.copySite && !!f.newOnly,
  };
  if (keep.projectId) params.projectId = keep.projectId;
  for (const key of ["destDir", "queueId", "maxBytes"]) {
    if (keep[key] != null) params[key] = keep[key];
  }
  if (f.subDir !== undefined) {
    const parts = subDirParts(f.subDir);
    if (parts === null) return { error: "subDir" };
    if (parts) params.subDir = parts;
  }
  return { params };
}

/// Une taille gardée par un projet, écrite pour le champ : « 10M » si elle tombe juste,
/// sinon en octets ; vide si aucune.
export function sizeField(n) {
  if (n == null) return "";
  for (const [unit, factor] of [["T", 1024 ** 4], ["G", 1024 ** 3], ["M", 1024 ** 2], ["K", 1024]]) {
    if (n >= factor && n % factor === 0) return `${n / factor}${unit}`;
  }
  return String(n);
}

/// Les champs de la boîte « Liens » d'un projet enregistré (« Modifier »).
export function projectFields(p) {
  return {
    name: p.name,
    source: p.pageUrl,
    depth: String(p.depth),
    maxPages: String(p.maxPages),
    exclude: p.exclude ?? "",
    sameFolder: !!p.sameFolder,
    ignoreRobots: !!p.ignoreRobots,
    extensions: (p.filters?.extensions ?? []).join(", "),
    min: sizeField(p.filters?.minSize),
    max: sizeField(p.filters?.maxSize),
    regex: p.filters?.regex ?? "",
    copySite: !!p.copySite,
    keepTree: !!p.keepTree,
    newOnly: !!p.newOnly,
    ...scheduleFields(p.schedule),
  };
}

/// Éléments d'un flux pris à sa première lecture : de 0 à 100, 5 par défaut
/// (`store::projects`).
export const MAX_FEED_FIRST = 100;
export const DEFAULT_FEED_FIRST = 5;
/// Vidéos d'un abonnement prises à sa première lecture, au plus (`MAX_VIDEO_FIRST`).
export const MAX_VIDEO_FIRST = 10;
/// Plafonds de qualité d'un abonnement vidéo (`VideoQuality` du moteur).
export const VIDEO_QUALITIES = ["best", "1080", "720", "480", "audio"];

/// Sélecteur de yt-dlp d'un plafond de qualité (`VIDEO_QUALITIES`) ; `null` : la meilleure,
/// celle du moteur. Recopié de `VideoQuality::format` du moteur, comparé par un test.
export function videoQualityFormat(quality) {
  if (quality === "audio") return "ba/w";
  if (quality !== "best" && VIDEO_QUALITIES.includes(quality)) {
    return `bv*[height<=${quality}]+ba/b[height<=${quality}]/wv*+ba/w`;
  }
  return null;
}

// ---------- Listes de lecture (SPEC §7.29, phase 10, étape 4) ----------

/// Vidéos d'une liste de lecture proposées, au plus (`MAX_PLAYLIST` du moteur).
export const PLAYLIST_MAX = 200;

/// Largeur du rang au début du nom des vidéos d'une liste : celle du plus grand rang de la
/// liste lue, 2 au moins (« 01 », « 007 »). Même règle dans la CLI (`playlist_width`).
export function playlistWidth(entries) {
  const highest = Math.max(1, ...entries.map((e) => e.index).filter(Number.isInteger));
  return Math.max(2, String(highest).length);
}

/// Titre d'une vidéo d'une liste, son rang devant : « 01 Titre » ; sans titre connu, `null`
/// (yt-dlp nommera le fichier).
export function playlistTitle(entry, width) {
  if (!Number.isInteger(entry.index) || typeof entry.title !== "string") return null;
  return `${String(entry.index).padStart(width, "0")} ${entry.title}`;
}

/// Éléments de `task.addBatch` des vidéos cochées d'une liste (SPEC §7.29), dans l'ordre de
/// la liste : `{entry, item}`. `choice` : `chosen` (rangs cochés), `known` (pages déjà dans
/// la bibliothèque : recochées par l'utilisateur, ajoutées sans contrôle), `quality`
/// (`VIDEO_QUALITIES`), `container`, `subtitles`, `startPaused`, `subDir` (celui de
/// l'utilisateur, sous lequel va le dossier de la liste).
export function playlistItems(list, choice) {
  const width = playlistWidth(list.entries);
  const subDir = [choice.subDir, list.folder].filter(Boolean).join("/");
  const format = videoQualityFormat(choice.quality);
  return list.entries.filter((e) => choice.chosen.has(e.index)).map((entry) => {
    const media = { pageUrl: entry.pageUrl };
    const title = playlistTitle(entry, width);
    if (title) media.title = title;
    if (format) media.format = format;
    if (choice.container) media.container = choice.container;
    if (choice.subtitles?.length) media.subtitles = choice.subtitles;
    const item = { media, startPaused: Boolean(choice.startPaused) };
    if (subDir) item.subDir = subDir;
    if (!choice.known?.has(entry.pageUrl)) item.checkDuplicate = true;
    return { entry, item };
  });
}

// ---------- Liens envoyés par le navigateur (SPEC §7.30, phase 10, étape 5) ----------

/// Les liens d'un envoi de l'extension (`linkscan.take`), comme ceux d'une analyse, chacun
/// avec les en-têtes de son ajout : son `Referer` (ce que le navigateur enverrait) et le
/// `User-Agent` du navigateur ; jamais de cookies. Un lien magnet n'en a pas.
export function offeredLinks(offer) {
  return (offer?.links ?? []).map((l) => {
    const link = { url: l.url, name: l.name, ext: l.ext ?? null, kind: l.kind };
    if (l.kind !== "magnet") {
      const headers = {};
      if (l.referer) headers.Referer = l.referer;
      if (offer.userAgent) headers["User-Agent"] = offer.userAgent;
      if (Object.keys(headers).length) link.headers = headers;
    }
    return link;
  });
}

/// Langues de sous-titres écrites dans un champ : séparées par des virgules ou des espaces,
/// casse gardée (« pt-BR ») ; `null` si l'une n'est pas un code (lettres, chiffres, `-`,
/// `_`, 20 au plus), ou s'il y en a plus de 20 (`valid_languages` du moteur).
export function subtitleLanguages(text) {
  const items = [...new Set((text ?? "").split(/[\s,;]+/).map((s) => s.trim()).filter(Boolean))];
  if (items.length > 20 || items.some((l) => !/^[A-Za-z0-9_-]{1,20}$/.test(l))) return null;
  return items;
}

/// Paramètres de `project.set` d'un flux (F-47, étape 8.5c), lus de la boîte « Flux » :
/// `{params}`, ou `{error}` (`name`, `url`, `first`, `videoFirst`, `subtitles`, `time`,
/// `every`, `subDir`). `take` : `files` (fichiers joints) ou `videos` (abonnement vidéo,
/// SPEC §7.23 : `quality`, `subtitles`, `title`, sans les filtres de fichiers). `keep` :
/// ce que la boîte ne montre pas et qu'un flux modifié garde (`projectId`, `destDir`,
/// `queueId`, `filters` : expression et tailles écrites par la ligne de commande).
export function feedParams(f, keep = {}) {
  const name = (f.name ?? "").trim();
  if (!name || [...name].length > MAX_PROJECT_NAME) return { error: "name" };
  const url = (f.url ?? "").trim();
  let parsed = null;
  try {
    parsed = new URL(url);
  } catch {
    // Illisible : refusé ci-dessous.
  }
  if (!parsed || !/^https?:$/.test(parsed.protocol) || !parsed.hostname) return { error: "url" };
  const first = String(f.first ?? "").trim();
  if (!/^\d{1,3}$/.test(first) || Number(first) > MAX_FEED_FIRST) return { error: "first" };
  const videos = f.take === "videos";
  if (videos && Number(first) > MAX_VIDEO_FIRST) return { error: "videoFirst" };
  const languages = videos ? subtitleLanguages(f.subtitles) : [];
  if (!languages) return { error: "subtitles" };
  const { schedule, error } = scheduleParams(f);
  if (error) return { error };
  const params = {
    name,
    kind: "feed",
    pageUrl: url,
    firstItems: Number(first),
    filters: {
      extensions: splitList(f.extensions, { extensions: true }),
      regex: keep.filters?.regex ?? null,
      minSize: keep.filters?.minSize ?? null,
      maxSize: keep.filters?.maxSize ?? null,
    },
    copySite: false,
    schedule,
  };
  if (videos) {
    // Les vidéos n'ont que le filtre du titre : ceux des fichiers partent.
    params.filters = { extensions: [], regex: null, minSize: null, maxSize: null };
    params.feedMode = "videos";
    params.video = {
      quality: VIDEO_QUALITIES.includes(f.quality) ? f.quality : "best",
      subtitles: languages,
    };
    params.titleFilter = (f.title ?? "").trim() || null;
  }
  for (const key of ["projectId", "destDir", "queueId"]) {
    if (keep[key] != null) params[key] = keep[key];
  }
  if (f.subDir !== undefined) {
    const parts = subDirParts(f.subDir);
    if (parts === null) return { error: "subDir" };
    if (parts) params.subDir = parts;
  }
  return { params };
}

/// Les champs de la boîte « Flux » : ceux d'un flux enregistré (« Modifier »), sinon ceux
/// d'un nouveau flux, lu toutes les heures (décision du 2026-12-04).
export function feedFields(p) {
  return {
    name: p?.name ?? "",
    url: p?.pageUrl ?? "",
    first: String(p?.firstItems ?? DEFAULT_FEED_FIRST),
    extensions: (p?.filters?.extensions ?? []).join(", "),
    take: p?.feedMode === "videos" ? "videos" : "files",
    quality: p?.video?.quality ?? "best",
    subtitles: (p?.video?.subtitles ?? []).join(", "),
    title: p?.titleFilter ?? "",
    ...scheduleFields(p ? p.schedule : { every: 60 }),
  };
}

/// Dernière lecture d'un flux : `reading` (lancée, pas finie), `error` (son message),
/// `found` (éléments nouveaux), ou `null` avant la première.
export function feedPass(p) {
  const feed = p?.feed;
  if (p?.lastRunAt && !(feed?.checkedAt >= p.lastRunAt)) return { reading: true };
  if (!feed?.checkedAt) return null;
  if (feed.error) return { error: feed.error };
  return { found: feed.found ?? 0 };
}

/// Un lien classé « page » (sans extension, ou extension de page web) que le serveur décrit
/// comme un fichier (`linkscan.probe`, `kind`) devient un fichier (décision du 2026-11-11) ;
/// jamais l'inverse : un fichier qui rend une page d'erreur reste un fichier.
export const reclassifyLink = (link, probedKind) =>
  link.kind === "page" && probedKind === "file" ? { ...link, kind: "file" } : link;

// --- Interface distante (SPEC §7.19, étape 3c) ---

/// Jeton apporté par l'ancre de l'adresse (`#token=auro_…`, QR code du bureau) ; null sans
/// lui. L'ancre n'est jamais envoyée au serveur.
export function takeHashToken(hash) {
  const params = new URLSearchParams((hash ?? "").replace(/^#/, ""));
  const token = params.get("token");
  return token && /^auro_[A-Za-z0-9_-]{43}$/.test(token) ? token : null;
}

/// Un jeton complet : `auro_` suivi de 43 caractères base64url.
export const isToken = (text) => /^auro_[A-Za-z0-9_-]{43}$/.test(text ?? "");

/// Le jeton contenu dans un texte collé dans la connexion : le jeton seul, l'adresse du QR
/// code (`…#token=auro_…`) ou une ligne qui le contient ; sinon le texte, sans ses espaces.
export function pastedToken(text) {
  const found = (text ?? "").match(/auro_[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/);
  return found ? found[0] : (text ?? "").trim();
}

/// Erreur d'une connexion refusée (`/login`), d'après son statut HTTP.
export function sessionError(status) {
  if (status === 401) return { code: "UNAUTHORIZED", message: "jeton refusé" };
  if (status === 429) return { code: "TOO_MANY_ATTEMPTS", message: "trop d'essais refusés" };
  return { code: "ENGINE_DOWN", message: `serveur : ${status}` };
}

/// Sous-dossier saisi dans la page distante, tel que `task.add` l'attend (`subDir`) : parties
/// séparées par `/` (ou `\`), sans vide ; null s'il contient `.` ou `..` (refusé), "" s'il
/// est vide.
export function subDirParts(text) {
  const parts = (text ?? "").split(/[\\/]+/).map((p) => p.trim()).filter((p) => p !== "");
  if (parts.some((p) => p === "." || p === "..")) return null;
  return parts.join("/");
}

/// Ce que permet une portée (SPEC §6.9) : `read` lit, `add` ajoute, `control` lit, ajoute
/// et agit sur les tâches, `admin` règle aussi le moteur.
export function scopeAllows(scope, need) {
  if (scope === "admin") return true;
  if (scope === "control") return need !== "admin";
  return scope === need;
}

// ---------- Accès à distance (SPEC §7.19, étape 3d) ----------

/// Le réglage `remote.listen` (`127.0.0.1:7380`, `[fd00::20]:7380`) en adresse et port ;
/// null s'il n'a pas cette forme.
export function splitListen(text) {
  const found = /^(?:\[([^\]]+)\]|([^:[\]]+)):(\d{1,5})$/.exec(text ?? "");
  if (!found) return null;
  const port = Number(found[3]);
  return port >= 1 && port <= 65535 ? { host: found[1] ?? found[2], port } : null;
}

/// L'inverse : une adresse IPv6 entre crochets.
export function joinListen(host, port) {
  return host.includes(":") ? `[${host}]:${port}` : `${host}:${port}`;
}

/// L'adresse de la page (`https://192.168.1.20:7380`, une des `urls` de `remote.status`)
/// avec le jeton dans l'ancre, que le navigateur n'envoie jamais au serveur.
export function pageLink(url, token) {
  return `${url.replace(/\/+$/, "")}/#token=${token}`;
}

/// Une adresse de la page qui ne se joint que depuis cet ordinateur.
export function isLoopbackUrl(url) {
  let host;
  try {
    host = new URL(url).hostname.replace(/^\[|\]$/g, "").toLowerCase();
  } catch {
    return false;
  }
  return host === "localhost" || host === "::1" || /^127\./.test(host);
}

/// Adresses qu'aura la page une fois l'accès ouvert, d'après les réglages (même règle que
/// le moteur : HTTP sur la boucle locale, HTTPS ailleurs ; pour une écoute sur toutes les
/// adresses, celles des interfaces ; puis les noms de `remote.hosts`). Le QR code d'un
/// appareil ajouté avant l'ouverture sert ainsi quand elle viendra.
export function plannedUrls(settings, addresses) {
  const listen = splitListen(settings["remote.listen"]) ?? { host: "127.0.0.1", port: 7380 };
  const loopback = listen.host === "localhost" || listen.host === "::1" || /^127\./.test(listen.host);
  const scheme = loopback ? "http" : "https";
  const at = (host) => `${scheme}://${joinListen(host, listen.port)}`;
  let hosts;
  if (listen.host === "0.0.0.0" || listen.host === "::") {
    hosts = (addresses ?? []).map((a) => a.address).filter((ip) => listen.host === "::" || !ip.includes(":"));
  } else {
    hosts = [listen.host];
  }
  const urls = hosts.map(at);
  for (const name of settings["remote.hosts"] ?? []) {
    const url = name.includes(":") ? at(name) : `${scheme}://${name}:${listen.port}`;
    if (!urls.includes(url)) urls.push(url);
  }
  return urls;
}

/// Adresses de la page à proposer pour le QR code : celles du réseau d'abord.
export function qrUrls(urls) {
  return [...(urls ?? [])].sort((a, b) => Number(isLoopbackUrl(a)) - Number(isLoopbackUrl(b)));
}

/// Tracé SVG des modules foncés d'un QR code (`{width, modules}` de l'hôte), décalé de la
/// marge de 4 modules qu'exige la norme.
export function qrPath(width, modules) {
  let d = "";
  for (let y = 0; y < width; y++) {
    for (let x = 0; x < width; x++) {
      if (modules[y * width + x] === "1") d += `M${x + 4} ${y + 4}h1v1h-1z`;
    }
  }
  return d;
}

/// L'écoute suit-elle les réglages enregistrés ? (Le moteur l'ajuste un instant après
/// `settings.set` ; même règle que `auro remote`.)
export function remoteSettled(status, settings) {
  if (!status) return false;
  const wanted = settings["remote.enabled"] === true;
  const applied = status.enabled === wanted
    && (status.listen ?? null) === (settings["remote.listen"] ?? null)
    && JSON.stringify(status.hosts ?? []) === JSON.stringify(settings["remote.hosts"] ?? [])
    && (status.tlsCert ?? null) === (settings["remote.tlsCert"] ?? null);
  const settled = wanted ? status.listening === true || typeof status.error === "string" : !status.listening;
  return applied && settled;
}

// ---------- Règles de rangement (F-32, F-34, SPEC §7.21) ----------

/// Valeurs d'un champ de liste (extensions, domaines) : séparées par des virgules ou des
/// espaces, sans doublon ; les extensions perdent leur point.
export function splitList(text, { extensions = false } = {}) {
  const items = (text ?? "")
    .split(/[\s,;]+/)
    .map((s) => s.trim())
    .map((s) => (extensions ? s.replace(/^\.+/, "").toLowerCase() : s.toLowerCase()))
    .filter(Boolean);
  return [...new Set(items)];
}

/// Arguments d'une commande : un par ligne, lignes vides ignorées (un argument garde ses
/// espaces intérieurs).
export const splitArgs = (text) => (text ?? "").split(/\r?\n/).filter((line) => line.trim() !== "");

/// Règle à envoyer à `rules.set`, depuis les champs de la boîte (textes bruts). `command`
/// vaut null sans programme.
export function ruleFromFields(f) {
  const text = (v) => (v ?? "").trim() || null;
  const program = text(f.program);
  const timeout = Number.parseInt(f.timeout, 10);
  return {
    ...(f.ruleId ? { ruleId: f.ruleId } : {}),
    name: (f.name ?? "").trim(),
    enabled: f.enabled !== false,
    match: {
      categories: [...(f.categories ?? [])],
      extensions: splitList(f.extensions, { extensions: true }),
      domains: splitList(f.domains),
      // Une expression garde ses espaces : ils comptent.
      urlRegex: f.urlRegex ? f.urlRegex : null,
      nameRegex: f.nameRegex ? f.nameRegex : null,
    },
    actions: {
      folder: text(f.folder),
      rename: text(f.rename),
      command: program
        ? { program, args: splitArgs(f.args), ...(Number.isFinite(timeout) ? { timeoutS: timeout } : {}) }
        : null,
      // Extraction de l'archive téléchargée (SPEC §7.28, lot 3) ; la corbeille seulement avec elle.
      extract: f.extract ? { trash: Boolean(f.trash) } : null,
      // Rangement selon l'âge (SPEC §7.33) : un nombre de jours illisible part null, que le
      // moteur refuse en nommant le champ.
      age: f.age ? ageFromFields(f) : null,
    },
  };
}

/// Action « Après N jours » d'une règle, depuis les champs de la boîte ; le dossier ne part
/// qu'avec un déplacement.
function ageFromFields(f) {
  const days = String(f.ageDays ?? "").trim();
  return {
    days: /^\d+$/.test(days) ? Number(days) : null,
    ...(f.ageAction === "trash"
      ? { action: "trash" }
      : { action: "move", folder: (f.ageFolder ?? "").trim() || null }),
  };
}

/// Règle telle que le moteur la rend, remise à la forme de `rules.set` (sans `hasCommand`).
export function ruleForSet(rule) {
  const { hasCommand: _, ...actions } = rule.actions ?? {};
  return { ruleId: rule.ruleId, name: rule.name, enabled: rule.enabled, match: rule.match, actions };
}

/// Résumé d'une règle pour la liste : `{when, then}`, des listes de morceaux
/// `[clé, valeur]` que la page traduit (`type`, `domain`, `url`, `name` ; `folder`,
/// `rename`, `extract` (valeur : la corbeille), `command`, `hasCommand`, `age` (valeur :
/// l'action entière)). `when` vide : toute tâche.
export function ruleSummary(rule) {
  const m = rule.match ?? {};
  const a = rule.actions ?? {};
  const when = [];
  const types = [...(m.categories ?? []), ...(m.extensions ?? [])];
  if (types.length) when.push(["type", types]);
  if (m.domains?.length) when.push(["domain", m.domains]);
  if (m.urlRegex) when.push(["url", m.urlRegex]);
  if (m.nameRegex) when.push(["name", m.nameRegex]);
  const then = [];
  if (a.folder) then.push(["folder", a.folder]);
  if (a.rename) then.push(["rename", a.rename]);
  // Dans l'ordre de la chaîne : l'extraction passe avant la commande (SPEC §7.28).
  if (a.extract) then.push(["extract", a.extract.trash === true]);
  if (a.command) then.push(["command", a.command.program]);
  else if (a.hasCommand) then.push(["hasCommand", true]);
  // Bien après la fin (SPEC §7.33) : en dernier.
  if (a.age) then.push(["age", a.age]);
  return { when, then };
}

/// Champs de la boîte d'une règle, selon le chemin que nomme une erreur du moteur.
const RULE_FIELDS = {
  "match.extensions": "rule-extensions",
  "match.domains": "rule-domains",
  "match.urlRegex": "rule-url-regex",
  "match.nameRegex": "rule-name-regex",
  "actions.folder": "rule-folder",
  "actions.rename": "rule-rename",
  "actions.command": "rule-program",
  "actions.command.program": "rule-program",
  "actions.command.args": "rule-args",
  "actions.command.timeoutS": "rule-timeout",
  "actions.extract": "rule-extract",
  "actions.extract.trash": "rule-trash",
  "actions.age": "rule-age",
  "actions.age.days": "rule-age-days",
  "actions.age.action": "rule-age-action",
  "actions.age.folder": "rule-age-folder",
};

/// Erreur du moteur sur une règle (`rules[0] : actions.folder : …`) : `text`, le message
/// sans ce chemin technique ; `field`, l'identifiant du champ concerné, ou null.
export function ruleError(message) {
  const found = /^rules\[\d+\] : ([\w.]+) : ([\s\S]+)$/.exec(message ?? "");
  if (!found) return { field: null, text: message ?? "" };
  return { field: RULE_FIELDS[found[1]] ?? null, text: found[2] };
}

/// Liste de règles avec celle de rang `index` déplacée de `delta` (−1 : monter, +1 :
/// descendre) ; inchangée au bord.
export function moveRule(rules, index, delta) {
  const to = index + delta;
  if (index < 0 || index >= rules.length || to < 0 || to >= rules.length) return rules;
  const list = [...rules];
  const [rule] = list.splice(index, 1);
  list.splice(to, 0, rule);
  return list;
}

// ---------- Rangement selon l'âge (SPEC §7.33, phase 11, étape 4) ----------

/// Rangements montrés au plus sous la liste des règles ; `auro tidy` les montre tous.
export const TIDY_SHOWN = 20;

/// Pourquoi un fichier reste en place, ou attend le passage suivant (mêmes raisons que
/// `auro tidy`).
const TIDY_REASONS = {
  missing: "fichier introuvable",
  moved: "déplacé ou renommé",
  changed: "modifié depuis son téléchargement",
  not_a_file: "devenu un dossier ou un lien",
  suspect: "suspect pour l'antivirus",
  already_there: "déjà dans ce dossier",
  trash_refused: "refusé par la corbeille",
  user: "gardé à votre demande",
  in_use: "encore utilisé",
  volume: "disque absent",
  disk: "dossier ou copie impossible",
};

/// Un fichier noté par le rangement (`tidyFile` du protocole) : `head` (clé à traduire ;
/// `{0}` : la date `at`, `{1}` : l'emplacement `place`), `day` (vrai : `at` est un jour prévu,
/// sans heure), `reason` (clé à traduire) d'un fichier laissé ou repoussé, `error` (texte du
/// système) et `keepable` : « Garder ce fichier » a encore un sens. null sans rangement. Un
/// jeton ne reçoit pas les chemins : la phrase s'en passe.
export function tidySummary(file) {
  if (!file?.state) return null;
  const trash = file.action === "trash";
  const reason = file.reason ? TIDY_REASONS[file.reason] ?? null : null;
  const summary = { head: "Rangement en cours.", at: null, day: false, place: null, reason, error: file.error ?? null, keepable: false };
  if (file.state === "waiting") {
    if (file.dueAt == null) return { ...summary, head: "La règle ne s'en occupe plus : ce fichier reste en place." };
    const head = trash
      ? "À partir du {0} : mis à la corbeille."
      : file.folder ? "À partir du {0} : déplacé vers {1}." : "À partir du {0} : déplacé dans un autre dossier.";
    return { ...summary, head, at: file.dueAt, day: true, place: file.folder ?? null, keepable: true };
  }
  if (file.state === "done") {
    const head = trash
      ? "Mis à la corbeille le {0}."
      : file.toPath ? "Déplacé le {0} : {1}" : "Déplacé le {0}.";
    return { ...summary, head, at: file.actedAt, place: file.toPath ?? null };
  }
  if (file.state === "kept") return { ...summary, head: "Laissé en place le {0}.", at: file.actedAt };
  return summary;
}

/// Un passage fini (`tidy.done`) a-t-il quelque chose à dire ? Pas pour des fichiers que
/// l'utilisateur a lui-même modifiés ou déplacés.
export const tidyWorthTelling = (report) =>
  (report?.moved ?? 0) + (report?.trashed ?? 0) + (report?.refused ?? 0) > 0;

// ---------- Analyse antivirus (SPEC §7.26, phase 9, étape 6) ----------

/// Délai d'une analyse, en minutes dans la page (le moteur compte en secondes, 60 à 7 200).
export const SCAN_MINUTES = { min: 1, max: 120 };

/// Champs de la rubrique « Antivirus » depuis les réglages (`scan.get`).
export function scanFields(settings) {
  return {
    antivirus: settings?.antivirus ?? "",
    program: settings?.program ?? "",
    args: (settings?.args ?? []).join("\n"),
    minutes: Math.round((settings?.timeoutSeconds ?? 600) / 60),
    enabled: settings?.enabled === true,
  };
}

/// Paramètres de `scan.set` (ou de `scan.test`, sans `enabled`) depuis les champs : programme
/// et arguments seulement pour un autre programme (`custom`), un argument par ligne non vide
/// (les blancs des bords retirés) ; délai en secondes. `null` : délai illisible.
export function scanParams(fields, { withEnabled = true } = {}) {
  const minutes = Number(fields.minutes);
  if (!Number.isInteger(minutes) || minutes < SCAN_MINUTES.min || minutes > SCAN_MINUTES.max) return null;
  const custom = fields.antivirus === "custom";
  const params = {
    antivirus: fields.antivirus || null,
    program: custom ? fields.program.trim() || null : null,
    args: custom ? fields.args.split(/\r?\n/).map((a) => a.trim()).filter(Boolean) : [],
    timeoutSeconds: minutes * 60,
  };
  if (withEnabled) params.enabled = !!fields.enabled && !!params.antivirus;
  return params;
}

/// Une tâche ou une entrée de la bibliothèque jugée suspecte : jamais ouverte (SPEC §7.26).
export const isSuspect = (item) => item?.scan?.state === "suspect";

/// Erreurs de « Chercher sur VirusTotal » : le texte de la page, ou `null` (message du
/// moteur).
export const VIRUSTOTAL_ERRORS = {
  SCAN_NO_KEY: "Aucune clé VirusTotal : ajoutez la vôtre dans Options › Antivirus.",
  SCAN_KEY_REFUSED: "Clé VirusTotal refusée par le service.",
  SCAN_RATE_LIMITED: "Limite de requêtes de la clé VirusTotal atteinte : réessayez plus tard.",
  SOURCE_UNREACHABLE: "VirusTotal ne répond pas : réessayez plus tard.",
};

// ---------- Notifications du moteur (SPEC §7.24, phase 9, étape 4) ----------

/// Événements d'une destination, dans l'ordre de la boîte, et ceux d'une destination neuve.
export const NOTIFY_EVENTS = ["completed", "failed", "newItems", "queueDone", "diskFull", "suspect", "tidied"];
export const NOTIFY_DEFAULT_EVENTS = ["failed", "newItems", "diskFull", "suspect"];

/// Paramètres de `notify.set` depuis les champs de la boîte. `editing` : la destination
/// modifiée (null : nouvelle). Jeton vide : gardé (rien d'envoyé) ; `dropToken` : retiré
/// (`token: null`) ; sinon le jeton tapé, sans les blancs des bords (collé).
export function notifyParams(fields, editing = null) {
  const params = {
    name: fields.name.trim(),
    kind: fields.kind,
    url: fields.url.trim(),
    events: NOTIFY_EVENTS.filter((e) => fields.events.includes(e)),
    discreet: !!fields.discreet,
    enabled: !!fields.enabled,
    language: fields.language === "en" ? "en" : "fr",
  };
  if (editing) params.targetId = editing.targetId;
  const token = (fields.token ?? "").trim();
  if (token) params.token = token;
  else if (editing?.hasToken && fields.dropToken) params.token = null;
  return params;
}

/// Erreur du moteur sur une destination : le champ concerné (identifiant de la boîte), ou
/// null, et le texte à montrer. Les messages du moteur commencent par « demande invalide : »
/// (`EngineError::BadRequest`), retiré, puis par ce qu'ils refusent (`adresse : …`, `jeton : …`).
export function notifyError(message, code = null) {
  const text = (message ?? "").replace(/^demande invalide : /, "");
  if (code === "ADDRESS_FORBIDDEN") return { field: "notify-url", text };
  let field = null;
  if (/^(nom de la destination|une destination s'appelle)/.test(text)) field = "notify-name";
  else if (/^(adresse|ntfy :|Gotify : adresse|un jeton ne part)/.test(text)) field = "notify-url";
  else if (/^(jeton|Gotify : jeton)/.test(text)) field = "notify-token";
  return { field, text };
}

// ---------- Contenu d'une archive (phase 9, SPEC §7.25, étape 5b) ----------

/// Extensions pour lesquelles la page propose « Contenu de l'archive » (décision du
/// 2026-12-15) ; le moteur juge ensuite le format à ses octets.
export const ARCHIVE_EXTENSIONS = [
  "zip", "7z", "rar", "tar", "tgz", "txz", "tbz2", "tbz", "tzst", "gz", "xz", "bz2", "zst",
  "jar", "apk", "cbz", "cbr",
];

/// Lignes montrées d'un coup, puis à chaque « Afficher plus » (décision du 2026-12-15).
export const ARCHIVE_PAGE = 500;

/// Nom de format montré, pour `format` d'`archive.list`.
export const ARCHIVE_FORMATS = {
  zip: "ZIP", "7z": "7z", rar: "RAR", tar: "TAR", gzip: "gzip", xz: "xz", bzip2: "bzip2", zstd: "zstd",
};

/// Le nom (ou le chemin) porte une extension d'archive.
export function isArchiveName(name) {
  const base = String(name ?? "").split(/[/\\]/).pop();
  const dot = base.lastIndexOf(".");
  return dot > 0 && ARCHIVE_EXTENSIONS.includes(base.slice(dot + 1).toLowerCase());
}

/// Une seule adresse lisible par le moteur avant le téléchargement (HTTP(S), FTP(S), SFTP)
/// dans le champ « Ajouter » : elle, sinon null.
export function archiveAddress(text) {
  const lines = String(text ?? "").split(/\s+/).filter(Boolean);
  return lines.length === 1 && /^(https?|ftps?|sftp):\/\/\S/i.test(lines[0]) ? lines[0] : null;
}

/// Chemin montré d'une entrée : un dossier finit par `/`.
export function archivePath(entry) {
  const path = entry.path ?? "";
  return entry.dir && !/[/\\]$/.test(path) ? `${path}/` : path;
}

/// Entrées filtrées (chemin, sans casse ni accents), triées (`name`, `size`, `date` ; null :
/// ordre de l'archive), puis coupées à `shown`. `matched` : nombre après le filtre.
export function archiveRows(entries, { filter = "", column = null, descending = false } = {}, shown = ARCHIVE_PAGE) {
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

/// Refus d'`archive.list` montré comme un texte de la boîte (clé à traduire), ou null pour
/// le message du moteur. `info` : ce n'est pas une erreur (lisible après le téléchargement).
export function archiveFailure(code) {
  switch (code) {
    case "ARCHIVE_AFTER_DOWNLOAD":
      return { info: true, text: "Le contenu sera visible après le téléchargement : ce format, ce serveur ou cette taille ne permet pas de le lire avant." };
    case "ARCHIVE_UNSUPPORTED":
      return { info: false, text: "Ce fichier n'est pas une archive reconnue (ZIP, 7z, RAR, TAR), ou sa forme n'est pas prise en charge." };
    case "ARCHIVE_DAMAGED":
      return { info: false, text: "Archive abîmée : sa structure est illisible." };
    case "FILE_MISSING":
      return { info: false, text: "Fichier introuvable sur le disque." };
    default:
      return null;
  }
}

// ---------- Extraction d'une archive (phase 10, SPEC §7.28, lot 4) ----------

/// Extensions d'une archive compressée d'un bloc (TAR compressé, fichier compressé seul) :
/// sa liste ne se lit qu'en la décompressant en entier (recopiées par `readsWhole` d'Android).
export const WHOLE_READ_EXTENSIONS = ["tgz", "txz", "tbz2", "tbz", "tzst", "gz", "xz", "bz2", "zst"];

/// La lecture de la liste de cette archive peut être longue : la boîte le dit pendant
/// qu'elle attend (essai réel sur le téléphone, pièce 5c, 2026-12-23).
export function readsWhole(name) {
  const base = String(name ?? "").split(/[\\/]/).pop();
  const dot = base.lastIndexOf(".");
  return dot > 0 && WHOLE_READ_EXTENSIONS.includes(base.slice(dot + 1).toLowerCase());
}

/// Le moteur extrait ce nom d'archive : RAR seulement listé, jamais extrait.
export function isExtractableName(name) {
  if (!isArchiveName(name)) return false;
  const ext = String(name).split(".").pop().toLowerCase();
  return ext !== "rar" && ext !== "cbr";
}

/// Champs de la boîte « Extraire l'archive » d'après la liste (`archive.list`) : mot de passe
/// (fichiers ou liste chiffrés), confirmation (bombe signalée), corbeille (`trash` : l'hôte en
/// a une et la connexion est locale ; jamais un fichier d'un torrent).
export function extractFields(listing, { torrent = false, trash = false } = {}) {
  const alerts = listing?.alerts ?? {};
  return {
    password: Boolean(listing?.listEncrypted || alerts.encrypted),
    confirm: Boolean(alerts.bomb),
    trash: Boolean(trash) && !torrent,
  };
}

/// Paramètres d'`extract.start` : la source (`taskId` et `fileIndex`, ou `historyId`), puis le
/// mot de passe tapé, la corbeille et la confirmation, seulement s'ils servent.
export function extractParams(source, { password = "", trash = false, confirm = false } = {}) {
  const params = { ...source };
  if (password) params.password = password;
  if (trash) params.trash = true;
  if (confirm) params.confirm = true;
  return params;
}

/// Refus d'`extract.start` : le texte (clé à traduire) et le champ qu'il concerne
/// (`password`, `confirm`, ou null) ; null pour un refus sans texte propre.
export function extractRefusal(code) {
  switch (code) {
    case "EXTRACT_PASSWORD_NEEDED":
      return { field: "password", text: "Archive protégée par mot de passe : tapez-le pour l'extraire." };
    case "EXTRACT_BAD_PASSWORD":
      return { field: "password", text: "Mot de passe faux : rien n'a été extrait." };
    case "EXTRACT_CONFIRM":
      return { field: "confirm", text: "Bombe de décompression possible : cochez « Extraire quand même » pour continuer." };
    case "EXTRACT_BUSY":
      return { field: null, text: "Cette archive est déjà en cours d'extraction, ou trop d'extractions attendent : réessayez plus tard." };
    default: {
      const failure = archiveFailure(code);
      return failure ? { field: null, text: failure.text } : null;
    }
  }
}

/// Cause d'une extraction en échec (`error` d'`extract.updated`) : clé à traduire, ou null
/// (le message du moteur sera montré).
export function extractFailure(error) {
  if (!error) return null;
  if (error.code === "EXTRACT_FAILED") {
    switch (error.cause) {
      case "damaged": return "Archive abîmée : extraction arrêtée, rien n'a été gardé.";
      case "size": return "L'archive contient plus que ce qu'elle annonce : extraction arrêtée, rien n'a été gardé.";
      case "disk_full": return "Place insuffisante sur le disque : rien n'a été gardé.";
      case "entries": return "Trop d'entrées dans l'archive : rien n'a été extrait.";
      case "io": return "Écriture refusée par le système : rien n'a été gardé.";
      default: return null;
    }
  }
  return extractRefusal(error.code)?.text ?? null;
}

/// Bilan d'une extraction finie (`report`) : nombres non nuls, dans l'ordre de la boîte, avec
/// leur phrase (clé à traduire, `{0}` : le nombre).
export function extractReport(report) {
  const notes = [
    ["skippedUnsafe", "{0} chemin(s) dangereux ou lien(s) non écrit(s)."],
    ["skippedEncrypted", "{0} fichier(s) protégé(s) par mot de passe sauté(s)."],
    ["skippedMethod", "{0} fichier(s) d'une méthode de compression non prise en charge sauté(s)."],
    ["renamed", "{0} nom(s) changé(s) ou numéroté(s)."],
    ["executables", "{0} programme(s) ou script(s) : à n'ouvrir que si la source est sûre."],
  ];
  return notes.filter(([key]) => (report?.[key] ?? 0) > 0).map(([key, text]) => ({ key, count: report[key], text }));
}

/// Ce qu'est devenue l'archive (`trashed`, `trashKept`, `trashError` du bilan) : phrase (clé
/// à traduire) et ses valeurs, ou null si rien n'est noté. Une archive aux entrées laissées
/// de côté, ou changée depuis, est gardée exprès (audit de la phase 10, Q1 et Q5).
export function trashNote(report) {
  if (report?.trashed === true) return { text: "Archive mise à la corbeille.", args: [] };
  if (report?.trashKept === "skipped") {
    const left = ["skippedUnsafe", "skippedEncrypted", "skippedMethod"].reduce((n, key) => n + (report[key] ?? 0), 0);
    return { text: "Archive gardée : {0} entrée(s) non extraite(s).", args: [left] };
  }
  if (report?.trashKept === "changed") return { text: "Archive gardée : elle a changé depuis le début de l'extraction.", args: [] };
  if (report?.trashError) return { text: "Archive gardée : la corbeille l'a refusée ({0}).", args: [report.trashError] };
  return null;
}

/// Dernière extraction d'une tâche ou d'une entrée de la bibliothèque (champ `extract` de
/// `task.get` et de `history.list`), pour les Propriétés et la fiche : `head` (clé à traduire,
/// `{0}` : la date `at`), `reason` (clé à traduire) ou `message` (texte du moteur) d'un échec
/// ou d'un refus, `path` et `counts` d'une extraction finie, `notes` (bilan, comme la boîte),
/// `trash` (`trashNote`, ou null). null sans extraction.
export function extractionSummary(e) {
  if (!e?.state) return null;
  const heads = {
    queued: "Extraction en attente.",
    running: "Extraction en cours.",
    committing: "Extraction en cours.",
    done: e.byRule ? "Extraite par une règle le {0}." : "Extraite le {0}.",
    failed: e.byRule ? "Extraction par une règle en échec le {0}." : "Extraction en échec le {0}.",
    canceled: "Extraction annulée le {0}.",
    interrupted: "Extraction interrompue par l'arrêt du moteur le {0}.",
    refused: e.byRule ? "Pas extraite par la règle le {0}." : "Extraction refusée le {0}.",
  };
  let reason = null;
  if (e.state === "failed") reason = extractFailure(e.error);
  else if (e.state === "refused") {
    // Refus d'une règle : rien à cocher ni à taper ici, la phrase de la boîte ne convient pas.
    reason = {
      EXTRACT_CONFIRM: "Bombe de décompression possible : rien n'a été extrait.",
      EXTRACT_PASSWORD_NEEDED: "Archive protégée par mot de passe : rien n'a été extrait.",
    }[e.error?.code] ?? extractFailure(e.error);
  }
  const report = e.report ?? {};
  const done = e.state === "done";
  return {
    head: heads[e.state] ?? "Extraction en cours.",
    at: e.finishedAt ?? e.createdAt ?? null,
    reason,
    message: reason || !["failed", "refused"].includes(e.state) ? null : e.error?.message ?? null,
    path: done ? e.path ?? null : null,
    counts: done ? { files: report.files ?? 0, dirs: report.dirs ?? 0, bytes: report.bytes ?? 0 } : null,
    notes: done ? extractReport(report) : [],
    trash: trashNote(e.report),
  };
}

// ---------- Export et import des réglages (phase 9, SPEC §7.27, étape 7, lot 2) ----------

/// Groupes d'un fichier de réglages, dans l'ordre de la boîte (`settings.export`).
export const SETTINGS_GROUPS = ["engine", "rules", "accounts", "library"];

/// Nom proposé pour l'export : `aurodownloader-reglages-AAAA-MM-JJ.json` (date locale).
export function settingsFileName(date = new Date()) {
  const two = (n) => String(n).padStart(2, "0");
  return `aurodownloader-reglages-${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}.json`;
}

/// Le texte d'un fichier choisi, lu comme un export des réglages : `{ document }`, ou
/// `{ error }` (clé à traduire) pour un fichier qui n'est pas du JSON, ou pas un tel export.
/// Le moteur vérifie le reste (version, valeurs).
export function readSettingsDocument(text) {
  let document;
  try {
    document = JSON.parse(text);
  } catch {
    return { error: "Ce fichier n'est pas du JSON lisible." };
  }
  if (!document || typeof document !== "object" || Array.isArray(document) || document.format !== "aurodownloader-settings") {
    return { error: "Ce fichier n'est pas un export des réglages d'AuroDownloader." };
  }
  return { document };
}

/// Groupes présents dans un document : une de leurs sections au moins, non vide (une liste
/// vide ou un objet sans clé ne compte pas : le groupe se cache dans l'aperçu).
export function settingsGroupsOf(document) {
  const filled = (section) =>
    Array.isArray(section) ? section.length > 0
      : section && typeof section === "object" ? Object.keys(section).length > 0
        : section != null;
  const sections = {
    engine: ["settings", "schedules", "queues"],
    rules: ["rules", "projects"],
    accounts: ["notify", "logins", "hostKeys"],
    library: ["library"],
  };
  return SETTINGS_GROUPS.filter((g) => sections[g].some((key) => filled(document?.[key])));
}

/// Groupe d'un secret à saisir.
export const toEnterGroup = (entry) => (["proxyPassword", "virustotalKey"].includes(entry.kind) ? "engine" : "accounts");

/// Aperçu ou résultat de `settings.import` rangé par groupe : `{ group, rows, same, changes }`
/// où `rows` sont les éléments à montrer (tout sauf `same`, comptés à part) et `changes` le
/// nombre d'ajouts et de remplacements. Programme et arguments d'une règle à commande ou d'un
/// antivirus `custom` : `program`, à revoir avant de les activer.
export function importGroups(result) {
  return SETTINGS_GROUPS.map((group) => {
    const items = (result?.items ?? []).filter((item) => item.group === group);
    const rows = items.filter((item) => item.action !== "same").map((item) => {
      const command = item.kind === "rule" ? item.value?.actions?.command
        : item.kind === "scan" && item.value?.antivirus === "custom" ? item.value : null;
      const program = item.action !== "skip" && typeof command?.program === "string"
        ? [command.program, ...(command.args ?? [])].join(" ")
        : null;
      return { ...item, program };
    });
    return {
      group,
      rows,
      same: items.length - rows.length,
      changes: rows.filter((row) => row.action === "add" || row.action === "replace").length,
    };
  }).filter((g) => g.rows.length || g.same);
}

/// Libellés des champs montrés dans l'aperçu de l'import (audit de la phase 9, P2) ; un
/// champ absent garde son nom (`depth`, `match.nameRegex`…). Recopiés par la CLI
/// (`import_field_label` de `crates/cli/src/remote.rs`).
export const IMPORT_FIELD_LABELS = {
  url: "adresse",
  mode: "mode",
  exceptions: "exceptions",
  username: "utilisateur",
  kind: "service",
  enabled: "active",
  pageUrl: "page",
  destDir: "dossier",
  "match.categories": "types",
  "match.extensions": "extensions",
  "match.domains": "sites",
  "actions.folder": "dossier",
  "actions.rename": "nom",
  "actions.extract": "extraire l'archive",
  allowPlain: "envoi en clair",
  keyPath: "clé",
};

/// Ce qu'un ajout montre de lui : ce qui agit sur la machine (adresse du proxy, critères et
/// dossier d'une règle, page et dossier d'un projet, adresse d'une destination).
const IMPORT_ADD_FIELDS = {
  proxy: ["mode", "url", "exceptions", "username"],
  rule: ["match.categories", "match.extensions", "match.domains", "match.nameRegex", "match.urlRegex",
    "actions.folder", "actions.rename", "actions.extract"],
  project: ["pageUrl", "destDir"],
  notify: ["kind", "url"],
};

const isPlainObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

/// Changements feuille par feuille : un objet (`actions`, `match`, `rules` d'une plage) est
/// déplié en `actions.folder`, `match.extensions`… ; l'extraction se montre d'un bloc
/// (`extractValue`).
function leafChanges(field, from, to, out) {
  if (field !== "actions.extract" && (isPlainObject(from) || isPlainObject(to))) {
    const a = isPlainObject(from) ? from : {};
    const b = isPlainObject(to) ? to : {};
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) leafChanges(`${field}.${key}`, a[key], b[key], out);
    return;
  }
  if (JSON.stringify(from ?? null) !== JSON.stringify(to ?? null)) out.push({ field, from: from ?? null, to: to ?? null });
}

/// Valeurs d'un élément de l'aperçu (audit de la phase 9, P2) : `{field, from, to}` pour
/// chaque champ remplacé (déplié), `{field, to}` pour ce qu'un ajout fera ; rien pour un
/// réglage simple (sa ligne dit déjà l'ancienne et la nouvelle valeur), un élément écarté ou
/// refusé. La commande de fin se montre à part (`program`).
export function importDetails(row) {
  const out = [];
  if (row.action === "replace" && row.kind !== "setting") {
    for (const c of row.changes ?? []) leafChanges(c.field, c.from, c.to, out);
  } else if (row.action === "add") {
    for (const field of IMPORT_ADD_FIELDS[row.kind] ?? []) {
      const to = field.split(".").reduce((v, k) => (isPlainObject(v) ? v[k] : undefined), row.value);
      if (to == null || to === "" || (Array.isArray(to) && !to.length)) continue;
      out.push({ field, to });
    }
  }
  return out.filter((d) => !d.field.startsWith("actions.command"));
}

/// L'action d'extraction d'une règle en clair (clé à traduire ; audit de la phase 10, Q3).
export const extractValue = (value) =>
  !isPlainObject(value) ? "non" : value.trash ? "oui, puis la mettre à la corbeille" : "oui";

/// Valeur d'un détail en clair : une liste jointe par des virgules.
export const detailValue = (value, none) =>
  Array.isArray(value) ? (value.length ? value.map((v) => plainValue(v, none)).join(", ") : none) : plainValue(value, none);

/// Une valeur en clair : texte sans guillemets ; `null` rendu par `none` (« aucun »).
export function plainValue(value, none) {
  if (value == null) return none;
  return typeof value === "string" ? value : JSON.stringify(value);
}

/// Secrets à saisir encore manquants, d'après ce que la machine a maintenant : identifiants
/// (`login.list`), destinations (`notify.list`), proxy (`proxy.get`), antivirus (`scan.get`).
/// Une destination absente (Gotify écartée sans jeton) reste à créer.
export function pendingSecrets(toEnter, { logins = [], targets = [], proxy = null, scan = null } = {}) {
  return (toEnter ?? []).filter((entry) => {
    switch (entry.kind) {
      case "proxyPassword": return !proxy?.hasPassword;
      case "virustotalKey": return !scan?.hasVirustotalKey;
      case "notifyToken": return !targets.some((t) => t.name === entry.name && t.hasToken);
      case "login": return !logins.some((l) => l.site === entry.site && l.username === entry.username);
      default: return false;
    }
  });
}
