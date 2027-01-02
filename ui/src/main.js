// Page de l'application : barre d'outils, arborescence des catégories, tableau des
// téléchargements, menu contextuel, propriétés d'un téléchargement, options. Toute action
// passe par le protocole du moteur (SPEC §6) ; la page ne garde que ce qu'elle affiche.
import { translator, stateText, errorText, bytes, duration, interval, languageName } from "./i18n.js";
import {
  TaskStore, GROUPS, CATEGORIES, COLUMNS, LIVE_COLUMNS, category, taskFileName, fold,
  canPause, canResume, canCancel, canRemove, canRestart, canRelocate, canAwaitLink, canSetChecksum, detailsOutdated,
  parseChecksum, ALGO_LABELS, historyCsv, localStamp, canChooseFiles, isFinishedDownload, isMagnet,
  asksFiles, fileHits, insideLines, insideOf, insideText, parseSearch,
  libraryParams, searchPhrase, splitPath, tagsOf, sourcePage, redoParams, otherCopies,
  shareRatio, qualityChoices, exactFormat, formatContent, parseMirrors, canAddMirror, sourceName,
  SOURCE_STATES, MAX_SOURCES, isMetalinkName, isMetalinkUrl, scanRequest, linkFilter, reclassifyLink,
  CRAWL_TEMPLATES, templateExtensions, matchingTemplate, crawlParams, siteSubDir,
  subDirParts, scopeAllows, pastedToken, isToken, pluginCandidate, pluginLinkName,
  splitListen, joinListen, pageLink, isLoopbackUrl, qrUrls, qrPath, remoteSettled, plannedUrls,
  ruleFromFields, ruleForSet, ruleSummary, ruleError, moveRule,
  pendingKeyFor, blockedByHostKey, projectParams, projectFields, scheduleFields, feedParams, feedFields,
  feedPass, MAX_FEED_FIRST, MAX_VIDEO_FIRST, NOTIFY_EVENTS, NOTIFY_DEFAULT_EVENTS, notifyParams, notifyError,
  ARCHIVE_PAGE, ARCHIVE_FORMATS, isArchiveName, archiveAddress, archivePath, archiveRows, archiveFailure,
  isExtractableName, readsWhole, extractFields, extractParams, extractRefusal, extractFailure, extractReport,
  extractionSummary, trashNote, tidySummary, tidyWorthTelling, TIDY_SHOWN,
  scanFields, scanParams, isSuspect, VIRUSTOTAL_ERRORS,
  SETTINGS_GROUPS, settingsFileName, readSettingsDocument, settingsGroupsOf, toEnterGroup, importGroups,
  importDetails, detailValue, extractValue, IMPORT_FIELD_LABELS,
  plainValue, pendingSecrets,
  subtitleLanguages, playlistWidth, playlistTitle, playlistItems, offeredLinks,
} from "./model.js";
import { tauriHost } from "./host.js";
import { webHost } from "./web.js";

// L'application de bureau (Tauri), ou la page servie par le moteur (interface distante,
// SPEC §7.19).
const host = window.__TAURI__ ? tauriHost() : webHost();
const store = new TaskStore();
let t = translator("fr");
let lang = "fr";
let info = null;
let connected = false;
let engineVersion = "";
let executables = new Set();

const $ = (id) => document.getElementById(id);

// ---------- Capacités (interface distante, étape 3c) ----------

/// Ce que cette page peut faire : services de l'hôte (application de bureau, ou page
/// distante), et portée de la connexion au moteur (SPEC §6.9 ; `admin` au bureau). Un élément
/// marqué `data-needs="…"` n'apparaît que si toutes ses capacités sont là.
const caps = {
  app: !host.remote,
  remote: Boolean(host.remote),
  files: typeof host.openFile === "function",
  folders: typeof host.pickFolder === "function",
  read: true,
  add: true,
  control: true,
  admin: true,
  // Accès à distance (étape 3d) : seulement avec un hôte qui sait faire un QR code.
  qr: typeof host.qrCode === "function",
  // Rubrique « Plugins » (étape 4c) : seulement avec un hôte qui sait lire un fichier choisi.
  plugins: typeof host.readPlugin === "function",
  // Export du diagnostic (N-12) : seulement avec un hôte qui sait enregistrer l'archive.
  diagnostic: typeof host.saveDiagnostic === "function",
  // Bibliothèque (étape 8.3b) : ouvrir une page web, choisir un fichier (« Le retrouver… »).
  pages: typeof host.openPage === "function",
  pick: typeof host.pickFile === "function",
  // Export et import des réglages (SPEC §7.27) : un hôte qui enregistre et lit leurs fichiers.
  settingsFile: ["saveSettings", "pickSettings", "readSettings"].every((name) => typeof host[name] === "function"),
  // Corbeille du système (F-46, étape 8.4b) : bureau seulement.
  trash: typeof host.trashFile === "function",
  // Mises à jour de l'application (étape 8b) : vrai quand l'hôte dit que cette installation
  // se met à jour (`refreshUpdateStatus`).
  updates: false,
  // Dossier des extensions de navigateur (SPEC §4.5) : vrai quand l'application l'a installé
  // (`applyInfo`).
  extensions: false,
};

function applyScope(scope) {
  for (const need of ["read", "add", "control", "admin"]) caps[need] = scopeAllows(scope ?? "admin", need);
  markNeeds(document);
  for (const row of rows.values()) markNeeds(row);
  $("empty-add-only").hidden = caps.read || !caps.add;
  $("add-only-status").hidden = $("empty-add-only").hidden;
}

/// Cache (classe `lacks`) les éléments de `root` dont une capacité manque.
function markNeeds(root) {
  for (const el of root.querySelectorAll("[data-needs]")) {
    el.classList.toggle("lacks", !el.dataset.needs.split(" ").every((need) => caps[need]));
  }
}

/// Sous-dossier saisi dans la page distante (champ `id`) : paramètres à ajouter à un ajout
/// (`subDir`), ou null s'il est refusé (`.` ou `..`).
function subDirParam(id) {
  if (!caps.remote) return {};
  const parts = subDirParts($(id).value);
  if (parts === null) return null;
  return parts ? { subDir: parts } : {};
}

const body = $("tasks");
const template = $("row");
/// Lignes affichées ou prêtes à l'être, par tâche.
const rows = new Map();

// ---------- Réglages d'affichage de ce poste ----------

// Vue, tri et branches repliées : de simples commodités, perdues sans dommage si le
// stockage du navigateur manque.
const LOCAL_KEY = "auro.display";

function loadLocal() {
  try {
    return JSON.parse(localStorage.getItem(LOCAL_KEY)) ?? {};
  } catch {
    return {};
  }
}

const local = loadLocal();
let view = typeof local.view === "string" ? local.view : "all";
const sort = {
  column: COLUMNS.includes(local.sort?.column) ? local.sort.column : "added",
  descending: local.sort?.descending ?? true,
};
const collapsed = new Set(Array.isArray(local.collapsed) ? local.collapsed : ["incomplete", "completed"]);

function saveLocal() {
  try {
    localStorage.setItem(LOCAL_KEY, JSON.stringify({ view, sort, collapsed: [...collapsed] }));
  } catch {
    // Stockage refusé : les réglages valent pour cette fois.
  }
}

// ---------- Messages ----------

// Une boîte modale rend le reste de la page inerte, hors de portée des lecteurs d'écran :
// bandeau d'erreur et annonces de la fenêtre s'y taisent (essai NVDA du 2026-11-18). Les
// messages vont donc dans la boîte au premier plan, s'il y en a une.

/// Boîte modale au premier plan : celle du focus, sinon la dernière ouverte.
function topDialog() {
  return document.activeElement?.closest?.("dialog[open]")
    ?? [...document.querySelectorAll("dialog[open]")].pop()
    ?? null;
}

/// Zone de messages d'une boîte, créée au premier besoin, avant ses boutons : `alert` pour
/// les erreurs (visibles), `status` pour les annonces (cachées à l'œil).
function dialogLive(dialog, kind) {
  let box = dialog.querySelector(`[data-live="${kind}"]`);
  if (!box) {
    box = document.createElement(kind === "alert" ? "p" : "div");
    box.dataset.live = kind;
    if (kind === "alert") {
      box.className = "form-error";
      box.setAttribute("role", "alert");
      box.hidden = true;
    } else {
      box.className = "visually-hidden";
      box.setAttribute("aria-live", "polite");
    }
    const buttons = dialog.querySelector(".buttons");
    if (buttons) buttons.before(box);
    else dialog.append(box);
  }
  return box;
}

// Créées dès le chargement : une zone `aria-live` doit exister avant que son texte change,
// sinon le lecteur d'écran prend le premier message pour du contenu initial et le tait
// (essai NVDA du 2026-11-18 : « Empreinte retirée » muet).
for (const dialog of document.querySelectorAll("dialog")) {
  dialogLive(dialog, "status");
  dialogLive(dialog, "alert");
}

// Une boîte fermée oublie ses messages.
document.addEventListener("close", (event) => {
  if (event.target?.tagName !== "DIALOG") return;
  clearFieldErrors(event.target);
  for (const box of event.target.querySelectorAll("[data-live]")) {
    box.textContent = "";
    if (box.dataset.live === "alert") box.hidden = true;
  }
}, true);

/// Écrit dans une zone de messages. Celle d'une erreur de champ garde son texte dans un `span`
/// à part, seul lié au champ (`errorTextId`) : WebKitGTK rend une description vide quand
/// `aria-describedby` vise une alerte ou un état (`role="alert"`, `role="status"` ; essai du
/// 2026-12-30, A31).
function writeLive(box, text) {
  if (!text || box.dataset.fieldError === undefined) {
    box.textContent = text;
    return;
  }
  const said = document.createElement("span");
  said.id = errorTextId(box);
  said.textContent = text;
  box.replaceChildren(said);
}

const errorTextId = (box) => `${box.id}-text`;

/// Erreur d'un champ d'une boîte : écrite dans la boîte et liée au champ (`aria-invalid`,
/// `aria-describedby`), lue avec lui quand il prend le focus. L'appelant le lui donne ensuite.
/// Une alerte seule est coupée par l'annonce du focus qui la suit (essai NVDA du 2026-11-18 :
/// ajout refusé affiché, mais pas lu).
function fieldError(field, text, box = null) {
  const dialog = field.closest("dialog");
  $("error").hidden = true;
  clearFieldErrors(dialog);
  box ??= dialogLive(dialog, "alert");
  box.id ||= `${dialog.id}-live-error`;
  box.dataset.fieldError = "";
  liveSerial.set(box, (liveSerial.get(box) ?? 0) + 1);
  writeLive(box, text);
  box.hidden = false;
  field.setAttribute("aria-invalid", "true");
  field.dataset.errorLinked = "";
  const ids = (field.getAttribute("aria-describedby") ?? "").split(/\s+/).filter(Boolean);
  field.setAttribute("aria-describedby", [errorTextId(box), ...ids].join(" "));
  // Déjà au focus : rien ne le relira, l'alerte le dit.
  if (document.activeElement === field) speak(box, text);
}

/// Erreur d'un seul champ, dans la zone d'erreur `boxId` de sa boîte : liée au champ avant
/// qu'il prenne le focus, pour que le lecteur d'écran la lise avec lui (leçon A15, audit W14).
function linkedError(fieldId, boxId, text) {
  const field = $(fieldId);
  fieldError(field, text, $(boxId));
  field.focus();
}

function clearFieldErrors(dialog) {
  const boxes = new Set([...dialog.querySelectorAll("[data-field-error]")].map(errorTextId));
  for (const field of dialog.querySelectorAll("[data-error-linked]")) {
    delete field.dataset.errorLinked;
    field.removeAttribute("aria-invalid");
    const ids = (field.getAttribute("aria-describedby") ?? "").split(/\s+/).filter((id) => id && !boxes.has(id));
    if (ids.length) field.setAttribute("aria-describedby", ids.join(" "));
    else field.removeAttribute("aria-describedby");
  }
}

/// Écrit un message après coup (image suivante) : un changement de contenu, lu par les
/// lecteurs d'écran même s'il redit le message d'avant. Un message plus récent l'emporte.
const liveSerial = new WeakMap();
function speak(box, text) {
  const serial = (liveSerial.get(box) ?? 0) + 1;
  liveSerial.set(box, serial);
  box.textContent = "";
  if (text) requestAnimationFrame(() => { if (liveSerial.get(box) === serial) writeLive(box, text); });
}

function showError(text) {
  const dialog = topDialog();
  if (!dialog) {
    $("error").hidden = !text;
    speak($("error-text"), text);
    return;
  }
  $("error").hidden = true;
  clearFieldErrors(dialog);
  const box = dialogLive(dialog, "alert");
  box.hidden = !text;
  speak(box, text);
}

function refused(e) {
  return t("Action refusée : {0}", e?.message ?? String(e));
}

function announce(text) {
  const dialog = topDialog();
  speak(dialog ? dialogLive(dialog, "status") : $("announce"), text);
}

/// Dit un texte un instant après : une annonce qui suit de trop près un tableau refait reste
/// muette avec NVDA (essai du 2026-12-29, A21 : perdue à 0,3 s, lue à 1 s). Un texte plus récent
/// l'emporte ; la boîte (ou la fenêtre) d'où il venait n'est plus devant : rien.
const LATER_MS = 900;
let laterTimer = null;
function announceLater(text) {
  const from = topDialog();
  clearTimeout(laterTimer);
  laterTimer = setTimeout(() => { if (topDialog() === from) announce(text); }, LATER_MS);
}

/// Ligne d'état d'une boîte, écrite tout de suite et dite à part, un instant plus tard : elle
/// change souvent avec un tableau refait ou un champ qui prend le focus (A21, A24). Vide : ce
/// qui attendait d'être dit ne l'est plus. `spoken` : ce qui est dit, s'il diffère du texte.
function sayStatus(id, text, spoken = text) {
  $(id).textContent = text;
  if (spoken) announceLater(spoken);
  else clearTimeout(laterTimer);
}

/// Texte à dire au retour dans la fenêtre : le lecteur d'écran tait une annonce faite pendant
/// que le navigateur est devant (A28).
let heldText = "";
function announceOnReturn(text) {
  if (document.hasFocus()) announceLater(text);
  else heldText = text;
}
window.addEventListener("focus", () => {
  if (heldText) announceLater(heldText);
  heldText = "";
});

/// Réactive un bouton grisé pendant son propre travail et lui rend le focus, que le navigateur
/// retire d'un bouton grisé (A26, A29) ; rien si sa boîte est fermée ou si le focus est ailleurs.
function enableAgain(id) {
  const button = $(id);
  button.disabled = false;
  const at = document.activeElement;
  if ((!at || at === document.body) && button.closest("dialog")?.open !== false) button.focus();
}

/// Lie à une boîte les textes que le lecteur d'écran dit à son ouverture : ceux qui sont
/// montrés seulement (un texte caché, mais lié, serait lu).
function describeBy(dialog, ...ids) {
  dialog.setAttribute("aria-describedby", ids.filter((id) => !$(id).hidden).join(" "));
}

/// Recopie l'élément choisi d'une liste des Options, que ses boutons donnent en description :
/// Orca tait l'élément choisi aux flèches sous WebKitGTK (A31).
function describeChosen(listId) {
  $(`${listId}-chosen`).textContent = $(listId).selectedOptions[0]?.textContent ?? "";
}

/// Un ajout réussi, dit une fois la boîte fermée. Un jeton « Ajouter seulement » ne voit pas
/// la liste : sans une ligne visible, avec l'heure, rien ne montrerait que l'ajout est fait
/// (essai du 2026-12-26, SPEC §7.32).
function announceAdded(text) {
  if (caps.read) announce(text);
  else speak($("add-only-status"), t("{0} : {1}.", new Date().toLocaleTimeString(lang), text));
}

// ---------- Textes ----------

const GROUP_LABELS = {
  all: "Tous les téléchargements",
  incomplete: "Incomplets",
  completed: "Terminés",
};

const CATEGORY_LABELS = {
  compressed: "Archives",
  documents: "Documents",
  images: "Images",
  music: "Musique",
  programs: "Programmes",
  video: "Vidéos",
  other: "Autres",
};

const COLUMN_LABELS = {
  name: "Nom du fichier",
  size: "Taille",
  progress: "Avancement",
  state: "Statut",
  eta: "Temps restant",
  rate: "Débit",
  added: "Ajouté le",
};

const QUEUE_LABELS = {
  default: "File principale",
};

const ICONS = { all: "i-all", incomplete: "i-incomplete", completed: "i-completed" };

/// Nom d'une ligne ; une copie de site : « Site : … », ou « Fichiers : … » pour les
/// fichiers seuls d'un projet (SPEC §7.18 quater).
function taskName(task) {
  if (task.kind !== "site") return taskFileName(task) || t("(sans nom)");
  const name = task.displayName || taskFileName(task);
  return store.siteMode(task) === "files" ? t("Fichiers : {0}", name) : t("Site : {0}", name);
}

/// Éléments téléchargés d'une copie de site ; en fichiers seuls, les fichiers (les pages lues
/// ne sont pas gardées).
const siteDownloaded = (counts, mode = "copy") => mode === "files"
  ? (counts.files ?? 0)
  : (counts.pages ?? 0) + (counts.resources ?? 0) + (counts.files ?? 0);

/// Éléments d'une copie de site : « 54 téléchargée(s), 3 échec(s), 37 ignorée(s) ».
/// Échecs techniques à part des liens laissés en ligne par choix (décision de
/// l'utilisateur du 2026-11-27) ; « inchangée(s) » : gardés par une mise à jour.
function siteCountsText(counts, mode = "copy") {
  if (!counts) return "";
  let text = t("{0} téléchargée(s)", siteDownloaded(counts, mode));
  if (counts.unchanged) text = t("{0}, {1} inchangée(s)", text, counts.unchanged);
  if (counts.failed) text = t("{0}, {1} échec(s)", text, counts.failed);
  if (counts.ignored) text = t("{0}, {1} ignorée(s)", text, counts.ignored);
  return text;
}
const queueName = (queue) => (QUEUE_LABELS[queue.name] ? t(QUEUE_LABELS[queue.name]) : queue.name);

function viewLabel(key) {
  if (key.startsWith("queue:")) {
    const queue = store.queues.get(key.slice(6));
    return queue ? queueName(queue) : t(GROUP_LABELS.all);
  }
  const [group, cat] = key.split("/");
  return cat ? t("{0} — {1}", t(GROUP_LABELS[group]), t(CATEGORY_LABELS[cat])) : t(GROUP_LABELS[group]);
}

let dateFormat = new Intl.DateTimeFormat("fr", { dateStyle: "short", timeStyle: "short" });
/// Info-bulle : la date en toutes lettres.
let longDateFormat = new Intl.DateTimeFormat("fr", { dateStyle: "full", timeStyle: "short" });

/// Un jour prévu, sans heure (rangement selon l'âge).
let dayFormat = new Intl.DateTimeFormat("fr", { dateStyle: "short" });

/// Date et heure, toujours les deux : « 07/11/2026 13:10 ».
function dateText(ms, format = dateFormat) {
  return ms ? format.format(new Date(ms)) : "";
}

function percent(task) {
  if (task.state === "completed") return 100;
  if (!(task.totalBytes > 0)) return null;
  return Math.min(100, (100 * (task.doneBytes ?? 0)) / task.totalBytes);
}

function percentText(task) {
  const p = percent(task);
  if (p === null) return "";
  return t("{0} %", p.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }));
}

const rate = (bps) => t("{0}/s", bytes(bps, lang, t));

/// Barre d'avancement en relief : la `<progress>` qu'elle contient garde l'avancement
/// pour les lecteurs d'écran, invisible ; la barre dessinée prend sa longueur (`--p`, de 0
/// à 1) et sa couleur de l'état, et s'anime pendant le téléchargement.
function paintMeter(meter, task) {
  const p = percent(task);
  const unknown = p === null && task.state === "active";
  meter.dataset.state = task.state;
  meter.classList.toggle("unknown", unknown);
  meter.style.setProperty("--p", unknown ? "1" : String((p ?? 0) / 100));
}

/// État affiché d'une tâche : une tâche en file dont la file est hors de ses plages
/// horaires le dit.
function taskStateText(task) {
  if (task.state === "queued" && store.waitsForWindow(task.queueId)) {
    return t("En attente de la plage horaire");
  }
  // Torrent qui attend son interface réseau (VPN, SPEC §7.16).
  if (task.kind === "torrent" && task.state === "queued" && !store.torrentInterfaceUp) {
    return t("En attente de l'interface réseau");
  }
  const ratio = task.state === "seeding" ? shareRatio(task) : null;
  if (ratio !== null) return t("Partage (ratio {0})", ratioText(ratio));
  return stateText(task, t);
}

/// Ratio de partage, deux décimales.
const ratioText = (ratio) =>
  ratio.toLocaleString(lang, { minimumFractionDigits: 2, maximumFractionDigits: 2 });

// ---------- Arborescence ----------

let treeSignature = "";

function viewButton(key, icon, label) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "view";
  button.dataset.view = key;
  button.innerHTML = '<svg class="icon" aria-hidden="true"><use/></svg><span class="label"></span><span class="count"></span>';
  button.querySelector("use").setAttribute("href", `#${icon}`);
  button.querySelector(".label").textContent = label;
  button.addEventListener("click", () => chooseView(key));
  return button;
}

function branch(id, button, children) {
  const item = document.createElement("li");
  item.className = "branch";
  const line = document.createElement("div");
  line.className = "tree-line";
  const twisty = document.createElement("button");
  twisty.type = "button";
  twisty.className = "twisty";
  twisty.dataset.branch = id;
  twisty.innerHTML = '<svg aria-hidden="true"><use href="#i-chevron"/></svg>';
  twisty.addEventListener("click", () => {
    if (collapsed.has(id)) collapsed.delete(id);
    else collapsed.add(id);
    saveLocal();
    renderTree();
  });
  line.append(twisty, button);
  const list = document.createElement("ul");
  list.append(...children.map((child) => {
    const li = document.createElement("li");
    li.append(child);
    return li;
  }));
  item.append(line, list);
  return item;
}

/// Construit l'arborescence quand ses branches changent (langue, files), puis met à jour
/// les nombres et la vue choisie.
function renderTree() {
  const queues = [...store.queues.values()].sort((a, b) => (a.position ?? 0) - (b.position ?? 0));
  const signature = JSON.stringify([lang, queues.map((q) => [q.queueId, q.name])]);
  const root = $("tree-items");
  if (signature !== treeSignature) {
    const focused = document.activeElement?.closest?.("#tree")
      ? document.activeElement.dataset.view ?? document.activeElement.dataset.branch
      : null;
    treeSignature = signature;
    const items = GROUPS.map((group) => branch(group,
      viewButton(group, ICONS[group], t(GROUP_LABELS[group])),
      CATEGORIES.map((cat) => viewButton(`${group}/${cat}`, `i-${cat}`, t(CATEGORY_LABELS[cat])))));
    if (queues.length) {
      const title = document.createElement("span");
      title.className = "view heading";
      title.textContent = t("Files d'attente");
      items.push(branch("queues", title,
        queues.map((q) => viewButton(`queue:${q.queueId}`, "i-queue", queueName(q)))));
    }
    root.replaceChildren(...items);
    if (focused) {
      const key = CSS.escape(focused);
      root.querySelector(`[data-view="${key}"], [data-branch="${key}"]`)?.focus();
    }
  }
  // Vue disparue (file supprimée) : retour à tout, une fois l'état du moteur chargé.
  if (store.rev !== null && !root.querySelector(`[data-view="${CSS.escape(view)}"]`)) view = "all";
  const counts = store.counts();
  for (const button of root.querySelectorAll("button.view")) {
    const n = counts[button.dataset.view] ?? 0;
    button.querySelector(".count").textContent = n ? t("({0})", n) : "";
    if (button.dataset.view === view) button.setAttribute("aria-current", "true");
    else button.removeAttribute("aria-current");
  }
  for (const twisty of root.querySelectorAll(".twisty")) {
    const id = twisty.dataset.branch;
    const open = !collapsed.has(id) || view.startsWith(`${id}/`) || (id === "queues" && view.startsWith("queue:"));
    twisty.setAttribute("aria-expanded", String(open));
    const label = id === "queues" ? t("Files d'attente") : t(GROUP_LABELS[id]);
    twisty.setAttribute("aria-label", open ? t("Replier {0}", label) : t("Déplier {0}", label));
    twisty.closest(".branch").querySelector("ul").hidden = !open;
  }
}

function chooseView(key) {
  view = key;
  saveLocal();
  renderTree();
  renderList();
  $("grid").setAttribute("aria-label", t("Téléchargements : {0}", viewLabel(view)));
}

// ---------- Tableau ----------

function renderHead() {
  const head = $("grid-head");
  if (!head.childElementCount) {
    for (const column of COLUMNS) {
      const th = document.createElement("th");
      th.setAttribute("role", "columnheader");
      th.className = column;
      const button = document.createElement("button");
      button.type = "button";
      button.addEventListener("click", () => {
        sort.descending = sort.column === column ? !sort.descending : column !== "name";
        sort.column = column;
        saveLocal();
        renderHead();
        renderList();
      });
      th.append(button);
      head.append(th);
    }
  }
  for (const th of head.children) {
    const column = th.className;
    const label = t(COLUMN_LABELS[column]);
    const button = th.firstElementChild;
    button.textContent = label;
    if (column === sort.column) {
      th.setAttribute("aria-sort", sort.descending ? "descending" : "ascending");
      button.dataset.arrow = sort.descending ? "▼" : "▲";
    } else {
      th.removeAttribute("aria-sort");
      delete button.dataset.arrow;
    }
    button.setAttribute("aria-label", t("Trier par {0}", label));
  }
}

function renderRow(taskId) {
  const task = store.tasks.get(taskId);
  if (!task) return;
  let row = rows.get(taskId);
  if (!row) {
    row = template.content.firstElementChild.cloneNode(true);
    row.dataset.taskId = taskId;
    // Nom de la ligne : ses cellules, dans l'ordre. Chromium le tire du contenu, WebKitGTK non,
    // et Orca ne lisait rien d'une ligne qui prend le focus (essai Orca du 2026-11-18).
    const parts = ["name .text", "inside", "size", "pct", "state", "eta", "rate", "added"].map((sel) => {
      const part = row.querySelector(`.${sel}`);
      part.id = `row-${taskId}-${sel.split(" ")[0]}`;
      return part.id;
    });
    row.setAttribute("aria-labelledby", parts.join(" "));
    markNeeds(row);
    rows.set(taskId, row);
  }
  const name = taskName(task);
  const cell = (c) => row.querySelector(`.${c}`);
  row.dataset.state = task.state;
  // Fichier jugé suspect par l'antivirus (SPEC §7.26) : une pastille en plus du texte.
  if (task.scan?.state === "suspect") row.dataset.scan = "suspect";
  else delete row.dataset.scan;
  cell("name").querySelector("use").setAttribute("href", `#i-${category(taskFileName(task))}`);
  cell("name").querySelector(".text").textContent = name;
  cell("name").title = name;
  const total = task.state === "completed" ? task.totalBytes ?? task.doneBytes : task.totalBytes;
  cell("size").textContent = total != null ? bytes(total, lang, t) : "";

  const bar = cell("progress").querySelector("progress");
  bar.setAttribute("aria-hidden", "true");
  const p = percent(task);
  if (p !== null) {
    bar.max = 100;
    bar.value = p;
  } else if (task.state === "active") {
    bar.removeAttribute("value");
  } else {
    bar.max = 1;
    bar.value = 0;
  }
  paintMeter(cell("progress").querySelector(".meter"), task);
  // Copie d'un site : ses éléments, le volume n'étant connu qu'à la fin (SPEC §7.18 ter).
  cell("pct").textContent = task.kind === "site" && task.site ? siteCountsText(task.site, store.siteMode(task)) : percentText(task);
  // Colonne étroite : le texte entier en info-bulle.
  cell("pct").title = cell("pct").textContent;
  cell("state").textContent = taskStateText(task);
  cell("state").title = cell("state").textContent;
  const active = task.state === "active";
  cell("eta").textContent = active ? duration(task.etaS, t) : "";
  // Un torrent qui partage : son débit d'envoi.
  cell("rate").textContent = active
    ? rate(task.bps ?? 0)
    : task.state === "seeding" ? t("↑ {0}", rate(task.uploadBps ?? 0)) : "";
  cell("added").textContent = dateText(task.createdAt);
  cell("added").title = dateText(task.createdAt, longDateFormat);
  // Bouton de la carte (écran étroit, page distante) : arrêter ou reprendre cette tâche.
  const action = cell("action").querySelector("button");
  const verb = canPause(task.state) ? "pause" : canResume(task.state) ? "resume" : "";
  action.hidden = !verb;
  action.dataset.verb = verb;
  action.className = `row-action ${verb}`;
  action.querySelector("use").setAttribute("href", `#i-${verb || "pause"}`);
  action.setAttribute("aria-label", verb === "pause" ? t("Arrêter {0}", name) : t("Reprendre {0}", name));
}

/// Met le tableau dans l'ordre de la vue ; ne déplace que les lignes mal placées, pour
/// garder le focus de celle qui l'a.
function renderList() {
  const query = listQuery.trim();
  const terms = parseSearch(query);
  const found = listFound?.query === query ? listFound.hits : null;
  const wanted = store.list(view, sort.column, sort.descending, query, found).map((task) => {
    if (!rows.has(task.taskId)) renderRow(task.taskId);
    const row = rows.get(task.taskId);
    // Trouvée par ses fichiers (SPEC §7.37) : la ligne le dit, sous son nom.
    const inside = insideOf(task, terms, found);
    const line = row.querySelector(".inside");
    setText(line, insideText(inside, t));
    line.title = insideLines(inside, t).join("\n");
    line.hidden = !inside;
    return row;
  });
  const keep = new Set(wanted);
  const children = [...body.children];
  const focused = children.findIndex((row) => row.contains(document.activeElement));
  const losing = focused >= 0 && !keep.has(children[focused]);
  for (const child of children) if (!keep.has(child)) child.remove();
  wanted.forEach((row, i) => {
    if (body.children[i] !== row) body.insertBefore(row, body.children[i] ?? null);
  });
  for (const id of rows.keys()) if (!store.tasks.has(id)) rows.delete(id);
  // La sélection ne garde que les lignes affichées.
  for (const id of selected) if (!rows.get(id)?.isConnected) selected.delete(id);
  if (cursor && !rows.get(cursor)?.isConnected) {
    const next = wanted[Math.min(Math.max(focused, 0), wanted.length - 1)];
    cursor = next?.dataset.taskId ?? null;
    if (losing && cursor) {
      selected.add(cursor);
      anchor = cursor;
    }
  }
  const searching = listQuery.trim() !== "";
  $("empty").hidden = wanted.length > 0 || searching;
  $("empty-search").hidden = wanted.length > 0 || !searching;
  if (!listSearchTimer) setText($("ls-count"), listCountText());
  renderSelection();
  renderTree();
  if (losing) (cursor ? rows.get(cursor) : $("tree").querySelector('[aria-current="true"]'))?.focus();
}

// ---------- Recherche dans la liste (Ctrl+F, étape 8.3c) ----------

/// Texte cherché : la vue de l'arborescence se filtre pendant la frappe (nom, dossier ;
/// `matchesSearch`). Le nombre de lignes et celui de la bibliothèque se disent un instant
/// après la dernière touche, pour ne pas lire chaque lettre.
let listQuery = "";
let listSearchTimer = null;
let listSearchSeq = 0;
/// Entrées de la bibliothèque comptées au plus : `history.list` ne donne pas de total, la
/// page en demande une de plus et dit « plus de 100 ».
const LIBRARY_PEEK = 100;

function setText(el, text) {
  if (el.textContent !== text) el.textContent = text;
}

function listCountText() {
  if (!listQuery.trim()) return "";
  const n = body.childElementCount;
  return n ? t("{0} dans la liste", n) : t("Rien dans la liste");
}

/// Dernière recherche et son résultat, dits, et quand : pas redit sans changement (bibliothèque refermée).
let listSaid = "";
let listSaidAt = 0;

/// Ce que le moteur trouve dans les fichiers des torrents et des copies de sites (SPEC §7.37),
/// pour la recherche `query` ; jamais mêlé à une autre.
let listFound = null;
let findFilesCapable = false;
let findSeq = 0;
let findTimer = null;

/// Demande au moteur les fichiers contenus qui répondent à la recherche de la liste, puis
/// refait la liste : les résultats de la page sont déjà affichés.
async function findListFiles() {
  const seq = ++findSeq;
  clearTimeout(findTimer);
  findTimer = null;
  const query = listQuery.trim();
  let hits = null;
  if (query && connected && caps.read && findFilesCapable && asksFiles(parseSearch(query))) {
    try {
      hits = fileHits(await host.call("task.findFiles", { search: query }));
    } catch {
      hits = null; // La recherche de la page reste.
    }
    if (seq !== findSeq) return;
  }
  const before = listFound;
  listFound = hits && { query, hits };
  if (before || hits) renderList();
}

/// Des tâches ont changé pendant une recherche : redemande, au plus toutes les 2 secondes.
function findFilesSoon() {
  if (!listQuery.trim() || findTimer || listSearchTimer) return;
  findTimer = setTimeout(findListFiles, 2000);
}

function searchList(text) {
  listQuery = text;
  renderList();
  searchStatusSoon();
}

function searchStatusSoon() {
  clearTimeout(listSearchTimer);
  // Le nombre d'avant n'est plus vrai.
  clearTimeout(laterTimer);
  listSearchTimer = setTimeout(() => {
    listSearchTimer = null;
    renderSearchStatus();
  }, 300);
}

/// Nombre de lignes montrées, et lien vers les entrées de la bibliothèque qui répondent au
/// même texte (portée `read`), écrits à côté du champ et dits par « announce » : une zone
/// `aria-live` à cet endroit restait muette avec NVDA (docs/ACCESSIBILITE.md, A21).
async function renderSearchStatus() {
  const seq = ++listSearchSeq;
  const query = listQuery.trim();
  let library = 0;
  const files = findListFiles();
  if (query && connected && caps.read) {
    try {
      // Même texte à syntaxe, lu par le moteur (phase 9, SPEC §7.23).
      library = (await host.call("history.list", { search: query, limit: LIBRARY_PEEK + 1 })).items.length;
    } catch {
      library = 0;
    }
  }
  await files;
  if (seq !== listSearchSeq) return;
  const link = $("ls-library");
  link.hidden = !query || library === 0;
  setText(link, library > LIBRARY_PEEK ? t("Plus de {0} résultats dans la bibliothèque", LIBRARY_PEEK)
    : library === 1 ? t("1 résultat dans la bibliothèque")
      : library ? t("{0} résultats dans la bibliothèque", library) : "");
  setText($("ls-count"), listCountText());
  const found = query ? [listCountText(), link.hidden ? "" : link.textContent].filter(Boolean).join(". ") + "." : "";
  const saying = `${query}\n${found}`;
  if (found && saying !== listSaid) {
    announceLater(found);
    listSaidAt = Date.now();
  }
  listSaid = saying;
}

function focusListSearch() {
  $("ls-query").focus();
  $("ls-query").select();
}

// ---------- Sélection ----------

/// Tâches choisies ; `anchor` : départ d'une sélection à la touche Maj ; `cursor` : ligne
/// active, qui reçoit le focus.
const selected = new Set();
let anchor = null;
let cursor = null;

const visibleIds = () => [...body.children].map((row) => row.dataset.taskId);
const selectedTasks = () => [...selected].map((id) => store.tasks.get(id)).filter(Boolean);

function renderSelection() {
  const ids = visibleIds();
  if (!cursor || !ids.includes(cursor)) cursor = ids[0] ?? null;
  for (const [id, row] of rows) {
    row.setAttribute("aria-selected", String(selected.has(id)));
    row.tabIndex = id === cursor ? 0 : -1;
  }
  $("selection-count").textContent = selected.size > 1 ? t("{0} sélectionnés", selected.size) : "";
  renderToolbar();
}

function moveTo(id, { extend = false, keep = false } = {}) {
  if (!id) return;
  if (extend && anchor) {
    const ids = visibleIds();
    const [from, to] = [ids.indexOf(anchor), ids.indexOf(id)].sort((a, b) => a - b);
    if (!keep) selected.clear();
    for (const other of ids.slice(from, to + 1)) selected.add(other);
  } else if (!keep) {
    selected.clear();
    selected.add(id);
    anchor = id;
  }
  cursor = id;
  renderSelection();
  rows.get(id)?.focus();
  rows.get(id)?.scrollIntoView({ block: "nearest" });
}

function toggle(id) {
  if (selected.has(id)) selected.delete(id);
  else selected.add(id);
  anchor = id;
  cursor = id;
  renderSelection();
  rows.get(id)?.focus();
}

function rowOf(event) {
  return event.target.closest?.("tr[data-task-id]");
}

function onGridClick(event) {
  const row = rowOf(event);
  if (!row) return;
  const action = event.target.closest(".row-action");
  if (action) {
    const task = store.tasks.get(row.dataset.taskId);
    if (task && connected) (action.dataset.verb === "pause" ? pause : resume)([task]);
    return;
  }
  const id = row.dataset.taskId;
  if (event.shiftKey) moveTo(id, { extend: true, keep: event.ctrlKey || event.metaKey });
  else if (event.ctrlKey || event.metaKey) toggle(id);
  else moveTo(id);
}

function onGridKey(event) {
  const ids = visibleIds();
  if (!ids.length) return;
  const at = Math.max(0, ids.indexOf(cursor));
  const go = (index) => {
    // Ctrl seul déplace la ligne active sans toucher à la sélection.
    const id = ids[Math.max(0, Math.min(ids.length - 1, index))];
    moveTo(id, { extend: event.shiftKey, keep: event.ctrlKey || event.metaKey });
  };
  const page = Math.max(1, Math.floor(body.parentElement.parentElement.clientHeight / 28) - 1);
  switch (event.key) {
    case "ArrowDown": go(at + 1); break;
    case "ArrowUp": go(at - 1); break;
    case "PageDown": go(at + page); break;
    case "PageUp": go(at - page); break;
    case "Home": go(0); break;
    case "End": go(ids.length - 1); break;
    case " ":
      if (event.ctrlKey || event.metaKey) toggle(cursor);
      else moveTo(cursor, { extend: event.shiftKey });
      break;
    case "a":
    case "A":
      if (!(event.ctrlKey || event.metaKey)) return;
      for (const id of ids) selected.add(id);
      renderSelection();
      break;
    case "Enter":
      if (cursor) openDetails(cursor);
      break;
    case "Delete":
      if (caps.control) openRemove();
      break;
    case "ContextMenu":
      openMenuAtRow();
      break;
    case "F10":
      if (!event.shiftKey) return;
      openMenuAtRow();
      break;
    default:
      return;
  }
  event.preventDefault();
}

// ---------- Barre d'outils ----------

function renderToolbar() {
  const chosen = selectedTasks();
  const all = [...store.tasks.values()];
  const off = !connected;
  $("tb-add").disabled = off;
  $("tb-video").disabled = off;
  $("tb-links").disabled = off;
  $("tb-resume").disabled = off || !chosen.some((task) => canResume(task.state));
  $("tb-pause").disabled = off || !chosen.some((task) => canPause(task.state));
  $("tb-resume-all").disabled = off || !all.some((task) => canResume(task.state));
  $("tb-pause-all").disabled = off || !all.some((task) => canPause(task.state));
  $("tb-remove").disabled = off || !chosen.length;
  $("tb-clear").disabled = off || !all.some((task) => task.state === "completed" || task.state === "cancelled");
  $("tb-properties").disabled = !cursor;
}

function resume(tasks) {
  const taskIds = tasks.filter((task) => canResume(task.state)).map((task) => task.taskId);
  if (taskIds.length) act("task.resume", { taskIds });
}

function pause(tasks) {
  const taskIds = tasks.filter((task) => canPause(task.state)).map((task) => task.taskId);
  if (taskIds.length) act("task.pause", { taskIds });
}

// ---------- Menu contextuel ----------

let menuReturn = null;

function openMenu(x, y) {
  const menu = $("menu");
  const chosen = selectedTasks();
  const one = chosen.length === 1 ? chosen[0] : null;
  const done = one?.state === "completed" && one.fileName;
  const enable = {
    open: done && (one.kind === "site" || !isExecutable(one.fileName)),
    reveal: done,
    archive: canListArchive(one),
    extract: canExtract(one),
    restart: chosen.some((task) => canRestart(task.state)),
    move: one && canRelocate(one),
    refresh: one && canRelocate(one),
    resume: chosen.some((task) => canResume(task.state)),
    pause: chosen.some((task) => canPause(task.state)),
    limit: one && (canPause(one.state) || canResume(one.state)),
    remove: chosen.length > 0,
    properties: !!one,
  };
  for (const item of menu.querySelectorAll("[data-command]")) {
    item.disabled = (!connected && item.dataset.command !== "properties") || !enable[item.dataset.command]
      || item.classList.contains("lacks");
  }
  menuReturn = document.activeElement;
  menu.hidden = false;
  const { width, height } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - height - 4))}px`;
  (menu.querySelector("[data-command]:not(:disabled)") ?? menu).focus();
}

function openMenuAtRow() {
  const row = cursor && rows.get(cursor);
  if (!row) return;
  if (!selected.has(cursor)) moveTo(cursor);
  const box = row.getBoundingClientRect();
  openMenu(box.left + 40, box.bottom);
}

function closeMenu(restore = true) {
  const menu = $("menu");
  if (menu.hidden) return;
  menu.hidden = true;
  if (restore) menuReturn?.focus();
  menuReturn = null;
}

function onMenuKey(event) {
  const items = [...$("menu").querySelectorAll("[data-command]:not(:disabled)")];
  const at = items.indexOf(document.activeElement);
  switch (event.key) {
    case "ArrowDown": items[(at + 1) % items.length]?.focus(); break;
    case "ArrowUp": items[(at - 1 + items.length) % items.length]?.focus(); break;
    case "Home": items[0]?.focus(); break;
    case "End": items[items.length - 1]?.focus(); break;
    case "Escape": closeMenu(); break;
    case "Tab": closeMenu(); break;
    default: return;
  }
  event.preventDefault();
}

function runCommand(command) {
  const chosen = selectedTasks();
  const one = chosen.length === 1 ? chosen[0] : null;
  closeMenu(!["properties", "limit", "remove", "restart", "move", "refresh", "archive", "extract"].includes(command));
  switch (command) {
    case "open": if (one) withFile(one.taskId, openTask); break;
    case "reveal": if (one) withFile(one.taskId, host.revealFile); break;
    case "archive":
      if (one) openArchive({ taskId: one.taskId }, taskName(one), rows.get(one.taskId));
      break;
    case "extract":
      if (one) openExtract({ taskId: one.taskId }, taskName(one), { returnTo: rows.get(one.taskId) });
      break;
    case "resume": resume(chosen); break;
    case "pause": pause(chosen); break;
    case "limit": if (one) openDetails(one.taskId, { focusLimit: true }); break;
    case "remove": openRemove(); break;
    case "restart": openRestart(); break;
    case "move": openMove(); break;
    case "refresh": openRefresh(); break;
    case "properties": if (one) openDetails(one.taskId); break;
  }
}

// ---------- Fichiers ----------

/// Ouvre ou montre le fichier d'une tâche, sous le nom que le moteur a enregistré : relu
/// au moment du clic, pour ne jamais viser le fichier d'une autre tâche.
async function withFile(taskId, action) {
  try {
    const task = await host.call("task.get", { taskId });
    await action(task.destDir, task.fileName, task);
  } catch (e) {
    showError(refused(e));
  }
}

/// « Ouvrir » : le fichier, ou la page de départ d'une copie de site, dans le navigateur.
function openTask(dir, name, task) {
  if (task.kind === "site") return host.openSite(dir, name, task.site?.startPath ?? "");
  // Jugé suspect par l'antivirus (SPEC §7.26) : jamais ouvert ; son dossier, sur demande.
  if (isSuspect(task)) return showSuspect(dir, name, task.scan);
  return host.openFile(dir, name);
}

function isExecutable(name) {
  const dot = name.lastIndexOf(".");
  return dot > 0 && executables.has(name.slice(dot + 1).toLowerCase());
}

// ---------- Suppression ----------

/// Tâches annulées pour être supprimées : retirées dès que le moteur annonce l'annulation.
const removeWhenCancelled = new Set();
let removing = [];

function openRemove() {
  const chosen = selectedTasks();
  if (!chosen.length || !connected) return;
  removing = chosen.map((task) => task.taskId);
  // Un torrent qui partage a ses fichiers complets : comme un téléchargement terminé.
  const completed = chosen.some(isFinishedDownload);
  $("remove-text").textContent = chosen.length === 1
    ? t("Supprimer « {0} » de la liste ?", taskName(chosen[0]))
    : t("Supprimer {0} téléchargements de la liste ?", chosen.length);
  $("remove-files").checked = false;
  $("remove-files-label").hidden = !completed;
  $("remove-note").hidden = chosen.every(isFinishedDownload);
  const dialog = $("remove-dialog");
  describeBy(dialog, "remove-text", "remove-note");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeRemove() {
  const ids = removing;
  removing = [];
  if ($("remove-dialog").returnValue === "confirm") await deleteTasks(ids, $("remove-files").checked);
  (cursor ? rows.get(cursor) : null)?.focus();
}

/// Supprime des tâches de la liste. Un fichier terminé ne part que si on le demande ; un
/// fichier partiel part toujours, il ne servirait plus. Les tâches inachevées s'annulent
/// d'abord, puis se retirent quand le moteur annonce l'annulation. Un torrent qui partage a
/// ses fichiers complets : annulé, il ne les perd que si on le demande (son retrait, ensuite,
/// n'efface que des fichiers partiels, qu'il n'a plus).
async function deleteTasks(ids, deleteCompleted) {
  const tasks = ids.map((id) => store.tasks.get(id)).filter(Boolean);
  const done = tasks.filter((task) => task.state === "completed").map((task) => task.taskId);
  const finished = tasks.filter((task) => canRemove(task.state) && task.state !== "completed")
    .map((task) => task.taskId);
  const sharing = tasks.filter((task) => task.state === "seeding").map((task) => task.taskId);
  const running = tasks.filter((task) => canCancel(task.state) && task.state !== "seeding")
    .map((task) => task.taskId);
  // Fusion d'une vidéo ou commande de fin : ni annulée ni retirée (SPEC §5.5) ; dit, au lieu
  // de ne rien faire (audit W7).
  const finishing = tasks.filter((task) => task.state === "post_processing");
  if (done.length) await act("task.remove", { taskIds: done, deleteFiles: deleteCompleted });
  if (finished.length) await act("task.remove", { taskIds: finished, deleteFiles: true });
  for (const [list, deleteFiles] of [[sharing, deleteCompleted], [running, true]]) {
    if (!list.length) continue;
    for (const id of list) removeWhenCancelled.add(id);
    const result = await act("task.cancel", { taskIds: list, deleteFiles });
    for (const error of result?.errors ?? []) removeWhenCancelled.delete(error.taskId);
    if (!result) for (const id of list) removeWhenCancelled.delete(id);
  }
  removeCancelled();
  if (finishing.length) {
    showError(finishing.length === 1
      ? t("« {0} » termine sa fusion ou sa commande de fin : il pourra être supprimé ensuite.", taskName(finishing[0]))
      : t("{0} téléchargements terminent leur fusion ou leur commande de fin : ils pourront être supprimés ensuite.", finishing.length));
  }
}

function removeCancelled() {
  const ready = [];
  for (const id of removeWhenCancelled) {
    const state = store.tasks.get(id)?.state;
    if (state === "cancelled" || state === undefined) {
      removeWhenCancelled.delete(id);
      if (state) ready.push(id);
    }
  }
  if (ready.length) act("task.remove", { taskIds: ready, deleteFiles: true });
}

/// « Retirer les finis » : un fichier téléchargé reste, un fichier partiel (annulation)
/// part avec sa tâche.
function clearFinished() {
  const all = [...store.tasks.values()];
  const done = all.filter((task) => task.state === "completed").map((task) => task.taskId);
  const cancelled = all.filter((task) => task.state === "cancelled").map((task) => task.taskId);
  if (done.length) act("task.remove", { taskIds: done, deleteFiles: false });
  if (cancelled.length) act("task.remove", { taskIds: cancelled, deleteFiles: true });
}

// ---------- Retéléchargement ----------

let restarting = [];

/// « Retélécharger… » : confirmation ; pour un fichier terminé, une case « Remplacer le
/// fichier déjà téléchargé », cochée par défaut (décision du 2026-11-07).
function openRestart() {
  const chosen = selectedTasks().filter((task) => canRestart(task.state));
  if (!chosen.length || !connected) return;
  restarting = chosen.map((task) => task.taskId);
  const completed = chosen.some((task) => task.state === "completed");
  $("restart-text").textContent = chosen.length === 1
    ? t("Retélécharger « {0} » depuis le début ?", taskName(chosen[0]))
    : t("Retélécharger {0} téléchargements depuis le début ?", chosen.length);
  $("restart-files").checked = true;
  $("restart-files-label").hidden = !completed;
  $("restart-keep-note").hidden = !completed;
  $("restart-part-note").hidden = chosen.every((task) => task.state === "completed");
  const dialog = $("restart-dialog");
  describeBy(dialog, "restart-text", "restart-keep-note", "restart-part-note");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeRestart() {
  const taskIds = restarting;
  restarting = [];
  if ($("restart-dialog").returnValue === "confirm") {
    await act("task.restart", { taskIds, deleteFiles: $("restart-files").checked });
  }
  (cursor ? rows.get(cursor) : null)?.focus();
}

// ---------- Déplacer/Renommer ----------

/// Tâche dont on change l'emplacement, et le dossier choisi : `{taskId, dir}`.
let moving = null;

/// « Déplacer/Renommer… » (SPEC §7.12) : le moteur déplace le fichier final d'une tâche
/// terminée, le fichier partiel des autres ; une tâche pas encore commencée prendra ce nom
/// et ce dossier.
function openMove() {
  const [task] = selectedTasks();
  if (!task || !canRelocate(task) || !connected) return;
  moving = { taskId: task.taskId, dir: task.destDir };
  const input = $("move-name");
  input.value = taskFileName(task);
  $("move-dir").textContent = task.destDir;
  $("move-part-note").hidden = !task.fileName || task.state === "completed";
  $("move-later-note").hidden = !!task.fileName;
  $("move-error").hidden = true;
  $("move-dir-change").hidden = typeof host.pickFolder !== "function";
  const dialog = $("move-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  input.focus();
  // Le nom sans son extension, prêt à être remplacé, comme dans l'explorateur.
  const dot = input.value.lastIndexOf(".");
  input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
}

async function chooseMoveDir() {
  if (!moving) return;
  const folder = await host.pickFolder(moving.dir).catch(() => null);
  if (folder && moving) {
    moving.dir = folder;
    $("move-dir").textContent = folder;
  }
  $("move-dir-change").focus();
}

async function saveMove() {
  if (!moving) return;
  const task = store.tasks.get(moving.taskId);
  const params = { taskId: moving.taskId };
  const name = $("move-name").value.trim();
  if (name && name !== (task ? taskFileName(task) : "")) params.fileName = name;
  if (moving.dir !== task?.destDir) params.destDir = moving.dir;
  if (!params.fileName && !params.destDir) {
    $("move-dialog").close();
    return;
  }
  $("move-save").disabled = true;
  try {
    const result = await host.call("task.update", params);
    // Vers un autre disque, la copie continue ; sa fin est annoncée par le moteur.
    if (result.moving) announce(t("Copie de « {0} » vers l'autre disque en cours", taskName(result)));
    $("move-dialog").close();
  } catch (e) {
    linkedError("move-name", "move-error", e?.message ?? String(e));
  } finally {
    $("move-save").disabled = false;
  }
}

// ---------- Actualiser l'adresse ----------

/// Tâche dont on remplace l'adresse.
let refreshing = null;

/// « Actualiser l'adresse… » (SPEC §7.13) : un lien expiré remplacé par un lien régénéré
/// sur le site d'origine ; le moteur vérifie qu'il donne le même fichier.
async function openRefresh() {
  const [task] = selectedTasks();
  if (!task || !canRelocate(task) || !connected) return;
  refreshing = task.taskId;
  // Adresse et page d'abord : la boîte s'ouvre complète, le focus sur ce qui est proposé.
  let full = null;
  try {
    full = await host.call("task.get", { taskId: task.taskId, include: ["sources"] });
  } catch {
    // L'adresse actuelle n'est qu'un rappel ; sans la page, l'adresse se colle.
  }
  if (refreshing !== task.taskId || document.querySelector("dialog[open]")) return;
  $("refresh-text").textContent = t(
    "Nouvelle adresse de « {0} », par exemple un lien régénéré sur le site d'origine.",
    taskName(task),
  );
  $("refresh-old").textContent = full?.sources?.[0]?.url ?? "";
  const awaits = refreshCapable && canAwaitLink(task);
  const page = awaits ? full?.pageUrl ?? "" : "";
  $("refresh-page").textContent = page;
  $("refresh-page-box").hidden = !page;
  $("refresh-page-unknown").hidden = !awaits || Boolean(page);
  // Page connue : c'est elle qui est proposée d'abord (essai 64 du 2026-12-28).
  const offered = Boolean(page) && caps.app && caps.control && caps.pages;
  $("refresh-open").classList.toggle("primary", offered);
  $("refresh-save").classList.toggle("primary", !offered);
  $("refresh-url").value = "";
  $("refresh-note").hidden = !task.totalBytes || ["completed", "cancelled"].includes(task.state);
  $("refresh-error").hidden = true;
  const dialog = $("refresh-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $(offered ? "refresh-open" : "refresh-url").focus();
}

async function saveRefresh() {
  const taskId = refreshing;
  if (!taskId) return;
  $("refresh-save").disabled = true;
  try {
    const task = await host.call("task.update", { taskId, url: $("refresh-url").value.trim() });
    $("refresh-dialog").close();
    // L'adresse donnée à la main : plus rien à attendre du navigateur.
    if (linkWait?.taskId === taskId) cancelLinkWait();
    // Un téléchargement en échec (lien expiré) repart aussitôt.
    if (task.state === "failed") await act("task.resume", { taskIds: [taskId] });
  } catch (e) {
    linkedError("refresh-url", "refresh-error", e?.message ?? String(e));
  } finally {
    $("refresh-save").disabled = false;
  }
}

// ---------- Lien neuf attendu du navigateur (SPEC §7.13 bis, phase 11, étape 2) ----------

/// Le moteur sait attendre un lien neuf (capacité `browserRefresh`).
let refreshCapable = false;
/// Attente en cours : tâche, nom, fin, dernier lien illisible ; `null` : aucune.
let linkWait = null;
/// Numéro du dernier changement de l'attente : une réponse lue avant lui est périmée.
let linkWaitSeq = 0;
/// Autres fichiers que celui attendu, ajoutés à part en pause : questions à poser, une à la fois.
const mismatches = [];
/// Question affichée.
let mismatchShown = null;

function setLinkWait(wait) {
  linkWaitSeq++;
  // La même attente relue garde ce qu'on en savait.
  const known = linkWait?.taskId === wait?.taskId && linkWait?.until === wait?.until ? linkWait : null;
  linkWait = wait
    ? { ...wait, name: taskNameOf(wait.taskId) || known?.name || "", unreadable: known?.unreadable ?? false }
    : null;
  if (!wait) heldText = "";
  renderLinkWait();
}

const taskNameOf = (taskId) => {
  const task = store.tasks.get(taskId);
  return task ? taskName(task) : "";
};

function linkWaitText() {
  const until = new Date(linkWait.until).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" });
  const text = t("Lien neuf attendu pour « {0} » jusqu'à {1} : relancez le téléchargement dans le navigateur.",
    linkWait.name, until);
  return linkWait.unreadable
    ? `${text} ${t("Le dernier lien n'a pas pu être lu : le navigateur l'a gardé.")}`
    : text;
}

function renderLinkWait() {
  const box = $("refresh-wait");
  const focused = box.contains(document.activeElement);
  box.hidden = !linkWait || !connected || !caps.app;
  if (!box.hidden) $("refresh-wait-text").textContent = linkWaitText();
  // Le bouton disparaît avec la bande : le focus revient à la liste.
  else if (focused) ((cursor && rows.get(cursor)) || $("tb-add")).focus();
}

/// Relit l'attente du moteur : à la connexion, ou commencée ailleurs (ligne de commande).
async function loadLinkWait() {
  if (!refreshCapable || !caps.app || !caps.control) return;
  const mine = ++linkWaitSeq;
  try {
    const { wait } = await host.call("refresh.get", {});
    if (mine === linkWaitSeq) setLinkWait(wait ?? null);
  } catch {
    // Connexion perdue : la suivante relira.
  }
}

/// « Ouvrir la page d'origine » : le moteur attend d'abord, la page s'ouvre ensuite. La boîte
/// se ferme avant : sinon WebView2 rend le focus au bouton suivant au retour du navigateur.
async function openOriginPage() {
  const taskId = refreshing;
  if (!taskId) return;
  $("refresh-open").disabled = true;
  try {
    const { wait } = await host.call("refresh.start", { taskId });
    setLinkWait(wait);
    $("refresh-dialog").close();
    // Le navigateur passe devant : redit au retour, si le lien est encore attendu.
    heldText = linkWaitText();
    try {
      await host.openPage(wait.pageUrl);
    } catch (e) {
      await cancelLinkWait();
      showError(refused(e));
    }
  } catch (e) {
    showError(refused(e));
  } finally {
    $("refresh-open").disabled = false;
  }
}

async function cancelLinkWait() {
  const taskId = linkWait?.taskId;
  if (!taskId) return;
  const result = await act("refresh.cancel", { taskId });
  // Finie, elle est annoncée ; déjà finie, elle ne le sera pas.
  if (result?.cancelled === false && linkWait?.taskId === taskId) setLinkWait(null);
}

/// `refresh.updated` : ce qui arrive à l'attente ; ne change pas la révision.
function onRefreshUpdated({ taskId, state, addedTaskId, expectedBytes, foundBytes }) {
  if (!caps.app || !taskId) return;
  const current = linkWait?.taskId === taskId;
  const name = taskNameOf(taskId) || (current ? linkWait.name : "");
  switch (state) {
    case "waiting":
      if (!current) loadLinkWait();
      break;
    case "unreachable":
      if (current) {
        linkWait.unreadable = true;
        renderLinkWait();
      }
      announceOnReturn(t("Le dernier lien n'a pas pu être lu : le navigateur l'a gardé."));
      break;
    case "mismatch":
      if (addedTaskId) mismatches.push({ name, addedTaskId, expectedBytes, foundBytes });
      presentMismatch();
      break;
    default:
      // Une autre tâche a pu prendre la place entre-temps : son attente reste.
      if (current || !linkWait) setLinkWait(null);
      if (state === "taken") announceOnReturn(t("Lien neuf reçu : « {0} » reprend.", name));
      else if (state === "expired") {
        const text = t("Aucun lien neuf reçu pour « {0} » : l'attente est finie.", name);
        showError(text);
        if (!document.hasFocus()) heldText = text;
      } else if (state === "cancelled" && current) announceLater(t("Lien neuf : attente arrêtée."));
  }
}

/// Pose la question suivante dès qu'aucune boîte n'est ouverte.
function presentMismatch() {
  if (mismatchShown || !connected || document.querySelector("dialog[open]")) return;
  // Retiré, repris ou fini entre-temps : plus rien à demander.
  while (mismatches.length && store.rev !== null
    && store.tasks.get(mismatches[0].addedTaskId)?.state !== "paused") mismatches.shift();
  const item = mismatches.shift();
  if (!item) return;
  mismatchShown = item;
  const size = (value) => (value != null ? bytes(value, lang, t) : t("taille inconnue"));
  // Même taille : ce sont les octets déjà reçus qui ne s'y retrouvent pas (SPEC §7.13).
  $("mismatch-text").textContent = item.foundBytes != null && item.foundBytes === item.expectedBytes
    ? t("Le lien reçu du navigateur donne « {0} », un autre fichier que « {1} » : même taille ({2}), mais un contenu différent.",
      taskNameOf(item.addedTaskId), item.name, size(item.expectedBytes))
    : t("Le lien reçu du navigateur donne « {0} » ({1}), un autre fichier que « {2} » ({3}).",
      taskNameOf(item.addedTaskId), size(item.foundBytes), item.name, size(item.expectedBytes));
  $("mismatch-note").textContent = linkWait
    ? t("Il est dans la liste, en pause. Le lien neuf de « {0} » reste attendu.", item.name)
    : t("Il est dans la liste, en pause.");
  const dialog = $("mismatch-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeMismatch() {
  const item = mismatchShown;
  mismatchShown = null;
  const answer = $("mismatch-dialog").returnValue;
  (cursor ? rows.get(cursor) : null)?.focus();
  if (!item) return;
  if (answer === "download") await act("task.resume", { taskIds: [item.addedTaskId] });
  else if (answer === "forget") await deleteTasks([item.addedTaskId], false);
}

// Une boîte fermée libère la place d'une question qui attendait.
document.addEventListener("close", (event) => {
  if (mismatches.length && event.target?.tagName === "DIALOG") setTimeout(presentMismatch, 0);
}, true);

// ---------- Propriétés d'un téléchargement ----------

let detailsTask = null;
/// Dernière réponse de `task.get` avec segments et sources, pour la tâche affichée.
let detailsFull = null;
let detailsTimer = 0;

/// Segments et sources : redemandés chaque seconde tant que les propriétés sont ouvertes
/// (SPEC §6.5, détail d'une tâche).
async function refreshDetails() {
  const id = detailsTask;
  if (!id || !connected) return;
  // Une tâche finie ne change plus : une seule lecture suffit, faite après la fin — sauf
  // si son état a changé depuis (relancée, retéléchargée).
  const stateRev = store.tasks.get(id)?.stateRev ?? null;
  if (!detailsOutdated(detailsFull, id, stateRev)) return;
  let full;
  // Un torrent : ses fichiers (SPEC §6.5) ; il n'a pas de segments.
  // Une copie de site : ses éléments, une fois la copie arrêtée ou finie (jusqu'à 20 000).
  const kind = store.tasks.get(id)?.kind;
  const include = kind === "torrent"
    ? ["sources", "files"]
    : kind === "site"
      ? store.tasks.get(id)?.state === "active" ? [] : ["items"]
      : ["segments", "sources"];
  try {
    full = await host.call("task.get", { taskId: id, include });
  } catch {
    return; // Tâche retirée ou moteur perdu : la notification suivra.
  }
  if (detailsTask !== id) return;
  // Révision lue avant la demande : un changement pendant celle-ci fera relire.
  full.stateRev = stateRev;
  detailsFull = full;
  renderDetails();
}

function openDetails(taskId, { focusLimit = false } = {}) {
  const task = store.tasks.get(taskId);
  if (!task) return;
  detailsTask = taskId;
  detailsFull = null;
  fileChoice.clear();
  $("d-files").tBodies[0].replaceChildren();
  clearInterval(detailsTimer);
  detailsTimer = setInterval(refreshDetails, 1000);
  refreshDetails();
  fillLimits($("d-limit"), task.speedLimitBps ?? null);
  // Rempli à l'ouverture seulement : l'affichage se refait chaque seconde.
  $("d-checksum-input").value = task.checksum ? `${task.checksum.algo}:${task.checksum.value}` : "";
  $("d-mirror-input").value = "";
  // Rapport VirusTotal et messages de l'analyse : ceux de la tâche d'avant s'effacent.
  detailsReport = null;
  $("d-scan-status").textContent = "";
  // Une autre tâche : sa carte se dessine à neuf.
  $("d-map").replaceChildren();
  renderDetails();
  const dialog = $("details");
  dialog.returnValue = "";
  dialog.showModal();
  if (focusLimit && !$("d-limit-field").hidden) $("d-limit").focus();
}

function renderDetails() {
  const task = store.tasks.get(detailsTask);
  if (!task) return;
  const name = taskName(task);
  const pct = percentText(task);
  $("details-title").textContent = pct ? t("{0} — {1}", pct, name) : name;
  const set = (key, text) => {
    $(`d-${key}`).textContent = text;
    $(`f-${key}`).hidden = !text;
  };
  const active = task.state === "active";
  const seeding = task.state === "seeding";
  const torrent = task.kind === "torrent";
  const source = detailsFull?.sources?.[0];
  // Une copie de site : le dossier de la copie, sous le dossier ci-dessous.
  set("name", task.kind === "site" ? task.fileName ?? "" : name);
  set("dir", task.destDir ?? "");
  set("url", source?.url ?? "");
  // Tâche venue d'un plugin (SPEC §7.20) : sa page, et le plugin qui l'a lue.
  const origin = detailsFull?.plugin;
  set("plugin", origin
    ? t("{0} (plugin {1})", origin.page, origin.name ?? t("retiré"))
    : "");
  set("state", taskStateText(task));
  // Finie sans taille annoncée (copie d'un site, serveur muet) : ce qui a été écrit, comme
  // dans la liste.
  const size = task.totalBytes ?? (task.state === "completed" ? task.doneBytes : null);
  set("size", size != null ? bytes(size, lang, t) : t("inconnue"));
  set("done", pct ? t("{0} ({1})", bytes(task.doneBytes, lang, t), pct) : bytes(task.doneBytes, lang, t));
  set("rate", active ? rate(task.bps ?? 0) : seeding ? t("Envoi : {0}", rate(task.uploadBps ?? 0)) : "");
  set("eta", active ? duration(task.etaS, t) : "");
  // Un torrent compte des pairs, pas des connexions.
  $("d-connections-label").textContent = torrent ? t("Pairs") : t("Connexions");
  set("connections", (active || seeding) && task.connections > 0 ? String(task.connections) : "");
  const ratio = torrent ? shareRatio(task) : null;
  set("uploaded", ratio === null ? "" : t("{0} (ratio {1})", bytes(task.uploadedBytes, lang, t), ratioText(ratio)));
  // F-20 : temps de partage actif, lu par `task.get` (relu chaque seconde).
  const seeded = torrent && detailsFull?.taskId === task.taskId ? detailsFull.seededS : null;
  set("seeded", seeded > 0 ? duration(seeded, t) : "");
  // F-04 : un serveur sans reprise le dit clairement.
  set("resume", source?.acceptsRanges === true
    ? t("Oui")
    : source?.acceptsRanges === false
      ? t("Non : ce serveur ne permet pas de reprendre ; un arrêt ou une coupure fait repartir de zéro")
      : "");
  $("d-resume").classList.toggle("warn", source?.acceptsRanges === false);
  // F-11 : empreinte attendue ; celle d'un fichier terminé a été vérifiée. Lue dans un
  // fichier voisin (`source`), elle le dit.
  const sum = task.checksum;
  const label = sum ? ALGO_LABELS[sum.algo] ?? sum.algo : "";
  const verified = task.state === "completed";
  set("checksum", !sum
    ? ""
    : sum.source
      ? t(verified ? "{0} {1} (lue dans {2}, vérifiée)" : "{0} {1} (lue dans {2})", label, sum.value, sum.source)
      : t(verified ? "{0} {1} (vérifiée)" : "{0} {1}", label, sum.value));
  $("d-checksum").classList.toggle("warn", task.errorCode === "CHECKSUM_MISMATCH");
  // F-12 : empreintes de morceaux d'un Metalink, et morceaux téléchargés de nouveau.
  const pieces = detailsFull?.pieces;
  const piecesHead = pieces
    ? t("{0} morceaux de {1} ({2})", pieces.count, bytes(pieces.length, lang, t), ALGO_LABELS[pieces.algo] ?? pieces.algo)
    : "";
  set("pieces", !pieces
    ? ""
    : pieces.redone === 0
      ? piecesHead
      : pieces.redone === 1
        ? t("{0}, 1 retéléchargé", piecesHead)
        : t("{0}, {1} retéléchargés", piecesHead, pieces.redone));
  $("d-pieces").classList.toggle("warn", task.errorCode === "CHECKSUM_MISMATCH");
  $("d-checksum-field").hidden = !canSetChecksum(task);
  $("d-checksum-apply").disabled = !connected;
  set("added", dateText(task.createdAt));
  set("finished", dateText(task.finishedAt));
  $("d-progress").setAttribute("aria-label", t("Avancement de {0}", name));
  const p = percent(task);
  if (p !== null) {
    $("d-progress").max = 100;
    $("d-progress").value = p;
  } else if (active) {
    $("d-progress").removeAttribute("value");
  } else {
    $("d-progress").value = 0;
  }
  paintMeter($("d-meter"), task);

  const toggleButton = $("d-toggle");
  const retry = task.state === "failed";
  const resumable = canResume(task.state);
  toggleButton.textContent = retry
    ? t("Relancer")
    : resumable ? t("Reprendre") : seeding ? t("Arrêter le partage") : t("Pause");
  toggleButton.hidden = !(resumable || canPause(task.state));
  toggleButton.disabled = !connected;
  // Pendant le partage, les fichiers sont complets : l'annulation les effacerait.
  $("d-cancel").hidden = !canCancel(task.state) || seeding;
  $("d-cancel").disabled = !connected;
  const done = task.state === "completed" && task.fileName;
  // Programmes et scripts : jamais ouverts depuis l'application (SPEC §8.1).
  $("d-open").hidden = !done || (task.kind !== "site" && isExecutable(task.fileName));
  $("d-reveal").hidden = !done;
  $("d-limit-field").hidden = seeding || !(canPause(task.state) || canResume(task.state));
  $("d-limit-apply").disabled = !connected;
  $("d-limit-torrent-note").hidden = !torrent;
  renderSegments(task);
  renderSources(task);
  renderTorrentFiles(task);
  renderHostKey(task);
  renderDuplicate(task);
  renderArchiveSection(task);
  renderExtractSection(task);
  renderScanSection(task);
  renderTidySection(task);
  renderSite(task);
}

const SITE_STOPS = {
  finished: "finie",
  maxPages: "arrêtée : limite de pages atteinte",
  maxBytes: "arrêtée : volume atteint",
  maxItems: "arrêtée : 20 000 éléments trouvés",
};

/// Copie d'un site (SPEC §7.18 ter) : page de départ, réglages, nombres, éléments en échec.
function renderSite(task) {
  const copy = task.kind === "site" ? detailsFull?.site : null;
  $("d-site-section").hidden = !copy;
  if (!copy) return;
  const set = (key, text) => {
    $(`d-${key}`).textContent = text;
    $(`f-${key}`).hidden = !text;
  };
  const mode = copy.mode ?? store.siteMode(task);
  set("site-project", store.projectOfTask(task.taskId)?.name ?? "");
  set("site-mode", mode === "files"
    ? (copy.keepTree ? t("fichiers seuls, arborescence du site gardée") : t("fichiers seuls"))
    : t("copie pour la navigation hors ligne"));
  set("site-page", copy.pageUrl ?? "");
  set("site-start", copy.startPath ?? "");
  const settings = [
    t("profondeur {0}", copy.depth),
    t("{0} pages au plus", copy.maxPages),
    t("{0} au plus", bytes(copy.maxBytes, lang, t)),
  ];
  if (copy.sameFolder) settings.push(t("sous le dossier de départ"));
  if (copy.ignoreRobots) settings.push(t("robots.txt ignoré"));
  set("site-settings", settings.join(", "));
  set("site-filters", siteFiltersText(copy.filters));
  set("site-run", copy.run > 1 ? t("n° {0} (mise à jour sur place)", copy.run) : "");
  // L'avancement est plus frais que la dernière lecture pendant la copie.
  const counts = task.state === "active" && task.site ? task.site : copy;
  set("site-counts", mode === "files"
    ? t("{0} fichier(s) ({1} page(s) lue(s))", counts.files ?? 0, counts.pages ?? 0)
    : t("{0} ({1})", siteDownloaded(counts),
      t("{0} page(s), {1} ressource(s), {2} fichier(s)", counts.pages ?? 0, counts.resources ?? 0, counts.files ?? 0)));
  set("site-unchanged-count", counts.unchanged ? String(counts.unchanged) : "");
  set("site-failed-count", String(counts.failed ?? 0));
  set("site-ignored-count", String(counts.ignored ?? 0));
  set("site-stop", copy.stop ? t(SITE_STOPS[copy.stop] ?? copy.stop) : t("en cours"));
  const items = copy.items ?? [];
  siteItems("failed", items.filter((i) => i.state === "failed"));
  siteItems("ignored", items.filter((i) => i.state === "ignored" || i.state === "skipped"));
}

/// Filtres d'un projet, en clair ; vide pour une copie de fichiers cochés.
function siteFiltersText(filters) {
  if (!filters) return "";
  const parts = [];
  if (filters.extensions?.length) parts.push(t("extensions : {0}", filters.extensions.join(", ")));
  if (filters.regex) parts.push(t("adresse : {0}", filters.regex));
  if (filters.minSize != null) parts.push(t("{0} au moins", bytes(filters.minSize, lang, t)));
  if (filters.maxSize != null) parts.push(t("{0} au plus", bytes(filters.maxSize, lang, t)));
  return parts.length ? parts.join(", ") : t("tous les fichiers");
}

/// Une liste d'éléments d'une copie de site (échecs techniques, ignorés), avec leur cause
/// ou leur raison ; cachée vide. Un élément laissé par une limite n'a pas de code.
function siteItems(which, items) {
  $(`d-site-${which}-box`).hidden = !items.length;
  const body = $(`d-site-${which}`).tBodies[0];
  body.replaceChildren(...items.slice(0, MAX_ROWS).map((i) => {
    const row = document.createElement("tr");
    for (const text of [i.url, errorText(i.error ?? "LIMIT", t)]) {
      const cell = document.createElement("td");
      cell.textContent = text;
      row.append(cell);
    }
    row.cells[0].className = "path";
    return row;
  }));
}

/// Nom court d'une source, traduit : « Principale » ou « Miroir 2 ».
function sourceText(source) {
  const [key, n] = sourceName(source);
  return t(key, n);
}

/// Sources d'un téléchargement HTTP (miroirs, SPEC §7.7) : rôle, adresse, état avec la raison
/// d'un refus, débit moyen ; et le champ « Ajouter un miroir » tant qu'il en accepte.
function renderSources(task) {
  const sources = detailsFull?.sources ?? [];
  const addable = canAddMirror(task, detailsFull?.sources?.[0]?.url);
  const section = $("d-sources-section");
  section.hidden = (task.kind ?? "http") !== "http" || !detailsFull || (sources.length < 2 && !addable);
  if (section.hidden) return;
  // Une seule source : son adresse est déjà plus haut.
  $("d-sources-box").hidden = sources.length < 2;
  $("d-mirror-field").hidden = !addable;
  $("d-mirror-add").disabled = !connected || addingMirror;
  $("d-sources").tBodies[0].replaceChildren(...sources.map((s) => {
    const row = document.createElement("tr");
    row.className = s.state;
    const state = t(SOURCE_STATES[s.state] ?? s.state);
    // Raison d'un refus ou du dernier échec ; une bonne source n'en a plus besoin.
    const status = s.lastError && s.state !== "ok" ? t("{0} : {1}", state, s.lastError) : state;
    const speed = s.avgBps > 0 ? rate(s.avgBps) : "";
    for (const [text, path] of [[sourceText(s), false], [s.url, true], [status, false], [speed, false]]) {
      const cell = document.createElement("td");
      cell.textContent = text;
      if (path) cell.className = "path";
      row.append(cell);
    }
    return row;
  }));
}

/// Un ajout de miroir attend la réponse du moteur (vérification du miroir comprise).
let addingMirror = false;

/// Ajoute un miroir à la tâche affichée (`task.addSource`) ; le moteur le vérifie aussitôt
/// si la tâche est préparée, et refuse un autre fichier (`SOURCE_MISMATCH`).
async function addMirror() {
  const input = $("d-mirror-input");
  const url = input.value.trim();
  const taskId = detailsTask;
  if (!url || !taskId || addingMirror) return;
  if (!/^https?:\/\/\S+$/i.test(url)) {
    fieldError(input, mirrorsError({ error: "scheme", url }));
    input.focus();
    return;
  }
  addingMirror = true;
  $("d-mirror-add").disabled = true;
  announce(t("Vérification du miroir…"));
  try {
    await host.call("task.addSource", { taskId, url });
    input.value = "";
    showError("");
    announce(t("Miroir ajouté"));
  } catch (e) {
    showError(refused(e));
  } finally {
    addingMirror = false;
    if (detailsTask === taskId) {
      refreshDetails();
      input.focus();
    }
  }
}

/// Choix des fichiers d'un torrent pas encore appliqué : rang → coché. Il passe avant ce que
/// dit le moteur, relu chaque seconde.
const fileChoice = new Map();

/// Fichiers d'un torrent (SPEC §7.16) : cases à cocher tant qu'on peut choisir, taille et
/// part reçue. Mis à jour sur place, pour garder le focus d'une case.
function renderTorrentFiles(task) {
  const section = $("d-files-section");
  section.hidden = task.kind !== "torrent";
  if (section.hidden) return;
  const files = detailsFull?.files ?? [];
  $("d-files-wait").hidden = files.length > 0;
  $("d-files-box").hidden = !files.length;
  const editable = canChooseFiles(task) && connected;
  $("d-files-apply").hidden = !files.length || !canChooseFiles(task);
  $("d-files-apply").disabled = !editable || fileChoice.size === 0;
  const tbody = $("d-files").tBodies[0];
  if (tbody.rows.length !== files.length) {
    tbody.replaceChildren(...files.map((f) => {
      const row = document.createElement("tr");
      const box = document.createElement("input");
      box.type = "checkbox";
      box.dataset.index = String(f.index);
      const check = document.createElement("td");
      check.append(box);
      // Contenu d'un fichier d'archive reçu en entier (SPEC 7.25, étape 5b).
      const show = document.createElement("button");
      show.type = "button";
      show.dataset.needs = "read";
      show.textContent = t("Contenu");
      show.addEventListener("click", () => {
        const file = (detailsFull?.files ?? []).find((f) => String(f.index) === show.dataset.index);
        if (file) openArchive({ taskId: detailsTask, fileIndex: file.index }, file.path, show);
      });
      markNeeds(show);
      // Extraction d'un fichier d'archive du torrent (SPEC §7.28), jamais à la corbeille.
      const extract = document.createElement("button");
      extract.type = "button";
      extract.dataset.needs = "control";
      extract.textContent = t("Extraire…");
      extract.addEventListener("click", () => {
        const file = (detailsFull?.files ?? []).find((f) => String(f.index) === extract.dataset.index);
        if (file) openExtract({ taskId: detailsTask, fileIndex: file.index }, file.path, { torrent: true, returnTo: extract });
      });
      markNeeds(extract);
      const content = document.createElement("td");
      content.append(show, " ", extract);
      row.append(check, ...[0, 1, 2].map(() => document.createElement("td")), content);
      return row;
    }));
  }
  files.forEach((f, i) => {
    const row = tbody.rows[i];
    const box = row.cells[0].firstElementChild;
    box.dataset.index = String(f.index);
    box.checked = fileChoice.get(f.index) ?? f.selected;
    box.disabled = !editable;
    box.setAttribute("aria-label", t("Télécharger {0}", f.path));
    row.cells[1].textContent = f.path;
    row.cells[1].className = "path";
    row.cells[2].textContent = bytes(f.length, lang, t);
    const part = f.length > 0 ? Math.floor((100 * Math.min(f.doneBytes, f.length)) / f.length) : 100;
    row.cells[3].textContent = f.selected || f.doneBytes > 0 ? t("{0} %", part) : "";
    row.classList.toggle("skipped", !box.checked);
    const show = row.cells[4].firstElementChild;
    show.dataset.index = String(f.index);
    show.hidden = !(["completed", "seeding"].includes(task.state) && f.selected && f.doneBytes >= f.length
      && isArchiveName(f.path));
    // Dossier du torrent introuvable (`present` de `task.get`) : rien à lire ni à extraire.
    const gone = detailsFull?.taskId === task.taskId && detailsFull.present === false;
    show.disabled = !connected || gone;
    show.setAttribute("aria-label", t("Contenu de {0}", f.path));
    const extract = row.cells[4].lastElementChild;
    extract.dataset.index = String(f.index);
    extract.hidden = show.hidden || !isExtractableName(f.path);
    extract.disabled = !connected || gone;
    extract.setAttribute("aria-label", t("Extraire {0}", f.path));
  });
}

/// Applique le choix des fichiers (`task.setFiles`) ; au moins un.
async function applyFileChoice() {
  const boxes = [...$("d-files").querySelectorAll("input[type=checkbox]")];
  const selected = boxes.filter((b) => b.checked).map((b) => Number(b.dataset.index));
  if (!selected.length) {
    showError(t("Choisissez au moins un fichier."));
    return;
  }
  try {
    const task = await host.call("task.setFiles", { taskId: detailsTask, selected });
    fileChoice.clear();
    detailsFull = null;
    showError("");
    announce(t("{0} fichier(s) choisi(s), {1} à télécharger", selected.length, bytes(task.totalBytes, lang, t)));
    refreshDetails();
  } catch (e) {
    showError(refused(e));
  }
}

/// Carte des segments (chacun à sa place dans le fichier, rempli de ce qu'il a reçu) et
/// tableau des segments, comme les connexions d'un gestionnaire classique.
function renderSegments(task) {
  const segments = detailsFull?.segments ?? [];
  const section = $("d-map-section");
  const size = (s) => s.end - s.start + 1;
  const total = task.totalBytes ?? segments.reduce((sum, s) => Math.max(sum, s.end + 1), 0);
  section.hidden = !segments.length || !(total > 0);
  if (section.hidden) return;
  const map = $("d-map");
  const pct = (n) => `${(100 * n) / total}%`;
  // Les segments déjà dessinés sont gardés : leurs reflets continuent d'une lecture à la
  // suivante au lieu de repartir chaque seconde.
  while (map.children.length > segments.length) map.lastElementChild.remove();
  segments.forEach((s, i) => {
    let part = map.children[i];
    if (!part) {
      part = document.createElement("div");
      const fill = document.createElement("div");
      fill.className = "fill";
      part.append(fill);
      map.append(part);
    }
    part.className = s.receiving ? "part receiving" : "part";
    part.style.left = pct(s.start);
    part.style.width = pct(size(s));
    part.firstElementChild.style.width = `${Math.min(100, (100 * s.doneBytes) / size(s))}%`;
  });
  const receiving = segments.filter((s) => s.receiving).length;
  map.setAttribute("aria-label", t("{0} segments, {1} en cours de réception", segments.length, receiving));
  // Miroirs (SPEC §7.7) : la source de chaque segment reçu, quand il y en a plusieurs.
  const sources = detailsFull?.sources ?? [];
  $("d-segments").classList.toggle("mirrored", sources.length > 1);
  const from = (s) => {
    const source = s.sourceId && sources.find((x) => x.sourceId === s.sourceId);
    return source ? sourceText(source) : "";
  };
  $("d-segments").tBodies[0].replaceChildren(...segments.map((s, i) => {
    const row = document.createElement("tr");
    const finished = s.doneBytes >= size(s);
    const status = s.receiving ? t("Réception des données") : finished ? t("Terminé") : t("En attente");
    row.className = s.receiving ? "receiving" : finished ? "finished" : "";
    for (const text of [String(i + 1), t("{0} sur {1}", bytes(s.doneBytes, lang, t), bytes(size(s), lang, t)), status, from(s)]) {
      const cell = document.createElement("td");
      cell.textContent = text;
      row.append(cell);
    }
    row.lastElementChild.className = "source-column";
    return row;
  }));
}

function closeDetails() {
  const id = detailsTask;
  detailsTask = null;
  detailsFull = null;
  clearInterval(detailsTimer);
  (id && rows.get(id)?.isConnected ? rows.get(id) : null)?.focus();
}

/// Message d'un champ « Miroirs » refusé par `parseMirrors`.
function mirrorsError({ error, url }) {
  switch (error) {
    case "many": return t("Des miroirs ne valent que pour une seule adresse.");
    case "torrent": return t("Un torrent trouve ses pairs lui-même : pas de miroir à donner.");
    case "metalink": return t("Un Metalink donne lui-même les miroirs de chaque fichier.");
    case "transfer": return t("Une adresse FTP ou SFTP n'a qu'une source : pas de miroir.");
    case "plugin": return t("Une page d'hébergeur donne ses liens par son plugin : pas de miroir à donner.");
    case "scheme": return t("Un miroir est une adresse http:// ou https:// : {0}", url);
    case "twice": return t("Adresse donnée deux fois : {0}", url);
    default: return t("{0} sources au plus, la principale comprise.", MAX_SOURCES);
  }
}

/// Message d'une empreinte mal écrite.
function checksumError() {
  return t("Empreinte illisible : 64 (SHA-256), 40 (SHA-1) ou 32 (MD5) chiffres hexadécimaux, ou « sha256:… »");
}

/// Empreinte attendue d'un téléchargement (F-11) : donnée, changée, ou retirée (champ vide).
async function applyChecksum() {
  const { checksum, error } = parseChecksum($("d-checksum-input").value);
  if (error) {
    fieldError($("d-checksum-input"), checksumError());
    $("d-checksum-input").focus();
    return;
  }
  try {
    await host.call("task.update", { taskId: detailsTask, checksum });
    showError("");
    announce(checksum ? t("Empreinte enregistrée") : t("Empreinte retirée"));
  } catch (e) {
    showError(refused(e));
  }
}

async function applyTaskLimit() {
  const value = Number($("d-limit").value);
  try {
    await host.call("task.update", { taskId: detailsTask, speedLimitBps: value > 0 ? value : null });
    announce(value > 0 ? t("Limite de {0} appliquée", rate(value)) : t("Limite retirée"));
  } catch (e) {
    showError(refused(e));
  }
}

// ---------- Planification (F-16) ----------

/// Lundi 2026-11-02 à midi, heure locale : pour nommer les jours dans la langue choisie.
const A_MONDAY = new Date(2026, 10, 2, 12);

function dayName(day, style) {
  const date = new Date(A_MONDAY);
  date.setDate(A_MONDAY.getDate() + day - 1);
  return new Intl.DateTimeFormat(lang, { weekday: style }).format(date);
}

/// Moment d'un changement de plage : l'heure seule aujourd'hui, avec le jour sinon.
function whenText(ms) {
  if (!ms) return "";
  const date = new Date(ms);
  const sameDay = date.toDateString() === new Date().toDateString();
  return new Intl.DateTimeFormat(lang, sameDay
    ? { timeStyle: "short" }
    : { weekday: "long", hour: "2-digit", minute: "2-digit" }).format(date);
}

/// État d'une planification, en une phrase ; vide sans planification active.
function planningText(schedule) {
  if (!schedule?.enabled) return "";
  if (schedule.open) {
    return schedule.nextChangeAt
      ? t("ouverte jusqu'à {0}", whenText(schedule.nextChangeAt))
      : t("ouverte");
  }
  return schedule.nextChangeAt
    ? t("fermée jusqu'à {0}", whenText(schedule.nextChangeAt))
    : t("fermée");
}

const END_ACTIONS = {
  sleep: "Mise en veille de l'ordinateur dans une minute : la file « {0} » n'a plus rien à télécharger.",
  shutdown: "Extinction de l'ordinateur dans une minute : la file « {0} » n'a plus rien à télécharger.",
};

let endActionTimer = 0;

/// Bandeau de l'action de fin annoncée, avec son compte à rebours.
function renderEndAction() {
  const pending = store.endAction;
  const box = $("end-action");
  clearInterval(endActionTimer);
  if (!pending) {
    box.hidden = true;
    return;
  }
  const queue = store.queues.get(pending.queueId);
  const text = t(END_ACTIONS[pending.action] ?? END_ACTIONS.shutdown, queue ? queueName(queue) : "?");
  // Lu une fois par les lecteurs d'écran ; le décompte, lui, ne l'est pas.
  if ($("end-action-text").textContent !== text) {
    $("end-action-text").textContent = text;
    // Derrière une boîte modale, le bandeau est inerte : l'annonce est dite dans la boîte
    // (Échap la ferme et rend « Annuler » joignable).
    if (topDialog()) announce(text);
  }
  const tick = () => {
    const left = Math.max(0, Math.ceil((pending.at - Date.now()) / 1000));
    $("end-action-count").textContent = t("({0} s)", left);
  };
  tick();
  endActionTimer = setInterval(tick, 1000);
  $("end-action-cancel").disabled = !connected;
  box.hidden = false;
}

/// Barre d'état : les files planifiées et leur ouverture.
function renderPlanningStatus() {
  const parts = [];
  for (const queue of store.queues.values()) {
    const text = planningText(store.scheduleOf(queue.queueId));
    if (text) parts.push(t("{0} : {1}", queueName(queue), text));
  }
  $("planning-status").textContent = parts.join(" · ");
}

function renderPlanning() {
  renderEndAction();
  renderPlanningStatus();
  $("tb-schedule").disabled = !connected || store.queues.size === 0;
}

/// File dont la boîte de planification est ouverte.
let scheduleQueue = null;

function windowRow(window) {
  const item = document.createElement("li");
  item.className = "window";
  const days = document.createElement("fieldset");
  days.className = "days";
  const legend = document.createElement("legend");
  legend.className = "visually-hidden";
  legend.textContent = t("Jours");
  days.append(legend);
  for (let day = 1; day <= 7; day++) {
    const label = document.createElement("label");
    label.className = "day";
    const box = document.createElement("input");
    box.type = "checkbox";
    box.value = String(day);
    box.checked = window.days.includes(day);
    box.setAttribute("aria-label", dayName(day, "long"));
    const short = document.createElement("span");
    short.setAttribute("aria-hidden", "true");
    short.textContent = dayName(day, "short");
    label.append(box, short);
    days.append(label);
  }
  const time = (cls, label, value) => {
    const wrap = document.createElement("label");
    wrap.className = "time";
    const text = document.createElement("span");
    text.textContent = label;
    const input = document.createElement("input");
    input.type = "time";
    input.className = cls;
    input.required = true;
    input.value = value;
    wrap.append(text, input);
    return wrap;
  };
  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "remove-window";
  remove.textContent = t("Retirer");
  remove.setAttribute("aria-label", t("Retirer cette plage"));
  remove.addEventListener("click", () => {
    const list = $("sch-windows");
    const next = item.nextElementSibling ?? item.previousElementSibling;
    item.remove();
    (next?.querySelector("input") ?? $("sch-add-window")).focus();
    if (!list.childElementCount) list.append(windowRow(NEW_WINDOW));
  });
  item.append(days, time("start", t("de"), window.start), time("end", t("à"), window.end), remove);
  return item;
}

/// Plage proposée à une file qui n'en a pas : la nuit, tous les jours.
const NEW_WINDOW = { days: [1, 2, 3, 4, 5, 6, 7], start: "23:00", end: "07:00" };

function fillSchedule(queueId) {
  scheduleQueue = queueId;
  const schedule = store.scheduleOf(queueId);
  $("sch-enabled").checked = schedule ? schedule.enabled : true;
  const windows = schedule?.rules?.windows?.length ? schedule.rules.windows : [NEW_WINDOW];
  $("sch-windows").replaceChildren(...windows.map(windowRow));
  $("sch-end").value = schedule?.rules?.onDone ?? "none";
  const state = planningText(schedule);
  $("sch-state").textContent = state ? t("En ce moment : {0}.", state) : "";
  $("sch-error").hidden = true;
  syncScheduleForm();
}

/// Les plages ne servent que si la planification est active.
function syncScheduleForm() {
  const on = $("sch-enabled").checked;
  $("sch-windows-box").disabled = !on;
  $("sch-end").disabled = !on;
}

function openSchedule() {
  if (!connected || !store.queues.size) return;
  const select = $("sch-queue");
  const queues = [...store.queues.values()].sort((a, b) => (a.position ?? 0) - (b.position ?? 0));
  select.replaceChildren(...queues.map((q) => {
    const option = document.createElement("option");
    option.value = q.queueId;
    option.textContent = queueName(q);
    return option;
  }));
  // La file de la vue choisie, sinon la première.
  const fromView = view.startsWith("queue:") ? view.slice(6) : null;
  select.value = fromView && store.queues.has(fromView) ? fromView : queues[0].queueId;
  $("sch-queue-field").hidden = queues.length < 2;
  fillSchedule(select.value);
  $("schedule-dialog").showModal();
}

/// Règles saisies, ou un message d'erreur.
function readSchedule() {
  const windows = [];
  for (const item of $("sch-windows").children) {
    const days = [...item.querySelectorAll(".days input:checked")].map((box) => Number(box.value));
    const start = item.querySelector("input.start").value;
    const end = item.querySelector("input.end").value;
    if (!days.length) return { error: t("Chaque plage a besoin d'au moins un jour.") };
    if (!start || !end) return { error: t("Chaque plage a besoin d'une heure de début et de fin.") };
    windows.push({ days, start: start.slice(0, 5), end: end.slice(0, 5) });
  }
  return { rules: { windows, onDone: $("sch-end").value } };
}

async function saveSchedule() {
  const queue = store.queues.get(scheduleQueue);
  if (!queue) return;
  const enabled = $("sch-enabled").checked;
  const existing = store.scheduleOf(scheduleQueue);
  const fail = (text) => {
    $("sch-error").textContent = text;
    $("sch-error").hidden = false;
  };
  // Rien à enregistrer : pas de planification, et aucune demandée.
  if (!enabled && !existing) {
    $("schedule-dialog").close();
    return;
  }
  // Désactivée, les plages ne se modifient pas (champs grisés) : celles enregistrées
  // restent si la saisie est incomplète, sinon on ne pourrait plus la désactiver.
  const read = readSchedule();
  const rules = read.error && !enabled ? existing.rules : read.rules;
  if (!rules) return fail(read.error);
  try {
    const params = { name: queueName(queue), enabled, rules };
    if (existing) params.scheduleId = existing.scheduleId;
    const saved = await host.call("schedule.set", params);
    if (queue.scheduleId !== saved.scheduleId) {
      await host.call("queue.update", { queueId: queue.queueId, scheduleId: saved.scheduleId });
    }
  } catch (e) {
    return fail(refused(e));
  }
  $("schedule-dialog").close();
  announce(enabled ? t("Planification enregistrée") : t("Planification désactivée"));
}

async function cancelEndAction() {
  try {
    await host.call("engine.cancelEndAction", {});
    announce(t("Action de fin annulée"));
  } catch (e) {
    showError(refused(e));
  }
}

// ---------- Rendu groupé ----------

function renderSummary() {
  const { active, bps } = store.activity();
  $("summary").textContent = active
    ? t("{0} téléchargement(s) en cours, {1}", active, rate(bps))
    : t("Aucun téléchargement en cours");
}

function renderAll() {
  for (const id of store.tasks.keys()) renderRow(id);
  renderHead();
  renderList();
  renderSummary();
  if (detailsTask) renderDetails();
}

// Changements regroupés et dessinés une fois par image.
const pending = { rows: new Set(), list: false, files: false };
let frame = 0;

function schedule(result) {
  for (const id of result.changed) pending.rows.add(id);
  // Tâche ajoutée, retirée ou d'un autre état : ses fichiers contenus ont pu changer.
  pending.files ||= result.list;
  // Un tri sur une valeur qui bouge suit l'avancement.
  pending.list ||= result.list || (result.changed.size > 0 && LIVE_COLUMNS.has(sort.column));
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    for (const id of pending.rows) renderRow(id);
    if (pending.list) renderList();
    else renderToolbar();
    if (pending.files) findFilesSoon();
    renderSummary();
    if (detailsTask) {
      if (!store.tasks.has(detailsTask)) $("details").close();
      else if (pending.rows.has(detailsTask)) renderDetails();
    }
    pending.rows.clear();
    pending.list = false;
    pending.files = false;
  });
}

// ---------- Moteur ----------

let syncing = 0;

/// Recharge l'état complet (SPEC §6.10).
async function resync() {
  const mine = ++syncing;
  store.reset();
  if (!caps.read) {
    renderAll();
    return;
  }
  let snapshot;
  try {
    snapshot = await host.call("sync.snapshot", {});
  } catch {
    return; // Connexion perdue : l'état de la connexion suivra.
  }
  if (mine !== syncing) return;
  const result = store.load(snapshot);
  renderAll();
  findFilesSoon();
  renderLimit();
  renderDest();
  renderPlanning();
  renderTorrentSettings();
  removeCancelled();
  refreshExtract();
  loadLinkWait();
  presentMismatch();
  if (result.resync) resync();
}

function onStatus(status) {
  const banner = $("banner");
  connected = status.state === "up";
  document.body.dataset.engine = status.state;
  if (status.state === "up") {
    banner.hidden = true;
    engineVersion = status.engine?.engine?.version ?? "";
    // Vidéo : seulement si le moteur la sait (Windows et Linux, SPEC §7.17).
    mediaCapable = status.engine?.capabilities?.includes("media") === true;
    applyScope(status.engine?.scope);
    $("tb-video").hidden = !mediaCapable || !caps.add;
    // Analyse de liens (SPEC §7.18) : un moteur plus ancien ne la sait pas.
    linkscanCapable = status.engine?.capabilities?.includes("linkscan") === true;
    $("tb-links").hidden = !linkscanCapable || !caps.add;
    // Exploration d'un site (SPEC §7.18 bis) : depuis le 2026-11-26.
    crawlCapable = status.engine?.capabilities?.includes("crawl") === true;
    $("l-crawl-box").hidden = !crawlCapable;
    // Copie d'un site (SPEC §7.18 ter) : depuis le 2026-11-26.
    siteCapable = status.engine?.capabilities?.includes("site") === true;
    // Projets (SPEC §7.18 quater) : depuis le 2026-11-27.
    projectsCapable = status.engine?.capabilities?.includes("projects") === true;
    $("tb-projects").hidden = !projectsCapable;
    // Liens envoyés par le navigateur (SPEC §7.30) : depuis le 2026-12-24, l'application
    // seulement. Un envoi qui attendait (application lancée par le relais) est pris.
    browserLinksCapable = status.engine?.capabilities?.includes("browserLinks") === true;
    if (browserLinksCapable && caps.app) {
      waitingOffer ??= "";
      takeOffer();
    }
    // Lien neuf attendu du navigateur (SPEC §7.13 bis) : depuis le 2026-12-28.
    refreshCapable = status.engine?.capabilities?.includes("browserRefresh") === true;
    // Rangement selon l'âge (SPEC §7.33) : depuis le 2026-12-29.
    tidyCapable = status.engine?.capabilities?.includes("tidy") === true;
    // Recherche dans les fichiers contenus (SPEC §7.37) : depuis le 2027-01-02.
    findFilesCapable = status.engine?.capabilities?.includes("findFiles") === true;
    syncProjectMode();
    $("tab-media").hidden = !mediaCapable;
    resync();
    loadTools();
    if (openedWaiting) {
      showError("");
      openAdd();
    }
  } else {
    // L'exploration tenait à la connexion : elle s'est arrêtée avec elle.
    if (!$("l-crawling").hidden) {
      crawlId = null;
      scanSeq++;
      endCrawling();
      sayStatus("l-status", "");
      showLinksError(t("Connexion au moteur perdue : l'exploration s'est arrêtée."));
    }
    banner.hidden = false;
    banner.textContent = status.state === "connecting"
      ? t("Connexion au moteur…")
      : status.message
        ? t("Moteur injoignable : {0}. Nouvel essai automatique.", status.message)
        : t("Moteur injoignable.");
  }
  renderTorrentSettings();
  renderToolbar();
  renderLimit();
  renderDest();
  renderPlanning();
  renderLinkWait();
  if (detailsTask) renderDetails();
  renderAbout();
}

function onEngine(event) {
  switch (event.kind) {
    case "status":
      onStatus(event);
      break;
    case "resync":
      resync();
      break;
    case "message": {
      const { method, params } = event.message;
      // Avancement d'une exploration de cette connexion (SPEC §7.18 bis) : pas un état.
      if (method === "linkscan.progress") {
        onCrawlProgress(params ?? {});
        return;
      }
      // Liens de la page ouverte envoyés par le navigateur (SPEC §7.30) : pas un état.
      if (method === "linkscan.offered") {
        onLinksOffered(params ?? {});
        return;
      }
      // Lien neuf attendu du navigateur (SPEC §7.13 bis) : à la révision courante.
      if (method === "refresh.updated") {
        onRefreshUpdated(params ?? {});
        return;
      }
      // Extraction d'une archive (SPEC §7.28) : à la révision courante, sans l'augmenter.
      if (method === "extract.updated") {
        onExtractUpdated(params?.extraction);
        return;
      }
      // Passage du rangement selon l'âge (SPEC §7.33) : à la révision courante aussi.
      if (method === "tidy.done") {
        onTidyDone(params ?? {});
        return;
      }
      const result = store.apply(method, params ?? {});
      if (result.resync) {
        resync();
        return;
      }
      for (const { taskId, to } of result.finished) {
        const task = store.tasks.get(taskId);
        if (!task) continue;
        announce(to === "completed"
          ? t("{0} terminé", taskName(task))
          : t("{0} en échec : {1}", taskName(task), errorText(task.errorCode, t)));
      }
      if (removeWhenCancelled.size) removeCancelled();
      schedule(result);
      if (result.limits) renderLimit();
      if (result.settings) renderDest();
      if (result.limits || result.settings || result.torrentInterface) renderTorrentSettings();
      if (result.tools || result.settings) renderTools();
      // Réglages de l'écoute changés ailleurs (CLI) pendant que la rubrique est ouverte.
      if (result.settings && $("settings").open && !$("panel-remote").hidden) settleRemote();
      // Outils installés pendant que la boîte « Vidéo » attendait : la page est analysée.
      if (result.tools && probeAfterInstall && store.tools?.ready && $("video-dialog").open) {
        probeAfterInstall = false;
        probeVideo();
      }
      showWarnings(result.warnings);
      // Une file en attente de son interface change d'état affiché.
      if (result.torrentInterface) renderAll();
      if (result.planning) renderPlanning();
      if (result.projects) renderProjects();
      else if ($("projects-dialog").open && result.changed.size) refreshProjectRows();
      for (const { taskId, error } of result.moveErrors) {
        const task = store.tasks.get(taskId);
        showError(t("Déplacement de « {0} » impossible : {1}", task ? taskName(task) : taskId, error));
      }
      if (result.endActionError) {
        showError(t("Action de fin refusée par le système : {0}", result.endActionError));
      }
      break;
    }
  }
}

/// Appelle le moteur ; montre un refus. Rend le résultat, ou `null` en cas d'erreur.
async function act(method, params) {
  try {
    const result = await host.call(method, params);
    const errors = result?.errors ?? [];
    if (errors.length) showError(refused(errors[0]));
    return result ?? {};
  } catch (e) {
    showError(refused(e));
    return null;
  }
}

// ---------- Ajout ----------

/// Dossier des téléchargements du moteur (`downloads.dir`), dans l'ajout et les options.
function renderDest() {
  const dir = store.settings["downloads.dir"] ?? "";
  for (const id of ["dest", "pref-dest"]) $(id).textContent = dir || t("(aucun)");
  for (const id of ["dest-change", "pref-dest-change", "tb-history", "pref-preallocate", "pref-neighbor"]) {
    $(id).disabled = !connected;
  }
  // F-10 : vrai tant que le moteur ne dit pas le contraire.
  $("pref-preallocate").checked = store.settings["downloads.preallocate"] !== false;
  // F-11 : de même.
  $("pref-neighbor").checked = store.settings["downloads.neighborChecksum"] !== false;
  // Journaux (N-12) : `info` tant que le moteur ne dit pas autre chose.
  $("pref-logs-level").value = store.settings["logs.level"] ?? "info";
  $("pref-logs-level").disabled = !connected;
  $("diagnostic-export").disabled = !connected;
  syncLoginButtons();
  syncHostKeyButtons();
  syncRuleButtons();
  syncNotifyButtons();
  syncScanForm();
}

/// Niveau des journaux du moteur (N-12), appliqué sans redémarrer.
function saveLogsLevel() {
  return saveSetting("logs.level", $("pref-logs-level").value, t("Détail des journaux changé"), renderDest);
}

/// Proxy du moteur (F-07), lu à l'ouverture des Options (`proxy.get`) ; jamais son mot de
/// passe, seulement s'il y en a un.
let proxyView = null;

async function loadProxy() {
  $("proxy-error").hidden = true;
  try {
    proxyView = await host.call("proxy.get", {});
  } catch (e) {
    proxyView = null;
    $("proxy-error").textContent = refused(e);
    $("proxy-error").hidden = false;
  }
  renderProxy();
}

function renderProxy() {
  const view = proxyView ?? { mode: "system", url: null, exceptions: [], username: null, hasPassword: false };
  for (const mode of ["system", "none", "manual"]) $(`proxy-${mode}`).checked = view.mode === mode;
  $("proxy-url").value = view.url ?? "";
  $("proxy-except").value = (view.exceptions ?? []).join(", ");
  $("proxy-user").value = view.username ?? "";
  $("proxy-password").value = "";
  $("proxy-password-note").hidden = !view.hasPassword;
  syncProxyFields();
  renderSettingsEnter();
}

/// Les champs du proxy manuel ne servent qu'en mode manuel.
function syncProxyFields() {
  const manual = $("proxy-manual").checked;
  for (const id of ["proxy-url", "proxy-except", "proxy-user", "proxy-password"]) $(id).disabled = !manual || !connected;
  $("proxy-apply").disabled = !connected;
}

async function saveProxy() {
  const mode = ["system", "none", "manual"].find((m) => $(`proxy-${m}`).checked) ?? "system";
  const params = { mode };
  if (mode === "manual") {
    params.url = $("proxy-url").value.trim();
    params.exceptions = $("proxy-except").value.split(/[\s,]+/).filter(Boolean);
    const user = $("proxy-user").value.trim();
    if (user) {
      params.username = user;
      // Vide : le mot de passe enregistré reste.
      const password = $("proxy-password").value;
      if (password) params.password = password;
      else if (!proxyView?.hasPassword) params.password = null;
    }
  }
  $("proxy-apply").disabled = true;
  try {
    proxyView = await host.call("proxy.set", params);
    clearFieldErrors($("proxy-url").closest("dialog"));
    $("proxy-error").hidden = true;
    announceLater(t("Proxy appliqué"));
    renderProxy();
  } catch (e) {
    // Proxy manuel : l'erreur porte sur son adresse, seul champ obligatoire.
    if (params.mode === "manual") linkedError("proxy-url", "proxy-error", e?.message ?? String(e));
    else {
      $("proxy-error").hidden = false;
      speak($("proxy-error"), e?.message ?? String(e));
    }
  } finally {
    // Le mot de passe ne reste pas dans la page.
    $("proxy-password").value = "";
    if (connected) enableAgain("proxy-apply");
  }
}

/// Lignes de journal montrées avant l'enregistrement (les dernières).
const DIAGNOSTIC_SHOWN = 20;
/// Diagnostic lu (`engine.diagnostic`), montré puis enregistré tel quel.
let pendingDiagnostic = null;

async function openDiagnostic() {
  let found;
  try {
    found = await host.call("engine.diagnostic", {});
  } catch (e) {
    showError(refused(e));
    return;
  }
  pendingDiagnostic = found;
  const logs = found.logs ?? [];
  $("diag-report").textContent = JSON.stringify(found.report, null, 2);
  $("diag-count").textContent = logs.length
    ? t("{0} ligne(s) de journal ; les {1} dernières :", logs.length, Math.min(DIAGNOSTIC_SHOWN, logs.length))
    : t("Aucune ligne de journal.");
  $("diag-logs").textContent = logs.slice(-DIAGNOSTIC_SHOWN).join("\n");
  $("diag-logs").hidden = !logs.length;
  $("diagnostic-error").hidden = true;
  const dialog = $("diagnostic-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("diagnostic-save").focus();
}

async function saveDiagnostic() {
  if (!pendingDiagnostic) return;
  $("diagnostic-save").disabled = true;
  try {
    const path = await host.saveDiagnostic(pendingDiagnostic);
    if (path) {
      $("diagnostic-dialog").close();
      announceLater(t("Diagnostic enregistré : {0}", path));
    }
  } catch (e) {
    $("diagnostic-error").hidden = false;
    speak($("diagnostic-error"), e?.message ?? String(e));
  } finally {
    enableAgain("diagnostic-save");
  }
}

/// Réservation de la place des fichiers (F-10), réglage du moteur.
function savePreallocate() {
  const on = $("pref-preallocate").checked;
  const done = on ? t("Place réservée dès le départ") : t("Place prise au fil du téléchargement");
  return saveSetting("downloads.preallocate", on, done, renderDest);
}

/// Empreintes lues dans les fichiers voisins (F-11), réglage du moteur.
function saveNeighbor() {
  const on = $("pref-neighbor").checked;
  const done = on ? t("Empreintes cherchées à côté des fichiers") : t("Empreintes non cherchées à côté des fichiers");
  return saveSetting("downloads.neighborChecksum", on, done, renderDest);
}

/// Fichiers `.torrent` à ajouter : `{name, data}` (base64), lus par l'hôte.
let addTorrents = [];
/// Des liens reçus attendent que la boîte « Ajouter » puisse s'ouvrir (moteur pas encore joint).
let openedWaiting = false;

function renderAddTorrents() {
  const list = $("add-torrents");
  list.replaceChildren(...addTorrents.map((file, i) => {
    const item = document.createElement("li");
    const name = document.createElement("span");
    name.className = "path";
    name.textContent = file.name;
    const drop = document.createElement("button");
    drop.type = "button";
    drop.textContent = t("Retirer");
    drop.setAttribute("aria-label", t("Retirer {0}", file.name));
    drop.addEventListener("click", () => {
      addTorrents.splice(i, 1);
      renderAddTorrents();
      $("add-torrent-pick").focus();
    });
    item.append(name, drop);
    return item;
  }));
  list.hidden = !addTorrents.length;
  renderAddMetalinks();
  // Sans hôte capable de lire un fichier (interface distante), pas de choix de fichier ;
  // un Metalink lu à son adresse s'y montre quand même.
  const local = Boolean(host.readTorrent);
  $("add-torrent-pick").closest(".row").hidden = !local;
  $("add-torrents-note").hidden = !local;
  $("add-torrents-field").hidden = !local && !addMetalinks.length;
}

/// Lit des fichiers `.torrent` (chemins) et les ajoute à la boîte ; un refus est montré.
async function takeTorrentFiles(paths) {
  for (const path of paths) {
    try {
      const file = await host.readTorrent(path);
      if (isMetalinkName(file.name)) {
        await takeMetalink(file);
      } else if (!addTorrents.some((f) => f.data === file.data)) {
        addTorrents.push(file);
      }
    } catch (e) {
      showError(refused(e));
    }
  }
  renderAddTorrents();
}

/// Fichiers Metalink de la boîte « Ajouter » (F-27, SPEC §7.7) : `{name, data, doc, chosen,
/// known}`, `doc` lu par le moteur (`metalink.read`), `chosen` les rangs des fichiers cochés,
/// `known` ceux déjà dans la bibliothèque (rang → entrée, SPEC §7.29).
let addMetalinks = [];

const metalinkEntry = (name, data, doc) => ({
  name, data, doc, chosen: new Set(doc.files.map((f) => f.index)), known: new Map(),
});

/// Rangs d'un groupe (fichiers d'un Metalink, liens d'une page lue) dont l'adresse est déjà
/// dans la bibliothèque (SPEC §7.29) : marqués dans `known` et décochés. `urls` : rang →
/// adresse de la tâche. Rend leur nombre.
async function markKnownRanks(urls, chosen, known) {
  const found = await knownUrls([...urls.values()]);
  for (const [index, url] of urls) {
    if (!found.has(url)) continue;
    known.set(index, found.get(url));
    chosen.delete(index);
  }
  return known.size;
}

/// Fichiers d'un Metalink déjà téléchargés : l'adresse d'une tâche est la première source.
const markKnownMetalink = (m) => markKnownRanks(
  new Map(m.doc.files.filter((f) => f.urls?.length).map((f) => [f.index, f.urls[0]])), m.chosen, m.known);

/// Liens d'une page lue par son plugin déjà téléchargés.
const markKnownPage = (page) => markKnownRanks(
  new Map(page.resolution.links.map((l, i) => [i, l.url])), page.chosen, page.known);

/// Ajoute les rangs cochés d'un groupe en deux appels au plus (SPEC §7.29) : les nouveaux,
/// contrôlés face à la bibliothèque sauf « Les télécharger quand même », puis les déjà
/// téléchargés recochés, sans contrôle. `call(rangs, contrôle)` fait l'appel. Rend les refus
/// `{index, code, message, entry?}` ; un appel refusé en entier refuse chacun de ses rangs.
async function addChosenRanks(chosen, known, force, call) {
  const select = [...chosen].sort((a, b) => a - b);
  const fresh = force ? select : select.filter((i) => !known.has(i));
  const again = force ? [] : select.filter((i) => known.has(i));
  const errors = [];
  for (const [part, check] of [[fresh, !force], [again, false]]) {
    if (!part.length) continue;
    try {
      errors.push(...(await call(part, check)).errors);
    } catch (e) {
      errors.push(...part.map((index) => ({ index, code: e?.code ?? "", message: e?.message ?? String(e) })));
    }
  }
  return errors;
}

/// Marque (« Déjà téléchargé ») d'un rang d'un groupe.
const knownMark = (known, index) => known?.has(index)
  ? { text: t("Déjà téléchargé"), title: knownTitle(known.get(index)) }
  : null;

/// Lit un fichier Metalink choisi ou reçu (`{name, data}`), tous ses fichiers cochés.
async function takeMetalink(file) {
  if (addMetalinks.some((m) => m.data === file.data)) return;
  // Moteur pas encore joint (fichier ouvert au lancement) : lu à l'ouverture de la boîte.
  if (!connected) {
    addMetalinks.push({ name: file.name, data: file.data, doc: null, chosen: new Set() });
    return;
  }
  const doc = await host.call("metalink.read", { data: file.data });
  const m = metalinkEntry(file.name, file.data, doc);
  await markKnownMetalink(m);
  addMetalinks.push(m);
}

/// Lit les Metalink reçus avant que le moteur soit joint ; un refus est montré.
async function readWaitingMetalinks() {
  for (const m of addMetalinks.filter((x) => !x.doc)) {
    try {
      Object.assign(m, metalinkEntry(m.name, m.data, await host.call("metalink.read", { data: m.data })));
      await markKnownMetalink(m);
    } catch (e) {
      addMetalinks.splice(addMetalinks.indexOf(m), 1);
      showError(refused(e));
    }
  }
  renderAddMetalinks();
}

/// Fichiers de chaque Metalink, à cocher, et ceux que le moteur a écartés, avec la raison.
function renderAddMetalinks() {
  const box = $("add-metalinks");
  box.replaceChildren(...addMetalinks.filter((m) => m.doc).map((m) => {
    const group = document.createElement("fieldset");
    const legend = document.createElement("legend");
    const title = document.createElement("span");
    title.className = "path";
    title.textContent = m.name;
    const drop = document.createElement("button");
    drop.type = "button";
    drop.textContent = t("Retirer");
    drop.setAttribute("aria-label", t("Retirer {0}", m.name));
    drop.addEventListener("click", () => {
      addMetalinks.splice(addMetalinks.indexOf(m), 1);
      renderAddMetalinks();
      $("add-torrent-pick").focus();
    });
    legend.append(title, drop);
    group.append(legend);
    for (const f of m.doc.files) {
      const text = f.size != null ? t("{0} ({1})", f.path, bytes(f.size, lang, t)) : f.path;
      group.append(checkLabel(text, { path: true, chosen: m.chosen, key: f.index, mark: knownMark(m.known, f.index) }));
    }
    for (const ignored of m.doc.ignored) {
      const note = document.createElement("p");
      note.className = "note flush";
      note.textContent = t("Écarté : {0} ({1})", ignored.name, ignored.reason);
      group.append(note);
    }
    return group;
  }));
  box.hidden = !addMetalinks.length;
}

/// Pages d'hébergeurs lues par leur plugin (SPEC §7.20, étape 4c), en attente de l'ajout :
/// `{resolution, chosen, known}`, `resolution` rendue par `plugin.resolve` (gardée 10 minutes
/// par le moteur), `chosen` les rangs des liens cochés, `known` ceux déjà dans la
/// bibliothèque (rang → entrée, SPEC §7.29).
let addPluginPages = [];
/// Numéro de la dernière recherche des plugins des adresses saisies : une réponse plus
/// ancienne est écartée.
let pluginMatchSeq = 0;
let pluginMatchTimer = 0;

/// Plugins des adresses (`plugin.match`, sans requête vers les sites) : adresse → `{pluginId,
/// name}`. Un moteur sans plugins, ou un refus, ne donne rien.
async function matchPlugins(urls) {
  const found = new Map();
  for (const url of urls.filter(pluginCandidate).slice(0, 50)) {
    try {
      const { plugin } = await host.call("plugin.match", { url });
      if (plugin) found.set(url, plugin);
    } catch {
      break;
    }
  }
  return found;
}

/// Montre, sous les adresses, les plugins qui liront certaines d'entre elles, et la case
/// pour les ajouter telles quelles.
async function renderPluginMatch() {
  const seq = ++pluginMatchSeq;
  const urls = $("urls").value.split(/\s+/).filter(Boolean);
  const found = connected ? await matchPlugins(urls) : new Map();
  if (seq !== pluginMatchSeq) return;
  const names = [...new Set([...found.values()].map((p) => p.name))];
  $("add-plugin-note").textContent = names.length === 1
    ? t("Page lue par le plugin {0}, qui en donnera les liens.", names[0])
    : t("Pages lues par les plugins {0}, qui en donneront les liens.", names.join(", "));
  $("add-plugin-row").hidden = !names.length;
}

function schedulePluginMatch() {
  clearTimeout(pluginMatchTimer);
  pluginMatchTimer = setTimeout(renderPluginMatch, 300);
}

/// Liens de chaque page lue, à cocher, et les messages du plugin, repliés.
function renderAddPluginPages() {
  const box = $("add-plugin-pages");
  box.replaceChildren(...addPluginPages.map((entry) => {
    const r = entry.resolution;
    const group = document.createElement("fieldset");
    const legend = document.createElement("legend");
    const title = document.createElement("span");
    title.className = "path";
    title.textContent = t("{0} (plugin {1})", r.page, r.pluginName);
    const drop = document.createElement("button");
    drop.type = "button";
    drop.textContent = t("Retirer");
    drop.setAttribute("aria-label", t("Retirer {0}", r.page));
    drop.addEventListener("click", () => {
      addPluginPages.splice(addPluginPages.indexOf(entry), 1);
      renderAddPluginPages();
      $("urls").focus();
    });
    legend.append(title, drop);
    group.append(legend);
    r.links.forEach((link, index) => {
      const name = pluginLinkName(link);
      const text = link.size != null ? t("{0} ({1})", name, bytes(link.size, lang, t)) : name;
      group.append(checkLabel(text, { path: true, title: link.url, chosen: entry.chosen, key: index, mark: knownMark(entry.known, index) }));
    });
    if (!r.links.length) {
      const none = document.createElement("p");
      none.className = "note flush";
      none.textContent = t("Le plugin n'a trouvé aucun lien sur cette page.");
      group.append(none);
    }
    // Messages du plugin (`auro.log`) : repliés, ouverts quand il n'a rien trouvé.
    if (r.logs?.length) {
      const details = document.createElement("details");
      details.open = !r.links.length;
      const summary = document.createElement("summary");
      summary.textContent = t("Messages du plugin ({0})", r.logs.length);
      const pre = document.createElement("pre");
      pre.textContent = r.logs.join("\n");
      details.append(summary, pre);
      group.append(details);
    }
    return group;
  }));
  box.hidden = !addPluginPages.length;
}

async function pickTorrentFiles() {
  const paths = await host.pickTorrents().catch(() => []);
  await takeTorrentFiles(paths);
  $("add-torrent-pick").focus();
}

/// Liens magnet et fichiers `.torrent` ouverts avec l'application (« Ouvrir avec… »,
/// association, glisser-déposer) : mis dans la boîte « Ajouter », jamais ajoutés d'office.
async function takeOpened() {
  let opened;
  try {
    opened = await host.takeOpened();
  } catch {
    return;
  }
  if (!opened?.length) return;
  const field = $("urls");
  const lines = field.value.split(/\s+/).filter(Boolean);
  for (const item of opened) {
    if ((item.kind === "magnet" || item.kind === "link") && !lines.includes(item.link)) lines.push(item.link);
  }
  field.value = lines.join("\n");
  await takeTorrentFiles(opened.filter((item) => item.kind === "torrent" || item.kind === "metalink").map((item) => item.path));
  if ($("add-dialog").open) return;
  if (!connected || document.querySelector("dialog[open]")) {
    openedWaiting = true;
    showError(t("Un lien ou un fichier vous attend dans « Ajouter »."));
    return;
  }
  openAdd();
}

function openAdd() {
  if (!connected || !caps.add || document.querySelector("dialog[open]")) return;
  openedWaiting = false;
  renderDest();
  renderAddTorrents();
  readWaitingMetalinks();
  renderAddPluginPages();
  renderPluginMatch();
  renderAddAlready();
  syncAddArchive();
  const dialog = $("add-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("urls").focus();
}

/// Ajout refusé, ou choix à faire : la boîte reste ouverte, le message lié au champ en cause
/// (`fieldError`), qui reprend le focus. Elle ne se ferme qu'une fois tout ajouté : refermée
/// puis rouverte, elle était relue en entier par NVDA, le message en dernier (essai du
/// 2026-11-18).
function addFailed(text, fieldId = "urls") {
  if (!$("add-dialog").open) {
    // Fermée entre-temps (Échap, moteur perdu) : le message va au bandeau de la fenêtre.
    showError(text);
    return;
  }
  renderAddTorrents();
  renderAddPluginPages();
  renderPluginMatch();
  renderAddAlready();
  fieldError($(fieldId), text);
  $(fieldId).focus();
}

/// Un ajout attend le moteur : un second « Démarrer » n'en lance pas un autre.
let addBusy = false;

/// Adresses refusées au dernier ajout car déjà dans la bibliothèque (F-46, SPEC §7.23) :
/// `{url, entry}` (`entry` : l'entrée trouvée, si le moteur la donne).
let addAlready = [];

function alreadyText(url, entry) {
  if (!entry) return t("{0} : déjà dans la bibliothèque", url);
  const where = entry.present === false ? t("introuvable depuis") : entry.finalPath ?? "";
  return t("{0} : déjà téléchargé le {1} ({2})", entry.displayName, dateText(entry.finishedAt), where);
}

/// Adresses déjà dans la bibliothèque (`history.known`, SPEC §7.29), 1 000 par appel :
/// adresse → entrée (nulle sans la portée `read`). Un refus (portée, ancien moteur) ne
/// marque rien : le contrôle à l'ajout reste.
async function knownUrls(urls) {
  const known = new Map();
  const unique = [...new Set(urls.filter(Boolean))];
  for (let i = 0; i < unique.length; i += 1000) {
    try {
      const result = await host.call("history.known", { urls: unique.slice(i, i + 1000) });
      for (const item of result.known) known.set(item.url, item.entry ?? null);
    } catch {
      break;
    }
  }
  return known;
}

/// Détail d'une marque « Déjà téléchargé » (infobulle) : quand, et où.
function knownTitle(entry) {
  if (!entry) return t("Déjà dans la bibliothèque");
  const where = entry.present === false ? t("introuvable depuis") : entry.finalPath ?? "";
  return t("Téléchargé le {0} ({1})", dateText(entry.finishedAt), where);
}

function renderAddAlready() {
  $("add-already").replaceChildren(...addAlready.map(({ url, entry }) => {
    const item = document.createElement("li");
    item.textContent = alreadyText(url, entry);
    return item;
  }));
  $("add-already-row").hidden = addAlready.length === 0;
}

/// « Démarrer » ou « Télécharger plus tard » (`choice`), la boîte ouverte.
async function submitAdd(choice) {
  if (addBusy) return;
  addBusy = true;
  try {
    await addFromDialog(choice);
  } finally {
    addBusy = false;
  }
}

async function addFromDialog(choice) {
  const dialog = $("add-dialog");
  const field = $("urls");
  let urls = field.value.split(/\s+/).filter(Boolean);
  if (!urls.length && !addTorrents.length && !addMetalinks.length && !addPluginPages.length) {
    dialog.close(choice);
    return;
  }
  // Moteur perdu : la boîte reste ouverte, ce qui a été saisi aussi, et c'est dit (audit W11).
  if (!connected) {
    addFailed(t("Le moteur ne répond pas : rien n'a été ajouté. Réessayer quand il sera de retour."));
    return;
  }
  // Pages d'hébergeurs (SPEC §7.20) : celles qu'un plugin lira, sauf « sans plugin ».
  const noPlugin = $("add-no-plugin").checked;
  const pluginUrls = noPlugin ? new Map() : await matchPlugins(urls);
  const hosted = pluginUrls.size > 0 || addPluginPages.length > 0;
  // F-11 : l'empreinte est celle d'un seul fichier, téléchargé en HTTP.
  const { checksum, error } = parseChecksum($("add-checksum").value);
  const torrents = addTorrents.length > 0 || urls.some(isMagnet);
  const metalinks = addMetalinks.length > 0 || urls.some(isMetalinkUrl);
  const items = urls.length + addTorrents.length + addMetalinks.length + addPluginPages.length;
  if (error || (checksum && (items > 1 || torrents || metalinks || hosted))) {
    addFailed(error
      ? checksumError()
      : torrents
        ? t("Un torrent vérifie ses morceaux lui-même : pas d'empreinte à donner.")
        : metalinks
          ? t("Un Metalink donne lui-même l'empreinte de chaque fichier.")
          : hosted
            ? t("Une page d'hébergeur donne ses liens par son plugin : pas d'empreinte à donner.")
            : t("Une empreinte ne vaut que pour une seule adresse."), "add-checksum");
    return;
  }
  const sub = subDirParam("add-subdir");
  if (sub === null) {
    addFailed(t("Sous-dossier refusé : « . » et « .. » ne sont pas permis."), "add-subdir");
    return;
  }
  // Miroirs (SPEC §7.7) : d'autres adresses du même fichier, pour une seule adresse HTTP.
  const parsed = parseMirrors($("add-mirrors").value, urls, addTorrents.length, addMetalinks.length);
  if (!parsed.error && parsed.mirrors.length && hosted) parsed.error = "plugin";
  if (parsed.error) {
    addFailed(mirrorsError(parsed), "add-mirrors");
    return;
  }
  const mirrors = parsed.mirrors.map((url) => ({ url }));
  // Adresses de Metalink : lues d'abord par le moteur. Un Metalink de plusieurs fichiers, ou
  // qui en écarte, revient dans la boîte pour le choix ; rien n'est ajouté avant.
  const metalinkUrls = urls.filter(isMetalinkUrl);
  if (metalinkUrls.length) {
    const unread = [];
    let readError = null;
    let toChoose = false;
    for (const url of metalinkUrls) {
      try {
        const doc = await host.call("metalink.read", { url });
        const name = url.split(/[?#]/)[0].split("/").pop() || url;
        const m = metalinkEntry(name, doc.data, doc);
        // Un fichier déjà téléchargé revient aussi pour le choix (SPEC §7.29).
        const known = await markKnownMetalink(m);
        addMetalinks.push(m);
        toChoose ||= doc.files.length > 1 || doc.ignored.length > 0 || known > 0;
      } catch (e) {
        unread.push(url);
        readError ??= e;
      }
    }
    urls = urls.filter((u) => !isMetalinkUrl(u) || unread.includes(u));
    field.value = urls.join("\n");
    if (readError || toChoose) {
      addFailed(readError
        ? refused(readError)
        : t("Choisissez les fichiers du Metalink (ceux déjà téléchargés sont décochés), puis « Démarrer » ou « Télécharger plus tard »."));
      return;
    }
  }
  // Pages d'hébergeurs : lues d'abord par leur plugin. Une page d'un seul lien s'ajoute
  // ensuite avec le reste ; une page de plusieurs liens, ou d'aucun, revient dans la boîte
  // pour le choix. Une page que le plugin n'a pas pu lire reste dans le champ.
  if (pluginUrls.size) {
    const unread = [];
    let readError = null;
    let toChoose = false;
    for (const url of pluginUrls.keys()) {
      try {
        const resolution = await host.call("plugin.resolve", { url });
        const page = { resolution, chosen: new Set(resolution.links.map((_, i) => i)), known: new Map() };
        const known = await markKnownPage(page);
        addPluginPages.push(page);
        toChoose ||= resolution.links.length !== 1 || known > 0;
      } catch (e) {
        unread.push(url);
        readError ??= { message: t("{0} : {1}", url, e?.message ?? String(e)) };
      }
    }
    urls = urls.filter((u) => !pluginUrls.has(u) || unread.includes(u));
    field.value = urls.join("\n");
    renderPluginMatch();
    if (readError || toChoose) {
      addFailed(readError
        ? refused(readError)
        : t("Choisissez les liens des pages d'hébergeurs (ceux déjà téléchargés sont décochés), puis « Démarrer » ou « Télécharger plus tard »."));
      return;
    }
  }
  const failed = [];
  const failedTorrents = [];
  const failedMetalinks = [];
  const failedPages = [];
  const already = [];
  let firstError = null;
  // Déjà dans la bibliothèque (F-46) : vérifié, sauf « Les télécharger quand même ».
  const force = $("add-force").checked;
  // Sans destDir : le dossier des téléchargements du moteur. « Sans plugin » : la page
  // telle quelle (`plugin: false`).
  const add = async (source) => {
    const params = { sources: [source, ...(source.url ? mirrors : [])], startPaused: choice === "later", ...sub };
    if (checksum) params.checksum = checksum;
    if (noPlugin && source.url) params.plugin = false;
    if (!force) params.checkDuplicate = true;
    await host.call("task.add", params);
  };
  for (const url of urls) {
    try {
      await add({ url });
    } catch (e) {
      failed.push(url);
      if (e?.code === "ALREADY_DOWNLOADED") {
        const entry = e.data?.entry ?? null;
        already.push({ url, entry });
        firstError ??= { message: alreadyText(url, entry) };
      }
      firstError ??= e;
    }
  }
  for (const file of addTorrents) {
    try {
      await add({ torrent: file.data });
    } catch (e) {
      failedTorrents.push(file);
      firstError ??= e;
    }
  }
  // Une tâche par fichier coché ; un Metalink dont un fichier est refusé reste dans la boîte,
  // ce fichier seul coché.
  // Un fichier arrivé dans la bibliothèque depuis la lecture est marqué et décoché.
  let groupedAlready = false;
  const keepGroup = (errors, known, label) => {
    const failedRanks = [];
    for (const e of errors) {
      if (e.code === "ALREADY_DOWNLOADED") {
        groupedAlready = true;
        known.set(e.index, e.entry ?? null);
        already.push({ url: label(e), entry: e.entry ?? null });
        firstError ??= { message: alreadyText(label(e), e.entry ?? null) };
      } else {
        failedRanks.push(e.index);
        firstError ??= { message: t("{0} : {1}", label(e), e.message) };
      }
    }
    return new Set(failedRanks);
  };
  for (const m of addMetalinks.filter((x) => x.doc)) {
    if (!m.chosen.size) {
      failedMetalinks.push(m);
      firstError ??= { message: t("aucun fichier choisi dans {0}", m.name) };
      continue;
    }
    const errors = await addChosenRanks(m.chosen, m.known, force, (select, check) => host.call("metalink.add", {
      data: m.data, select, startPaused: choice === "later", ...sub, ...(check ? { checkDuplicate: true } : {}),
    }));
    if (errors.length) {
      const path = (e) => e.path ?? m.doc.files.find((f) => f.index === e.index)?.path ?? m.name;
      m.chosen = keepGroup(errors, m.known, path);
      failedMetalinks.push(m);
    }
  }
  // Une tâche par lien coché d'une page lue ; une page dont un lien est refusé reste dans
  // la boîte, ce lien seul coché.
  for (const page of addPluginPages) {
    const r = page.resolution;
    page.known ??= new Map();
    if (!page.chosen.size) {
      failedPages.push(page);
      firstError ??= { message: t("aucun lien choisi dans {0}", r.page) };
      continue;
    }
    const errors = await addChosenRanks(page.chosen, page.known, force, (links, check) => host.call("plugin.add", {
      resolutionId: r.resolutionId, links, startPaused: choice === "later", ...sub, ...(check ? { checkDuplicate: true } : {}),
    }));
    if (errors.length) {
      page.chosen = keepGroup(errors, page.known, (e) => pluginLinkName(r.links[e.index] ?? { url: r.page }));
      failedPages.push(page);
    }
  }
  // Rien de refusé : tout ce qui était demandé est ajouté.
  const asked = urls.length + addTorrents.length
    + addMetalinks.reduce((n, m) => n + (m.doc ? m.chosen.size : 0), 0)
    + addPluginPages.reduce((n, page) => n + page.chosen.size, 0);
  field.value = failed.join("\n");
  addTorrents = failedTorrents;
  addMetalinks = failedMetalinks;
  addPluginPages = failedPages;
  addAlready = already;
  const refusedCount = failed.length + failedTorrents.length + failedMetalinks.length + failedPages.length;
  if (!refusedCount) {
    $("add-checksum").value = "";
    $("add-mirrors").value = "";
    $("add-no-plugin").checked = false;
    $("add-plugin-row").hidden = true;
    $("add-force").checked = false;
    renderAddAlready();
  }
  if (refusedCount) {
    // Une adresse saisie revient par la case ; un fichier d'un groupe, recoché (SPEC §7.29).
    const hint = groupedAlready
      ? ` ${t("Recochez les fichiers marqués « Déjà téléchargé » pour les ajouter de nouveau.")}`
      : already.length ? ` ${t("Cochez « Les télécharger quand même » pour les ajouter de nouveau.")}` : "";
    addFailed(t("{0} ajout(s) refusé(s) : {1}", refusedCount, firstError?.message ?? "") + hint);
    return;
  }
  dialog.close(choice);
  showError("");
  // Les nouvelles tâches doivent se voir ; dans la liste, ou par la ligne d'un jeton qui ne
  // la voit pas.
  if (view.startsWith("completed")) chooseView("all");
  if (!caps.read) announceAdded(t("{0} téléchargement(s) ajouté(s)", asked));
}

// ---------- Vidéo (SPEC §7.17, étape 5c) ----------

/// Le moteur sait télécharger des vidéos (capacité `media` : Windows et Linux).
let mediaCapable = false;
/// Dernière analyse (`media.probe`) et l'adresse analysée ; `null` tant qu'il n'y en a pas.
let videoProbe = null;
let probedPage = "";
/// Numéro de la dernière analyse demandée : une réponse plus ancienne est écartée.
let probeSeq = 0;
/// Analyser dès que les outils seront installés.
let probeAfterInstall = false;
/// Vidéo seule déjà dans la bibliothèque (SPEC §7.29) : `{entry}` (`entry` nulle sans la
/// portée `read`) ; `null` si elle n'y est pas, ou pas encore vérifiée. Ajoutée alors sans
/// contrôle : la note l'a dit.
let videoKnown = null;
/// Liste de lecture analysée (SPEC §7.29) : rangs cochés, pages déjà dans la bibliothèque
/// (page → entrée), rangs ajoutés lors d'un ajout en partie refusé.
const listChosen = new Set();
const listKnown = new Map();
const listAdded = new Set();

/// Taille estimée : « ≈ 12,3 Mio » ou « 12,3 Mio ».
function sizeText(size) {
  if (!size) return "";
  const text = bytes(size.bytes, lang, t);
  return size.approx ? t("≈ {0}", text) : text;
}

function toolText(tool) {
  if (!tool?.version) return t("absent");
  return tool.origin === "system"
    ? t("{0}, celui du système", tool.version)
    : t("{0}, téléchargé", tool.version);
}

/// Installation demandée depuis cette page : sa fin est dite.
let toolsAsked = false;

/// État des outils, dans les Options et dans la boîte « Vidéo ».
function renderTools() {
  const tools = store.tools;
  const ready = tools?.ready === true;
  const installing = tools?.installing === true;
  $("m-ytdlp").textContent = toolText(tools?.ytdlp);
  $("m-ffmpeg").textContent = toolText(tools?.ffmpeg);
  $("m-state").textContent = installing
    ? t("Installation en cours…")
    : tools?.error
      ? t("Dernière installation en échec : {0}", tools.error)
      : ready ? t("Outils prêts.") : t("Outils absents : les vidéos ne peuvent pas être téléchargées.");
  $("m-state").classList.toggle("warn", Boolean(tools?.error));
  const installFocused = document.activeElement === $("m-install");
  $("m-install").hidden = ready;
  $("m-reinstall").hidden = !ready;
  if (installFocused && ready) $("m-reinstall").focus();
  for (const id of ["m-install", "m-reinstall", "v-tools-install", "fd-tools-install"]) {
    $(id).disabled = !connected;
    // Pas `disabled` pendant l'installation : le bouton perdrait le focus (A26).
    $(id).setAttribute("aria-disabled", String(installing));
  }
  $("pref-ytdlp-update").checked = store.settings["media.autoUpdate"] !== false;
  $("pref-ytdlp-update").disabled = !connected;
  // Dans la boîte « Vidéo » : l'offre d'installation, tant que les outils manquent.
  $("v-tools").hidden = ready || tools === null;
  $("v-tools-install").textContent = installing ? t("Installation en cours…") : t("Installer yt-dlp et ffmpeg");
  // Dans la boîte « Flux », en mode vidéos (abonnements vidéo, SPEC §7.23).
  $("fd-tools").hidden = !$("fd-take-videos").checked || ready || tools === null;
  $("fd-tools-install").textContent = $("v-tools-install").textContent;
  // Fin d'une installation demandée ici : dite dans la boîte ouverte.
  if (toolsAsked && tools && !installing) {
    toolsAsked = false;
    announceLater($("m-state").textContent);
  }
}

async function loadTools() {
  if (!mediaCapable || !connected) return;
  try {
    store.tools = await host.call("media.tools");
  } catch {
    return;
  }
  renderTools();
}

/// Installe les outils (`media.installTools`) : la commande de l'utilisateur vaut accord
/// (SPEC §7.17). La fin s'annonce par `media.tools`.
async function installTools(force) {
  if (store.tools?.installing) return;
  announceLater(t("Installation en cours…"));
  try {
    store.tools = await host.call("media.installTools", { force });
    toolsAsked = true;
  } catch (e) {
    clearTimeout(laterTimer);
    showError(refused(e));
  }
  renderTools();
}

function openVideo() {
  if (!connected || !mediaCapable || document.querySelector("dialog[open]")) return;
  $("v-dest").textContent = store.settings["downloads.dir"] ?? t("(aucun)");
  $("v-error").hidden = true;
  renderVideo();
  loadTools();
  const dialog = $("video-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("v-page").focus();
}

/// Analyse la page (`media.probe`) ; sans outils, propose de les installer.
async function probeVideo() {
  const page = $("v-page").value.trim();
  clearFieldErrors($("video-dialog"));
  $("v-error").hidden = true;
  if (!/^https?:\/\/\S+$/i.test(page)) {
    sayStatus("v-status", "");
    linkedError("v-page", "v-error", t("Donnez l'adresse d'une page web (http ou https)."));
    return;
  }
  const mine = ++probeSeq;
  videoProbe = null;
  probedPage = "";
  videoKnown = null;
  sayStatus("v-status", t("Analyse de la page par yt-dlp…"));
  renderVideo();
  try {
    const probe = await host.call("media.probe", { pageUrl: page, playlist: true });
    if (mine !== probeSeq) return;
    // Déjà dans la bibliothèque (SPEC §7.29) : lu avant de montrer quoi que ce soit, pour
    // que les vidéos connues arrivent décochées.
    const list = probe.playlist ?? null;
    const known = await knownUrls(list ? list.entries.map((e) => e.pageUrl) : [page]);
    if (mine !== probeSeq) return;
    videoProbe = probe;
    probedPage = page;
    videoKnown = !list && known.has(page) ? { entry: known.get(page) } : null;
    listChosen.clear();
    listKnown.clear();
    listAdded.clear();
    for (const entry of list?.entries ?? []) {
      if (known.has(entry.pageUrl)) listKnown.set(entry.pageUrl, known.get(entry.pageUrl));
      else listChosen.add(entry.index);
    }
    sayStatus("v-status", "");
  } catch (e) {
    if (mine !== probeSeq) return;
    if (e?.code === "TOOLS_MISSING") {
      probeAfterInstall = true;
      sayStatus("v-status", t("yt-dlp et ffmpeg sont nécessaires pour lire cette page."));
      await loadTools();
    } else {
      sayStatus("v-status", t("Page non reconnue : {0}", e?.message ?? String(e)));
    }
  }
  renderVideo();
  if (!videoProbe) return;
  const list = videoProbe.playlist;
  $(list ? "v-list-quality" : "v-quality").focus();
  // Ce que l'analyse a trouvé : titre et note (déjà téléchargée, DRM), ou titre et compte.
  announceLater(list
    ? addSentence(t("Liste de lecture trouvée : {0}", list.title), $("v-list-count").textContent)
    : addSentence(t("Vidéo trouvée : {0}", videoProbe.title), $("v-status").textContent));
}

/// Note d'une vidéo seule déjà téléchargée : quand, et où (portée `read`).
function videoKnownText() {
  const entry = videoKnown?.entry;
  const again = t("Elle sera téléchargée de nouveau si vous l'ajoutez.");
  if (!entry) return t("Cette vidéo est déjà dans la bibliothèque. {0}", again);
  const when = dateText(entry.finishedAt);
  return entry.present === false
    ? t("Déjà téléchargée le {0} ; le fichier est introuvable depuis. {1}", when, again)
    : t("Déjà téléchargée le {0} : {1}. {2}", when, entry.finalPath ?? entry.displayName, again);
}

/// Résultat de l'analyse : titre, qualités, formats, sous-titres.
function renderVideo() {
  const probe = videoProbe;
  const list = probe?.playlist ?? null;
  $("v-result").hidden = !probe || Boolean(list);
  $("v-list").hidden = !list;
  $("v-container-row").hidden = !probe;
  $("v-probe").disabled = !connected;
  if (list) {
    renderVideoList();
    return;
  }
  const usable = Boolean(probe) && probe.formats.some((f) => !f.drm);
  $("v-start").disabled = !usable || !connected;
  $("v-later").disabled = !usable || !connected;
  if (!probe) return;
  if (!usable) $("v-status").textContent = t("Cette vidéo est protégée (DRM) : AuroDownloader ne la télécharge pas.");
  else if (videoKnown) $("v-status").textContent = videoKnownText();
  $("v-name").textContent = probe.title;
  $("v-duration").textContent = duration(probe.durationS, t);
  $("v-duration-row").hidden = probe.durationS == null;
  $("v-site").textContent = probe.extractor ?? "";
  $("v-site-row").hidden = !probe.extractor;

  const choices = qualityChoices(probe);
  const label = (c) => {
    const base = c.key === "best"
      ? t("Meilleure qualité")
      : c.key === "audio" ? t("Son seul") : t("{0}p", c.height);
    const size = sizeText(c.size);
    return size ? t("{0} — {1}", base, size) : base;
  };
  $("v-quality").replaceChildren(...choices.map((c) => {
    const option = new Option(label(c), c.key);
    option.dataset.format = c.format ?? "";
    return option;
  }));

  $("v-formats").tBodies[0].replaceChildren(...probe.formats.map((f) => {
    const row = document.createElement("tr");
    const pick = document.createElement("input");
    pick.type = "radio";
    pick.name = "v-format";
    pick.value = f.formatId;
    pick.disabled = f.drm;
    pick.setAttribute("aria-label", t("Format {0}", f.formatId));
    const cell = (text) => {
      const td = document.createElement("td");
      td.textContent = text;
      return td;
    };
    const first = document.createElement("td");
    first.append(pick);
    const content = { av: t("image et son"), v: t("image"), a: t("son"), "?": "?" }[formatContent(f)];
    const picture = f.width && f.height ? `${f.width}×${f.height}` : f.height ? t("{0}p", f.height) : "";
    row.append(
      first,
      cell(f.formatId),
      cell(f.drm ? t("{0}, protégé (DRM)", content) : content),
      cell(picture),
      cell(sizeText(f.filesize > 0 ? { bytes: f.filesize, approx: f.filesizeApprox } : null)),
      cell(f.protocol),
    );
    if (f.drm) row.classList.add("skipped");
    return row;
  }));

  const subs = probe.subtitles ?? [];
  $("v-subs").replaceChildren(...subs.map((code) => checkLabel(languageName(code, lang, t), { value: code })));
  $("v-subs-none").hidden = subs.length > 0;
}

/// Vidéos d'une liste de lecture (SPEC §7.29), à cocher : « 01 Titre — durée », celles de
/// la bibliothèque marquées et décochées, celles d'un ajout en partie refusé marquées.
function renderVideoList() {
  const list = videoProbe.playlist;
  $("v-list-name").textContent = list.title;
  $("v-list-site").textContent = videoProbe.extractor ?? "";
  $("v-list-site-row").hidden = !videoProbe.extractor;
  $("v-list-folder").textContent = list.folder;
  $("v-list-cut").hidden = !list.truncated;
  const width = playlistWidth(list.entries);
  $("v-list-items").replaceChildren(...list.entries.map((entry) => {
    const name = playlistTitle(entry, width) ?? `${String(entry.index).padStart(width, "0")} ${entry.pageUrl}`;
    const time = duration(entry.durationS, t);
    const added = listAdded.has(entry.index);
    const known = listKnown.has(entry.pageUrl);
    const label = checkLabel(time ? t("{0} — {1}", name, time) : name, {
      title: entry.pageUrl,
      chosen: listChosen,
      key: entry.index,
      mark: added
        ? { text: t("Ajoutée") }
        : known ? { text: t("Déjà téléchargé"), title: knownTitle(listKnown.get(entry.pageUrl)) } : null,
    });
    label.querySelector("input").disabled = added;
    return label;
  }));
  renderVideoListCount();
}

/// Compte des vidéos cochées ; les boutons d'ajout attendent au moins une vidéo cochée.
function renderVideoListCount() {
  const list = videoProbe?.playlist;
  if (!list) return;
  const parts = [t("{0} cochée(s) sur {1}", listChosen.size, list.entries.length)];
  if (listKnown.size) parts.push(t("{0} déjà téléchargée(s)", listKnown.size));
  $("v-list-count").textContent = parts.join(", ");
  const ready = listChosen.size > 0 && connected;
  $("v-start").disabled = !ready;
  $("v-later").disabled = !ready;
}

/// « Tout cocher » laisse décochées les vidéos déjà téléchargées : chacune se recoche à la
/// main (SPEC §7.29).
function checkListVideos(on) {
  for (const entry of videoProbe?.playlist?.entries ?? []) {
    if (on && !listKnown.has(entry.pageUrl) && !listAdded.has(entry.index)) listChosen.add(entry.index);
    else if (!on) listChosen.delete(entry.index);
  }
  renderVideoList();
  announceLater($("v-list-count").textContent);
}

/// Un format précis choisi dans le détail : la liste des qualités le dit.
function chooseExactFormat(formatId) {
  const format = videoProbe?.formats.find((f) => f.formatId === formatId);
  if (!format) return;
  const select = $("v-quality");
  select.querySelector('option[value="exact"]')?.remove();
  const option = new Option(t("Format choisi : {0}", formatId), "exact");
  option.dataset.format = exactFormat(format, videoProbe);
  select.append(option);
  select.value = "exact";
}

/// Ajoute la vidéo analysée (`task.add` avec `media`) ; la boîte ne se ferme qu'en cas de
/// succès.
async function addVideo(choice) {
  const page = $("v-page").value.trim();
  if (!videoProbe || page !== probedPage) {
    // L'adresse a changé depuis l'analyse : on analyse de nouveau d'abord.
    await probeVideo();
    return;
  }
  const sub = subDirParam("v-subdir");
  if (sub === null) {
    linkedError("v-subdir", "v-error", t("Sous-dossier refusé : « . » et « .. » ne sont pas permis."));
    return;
  }
  if (videoProbe.playlist) {
    await addListVideos(choice, sub);
    return;
  }
  const media = { pageUrl: page, title: videoProbe.title };
  const format = $("v-quality").selectedOptions[0]?.dataset.format;
  if (format) media.format = format;
  const container = $("v-container").value;
  if (container) media.container = container;
  const subtitles = [...$("v-subs").querySelectorAll("input:checked")].map((b) => b.value);
  if (subtitles.length) media.subtitles = subtitles;
  $("v-start").disabled = true;
  $("v-later").disabled = true;
  // Déjà dans la bibliothèque : la note l'a dit, l'ajout se fait sans contrôle (SPEC §7.29).
  const params = { media, startPaused: choice === "later", ...sub };
  if (!videoKnown) params.checkDuplicate = true;
  try {
    await host.call("task.add", params);
    $("video-dialog").close("added");
    if (view.startsWith("completed")) chooseView("all");
    announceAdded(t("Vidéo « {0} » ajoutée", videoProbe.title));
  } catch (e) {
    if (e?.code === "ALREADY_DOWNLOADED") {
      // Arrivée dans la bibliothèque depuis l'analyse : dit, puis ajoutée au clic suivant.
      videoKnown = { entry: e.data?.entry ?? null };
      $("v-error").textContent = t("Ajout refusé : cette vidéo est déjà dans la bibliothèque. Un nouveau clic l'ajoute quand même.");
    } else {
      $("v-error").textContent = refused(e);
    }
    $("v-error").hidden = false;
    renderVideo();
  }
}

/// Les vidéos cochées d'une liste de lecture (SPEC §7.29), par un seul `task.addBatch` :
/// dans le dossier de la liste, numérotées, à la qualité et aux sous-titres choisis. Les
/// refusées restent cochées ; celles arrivées dans la bibliothèque depuis l'analyse sont
/// marquées et décochées ; la boîte ne se ferme que si tout est ajouté.
async function addListVideos(choice, sub) {
  const subtitles = subtitleLanguages($("v-list-subs").value);
  if (!subtitles) {
    linkedError("v-list-subs", "v-error", t("Sous-titres : des codes de langue (fr, en, pt-BR), 20 au plus."));
    return;
  }
  const items = playlistItems(videoProbe.playlist, {
    chosen: listChosen,
    known: listKnown,
    quality: $("v-list-quality").value,
    container: $("v-container").value,
    subtitles,
    startPaused: choice === "later",
    subDir: sub.subDir,
  });
  if (!items.length) return;
  $("v-start").disabled = true;
  $("v-later").disabled = true;
  let result;
  try {
    result = await host.call("task.addBatch", { items: items.map((i) => i.item) });
  } catch (e) {
    $("v-error").textContent = refused(e);
    $("v-error").hidden = false;
    renderVideo();
    return;
  }
  const added = result.tasks.length;
  if (added && view.startsWith("completed")) chooseView("all");
  if (!result.errors.length) {
    $("video-dialog").close("added");
    announceAdded(t("{0} vidéo(s) ajoutée(s)", added));
    return;
  }
  const refusedRanks = new Set();
  const alreadyRanks = new Set();
  let first = null;
  for (const error of result.errors) {
    const entry = items[error.index]?.entry;
    if (!entry) continue;
    if (error.code === "ALREADY_DOWNLOADED") {
      listKnown.set(entry.pageUrl, error.entry ?? null);
      listChosen.delete(entry.index);
      alreadyRanks.add(entry.index);
    } else {
      refusedRanks.add(entry.index);
      first ??= error;
    }
  }
  for (const { entry } of items) {
    // Ajoutées, connues recochées comprises.
    if (!refusedRanks.has(entry.index) && !alreadyRanks.has(entry.index)) {
      listAdded.add(entry.index);
      listChosen.delete(entry.index);
    }
  }
  const parts = [t("{0} vidéo(s) ajoutée(s).", added)];
  if (refusedRanks.size) parts.push(t("{0} refusée(s), restées cochées : {1}", refusedRanks.size, first?.message ?? ""));
  if (alreadyRanks.size) {
    parts.push(t("{0} déjà téléchargée(s), décochée(s) : cochez-les pour les télécharger quand même.", alreadyRanks.size));
  }
  $("v-error").textContent = parts.join(" ");
  $("v-error").hidden = false;
  renderVideo();
  // Les boutons restent grisés sans vidéo cochée : le focus va à la liste.
  if (!listChosen.size) $("v-list-all").focus();
}

function closeVideo() {
  probeSeq++;
  probeAfterInstall = false;
  $("tb-video").focus();
}

/// Réinitialise la boîte pour la prochaine vidéo, une fois celle-ci ajoutée.
function resetVideo() {
  videoProbe = null;
  probedPage = "";
  videoKnown = null;
  listChosen.clear();
  listKnown.clear();
  listAdded.clear();
  $("v-list-subs").value = "";
  $("v-list-quality").value = "best";
  $("v-page").value = "";
  sayStatus("v-status", "");
  $("v-container").value = "";
  $("v-details").open = false;
}

/// Avertissements du moteur : sous-titres manquants et échec d'une mise à jour de yt-dlp
/// montrés ; une mise à jour réussie seulement annoncée.
function showWarnings(warnings) {
  for (const w of warnings) {
    if (w.code === "YTDLP_UPDATED") announce(w.message);
    else {
      showError(w.message);
      announce(w.message);
    }
  }
}

// ---------- Analyse de liens (F-29, F-31, SPEC §7.18, étape 2b) ----------

/// Le moteur sait analyser des liens (capacité `linkscan`).
let linkscanCapable = false;
/// Liens de la dernière analyse, tels que le moteur les rend.
let scanLinks = [];
/// Tailles lues : adresse → octets, `null` si inconnue, `undefined` pendant la lecture.
const linkSizes = new Map();
/// Adresses décochées ; les autres liens montrés sont cochés.
const linkUnchecked = new Set();
/// Liens déjà dans la bibliothèque (`history.known`, SPEC §7.29) : adresse → entrée (nulle
/// sans la portée `read`). Décochés à l'analyse ; recochés, ajoutés sans contrôle.
const linkKnown = new Map();
/// Numéro de la dernière analyse : une réponse plus ancienne est écartée.
let scanSeq = 0;
/// Le moteur sait explorer un site (capacité `crawl`, SPEC §7.18 bis).
let crawlCapable = false;
/// Le moteur sait copier un site (capacité `site`, SPEC §7.18 ter).
let siteCapable = false;
/// Réglages de la dernière exploration lancée : ceux d'une copie du site.
let crawlSettings = null;
/// Fichiers cochés d'une copie, au plus (SPEC §7.18 ter).
const MAX_SITE_FILES = 10000;
/// Exploration en cours, dont la réponse est arrivée ; `null` sinon.
let crawlId = null;
/// Avancements arrivés avant la réponse de `linkscan.crawl` : le dernier de chacune.
const earlyCrawlNotes = new Map();
/// Les liens montrés viennent d'une exploration : colonnes et arborescence du site.
let crawled = false;
/// Tailles demandées pour l'analyse en cours (500 au plus, décision de l'utilisateur).
let sizedCount = 0;
let probing = false;
const MAX_SIZED = 500;
const PROBE_CHUNK = 50;
const BATCH_CHUNK = 1000;
/// Lignes affichées au plus : la liste reste rapide, l'ajout prend tous les liens cochés.
const MAX_ROWS = 1000;

// ---------- Liens envoyés par le navigateur (SPEC §7.30, phase 10, étape 5) ----------

/// Le moteur garde les liens envoyés par l'extension (capacité `browserLinks`).
let browserLinksCapable = false;
/// Envoi annoncé, à prendre (`linkscan.take`) : son identifiant, `""` pour le plus récent ;
/// `null` : aucun.
let waitingOffer = null;
/// Envoi pris, qui attend que la boîte « Liens » soit libre.
let heldOffer = null;

/// `linkscan.offered` : la fenêtre est déjà passée au premier plan (bureau) ; l'envoi est
/// pris aussitôt, puis montré dès que la boîte « Liens » est libre.
function onLinksOffered(params) {
  if (!caps.app) return;
  waitingOffer = params.offerId ?? "";
  takeOffer();
}

/// Prend l'envoi annoncé : le moteur l'oublie, la page le garde jusqu'à le montrer. Un
/// envoi plus récent remplace celui qui attendait encore.
async function takeOffer() {
  if (waitingOffer === null || !connected || !browserLinksCapable || !caps.app) return;
  const offerId = waitingOffer;
  waitingOffer = null;
  try {
    const result = await host.call("linkscan.take", offerId ? { offerId } : {});
    if (result?.offer) heldOffer = result.offer;
  } catch {
    // Moteur perdu ou plus ancien : rien à montrer.
  }
  presentOffer();
}

/// La boîte « Liens » peut recevoir un envoi : fermée, sans autre boîte ouverte ; ou ouverte,
/// vide, sans analyse ni exploration en cours, hors du mode projet. Une boîte qui montre des
/// liens n'est jamais remplacée en silence.
function linksFree() {
  if (!$("links-dialog").open) return !document.querySelector("dialog[open]");
  return !scanLinks.length && $("l-crawling").hidden && !$("l-scan").disabled && projectEdit === null;
}

/// Montre l'envoi pris dans la boîte « Liens », ou dit qu'il attend sa fermeture.
function presentOffer() {
  if (!heldOffer) return;
  if (!linksFree()) {
    if ($("links-dialog").open) {
      $("l-offer").textContent = t("Liens envoyés par le navigateur en attente : ils s'afficheront à la fermeture de cette boîte.");
    }
    return;
  }
  // Boîte à ouvrir : seulement si elle le peut (sinon l'envoi attend).
  const opening = !$("links-dialog").open;
  if (opening && (!connected || !linkscanCapable)) return;
  const offer = heldOffer;
  heldOffer = null;
  const seq = ++scanSeq;
  scanLinks = offeredLinks(offer);
  linkSizes.clear();
  linkUnchecked.clear();
  linkKnown.clear();
  sizedCount = 0;
  setCrawled(false);
  showLinksError("");
  $("l-offer").textContent = "";
  $("l-source").value = offer.pageUrl ?? "";
  const from = offer.title || offer.pageUrl || "";
  let text = offer.selection
    ? t("{0} lien(s) de la sélection envoyé(s) par le navigateur : {1}", scanLinks.length, from)
    : t("{0} lien(s) envoyé(s) par le navigateur : {1}", scanLinks.length, from);
  if (offer.cut) text = addSentence(text, t("Page trop grande : seule une partie a été lue."));
  $("l-status").textContent = text;
  // La ligne liée au champ d'adresse avant son focus, lue avec lui : sinon NVDA, qui suit le
  // focus de la boîte qui s'ouvre, laisse l'annonce de la zone d'état (essai 58, 2026-12-24).
  $("l-source").setAttribute("aria-describedby", "l-status l-source-note");
  if (opening) openLinks();
  // Boîte déjà ouverte : aucun focus ne la fera lire.
  else announceLater(text);
  renderLinkList();
  probeSizes();
  markKnownLinks(seq, opening);
}

/// Le champ d'adresse ne décrit plus que sa note (boîte fermée, nouvelle analyse).
function unlinkOfferStatus() {
  $("l-source").setAttribute("aria-describedby", "l-source-note");
}

// Une boîte fermée libère la place d'un envoi qui attendait.
document.addEventListener("close", (event) => {
  if (heldOffer && event.target?.tagName === "DIALOG") setTimeout(presentOffer, 0);
}, true);

function openLinks() {
  if (!connected || !linkscanCapable || document.querySelector("dialog[open]")) return;
  $("l-dest").textContent = store.settings["downloads.dir"] ?? t("(aucun)");
  $("l-import").hidden = !host.readList;
  showLinksError("");
  renderLinkList();
  const dialog = $("links-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("l-source").focus();
}

function showLinksError(text) {
  delete $("l-error").dataset.kind;
  $("l-error").textContent = text;
  $("l-error").hidden = !text;
}

/// Analyse d'une page ou d'un texte (`linkscan.run`) ; `label` dit d'où viennent les liens.
async function scanLinksOf(request, label) {
  const seq = ++scanSeq;
  unlinkOfferStatus();
  showLinksError("");
  sayStatus("l-status", t("Analyse en cours…"));
  // Un bouton grisé perd le focus : rendu à la fin (A26).
  const hadFocus = document.activeElement === $("l-scan");
  $("l-scan").disabled = true;
  try {
    const result = await host.call("linkscan.run", request);
    if (seq !== scanSeq) return;
    scanLinks = result.links;
    linkSizes.clear();
    linkUnchecked.clear();
    linkKnown.clear();
    sizedCount = 0;
    setCrawled(false);
    sayStatus("l-status", t("{0} lien(s) trouvé(s) dans {1}", scanLinks.length, result.pageUrl ?? label));
    renderLinkList();
    probeSizes();
    markKnownLinks(seq);
  } catch (e) {
    if (seq !== scanSeq) return;
    sayStatus("l-status", "");
    showLinksError(refused(e));
  } finally {
    if (seq === scanSeq) {
      $("l-scan").disabled = !connected;
      const now = document.activeElement;
      if (hadFocus && $("links-dialog").open && (!now || now === document.body || now === $("links-dialog"))) $("l-scan").focus();
    }
  }
}

function scanSource() {
  const request = scanRequest($("l-source").value);
  clearFieldErrors($("links-dialog"));
  if (!request) {
    linkedError("l-source", "l-error", t("Collez l'adresse d'une page web, ou un texte qui contient des adresses."));
    return;
  }
  if (crawlCapable && $("l-crawl").checked) {
    if (!request.pageUrl) {
      linkedError("l-source", "l-error", t("« Explorer le site » demande l'adresse d'une page web."));
      return;
    }
    startCrawl(request.pageUrl);
    return;
  }
  scanLinksOf(request, request.pageUrl ?? t("le texte collé"));
}

// ---------- Exploration d'un site (F-42, SPEC §7.18 bis, étape A2) ----------

/// Lance l'exploration ; son avancement arrive par `linkscan.progress`.
async function startCrawl(pageUrl) {
  const read = crawlParams(pageUrl, {
    depth: $("l-depth").value,
    maxPages: $("l-max-pages").value,
    exclude: $("l-exclude").value,
    sameFolder: $("l-same-folder").checked,
    ignoreRobots: $("l-ignore-robots").checked,
  });
  // Ceux d'une copie du site, même si les champs changent ensuite.
  crawlSettings = read.params ?? null;
  if (read.error === "depth") return linkedError("l-depth", "l-error", t("Profondeur refusée : de 1 à 5."));
  if (read.error === "maxPages") return linkedError("l-max-pages", "l-error", t("Nombre de pages refusé : de 1 à 2000."));
  if (read.error === "exclude") {
    return linkedError("l-exclude", "l-error", t("Expression des pages à ne pas ouvrir illisible : {0}", read.message ?? ""));
  }
  const seq = ++scanSeq;
  unlinkOfferStatus();
  showLinksError("");
  earlyCrawlNotes.clear();
  crawlId = null;
  sayStatus("l-status", t("Exploration du site en cours…"));
  $("l-progress").textContent = "";
  $("l-crawling").hidden = false;
  $("l-scan").disabled = true;
  try {
    const result = await host.call("linkscan.crawl", read.params);
    if (seq !== scanSeq) {
      host.call("linkscan.cancel", { crawlId: result.crawlId }).catch(() => {});
      return;
    }
    crawlId = result.crawlId;
    const early = earlyCrawlNotes.get(crawlId);
    earlyCrawlNotes.clear();
    if (early) onCrawlProgress(early);
  } catch (e) {
    if (seq !== scanSeq) return;
    endCrawling();
    sayStatus("l-status", "");
    showLinksError(refused(e));
  }
}

/// Fin de l'attente : le bouton « Arrêter » disparaît, « Analyser » revient.
function endCrawling() {
  const hadFocus = $("l-crawling").contains(document.activeElement);
  $("l-crawling").hidden = true;
  $("l-scan").disabled = !connected;
  if (hadFocus) $("l-scan").focus();
}

function onCrawlProgress(params) {
  if (params.crawlId !== crawlId) {
    // Arrivé avant la réponse de `linkscan.crawl` : gardé pour elle.
    if (crawlId === null && !$("l-crawling").hidden) earlyCrawlNotes.set(params.crawlId, params);
    return;
  }
  $("l-progress").textContent = t("{0} page(s) lue(s), {1} en attente, {2} lien(s) trouvé(s)",
    params.pagesRead, params.pagesQueued, params.links);
  if (params.state !== "running") finishCrawl(params.crawlId);
}

const CRAWL_STOPS = {
  maxPages: "Limite de pages atteinte : les pages suivantes n'ont pas été lues.",
  maxBytes: "256 Mio de pages lus : l'exploration s'est arrêtée là.",
  maxLinks: "10 000 liens trouvés : l'exploration s'est arrêtée là.",
};

/// L'exploration est finie (ou arrêtée) : ses liens remplissent le tableau.
async function finishCrawl(id) {
  if (crawlId !== id) return;
  crawlId = null;
  const seq = scanSeq;
  let result;
  try {
    result = await host.call("linkscan.crawlResult", { crawlId: id });
  } catch (e) {
    if (seq !== scanSeq) return;
    endCrawling();
    sayStatus("l-status", "");
    showLinksError(refused(e));
    return;
  }
  if (seq !== scanSeq) return;
  endCrawling();
  if (result.state === "failed") {
    sayStatus("l-status", "");
    showLinksError(t("Exploration impossible : {0}", result.error?.message ?? ""));
    return;
  }
  scanLinks = result.links;
  linkSizes.clear();
  linkUnchecked.clear();
  linkKnown.clear();
  sizedCount = 0;
  setCrawled(true);
  const status = result.state === "cancelled"
    ? t("Exploration arrêtée : {0} lien(s) trouvé(s) ({1} page(s) lue(s))", scanLinks.length, result.pagesRead)
    : t("{0} lien(s) trouvé(s) en explorant {1} ({2} page(s) lue(s))", scanLinks.length, result.pageUrl ?? "", result.pagesRead);
  const why = CRAWL_STOPS[result.stop];
  sayStatus("l-status", why ? addSentence(status, t(why)) : status);
  renderLinkList();
  probeSizes();
  markKnownLinks(seq);
}

/// Une phrase ajoutée à une ligne d'état : la ligne finie par un point si elle n'en a pas (elle
/// peut finir par une adresse ou un titre ; essai réel du 2026-12-24).
function addSentence(line, sentence) {
  if (!line || !sentence) return line || sentence;
  return `${/[.!?…]$/.test(line) ? line : `${line}.`} ${sentence}`;
}

/// Liens déjà téléchargés (SPEC §7.29) : marqués et décochés, puis dit dans l'état.
/// `read` : la ligne vient d'être lue avec le champ d'adresse (envoi du navigateur qui ouvre la
/// boîte), l'ajout seul est dit.
async function markKnownLinks(seq, read = false) {
  const known = await knownUrls(scanLinks.map((l) => l.url));
  if (seq !== scanSeq || !known.size) return;
  for (const [url, entry] of known) {
    linkKnown.set(url, entry);
    linkUnchecked.add(url);
  }
  const already = t("{0} déjà téléchargé(s), décoché(s).", known.size);
  const line = addSentence($("l-status").textContent, already);
  sayStatus("l-status", line, read ? already : line);
  renderLinkList();
}

/// « Arrêter l'exploration » : ce qui a été trouvé est gardé.
async function stopCrawl() {
  const id = crawlId;
  if (!id) return;
  try {
    const result = await host.call("linkscan.cancel", { crawlId: id });
    if (result.state !== "running") finishCrawl(id);
  } catch (e) {
    showLinksError(refused(e));
  }
}

function setCrawled(on) {
  crawled = on;
  $("l-links").classList.toggle("crawled", on);
  // Copie du site (SPEC §7.18 ter) : seulement après une exploration, ou pour un projet.
  const shown = on || projectEdit !== null;
  $("l-tree-box").hidden = !shown;
  $("l-tree-note").hidden = !shown;
  $("l-site-box").hidden = !(shown && siteCapable);
  $("l-site-note").hidden = !(shown && siteCapable);
  $("l-tree").disabled = siteChosen();
}

/// Un modèle choisi : profondeur, extensions, et l'exploration cochée.
function applyTemplate() {
  const key = $("l-template").value;
  const template = CRAWL_TEMPLATES[key];
  if (!template) return;
  $("l-crawl").checked = true;
  $("l-depth").value = String(template.depth);
  $("l-ext").value = templateExtensions(key);
  renderLinkList();
  probeSizes();
}

/// Profondeur ou extensions changées à la main : le modèle qui leur correspond, s'il y en a un.
function syncTemplate() {
  $("l-template").value = matchingTemplate(Number($("l-depth").value), $("l-ext").value);
}

const VISITS = {
  read: "lue",
  queued: "en attente",
  depth: "non lue : au-delà de la profondeur",
  offsite: "non lue : autre site",
  folder: "non lue : hors du dossier de départ",
  robots: "non lue : robots.txt",
  excluded: "non lue : exclue",
  failed: "non lue : échec",
  limit: "non lue : exploration arrêtée",
};

/// Colonne « Niveau » : le niveau, et pour une page ce qu'il en est advenu.
function linkLevelText(link) {
  if (link.depth == null) return "";
  return link.visit ? t("{0} ({1})", String(link.depth), t(VISITS[link.visit] ?? link.visit)) : String(link.depth);
}

/// Liste importée (F-31) : un fichier texte ou CSV lu par l'hôte, analysé comme un texte.
async function importLinks() {
  const path = await host.pickList().catch(() => null);
  if (path) {
    try {
      const file = await host.readList(path);
      await scanLinksOf({ text: file.text }, file.name);
    } catch (e) {
      showLinksError(refused(e));
    }
  }
  $("l-import").focus();
}

/// Filtres des champs de la boîte ; `sizes` faux : sans ceux de taille.
function linkFields(sizes = true, all = $("l-all").checked) {
  return linkFilter({
    extensions: $("l-ext").value,
    min: sizes ? $("l-min").value : "",
    max: sizes ? $("l-max").value : "",
    regex: $("l-regex").value,
    all,
  });
}

function filterError(filter) {
  switch (filter.error) {
    case "min": return t("Taille minimale illisible (exemples : 500K, 10M, 1G).");
    case "max": return t("Taille maximale illisible (exemples : 500K, 10M, 1G).");
    default: return t("Expression régulière illisible : {0}", filter.message ?? "");
  }
}

/// Tailles des liens montrés (hors filtre de taille), par lots de 50, 500 au plus par analyse ;
/// les liens magnet n'en ont pas.
async function probeSizes() {
  if (probing) return;
  probing = true;
  const seq = scanSeq;
  try {
    while (seq === scanSeq && sizedCount < MAX_SIZED && connected && $("links-dialog").open) {
      const filter = linkFields(false);
      if (filter.error) break;
      // Les liens montrés d'abord ; puis les « pages » masquées, que le serveur dira peut-être
      // des fichiers (sans extension : SHA256SUMS, /download?id=…).
      const wide = linkFields(false, true);
      const waiting = scanLinks.filter((l) => l.kind !== "magnet" && !linkSizes.has(l.url));
      const batch = [
        ...waiting.filter((l) => filter.keep(l)),
        ...waiting.filter((l) => !filter.keep(l) && l.kind === "page" && wide.keep(l)),
      ].slice(0, Math.min(PROBE_CHUNK, MAX_SIZED - sizedCount));
      if (!batch.length) break;
      sizedCount += batch.length;
      for (const l of batch) linkSizes.set(l.url, undefined);
      renderLinkList();
      let result;
      try {
        result = await host.call("linkscan.probe", { urls: batch.map((l) => l.url) });
      } catch {
        for (const l of batch) linkSizes.set(l.url, null);
        break;
      }
      if (seq !== scanSeq) return;
      const kinds = new Map();
      for (const item of result.items) {
        linkSizes.set(item.url, item.size ?? null);
        if (item.kind) kinds.set(item.url, item.kind);
      }
      scanLinks = scanLinks.map((l) => reclassifyLink(l, kinds.get(l.url)));
      renderLinkList();
    }
  } finally {
    probing = false;
    // Une nouvelle analyse est arrivée pendant la lecture : ses tailles à leur tour.
    if (seq !== scanSeq && $("links-dialog").open) probeSizes();
  }
}

function linkSizeText(url) {
  if (!linkSizes.has(url)) return "";
  const size = linkSizes.get(url);
  return size === undefined ? "…" : size === null ? "?" : bytes(size, lang, t);
}

/// Liens montrés et cochés, d'après les filtres ; `null` si un filtre est illisible.
function chosenLinks() {
  const filter = linkFields();
  if (filter.error) return null;
  const shown = scanLinks.filter((l) => filter.keep(l, linkSizes.get(l.url)));
  return { shown, chosen: shown.filter((l) => !linkUnchecked.has(l.url)) };
}

function renderLinkCount() {
  const lists = chosenLinks();
  const chosen = lists?.chosen.length ?? 0;
  $("l-count").textContent = lists
    ? t("{0} coché(s) sur {1} montré(s), {2} trouvé(s)", chosen, lists.shown.length, scanLinks.length)
    : "";
  // Une copie du site se fait sans fichier coché : les pages viennent de l'exploration.
  const ready = (chosen > 0 || (siteChosen() && lists)) && connected;
  $("l-start").disabled = !ready;
  $("l-later").disabled = !ready;
}

function renderLinkList() {
  $("l-result").hidden = !scanLinks.length;
  // Les filtres servent aussi à un projet, qui les garde.
  $("l-filters").hidden = !scanLinks.length && projectEdit === null;
  const lists = chosenLinks();
  if (!lists) {
    showLinksError(filterError(linkFields()));
    renderLinkCount();
    return;
  }
  if ($("l-error").dataset.kind !== "add") showLinksError("");
  const rows = lists.shown.slice(0, MAX_ROWS).map((l) => {
    const row = document.createElement("tr");
    const tick = document.createElement("input");
    tick.type = "checkbox";
    tick.dataset.url = l.url;
    tick.checked = !linkUnchecked.has(l.url);
    const known = linkKnown.has(l.url);
    tick.setAttribute("aria-label", known ? t("Télécharger {0} (déjà téléchargé)", l.name) : t("Télécharger {0}", l.name));
    const check = document.createElement("td");
    check.append(tick);
    row.append(check);
    for (const [text, path] of [[l.name, true], [linkSizeText(l.url), false], [l.url, true]]) {
      const cell = document.createElement("td");
      cell.textContent = text;
      if (path) cell.className = "path";
      row.append(cell);
    }
    if (known) {
      const mark = document.createElement("span");
      mark.className = "mark";
      mark.textContent = t("Déjà téléchargé");
      mark.title = knownTitle(linkKnown.get(l.url));
      row.cells[1].append(" ", mark);
    }
    // Colonnes d'une exploration (cachées sinon, `style.css`).
    for (const [text, extra] of [[linkLevelText(l), ""], [l.foundOn ?? "", " path"]]) {
      const cell = document.createElement("td");
      cell.className = `crawl-col${extra}`;
      cell.textContent = text;
      row.append(cell);
    }
    return row;
  });
  $("l-links").tBodies[0].replaceChildren(...rows);
  $("l-more").hidden = lists.shown.length <= MAX_ROWS;
  $("l-more").textContent = t("Seuls les {0} premiers liens sont affichés ; tous ceux qui sont cochés seront ajoutés.", MAX_ROWS);
  renderLinkCount();
}

/// « Tout cocher » laisse décochés les liens déjà téléchargés : chacun se recoche à la main
/// (SPEC §7.29).
function checkShownLinks(on) {
  const lists = chosenLinks();
  if (!lists) return;
  for (const l of lists.shown) {
    if (on && !linkKnown.has(l.url)) linkUnchecked.delete(l.url);
    else if (!on) linkUnchecked.add(l.url);
  }
  renderLinkList();
  announceLater($("l-count").textContent);
}

/// Ajoute les liens cochés (`task.addBatch`, 1 000 par appel), contrôlés face à la
/// bibliothèque sauf ceux qu'elle a déjà et que l'utilisateur a recochés (SPEC §7.29). Les
/// refusés restent dans la boîte, seuls cochés ; ceux arrivés dans la bibliothèque depuis
/// l'analyse y restent, marqués et décochés ; la boîte se ferme si tout est ajouté.
async function addLinks(choice) {
  if (siteChosen()) return addSite(choice);
  const lists = chosenLinks();
  if (!lists?.chosen.length) return;
  const sub = subDirParam("l-subdir");
  if (sub === null) {
    showLinksError(t("Sous-dossier refusé : « . » et « .. » ne sont pas permis."));
    return;
  }
  $("l-start").disabled = true;
  $("l-later").disabled = true;
  const chosen = lists.chosen;
  const refusedLinks = [];
  const alreadyLinks = [];
  let firstError = null;
  let added = 0;
  // Arborescence du site (SPEC §7.18 bis) : le sous-dossier choisi, puis celui du lien.
  const tree = crawled && $("l-tree").checked;
  const placed = (l) => {
    if (!tree) return sub;
    const subDir = siteSubDir(sub.subDir, l.sitePath);
    return subDir ? { subDir } : {};
  };
  for (let i = 0; i < chosen.length; i += BATCH_CHUNK) {
    const part = chosen.slice(i, i + BATCH_CHUNK);
    try {
      const items = part.map((l) => {
        const item = { sources: [{ url: l.url }], startPaused: choice === "later", ...placed(l) };
        if (!linkKnown.has(l.url)) item.checkDuplicate = true;
        // Liens envoyés par le navigateur (SPEC §7.30) : `Referer` et `User-Agent`.
        if (l.headers) item.headers = l.headers;
        return item;
      });
      const result = await host.call("task.addBatch", { items });
      added += result.tasks.length;
      for (const e of result.errors) {
        const l = part[e.index];
        if (e.code === "ALREADY_DOWNLOADED") {
          linkKnown.set(l.url, e.entry ?? null);
          alreadyLinks.push(l);
        } else {
          refusedLinks.push(l);
          firstError ??= e;
        }
      }
    } catch (e) {
      refusedLinks.push(...part);
      firstError ??= e;
    }
  }
  if (view.startsWith("completed") && added) chooseView("all");
  if (!refusedLinks.length && !alreadyLinks.length) {
    $("links-dialog").close("added");
    announceAdded(t("{0} téléchargement(s) ajouté(s)", added));
    return;
  }
  const done = new Set(chosen.map((l) => l.url));
  for (const l of [...refusedLinks, ...alreadyLinks]) done.delete(l.url);
  scanLinks = scanLinks.filter((l) => !done.has(l.url));
  const refusedUrls = new Set(refusedLinks.map((l) => l.url));
  linkUnchecked.clear();
  for (const l of scanLinks) if (!refusedUrls.has(l.url)) linkUnchecked.add(l.url);
  const parts = [refusedLinks.length
    ? t("{0} ajouté(s), {1} refusé(s) : {2}", added, refusedLinks.length, firstError?.message ?? "")
    : t("{0} ajouté(s).", added)];
  if (alreadyLinks.length) {
    parts.push(t("{0} déjà téléchargé(s), décoché(s) : cochez-les pour les télécharger quand même.", alreadyLinks.length));
  }
  showLinksError(parts.join(" "));
  $("l-error").dataset.kind = "add";
  renderLinkList();
}

/// « Copier le site pour la navigation hors ligne » est coché, après une exploration.
const siteChosen = () => siteCapable && $("l-site").checked
  && (projectEdit !== null || (crawled && crawlSettings !== null));

/// La copie garde toujours l'arborescence du site : la case des fichiers ne s'applique pas.
function syncSiteChoice() {
  $("l-tree").disabled = siteChosen();
  renderLinkCount();
}

/// Copie du site (F-43, SPEC §7.18 ter) : une seule tâche, avec les réglages de
/// l'exploration et les fichiers cochés (adresses HTTP(S), ni pages ni liens magnet).
async function addSite(choice) {
  const lists = chosenLinks();
  if (!lists) return;
  const sub = subDirParam("l-subdir");
  if (sub === null) {
    showLinksError(t("Sous-dossier refusé : « . » et « .. » ne sont pas permis."));
    return;
  }
  const files = lists.chosen
    .filter((l) => l.kind !== "page" && l.kind !== "magnet" && /^https?:\/\//i.test(l.url))
    .map((l) => l.url);
  if (files.length > MAX_SITE_FILES) {
    showLinksError(t("{0} fichiers cochés : une copie en prend 10 000 au plus.", files.length));
    return;
  }
  $("l-start").disabled = true;
  $("l-later").disabled = true;
  try {
    await host.call("task.add", { site: { ...crawlSettings, files }, startPaused: choice === "later", ...sub });
  } catch (e) {
    showLinksError(refused(e));
    $("l-error").dataset.kind = "add";
    renderLinkCount();
    return;
  }
  if (view.startsWith("completed")) chooseView("all");
  $("links-dialog").close("added");
  announceAdded(t("Copie du site ajoutée"));
}

function closeLinks() {
  scanSeq++;
  unlinkOfferStatus();
  // Fermer la boîte arrête l'exploration (SPEC §7.18 bis).
  if (crawlId) host.call("linkscan.cancel", { crawlId }).catch(() => {});
  crawlId = null;
  endCrawling();
  // Un projet enregistré depuis les liens de la boîte les emporte ; ouvert depuis
  // « Projets », la boîte retrouve ce qu'elle avait.
  const saved = $("links-dialog").returnValue === "project" && !projectEdit?.saved;
  if (projectEdit !== null) leaveProjectMode();
  if ($("links-dialog").returnValue === "added" || saved) {
    scanLinks = [];
    linkSizes.clear();
    linkUnchecked.clear();
    linkKnown.clear();
    $("l-source").value = "";
    sayStatus("l-status", "");
    $("l-site").checked = false;
    $("l-tree").disabled = false;
  }
  delete $("l-error").dataset.kind;
  $("l-offer").textContent = "";
  const notice = linksNotice;
  linksNotice = "";
  if (projectsReturn) {
    projectsReturn = false;
    openProjects();
  } else {
    $("tb-links").focus();
  }
  if (notice) announceLater(notice);
}

// ---------- Historique (F-35) ----------

const HISTORY_PAGE = 200;
/// Entrées affichées, curseur de la page suivante, et numéro de la dernière lecture : une
/// réponse arrivée après une autre recherche est écartée.
// ---------- Projets enregistrés (F-44, SPEC §7.18 quater, étape C3) ----------

/// Le moteur sait les projets (capacité `projects`, depuis le 2026-11-27).
let projectsCapable = false;
/// Boîte « Liens » en mode projet : `{ project }` (`null` : nouveau projet), sinon `null`.
let projectEdit = null;
/// La boîte « Liens » a été ouverte depuis « Projets », qui se rouvre à sa fermeture.
let projectsReturn = false;
/// Annonce à faire une fois la boîte « Liens » fermée (et « Projets » rouverte).
let linksNotice = "";

/// Cases des jours du programme `prefix` (`l-p` : mode projet de la boîte « Liens », `fd` :
/// boîte « Flux »), cochées selon `days`.
function projectDayBoxes(days, prefix = "l-p") {
  const box = $(`${prefix}-days`);
  const labels = [];
  for (let day = 1; day <= 7; day++) {
    const label = document.createElement("label");
    label.className = "day";
    const input = document.createElement("input");
    input.type = "checkbox";
    input.value = String(day);
    input.checked = days.includes(day);
    input.setAttribute("aria-label", dayName(day, "long"));
    const short = document.createElement("span");
    short.setAttribute("aria-hidden", "true");
    short.textContent = dayName(day, "short");
    label.append(input, short);
    labels.push(label);
  }
  box.replaceChildren(box.querySelector("legend"), ...labels);
}

/// Remplit le programme `prefix` (champs de `scheduleFields`).
function fillRunSchedule(prefix, f) {
  const radio = { manual: "manual", time: "at", every: "interval" }[f.mode] ?? "manual";
  $(`${prefix}-${radio}`).checked = true;
  $(`${prefix}-time`).value = f.time;
  projectDayBoxes(f.days, prefix);
  $(`${prefix}-every`).value = f.every;
  $(`${prefix}-unit`).value = f.unit;
  syncRunSchedule(prefix);
}

/// Le programme `prefix` tel que ses champs le montrent, pour `scheduleParams`.
function readRunSchedule(prefix) {
  const mode = $(`${prefix}-at`).checked ? "time" : $(`${prefix}-interval`).checked ? "every" : "manual";
  return {
    mode,
    time: $(`${prefix}-time`).value,
    days: [...$(`${prefix}-days`).querySelectorAll("input:checked")].map((box) => Number(box.value)),
    every: $(`${prefix}-every`).value,
    unit: $(`${prefix}-unit`).value,
  };
}

/// Seuls les champs du choix coché servent.
function syncRunSchedule(prefix) {
  const { mode } = readRunSchedule(prefix);
  $(`${prefix}-time`).disabled = mode !== "time";
  $(`${prefix}-days`).disabled = mode !== "time";
  $(`${prefix}-every`).disabled = mode !== "every";
  $(`${prefix}-unit`).disabled = mode !== "every";
}

/// Hôte d'une adresse, nom proposé à un nouveau projet ; vide si illisible.
function pageHost(text) {
  const request = scanRequest(text);
  if (!request?.pageUrl) return "";
  try {
    return new URL(request.pageUrl).host;
  } catch {
    return "";
  }
}

/// Champs de la boîte « Liens » qu'un projet ouvert depuis « Projets » remplit : notés à
/// l'entrée, remis à la sortie (la boîte retrouve son usage d'avant).
const LINK_FIELDS = ["l-source", "l-crawl", "l-template", "l-depth", "l-max-pages", "l-exclude", "l-same-folder",
  "l-ignore-robots", "l-ext", "l-min", "l-max", "l-regex", "l-all", "l-site", "l-tree", "l-subdir"];

const linkFieldValues = () => LINK_FIELDS.map((id) => [id, $(id).type === "checkbox" ? $(id).checked : $(id).value]);

function restoreLinkFields(values) {
  for (const [id, value] of values) {
    if (typeof value === "boolean") $(id).checked = value;
    else $(id).value = value;
  }
}

/// Passe la boîte « Liens » en mode projet : `project` (« Modifier ») remplit ses champs ;
/// sans lui, le projet garde ce que la boîte montre. `watch` (« Surveiller cette page… »,
/// F-47) : fichiers seuls, nouveaux seulement, toutes les heures.
function enterProjectMode(project, { watch = false } = {}) {
  projectEdit = { project, saved: projectsReturn ? linkFieldValues() : null };
  const f = project ? projectFields(project) : null;
  if (f) {
    $("l-source").value = f.source;
    $("l-depth").value = f.depth;
    $("l-max-pages").value = f.maxPages;
    $("l-exclude").value = f.exclude;
    $("l-same-folder").checked = f.sameFolder;
    $("l-ignore-robots").checked = f.ignoreRobots;
    $("l-ext").value = f.extensions;
    $("l-min").value = f.min;
    $("l-max").value = f.max;
    $("l-regex").value = f.regex;
    $("l-site").checked = f.copySite;
    $("l-tree").checked = f.keepTree;
    $("l-subdir").value = "";
    syncTemplate();
  }
  $("l-crawl").checked = true;
  $("l-p-name").value = f?.name ?? pageHost($("l-source").value);
  if (watch) $("l-site").checked = false;
  $("l-p-new-only").checked = f?.newOnly ?? watch;
  fillRunSchedule("l-p", f ?? scheduleFields(watch ? { every: 60 } : null));
  // Un projet neuf se lance d'habitude tout de suite ; un projet modifié, à son heure.
  $("l-p-run").checked = !project;
  $("l-dest").textContent = project?.destDir ?? store.settings["downloads.dir"] ?? t("(aucun)");
  showLinksError("");
  syncProjectMode();
  $("l-p-name").focus();
}

/// Retour aux liens : la boîte ajoute de nouveau ; ouverte depuis « Projets », elle retrouve
/// ses champs d'avant.
function leaveProjectMode() {
  if (projectEdit?.saved) restoreLinkFields(projectEdit.saved);
  projectEdit = null;
  $("l-dest").textContent = store.settings["downloads.dir"] ?? t("(aucun)");
  syncProjectMode();
}

/// Boutons et champs du mode projet ; le programme ne sert que s'il est coché.
function syncProjectMode() {
  const on = projectEdit !== null;
  $("l-project-box").hidden = !on;
  $("l-p-save").hidden = !on;
  $("l-p-back").hidden = !on || projectsReturn;
  $("l-later").hidden = on;
  $("l-start").hidden = on;
  $("l-project").hidden = on || !projectsCapable || !crawlCapable;
  $("l-watch").hidden = $("l-project").hidden;
  // Un projet explore toujours le site.
  $("l-crawl").disabled = on;
  syncRunSchedule("l-p");
  $("l-p-new-only").disabled = siteChosen();
  $("l-p-save").disabled = !connected;
  setCrawled(crawled);
  renderLinkList();
}

/// Champ et texte d'une erreur de `projectParams`.
const PROJECT_ERRORS = {
  name: ["l-p-name", () => t("Nom du projet : de 1 à 100 caractères.")],
  page: ["l-source", () => t("Un projet demande l'adresse d'une page web.")],
  depth: ["l-depth", () => t("Profondeur refusée : de 1 à 5.")],
  maxPages: ["l-max-pages", () => t("Nombre de pages refusé : de 1 à 2000.")],
  exclude: ["l-exclude", (m) => t("Expression des pages à ne pas ouvrir illisible : {0}", m)],
  min: ["l-min", () => t("Taille minimale illisible (exemples : 500K, 10M, 1G).")],
  max: ["l-max", () => t("Taille maximale illisible (exemples : 500K, 10M, 1G).")],
  regex: ["l-regex", (m) => t("Expression régulière illisible : {0}", m)],
  time: ["l-p-time", () => t("Heure du lancement illisible.")],
  every: ["l-p-every", () => t("Intervalle refusé : de 15 minutes à 7 jours.")],
  subDir: ["l-subdir", () => t("Sous-dossier refusé : « . » et « .. » ne sont pas permis.")],
};

/// « Enregistrer le projet » : `project.set`, puis `project.run` si « Lancer maintenant ».
async function saveProject() {
  if (!projectEdit) return;
  const project = projectEdit.project;
  clearFieldErrors($("links-dialog"));
  showLinksError("");
  const read = projectParams({
    name: $("l-p-name").value,
    source: $("l-source").value,
    depth: $("l-depth").value,
    maxPages: $("l-max-pages").value,
    exclude: $("l-exclude").value,
    sameFolder: $("l-same-folder").checked,
    ignoreRobots: $("l-ignore-robots").checked,
    extensions: $("l-ext").value,
    min: $("l-min").value,
    max: $("l-max").value,
    regex: $("l-regex").value,
    copySite: siteCapable && $("l-site").checked,
    keepTree: $("l-tree").checked,
    newOnly: $("l-p-new-only").checked,
    ...readRunSchedule("l-p"),
    subDir: caps.remote ? $("l-subdir").value : undefined,
  }, project
    ? { projectId: project.projectId, destDir: project.destDir, queueId: project.queueId, maxBytes: project.maxBytes }
    : {});
  if (read.error) {
    const [field, text] = PROJECT_ERRORS[read.error];
    return linkedError(field, "l-error", text(read.message ?? ""));
  }
  const name = read.params.name;
  const launch = $("l-p-run").checked;
  $("l-p-save").disabled = true;
  let projectId;
  try {
    projectId = (await host.call("project.set", read.params)).projectId;
  } catch (e) {
    $("l-p-save").disabled = !connected;
    showLinksError(refused(e));
    $("l-error").dataset.kind = "add";
    return;
  }
  let notice = t("Projet « {0} » enregistré", name);
  if (launch) {
    try {
      await host.call("project.run", { projectId });
      notice = t("Projet « {0} » enregistré et lancé", name);
      if (view.startsWith("completed")) chooseView("all");
    } catch (e) {
      // Enregistré : la boîte se ferme (le renvoyer en ferait un double).
      notice = t("Projet « {0} » enregistré ; lancement refusé : {1}", name, e?.message ?? String(e));
    }
  }
  linksNotice = notice;
  $("links-dialog").close("project");
}

/// Programme d'un projet, en clair.
function projectScheduleText(schedule) {
  if (!schedule) return t("À la main");
  if (schedule.every) return t("Toutes les {0}", interval(schedule.every, t));
  if (!schedule.days.length) return t("Une fois, à {0}", schedule.time);
  if (schedule.days.length === 7) return t("Chaque jour à {0}", schedule.time);
  return t("{0} à {1}", schedule.days.map((d) => dayName(d, "short")).join(" "), schedule.time);
}

/// États où la copie d'un projet tourne : « Lancer » est refusé (`INVALID_STATE`).
const PROJECT_BUSY = new Set(["queued", "active", "retry_wait", "verifying", "post_processing"]);

/// Dernière lecture d'un flux, en clair (après sa date).
function feedPassText(p) {
  const pass = feedPass(p);
  if (!pass) return null;
  if (pass.reading) return t("lecture en cours");
  if (pass.error) return t("lecture en échec : {0}", pass.error);
  if (!pass.found) return t("rien de nouveau");
  return p.feedMode === "videos"
    ? t("{0} vidéo(s) nouvelle(s)", pass.found)
    : t("{0} élément(s) nouveau(x)", pass.found);
}

/// Dernier lancement : sa date, l'état de sa copie et ses nombres ; un lancement sauté. Un
/// flux : sa dernière lecture.
function projectLastText(p) {
  if (!p.lastRunAt) return t("Jamais");
  const parts = [dateText(p.lastRunAt)];
  if (p.kind === "feed") {
    const pass = feedPassText(p);
    if (pass) parts.push(pass);
    // Le titre du flux réellement lu : celui de toute une instance se voit (SPEC §7.23).
    if (p.feed?.title) parts.push(t("flux lu : « {0} »", p.feed.title));
    return parts.join(" — ");
  }
  const task = p.taskId ? store.tasks.get(p.taskId) : null;
  if (task) {
    parts.push(stateText(task, t));
    if (task.site) parts.push(siteCountsText(task.site, store.siteMode(task)));
  }
  if (p.lastSkippedAt && p.lastSkippedAt > p.lastRunAt) {
    parts.push(t("lancement du {0} sauté : copie en cours", dateText(p.lastSkippedAt)));
  }
  return parts.join(" — ");
}

/// « Lancer » est refusé pendant que la copie du projet tourne.
function projectBusy(p) {
  const task = p.taskId ? store.tasks.get(p.taskId) : null;
  return task != null && PROJECT_BUSY.has(task.state);
}

/// Avancement des copies : la colonne « Dernier lancement » et « Lancer », à leur place
/// (sans refaire le tableau, que parcourt peut-être un lecteur d'écran).
function refreshProjectRows() {
  for (const row of $("pj-table").tBodies[0].rows) {
    const p = store.projects.get(row.dataset.project);
    if (!p) continue;
    const last = projectLastText(p);
    if (row.cells[4].textContent !== last) row.cells[4].textContent = last;
    row.querySelector('button[data-action="run"]').disabled = !connected || projectBusy(p);
  }
}

function renderProjects() {
  const body = $("pj-table").tBodies[0];
  const focused = document.activeElement?.closest?.("#pj-table") ? document.activeElement : null;
  const keep = focused?.dataset?.project ? [focused.dataset.project, focused.dataset.action] : null;
  const list = store.projectList();
  body.replaceChildren(...list.map((p) => {
    const row = document.createElement("tr");
    row.dataset.project = p.projectId;
    const cell = (text, className = "") => {
      const td = document.createElement("td");
      td.textContent = text;
      if (className) td.className = className;
      row.append(td);
      return td;
    };
    cell(p.name);
    cell(p.kind !== "feed" ? p.pageUrl
      : p.feedMode === "videos" ? t("Vidéos : {0}", p.pageUrl) : t("Flux : {0}", p.pageUrl), "path");
    cell(p.paused ? t("{0} (en pause)", projectScheduleText(p.schedule)) : projectScheduleText(p.schedule));
    cell(p.nextRunAt ? dateText(p.nextRunAt) : "—");
    cell(projectLastText(p));
    const actions = cell("", "actions");
    for (const [action, label, named, needs] of [
      ["run", t("Lancer"), t("Lancer {0}", p.name), "control"],
      ["edit", t("Modifier"), t("Modifier {0}", p.name), "admin"],
      // Un projet programmé se met en pause (SPEC §7.27) ; même bouton pour la reprise, qui
      // garde ainsi le focus.
      ...(p.schedule || p.paused ? [["pause", p.paused ? t("Reprendre") : t("Mettre en pause"),
        p.paused ? t("Reprendre {0}", p.name) : t("Mettre en pause {0}", p.name), "admin"]] : []),
      ["delete", t("Supprimer"), t("Supprimer {0}", p.name), "admin"],
    ]) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.project = p.projectId;
      button.dataset.action = action;
      button.dataset.needs = needs;
      button.textContent = label;
      button.setAttribute("aria-label", named);
      button.disabled = !connected || (action === "run" && projectBusy(p));
      if (action === "delete") button.className = "danger";
      actions.append(button);
    }
    return row;
  }));
  markNeeds(body);
  // Sans projet, l'en-tête seul se tasserait : le message de `pj-status` suffit.
  $("pj-box").hidden = !list.length;
  const status = list.length
    ? t("{0} projet(s)", list.length)
    : t("Aucun projet : enregistrez une exploration depuis la boîte « Liens », ou créez-en un avec « Nouveau projet… ».");
  if ($("pj-status").textContent !== status) $("pj-status").textContent = status;
  $("pj-new").disabled = !connected || !crawlCapable;
  $("pj-feed").disabled = !connected;
  if (keep) {
    const again = body.querySelector(`button[data-project="${CSS.escape(keep[0])}"][data-action="${keep[1]}"]`);
    (again && !again.disabled ? again : $("pj-new")).focus();
  }
}

function openProjects() {
  if (!connected || !projectsCapable || document.querySelector("dialog[open]")) return;
  $("pj-error").hidden = true;
  renderProjects();
  const dialog = $("projects-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  announceLater($("pj-status").textContent);
}

/// Ouvre la boîte « Liens » en mode projet depuis « Projets » (« Modifier », « Nouveau
/// projet… ») ; « Projets » se rouvre à sa fermeture.
function editProject(project) {
  projectsReturn = true;
  $("projects-dialog").close();
  openLinks();
  if (!$("links-dialog").open) {
    projectsReturn = false;
    return;
  }
  enterProjectMode(project);
}

async function projectAction(event) {
  const button = event.target.closest("button[data-action]");
  if (!button) return;
  const project = store.projects.get(button.dataset.project);
  if (!project) return;
  $("pj-error").hidden = true;
  if (button.dataset.action === "edit") return project.kind === "feed" ? openFeed(project) : editProject(project);
  try {
    if (button.dataset.action === "pause") {
      const paused = !project.paused;
      await host.call("project.pause", { projectId: project.projectId, paused });
      announceLater(paused
        ? t("Projet « {0} » en pause : il ne sera plus lancé à son heure", project.name)
        : t("Projet « {0} » repris", project.name));
    } else if (button.dataset.action === "run") {
      await host.call("project.run", { projectId: project.projectId });
      if (view.startsWith("completed")) chooseView("all");
      announceLater(project.kind === "feed" ? t("Lecture du flux « {0} » lancée", project.name) : t("Projet « {0} » lancé", project.name));
    } else {
      await host.call("project.delete", { projectId: project.projectId });
      announceLater(t("Projet « {0} » supprimé ; sa tâche et ses fichiers restent", project.name));
    }
  } catch (e) {
    $("pj-error").textContent = refused(e);
    $("pj-error").hidden = false;
  }
}

// ---------- Flux (F-47, SPEC §7.18 quater, « Flux » ; étape 8.5c) ----------

/// Boîte « Flux » ouverte : `{ project }` (`null` : nouveau flux) ; annonce à faire une fois
/// « Projets » rouverte.
let feedEdit = null;
let feedNotice = "";

/// « Nouveau flux… » ou « Modifier » d'un flux, depuis « Projets », qui se rouvre à la
/// fermeture.
function openFeed(project) {
  feedEdit = { project };
  $("projects-dialog").close();
  const f = feedFields(project);
  $("feed-title").textContent = project ? t("Modifier le flux") : t("Nouveau flux");
  $("fd-name").value = f.name;
  $("fd-url").value = f.url;
  $("fd-first").value = f.first;
  $("fd-ext").value = f.extensions;
  $(f.take === "videos" ? "fd-take-videos" : "fd-take-files").checked = true;
  $("fd-take-videos-label").hidden = !mediaCapable && f.take !== "videos";
  $("fd-quality").value = f.quality;
  $("fd-subs").value = f.subtitles;
  $("fd-title").value = f.title;
  $("fd-read").textContent = project?.feed?.title ? t("Flux lu à la dernière lecture : « {0} »", project.feed.title) : "";
  $("fd-read").hidden = !project?.feed?.title;
  fillRunSchedule("fd", f);
  $("fd-subdir").value = "";
  $("fd-run").checked = !project;
  $("fd-dest").textContent = project?.destDir ?? store.settings["downloads.dir"] ?? t("(aucun)");
  clearFieldErrors($("feed-dialog"));
  $("fd-error").hidden = true;
  $("fd-save").disabled = !connected;
  const dialog = $("feed-dialog");
  dialog.returnValue = "";
  renderFeedTake();
  loadTools();
  dialog.showModal();
  $(project ? "fd-name" : "fd-url").focus();
}

/// Fichiers joints ou vidéos : les champs de l'un ou de l'autre, l'offre d'installation des
/// outils tant qu'ils manquent (SPEC §7.23, « Abonnements vidéo »).
function renderFeedTake() {
  const videos = $("fd-take-videos").checked;
  $("fd-video").hidden = !videos;
  $("fd-ext-field").hidden = videos;
  $("fd-first").max = String(videos ? MAX_VIDEO_FIRST : MAX_FEED_FIRST);
  $("fd-tools").hidden = !videos || store.tools?.ready === true || store.tools == null;
}

/// Champ et texte d'une erreur de `feedParams`.
const FEED_ERRORS = {
  name: ["fd-name", () => t("Nom du flux : de 1 à 100 caractères.")],
  url: ["fd-url", () => t("Adresse refusée : celle d'un flux ou d'une page web, en http ou https.")],
  first: ["fd-first", () => t("Éléments de la première lecture : de 0 à 100.")],
  videoFirst: ["fd-first", () => t("Vidéos de la première lecture : de 0 à 10.")],
  subtitles: ["fd-subs", () => t("Sous-titres : des codes de langue (fr, en, pt-BR), 20 au plus.")],
  time: ["fd-time", () => t("Heure du lancement illisible.")],
  every: ["fd-every", () => t("Intervalle refusé : de 15 minutes à 7 jours.")],
  subDir: ["fd-subdir", () => t("Sous-dossier refusé : « . » et « .. » ne sont pas permis.")],
};

/// « Enregistrer le flux » : `project.set`, puis `project.run` si « Lire maintenant ».
async function saveFeed() {
  if (!feedEdit) return;
  const project = feedEdit.project;
  clearFieldErrors($("feed-dialog"));
  $("fd-error").hidden = true;
  const read = feedParams({
    name: $("fd-name").value,
    url: $("fd-url").value,
    first: $("fd-first").value,
    extensions: $("fd-ext").value,
    take: $("fd-take-videos").checked ? "videos" : "files",
    quality: $("fd-quality").value,
    subtitles: $("fd-subs").value,
    title: $("fd-title").value,
    ...readRunSchedule("fd"),
    subDir: caps.remote ? $("fd-subdir").value : undefined,
  }, project
    ? { projectId: project.projectId, destDir: project.destDir, queueId: project.queueId, filters: project.filters }
    : {});
  if (read.error) {
    const [field, text] = FEED_ERRORS[read.error];
    return linkedError(field, "fd-error", text());
  }
  const name = read.params.name;
  $("fd-save").disabled = true;
  let projectId;
  try {
    projectId = (await host.call("project.set", read.params)).projectId;
  } catch (e) {
    $("fd-save").disabled = !connected;
    $("fd-error").textContent = refused(e);
    $("fd-error").hidden = false;
    return;
  }
  let notice = t("Flux « {0} » enregistré", name);
  if ($("fd-run").checked) {
    try {
      await host.call("project.run", { projectId });
      notice = t("Flux « {0} » enregistré, lecture lancée", name);
      if (view.startsWith("completed")) chooseView("all");
    } catch (e) {
      notice = t("Flux « {0} » enregistré ; lecture refusée : {1}", name, e?.message ?? String(e));
    }
  }
  feedNotice = notice;
  $("feed-dialog").close("saved");
}

function closeFeed() {
  feedEdit = null;
  const notice = feedNotice;
  feedNotice = "";
  openProjects();
  if (notice) announceLater(notice);
}

let historyItems = [];
let historyNext = null;
let historySeq = 0;
let historyTimer = null;
/// Entrée choisie dans la bibliothèque (`historyId`), dont le volet montre les détails.
let historyChosen = null;
/// Élément qui reprend le focus à la fermeture de la bibliothèque.
let historyReturn = null;

/// Bibliothèque (SPEC §7.23, étape 8.3b) : recherche, filtres, tableau et détails de
/// l'entrée choisie. `query` : recherche de départ (lien de Ctrl+F, étape 8.3c).
function openHistory(query = "") {
  if (!connected || document.querySelector("dialog[open]")) return;
  // Le focus revient à ce qui l'a ouverte : bouton de la barre d'outils, ou lien de Ctrl+F.
  const from = document.activeElement;
  historyReturn = from && from !== document.body ? from : null;
  $("h-query").value = typeof query === "string" ? query : "";
  // Types de fichier, dans la langue en cours ; « Tous » reste en tête.
  const type = $("h-type");
  type.replaceChildren(type.options[0], ...CATEGORIES.map((cat) => new Option(t(CATEGORY_LABELS[cat]), cat)));
  for (const id of ["h-type", "h-site", "h-size", "h-date", "h-state"]) $(id).value = "";
  $("h-dups").checked = false;
  historyItems = [];
  historyNext = null;
  historyChosen = null;
  renderHistory();
  const dialog = $("history-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("h-query").focus();
  loadHistory(true);
}

/// Paramètres de `history.list` pour la recherche et les filtres de la boîte.
function historyParams() {
  return libraryParams({
    query: $("h-query").value,
    type: $("h-type").value,
    site: $("h-site").value,
    size: $("h-size").value,
    days: $("h-date").value,
    state: $("h-state").value,
    duplicates: $("h-dups").checked,
  }, Date.now());
}

/// Lit une page de l'historique : la première pour la recherche en cours (`fresh`), ou la
/// suivante.
async function loadHistory(fresh) {
  const seq = ++historySeq;
  const params = { ...historyParams(), limit: HISTORY_PAGE };
  if (!fresh && historyNext) params.cursor = historyNext;
  try {
    const page = await host.call("history.list", params);
    if (seq !== historySeq) return;
    historyItems = fresh ? page.items : historyItems.concat(page.items);
    historyNext = page.nextCursor ?? null;
    if (!historyItems.some((h) => h.historyId === historyChosen)) historyChosen = null;
    renderHistory();
    announceLater($("h-status").textContent);
  } catch (e) {
    showError(refused(e));
  }
}

function renderHistory() {
  const body = $("h-table").tBodies[0];
  body.replaceChildren(...historyItems.map((h) => {
    const row = document.createElement("tr");
    row.className = h.finalState;
    if (h.scan?.state === "suspect") row.dataset.scan = "suspect";
    const chosen = h.historyId === historyChosen;
    row.classList.toggle("chosen", chosen);
    const cell = (className, content) => {
      const td = document.createElement("td");
      td.className = className;
      td.append(content);
      row.append(td);
      return td;
    };
    cell("when", dateText(h.finishedAt));
    // Le nom est un bouton : il choisit l'entrée dont le volet montre les détails.
    const pick = document.createElement("button");
    pick.type = "button";
    pick.className = "pick";
    pick.textContent = h.displayName;
    pick.title = h.finalPath ?? "";
    pick.setAttribute("aria-pressed", String(chosen));
    pick.addEventListener("click", () => chooseHistory(h.historyId));
    const name = cell("name", pick);
    if (h.present === false) {
      const missing = document.createElement("span");
      missing.className = "missing";
      missing.textContent = t(" (introuvable)");
      name.append(missing);
      // Le bouton est tout ce que Tab fait lire de la ligne (A22).
      pick.setAttribute("aria-label", h.displayName + missing.textContent);
    }
    // Trouvée par ses fichiers, torrent ou copie de site (SPEC §7.37).
    if (h.inside) {
      const inside = document.createElement("span");
      inside.className = "inside";
      inside.textContent = insideText(h.inside, t);
      name.append(inside);
      pick.setAttribute("aria-label", `${pick.getAttribute("aria-label") ?? h.displayName}. ${inside.textContent}`);
    }
    cell("size", h.totalBytes != null ? bytes(h.totalBytes, lang, t) : "");
    cell("state", stateText({ state: h.finalState, scan: h.scan }, t));
    cell("host", h.sourceHost ?? "");
    return row;
  }));
  const n = historyItems.length;
  $("h-status").textContent = n === 0
    ? t("Aucune entrée")
    : historyNext ? t("{0} entrées affichées, d'autres suivent", n) : t("{0} entrée(s)", n);
  $("h-more").hidden = !historyNext;
  for (const id of ["h-more", "h-export", "h-clear", "h-stats"]) $(id).disabled = !connected;
  $("h-export").disabled ||= n === 0;
  renderHistoryDetails();
}

function chooseHistory(historyId) {
  if (historyId !== historyChosen) {
    announceLater(t("Détails affichés sous la liste."));
    clearTimeout(historyDoneTimer);
    $("hd-done").textContent = "";
    historyReport = null;
    $("hd-vt-result").textContent = "";
  }
  historyChosen = historyId;
  renderHistory();
  const chosen = [...$("h-table").querySelectorAll("button.pick")]
    .find((b) => b.getAttribute("aria-pressed") === "true");
  chosen?.focus();
}

const chosenEntry = () => historyItems.find((h) => h.historyId === historyChosen) ?? null;

/// Volet des détails de l'entrée choisie : adresse, page source, emplacement, empreinte,
/// actions, tags et note.
function renderHistoryDetails() {
  const entry = chosenEntry();
  const section = $("h-details");
  section.hidden = !entry;
  if (!entry) return;
  $("hd-title").textContent = entry.displayName;
  const none = t("—");
  $("hd-url").textContent = entry.url ?? none;
  const page = entry.pageUrl ?? sourcePage(entry);
  $("hd-page").textContent = page ?? none;
  const path = $("hd-path");
  path.textContent = entry.finalPath ?? none;
  path.classList.toggle("warn", entry.present === false);
  if (entry.present === false) path.textContent = t("{0} — introuvable", entry.finalPath);
  $("hd-sha").textContent = entry.sha256 ?? none;
  $("hd-scan").textContent = entry.kind === "site" ? none : scanText(entry.scan);
  $("hd-scan").classList.toggle("warn", isSuspect(entry));
  const present = entry.present === true;
  $("hd-open").disabled = !present || entry.kind === "site";
  $("hd-reveal").disabled = !present;
  // Contenu d'une archive (SPEC 7.25) : nom d'archive, fichier pas marqué introuvable.
  $("hd-archive").hidden = entry.kind === "site" || !isArchiveName(entry.finalPath ?? entry.displayName);
  $("hd-archive").disabled = entry.present === false || !connected;
  // Extraire (SPEC §7.28) : pas un RAR ; le fichier doit être là.
  $("hd-extract").hidden = $("hd-archive").hidden || !isExtractableName(entry.finalPath ?? entry.displayName);
  $("hd-extract").disabled = !present || !connected;
  // Analyse antivirus (SPEC §7.26) : un fichier présent ; VirusTotal, une empreinte connue.
  $("hd-scan-run").hidden = entry.kind === "site";
  $("hd-scan-run").disabled = !present || !connected;
  $("hd-vt").hidden = entry.kind === "site";
  $("hd-vt").disabled = !entry.sha256 || !connected;
  $("hd-vt-open").hidden = !(historyReport?.historyId === entry.historyId && historyReport.link);
  $("hd-open-page").disabled = !sourcePage(entry);
  $("hd-copy").disabled = !entry.url;
  $("hd-redo").disabled = !redoParams(entry, "");
  $("hd-locate").disabled = entry.present !== false;
  // Un fichier seulement : ni une copie de site, ni un dossier de torrent (le bureau refuse).
  $("hd-trash").disabled = !present || entry.kind === "site";
  $("hd-remove").disabled = !connected;
  $("hd-tags").value = (entry.tags ?? []).join(", ");
  $("hd-note").value = entry.note ?? "";
  if (historyCopies.for !== entry.historyId) loadCopies(entry);
  renderCopies();
  // Fichiers contenus qui répondent à la recherche (SPEC §7.37).
  $("hd-inside-box").hidden = !entry.inside;
  fillLines($("hd-inside"), insideLines(entry.inside, t));
  // Mis à la corbeille par une règle (SPEC §7.33).
  $("hd-trashed").hidden = !entry.trashed;
  $("hd-trashed").textContent = entry.trashed
    ? t("Mis à la corbeille le {0} par la règle « {1} ».", dateText(entry.trashed.at), entry.trashed.ruleName || t("(sans nom)"))
    : "";
  // Dernière extraction (SPEC §7.28, lot 4b).
  const extracted = extractionLines(entry.extract);
  $("hd-extract-box").hidden = !extracted.length;
  fillLines($("hd-extract-lines"), extracted);
  $("hd-extract-reveal").hidden = !(entry.extract?.state === "done" && entry.extract.path);
}

/// Autres copies de l'entrée choisie : même SHA-256 ailleurs dans la bibliothèque (F-46),
/// relues à chaque nouveau choix.
let historyCopies = { for: null, items: [] };
let copiesSeq = 0;

async function loadCopies(entry) {
  const seq = ++copiesSeq;
  historyCopies = { for: entry.historyId, items: [] };
  if (!entry.sha256 || !connected) return;
  try {
    const page = await host.call("history.list", { sha256: entry.sha256, limit: 50 });
    if (seq !== copiesSeq) return;
    historyCopies = { for: entry.historyId, items: otherCopies(entry, page.items) };
  } catch {
    return;
  }
  renderCopies();
}

function renderCopies() {
  const items = historyCopies.for === historyChosen ? historyCopies.items : [];
  $("hd-copies-box").hidden = items.length === 0;
  $("hd-copies").replaceChildren(...items.map((h) => {
    const item = document.createElement("li");
    const where = h.finalPath ?? h.displayName;
    const shown = h.present === false ? t("{0} — introuvable", where) : where;
    item.textContent = t("{0} ({1})", shown, dateText(h.finishedAt));
    return item;
  }));
}

/// Entrée à mettre à la corbeille, le temps de la confirmation.
let trashEntry = null;

function openTrash() {
  const entry = chosenEntry();
  if (!entry || !connected || !caps.trash) return;
  trashEntry = entry;
  $("ht-text").textContent = t("« {0} » ira dans la corbeille du système ({1}). Vous pourrez l'en sortir tant qu'elle n'est pas vidée.",
    entry.displayName, entry.finalPath);
  const dialog = $("history-trash-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeTrash() {
  const entry = trashEntry;
  trashEntry = null;
  if ($("history-trash-dialog").returnValue !== "confirm" || !entry) {
    $("hd-trash").focus();
    return;
  }
  try {
    await host.trashFile(entry.finalPath);
    replaceHistory({ ...entry, present: false });
    historyDone(t("« {0} » est dans la corbeille", entry.displayName));
  } catch (e) {
    showError(refused(e));
  }
  // Le bouton est désormais grisé : le focus revient au nom de l'entrée.
  const chosen = [...$("h-table").querySelectorAll("button.pick")]
    .find((b) => b.getAttribute("aria-pressed") === "true");
  (chosen ?? $("h-query")).focus();
}

/// Entrée à retirer de la bibliothèque, le temps de la confirmation (phase 10, SPEC §7.23) :
/// l'entrée seulement, jamais le fichier.
let removeEntry = null;

function openRemoveHistory() {
  const entry = chosenEntry();
  if (!entry || !connected) return;
  removeEntry = entry;
  $("hr-text").textContent = t("« {0} » sera retirée de la bibliothèque. Le fichier reste sur le disque.",
    entry.displayName);
  const dialog = $("history-remove-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeRemoveHistory() {
  const entry = removeEntry;
  removeEntry = null;
  if ($("history-remove-dialog").returnValue !== "confirm" || !entry) {
    $("hd-remove").focus();
    return;
  }
  try {
    await host.call("history.remove", { historyId: entry.historyId });
    historyItems = historyItems.filter((h) => h.historyId !== entry.historyId);
    historyChosen = null;
    renderHistory();
    announceLater(t("« {0} » est retirée de la bibliothèque", entry.displayName));
  } catch (e) {
    showError(refused(e));
  }
  // Le volet des détails est fermé : le focus revient à la recherche.
  $("h-query").focus();
}

/// Ce que la dernière action du volet a fait : écrit sous ses boutons, visible (remarque de
/// l'utilisateur du 2026-12-03) et dit par la zone des annonces de la boîte, puis effacé après
/// quelques secondes.
let historyDoneTimer = null;
function historyDone(text) {
  clearTimeout(historyDoneTimer);
  $("hd-done").textContent = text;
  announceLater(text);
  historyDoneTimer = setTimeout(() => { $("hd-done").textContent = ""; }, 6000);
}

/// Remplace une entrée relue (tags, note, emplacement), et redessine.
function replaceHistory(entry) {
  historyItems = historyItems.map((h) => (h.historyId === entry.historyId ? entry : h));
  renderHistory();
}

async function historyAction(action) {
  const entry = chosenEntry();
  if (!entry) return;
  const { dir, name } = splitPath(entry.finalPath ?? "");
  try {
    switch (action) {
      case "open":
        if (isSuspect(entry)) showSuspect(dir, name, entry.scan);
        else await host.openFile(dir, name);
        break;
      case "reveal": await host.revealFile(dir, name); break;
      case "scan": {
        historyDone(t("Analyse en cours…"));
        const scan = await host.call("scan.run", { historyId: entry.historyId });
        replaceHistory({ ...entry, scan });
        historyDone(t("Analyse terminée : {0}", scanText(scan)));
        break;
      }
      case "virustotal": {
        const box = $("hd-vt-result");
        speak(box, t("Recherche sur VirusTotal…"));
        try {
          const report = await host.call("scan.virustotal", { historyId: entry.historyId });
          historyReport = { historyId: entry.historyId, link: report.link };
          speak(box, virustotalText(report));
        } catch (e) {
          historyReport = null;
          speak(box, virustotalFailure(e));
        }
        renderHistoryDetails();
        break;
      }
      case "vt-open":
        if (historyReport?.link) await host.openPage(historyReport.link);
        break;
      case "page":
        await host.openPage(sourcePage(entry));
        historyDone(t("Page ouverte dans le navigateur"));
        break;
      case "copy":
        await navigator.clipboard.writeText(entry.url);
        historyDone(t("Adresse copiée"));
        break;
      case "redo": {
        // Dans son dossier au bureau ; la page distante choisit celui du moteur.
        const params = redoParams(entry, caps.remote ? "" : dir);
        await host.call("task.add", params);
        historyDone(t("« {0} » est ajouté à la liste", entry.displayName));
        break;
      }
      case "locate": {
        const path = await host.pickFile(dir);
        if (!path) return;
        const found = await host.call("history.locate", { historyId: entry.historyId, path });
        replaceHistory(found);
        historyDone(t("Retrouvé : {0}", found.finalPath));
        break;
      }
      case "save": {
        const saved = await host.call("history.update", {
          historyId: entry.historyId,
          tags: tagsOf($("hd-tags").value),
          note: $("hd-note").value,
        });
        replaceHistory(saved);
        historyDone(t("Tags et note enregistrés"));
        break;
      }
    }
  } catch (e) {
    showError(refused(e));
  }
}

/// Toutes les entrées de la recherche en cours, en CSV, dans un fichier choisi par
/// l'utilisateur.
/// Statistiques (phase 9, SPEC §7.23) : par-dessus la bibliothèque, sur sa recherche et ses
/// filtres (`history.stats`) ; le focus revient au bouton à la fermeture (boîte native).
let statsSeq = 0;

async function openStats() {
  const dialog = $("stats-dialog");
  if (!connected || dialog.open) return;
  const params = historyParams();
  const seq = ++statsSeq;
  $("st-scope").textContent = Object.keys(params).length === 0
    ? t("Toute la bibliothèque, fichiers terminés seulement.")
    : t("Selon la recherche et les filtres de la bibliothèque, fichiers terminés seulement.");
  $("st-total").textContent = t("Calcul…");
  for (const id of ["st-months", "st-types", "st-sites"]) {
    $(id).tBodies[0].replaceChildren();
    $(id).closest("section").hidden = false;
  }
  dialog.returnValue = "";
  dialog.showModal();
  // Le contenu défile au clavier ; le total est dit à l'arrivée (`announceLater`).
  const content = $("st-content");
  content.scrollTop = 0;
  content.focus();
  try {
    const stats = await host.call("history.stats", params);
    if (seq !== statsSeq || !dialog.open) return;
    renderStats(stats);
    announceLater($("st-total").textContent);
  } catch (e) {
    if (seq !== statsSeq || !dialog.open) return;
    $("st-total").textContent = refused(e);
    announceLater($("st-total").textContent);
  }
}

/// Mois « AAAA-MM » écrit dans la langue de la page (« décembre 2026 »).
function monthText(month) {
  const [year, number] = month.split("-").map(Number);
  return new Intl.DateTimeFormat(lang, { month: "long", year: "numeric" }).format(new Date(year, number - 1, 1));
}

function renderStats(stats) {
  const total = stats.total;
  const speed = (g) => (g.bytesPerSecond == null ? "—" : rate(g.bytesPerSecond));
  if (total.count === 0) {
    $("st-total").textContent = t("Aucun fichier terminé ne correspond.");
    for (const id of ["st-months", "st-types", "st-sites"]) $(id).closest("section").hidden = true;
    return;
  }
  $("st-total").textContent = t("{0} fichier(s), {1}, vitesse moyenne {2}",
    total.count, bytes(total.bytes, lang, t), speed(total));
  const fill = (id, rows, label, withSpeed) => {
    const most = Math.max(1, ...rows.map((g) => g.bytes));
    $(id).tBodies[0].replaceChildren(...rows.map((g) => {
      const row = document.createElement("tr");
      const cell = (className, ...content) => {
        const td = document.createElement("td");
        td.className = className;
        td.append(...content);
        row.append(td);
      };
      cell("label", label(g));
      cell("num", String(g.count));
      // Barre décorative : le volume est écrit à côté.
      const bar = document.createElement("span");
      bar.className = "bar";
      bar.setAttribute("aria-hidden", "true");
      bar.style.width = `${Math.round((g.bytes / most) * 100)}%`;
      cell("num volume", bytes(g.bytes, lang, t), bar);
      if (withSpeed) cell("num", speed(g));
      return row;
    }));
  };
  fill("st-months", stats.months, (m) => (m.month ? monthText(m.month) : t("Avant")), true);
  fill("st-types", stats.types, (g) => t(CATEGORY_LABELS[g.type] ?? "Autres"), false);
  fill("st-sites", stats.sites, (g) => g.host ?? (g.other ? t("Autres sites") : t("Sans site")), true);
}

// ---------- Contenu d'une archive (phase 9, SPEC §7.25, étape 5b) ----------

/// Raison d'une bombe de décompression possible (`alerts.bomb`).
const BOMB_LABELS = {
  ratio: "Bombe de décompression possible : plus de 100 fois la taille de l'archive une fois décompressée.",
  entryRatio: "Bombe de décompression possible : un fichier plus de 1 000 fois plus grand une fois décompressé.",
  freeSpace: "Plus grande, une fois décompressée, que la place libre du dossier.",
};

/// Marques d'une entrée, dans la cellule de son nom.
const MARK_LABELS = {
  executable: "programme",
  unsafePath: "chemin dangereux",
  link: "lien",
  encrypted: "chiffré",
};

/// Liste reçue, filtre, tri et lignes montrées de la boîte ouverte ; l'élément qui reprend
/// le focus à sa fermeture.
let archiveView = { entries: [], filter: "", column: null, descending: false, shown: ARCHIVE_PAGE, returnTo: null };
let archiveSeq = 0;

/// Le menu contextuel propose le contenu d'une tâche terminée au nom d'archive.
function canListArchive(task) {
  return !!task && ["completed", "seeding"].includes(task.state) && task.kind !== "site"
    && isArchiveName(task.fileName);
}

/// Bouton de « Ajouter » : une seule adresse lisible avant le téléchargement.
function syncAddArchive() {
  $("add-archive").disabled = !connected || !archiveAddress($("urls").value);
}

/// Section « Contenu de l'archive » des Propriétés : tâche terminée au nom d'archive (un
/// torrent : bouton par fichier, dans « Fichiers du torrent »).
function renderArchiveSection(task) {
  $("d-archive").hidden = task.kind === "torrent" || !canListArchive(task);
  // Fichier déplacé, effacé ou mis à la corbeille (`present` de `task.get`) : boutons grisés,
  // la raison dite (essai de l'interface du 2026-12-23).
  const missing = detailsFull?.taskId === task.taskId && detailsFull.present === false;
  $("d-archive-missing").hidden = !missing;
  $("d-archive-show").disabled = !connected || missing;
  // Extraire (SPEC §7.28) : pas un RAR, seulement listé.
  $("d-archive-extract").hidden = !canExtract(task);
  $("d-archive-extract").disabled = !connected || missing;
}

/// Lignes de la dernière extraction (SPEC §7.28, lot 4b), pour les Propriétés et la fiche de
/// la bibliothèque ; vide sans extraction.
function extractionLines(extraction) {
  const s = extractionSummary(extraction);
  if (!s) return [];
  const lines = [t(s.head, dateText(s.at))];
  if (s.reason) lines.push(t(s.reason));
  else if (s.message) lines.push(s.message);
  if (s.path) lines.push(s.path);
  if (s.counts) lines.push(t("{0} fichier(s), {1} dossier(s), {2}.", s.counts.files, s.counts.dirs, bytes(s.counts.bytes, lang, t)));
  for (const { count, text } of s.notes) lines.push(t(text, count));
  if (s.trash) lines.push(t(s.trash.text, ...s.trash.args));
  return lines;
}

function fillLines(list, lines) {
  list.replaceChildren(...lines.map((text) => {
    const li = document.createElement("li");
    li.textContent = text;
    return li;
  }));
}

/// Dernière extraction connue : celle de `task.get`, ou celle qu'une annonce a apportée depuis.
function detailsExtraction(task) {
  return detailsFull?.taskId === task.taskId ? detailsFull.extract ?? null : null;
}

/// Section « Dernière extraction » des Propriétés : seulement s'il y en a eu une.
function renderExtractSection(task) {
  const extraction = detailsExtraction(task);
  const lines = extractionLines(extraction);
  $("d-extract").hidden = !lines.length;
  if (!lines.length) return;
  fillLines($("d-extract-lines"), lines);
  $("d-extract-reveal").hidden = !extraction.path || extraction.state !== "done";
}

/// Montre le résultat d'une extraction dans son dossier (dossier extrait ou fichier seul).
async function revealPath(path) {
  if (!path) return;
  const { dir, name } = splitPath(path);
  try {
    await host.revealFile(dir, name);
  } catch (e) {
    showError(refused(e));
  }
}

/// Ouvre la boîte par-dessus ce qui est ouvert et lit le contenu (`archive.list`) : d'une
/// adresse (`url`), d'une tâche (`taskId`, `fileIndex`) ou d'une entrée de la bibliothèque.
async function openArchive(params, label, returnTo = document.activeElement) {
  const dialog = $("archive-dialog");
  if (!connected || dialog.open) return;
  const seq = ++archiveSeq;
  archiveView = { entries: [], filter: "", column: null, descending: false, shown: ARCHIVE_PAGE, returnTo };
  // « Extraire… » (SPEC §7.28) : une archive déjà téléchargée, pas un RAR.
  archiveView.extract = params.url || !isExtractableName(label) ? null : {
    source: params,
    label,
    torrent: params.fileIndex != null
      || store.tasks.get(params.taskId)?.kind === "torrent"
      || historyItems.find((h) => h.historyId === params.historyId)?.kind === "torrent",
  };
  $("ar-extract").hidden = !archiveView.extract;
  $("ar-extract").disabled = true;
  $("ar-name").textContent = label;
  $("ar-filter").value = "";
  $("ar-alerts").replaceChildren();
  $("ar-alerts").hidden = true;
  $("ar-body").hidden = false;
  $("ar-table").tBodies[0].replaceChildren();
  $("ar-count").textContent = "";
  $("ar-more").hidden = true;
  $("ar-summary").classList.remove("warn");
  renderArchiveHead();
  dialog.returnValue = "";
  dialog.showModal();
  $("ar-filter").focus();
  speak($("ar-summary"), readingText(params.url ? null : label));
  let listing;
  try {
    listing = await host.call("archive.list", params);
  } catch (e) {
    if (seq !== archiveSeq || !dialog.open) return;
    const failure = archiveFailure(e?.code);
    $("ar-body").hidden = true;
    $("ar-summary").classList.toggle("warn", !failure?.info);
    speak($("ar-summary"), failure ? t(failure.text) : refused(e));
    $("ar-close").focus();
    return;
  }
  if (seq !== archiveSeq || !dialog.open) return;
  $("ar-extract").disabled = !connected;
  renderArchive(listing);
}

function closeArchive() {
  archiveSeq++;
  const back = archiveView.returnTo;
  archiveView = { ...archiveView, entries: [], returnTo: null };
  // Le menu contextuel est refermé : sa ligne reprend le focus.
  if (back?.isConnected && !back.closest("[hidden], .lacks") && !back.disabled) back.focus();
  else (cursor ? rows.get(cursor) : null)?.focus();
}

/// En-tête : format, nombre d'entrées, tailles ; puis les alertes, et le tableau.
function renderArchive(listing) {
  const parts = [
    t("Archive {0}", ARCHIVE_FORMATS[listing.format] ?? listing.format),
    listing.entryCount == null ? t("nombre d'entrées inconnu") : t("{0} entrée(s)", listing.entryCount),
    listing.totalSize == null ? t("taille décompressée inconnue") : t("{0} décompressés", bytes(listing.totalSize, lang, t)),
    t("archive de {0}", bytes(listing.archiveSize, lang, t)),
  ];
  const alerts = archiveAlerts(listing);
  let summary = `${parts.join(", ")}.`;
  if (alerts.length) summary = t("{0} {1} alerte(s) ci-dessous.", summary, alerts.length);
  $("ar-alerts").replaceChildren(...alerts.map((text) => {
    const li = document.createElement("li");
    li.textContent = text;
    return li;
  }));
  $("ar-alerts").hidden = !alerts.length;
  archiveView.entries = listing.entries ?? [];
  $("ar-body").hidden = !archiveView.entries.length;
  if ($("ar-body").hidden) $("ar-close").focus();
  speak($("ar-summary"), summary);
  renderArchiveRows();
}

/// Alertes de la liste, dans l'ordre de gravité. `cut` : dire aussi que la liste est coupée
/// (la boîte « Extraire l'archive » n'en lit qu'une entrée : ce serait faux, essai de
/// l'interface du 2026-12-22).
function archiveAlerts(listing, { cut = true } = {}) {
  const a = listing.alerts ?? {};
  const out = [];
  if (listing.listEncrypted) out.push(t("Liste protégée par mot de passe : noms des fichiers illisibles."));
  if (a.executables) out.push(t("{0} programme(s) ou script(s) : à n'ouvrir que si la source est sûre.", a.executables));
  if (a.unsafePaths) out.push(t("{0} chemin(s) qui sortirai(en)t du dossier à l'extraction, ou lien(s).", a.unsafePaths));
  if (a.bomb) out.push(t(BOMB_LABELS[a.bomb] ?? BOMB_LABELS.ratio));
  if (a.encrypted) out.push(t("{0} fichier(s) protégé(s) par mot de passe.", a.encrypted));
  if (listing.multiVolume) out.push(t("Volume d'une archive en plusieurs volumes : liste incomplète."));
  const got = listing.entries?.length ?? 0;
  if (cut && listing.truncated) {
    out.push(listing.entryCount != null && listing.entryCount > got
      ? t("Liste coupée : {0} entrées reçues sur {1}.", got, listing.entryCount)
      : t("Liste incomplète : {0} entrées lues.", got));
  }
  return out;
}

/// Flèche et `aria-sort` de la colonne triée ; ordre de l'archive tant qu'aucune ne l'est.
function renderArchiveHead() {
  for (const th of $("ar-table").tHead.rows[0].cells) {
    const button = th.firstElementChild;
    const label = button.textContent;
    if (th.dataset.sort === archiveView.column) {
      th.setAttribute("aria-sort", archiveView.descending ? "descending" : "ascending");
      button.dataset.arrow = archiveView.descending ? "▼" : "▲";
    } else {
      th.removeAttribute("aria-sort");
      delete button.dataset.arrow;
    }
    button.setAttribute("aria-label", t("Trier par {0}", label));
  }
}

/// Lignes après le filtre et le tri, par 500 (« Afficher plus »).
function renderArchiveRows() {
  const view = archiveView;
  const { rows: shown, matched } = archiveRows(view.entries, view, view.shown);
  $("ar-table").tBodies[0].replaceChildren(...shown.map((entry) => {
    const row = document.createElement("tr");
    const name = document.createElement("td");
    name.className = "path";
    name.append(archivePath(entry));
    // Un lien compte parmi les chemins dangereux : la marque « lien » suffit.
    const marks = {
      executable: entry.executable,
      unsafePath: entry.unsafePath && !entry.link,
      link: entry.link,
      encrypted: entry.encrypted,
    };
    for (const [key, on] of Object.entries(marks)) {
      if (!on) continue;
      const mark = document.createElement("span");
      mark.className = key === "encrypted" ? "mark" : "mark warn";
      mark.textContent = t(MARK_LABELS[key]);
      name.append(" ", mark);
    }
    const size = document.createElement("td");
    size.className = "num";
    size.textContent = entry.dir || entry.size == null ? t("—") : bytes(entry.size, lang, t);
    const date = document.createElement("td");
    date.textContent = entry.modified ? dateText(entry.modified) : t("—");
    row.append(name, size, date);
    return row;
  }));
  const total = view.entries.length;
  // Le sens du tri se dit dans cette ligne polie : NVDA ne relit pas l'`aria-sort` de l'en-tête
  // quand le focus reste sur son bouton (essai réel du 2026-12-16).
  const sorted = view.column
    ? $("ar-table").tHead.querySelector(`th[data-sort="${view.column}"] button`).textContent
    : null;
  const filtered = view.filter.trim();
  let count;
  if (!sorted) {
    count = filtered
      ? t("{0} entrée(s) sur {1} correspondent au filtre.", matched, total)
      : t("{0} entrée(s).", total);
  } else if (view.descending) {
    count = filtered
      ? t("{0} entrée(s) sur {1} correspondent au filtre, triées par {2}, ordre décroissant.", matched, total, sorted)
      : t("{0} entrée(s), triées par {1}, ordre décroissant.", total, sorted);
  } else {
    count = filtered
      ? t("{0} entrée(s) sur {1} correspondent au filtre, triées par {2}, ordre croissant.", matched, total, sorted)
      : t("{0} entrée(s), triées par {1}, ordre croissant.", total, sorted);
  }
  if (shown.length < matched) count = t("{0} {1} montrées.", count, shown.length);
  $("ar-count").textContent = total ? count : "";
  $("ar-more").hidden = shown.length >= matched;
}

// ---------- Extraction d'une archive (phase 10, SPEC §7.28, lot 4) ----------

/// La boîte ouverte : source (`taskId` et `fileIndex`, ou `historyId`), étape (`loading`,
/// `ready`, `starting`, `running`, `ended`), extraction suivie et son dernier état, corbeille
/// demandée ; l'élément qui reprend le focus.
let extractView = { source: null, phase: "ended", extractId: null, state: null, trash: false, returnTo: null };
let extractSeq = 0;
/// Dernière annonce de chaque extraction, reçue parfois avant la réponse d'`extract.start`.
const extractSeen = new Map();

/// Texte de l'attente de la liste : plus long pour une archive qui se lit en entier.
function readingText(name) {
  return t(readsWhole(name) ? "Lecture du contenu… Une archive compressée de ce type se lit en entier : cela peut prendre un moment pour un gros fichier." : "Lecture du contenu…");
}

/// Le menu contextuel et les Propriétés proposent d'extraire une tâche terminée au nom
/// d'archive (pas un RAR, seulement listé ; un torrent : par fichier).
function canExtract(task) {
  return canListArchive(task) && task.kind !== "torrent" && isExtractableName(task.fileName);
}

/// Ouvre la boîte par-dessus ce qui est ouvert et lit la liste (`archive.list`, une entrée
/// suffit) : alertes, mot de passe, bombe. `torrent` : un fichier d'un torrent, jamais à la
/// corbeille.
async function openExtract(source, label, { torrent = false, returnTo = document.activeElement } = {}) {
  const dialog = $("extract-dialog");
  if (!connected || dialog.open) return;
  const seq = ++extractSeq;
  extractSeen.clear();
  extractView = { source, phase: "loading", extractId: null, state: null, trash: false, torrent, returnTo };
  $("xt-name").textContent = label;
  $("xt-alerts").replaceChildren();
  $("xt-alerts").hidden = true;
  $("xt-form").hidden = true;
  $("xt-password").value = "";
  $("xt-password-field").hidden = true;
  $("xt-confirm").checked = false;
  $("xt-confirm-field").hidden = true;
  $("xt-trash").checked = false;
  $("xt-trash-field").hidden = true;
  $("xt-progress-row").hidden = true;
  $("xt-result").hidden = true;
  $("xt-path").textContent = "";
  $("xt-report").replaceChildren();
  $("xt-summary").classList.remove("warn");
  $("xt-reveal").hidden = true;
  $("xt-stop").hidden = true;
  $("xt-go").hidden = false;
  $("xt-go").disabled = true;
  dialog.returnValue = "";
  dialog.showModal();
  $("xt-close").focus();
  sayStatus("xt-summary", readingText(label));
  let listing;
  try {
    listing = await host.call("archive.list", { ...source, limit: 1 });
  } catch (e) {
    if (seq !== extractSeq || !dialog.open) return;
    const failure = archiveFailure(e?.code);
    extractView.phase = "ended";
    $("xt-go").hidden = true;
    $("xt-summary").classList.toggle("warn", !failure?.info);
    sayStatus("xt-summary", failure ? t(failure.text) : refused(e));
    return;
  }
  if (seq !== extractSeq || !dialog.open) return;
  const fields = extractFields(listing, { torrent, trash: caps.app && caps.control });
  const alerts = archiveAlerts(listing, { cut: false });
  // Verdict de l'antivirus rappelé (audit de la phase 10, Q8) : extraire reste permis.
  const judged = source.taskId ? store.tasks.get(source.taskId) : historyItems.find((e) => e.historyId === source.historyId);
  if (isSuspect(judged)) {
    alerts.unshift(t("Cette archive a été jugée suspecte par l'antivirus : ses fichiers peuvent être dangereux."));
  }
  $("xt-alerts").replaceChildren(...alerts.map((text) => {
    const li = document.createElement("li");
    li.textContent = text;
    return li;
  }));
  $("xt-alerts").hidden = !alerts.length;
  $("xt-password-field").hidden = !fields.password;
  $("xt-confirm-field").hidden = !fields.confirm;
  $("xt-trash-field").hidden = !fields.trash;
  $("xt-form").hidden = false;
  $("xt-go").disabled = !connected;
  extractView.phase = "ready";
  const size = listing.totalSize == null
    ? t("taille décompressée inconnue")
    : t("{0} décompressés", bytes(listing.totalSize, lang, t));
  let summary = t("Archive {0}, {1}.", ARCHIVE_FORMATS[listing.format] ?? listing.format, size);
  if (alerts.length) summary = t("{0} {1} alerte(s) ci-dessous.", summary, alerts.length);
  sayStatus("xt-summary", summary);
  (fields.password ? $("xt-password") : $("xt-go")).focus();
}

/// La case de la corbeille est montrée et cochée.
function extractTrashChosen() {
  const field = $("xt-trash-field");
  return !field.hidden && !field.classList.contains("lacks") && $("xt-trash").checked;
}

/// « Extraire » : `extract.start`, puis l'avancement par `extract.updated`. Un refus revient
/// au champ qu'il concerne (mot de passe, confirmation), son erreur liée avant le focus.
async function startExtract() {
  if (extractView.phase !== "ready") return;
  const dialog = $("extract-dialog");
  const seq = extractSeq;
  // Le refus d'avant s'efface : un nouvel essai, réussi, ne doit pas le laisser à l'écran
  // (essai de l'interface du 2026-12-22 : « Mot de passe faux » resté sous le résultat).
  clearFieldErrors(dialog);
  const alert = dialogLive(dialog, "alert");
  alert.textContent = "";
  alert.hidden = true;
  const trash = extractTrashChosen();
  const params = extractParams(extractView.source, {
    password: $("xt-password-field").hidden ? "" : $("xt-password").value,
    trash,
    confirm: !$("xt-confirm-field").hidden && $("xt-confirm").checked,
  });
  extractView.phase = "starting";
  clearTimeout(laterTimer);
  const fromButton = document.activeElement === $("xt-go");
  $("xt-go").disabled = true;
  let started;
  try {
    started = await host.call("extract.start", params);
  } catch (e) {
    if (seq !== extractSeq || !dialog.open) return;
    extractView.phase = "ready";
    $("xt-go").disabled = !connected;
    const refusal = extractRefusal(e?.code);
    if (refusal?.field === "password") {
      $("xt-password-field").hidden = false;
      $("xt-password").value = "";
      fieldError($("xt-password"), t(refusal.text));
      // Liée aussi au bouton : Orca tait ce champ quand il prend le focus (A31).
      $("xt-go").dataset.errorLinked = "";
      $("xt-go").setAttribute("aria-describedby", errorTextId(dialogLive(dialog, "alert")));
      $("xt-password").focus();
    } else if (refusal?.field === "confirm") {
      $("xt-confirm-field").hidden = false;
      fieldError($("xt-confirm"), t(refusal.text));
      $("xt-confirm").focus();
    } else {
      showError(refusal ? t(refusal.text) : refused(e));
      // Grisé pendant la demande, le bouton a perdu le focus.
      if (fromButton) $("xt-go").focus();
    }
    return;
  }
  // Jamais gardé : le moteur l'a reçu.
  $("xt-password").value = "";
  if (seq !== extractSeq || !dialog.open) return;
  extractView = { ...extractView, phase: "running", extractId: started.extractId, trash };
  $("xt-form").hidden = true;
  $("xt-alerts").hidden = true;
  $("xt-go").hidden = true;
  $("xt-stop").hidden = false;
  $("xt-progress-row").hidden = false;
  $("xt-stop").focus();
  renderExtraction(extractSeen.get(started.extractId) ?? started);
}

/// Une annonce `extract.updated` : celle de la boîte ouverte est montrée.
function onExtractUpdated(extraction) {
  if (!extraction?.extractId) return;
  extractSeen.set(extraction.extractId, extraction);
  if (extraction.extractId === extractView.extractId && $("extract-dialog").open) renderExtraction(extraction);
  // La plus récente remplace la dernière connue (comme `task.get` et `history.list`) : une
  // extraction partie de la tâche vaut aussi pour son entrée, et l'inverse.
  if (extraction.taskId && detailsFull?.taskId === extraction.taskId) {
    detailsFull.extract = extraction;
    const task = store.tasks.get(detailsTask);
    if (task && $("details").open) renderExtractSection(task);
  }
  let shown = false;
  for (const entry of historyItems) {
    const same = extraction.historyId
      ? entry.historyId === extraction.historyId
      : extraction.taskId != null && entry.taskId === extraction.taskId;
    if (!same) continue;
    entry.extract = extraction;
    shown ||= entry === chosenEntry();
  }
  if (shown && $("history-dialog").open) renderHistoryDetails();
}

/// Avancement, puis résultat ou échec. Les changements d'étape s'annoncent ; les octets non.
function renderExtraction(e) {
  const changed = extractView.state !== e.state;
  extractView.state = e.state;
  const done = e.doneBytes ?? 0;
  const total = e.totalBytes ?? null;
  $("xt-progress").value = total ? Math.min(1, done / total) : 0;
  $("xt-bytes").textContent = total
    ? t("{0} sur {1}", bytes(done, lang, t), bytes(total, lang, t))
    : bytes(done, lang, t);
  switch (e.state) {
    case "queued":
      if (changed) sayStatus("xt-summary", t("Extraction en attente : deux à la fois au plus."));
      return;
    case "running":
      if (changed) sayStatus("xt-summary", t("Extraction en cours…"));
      return;
    case "committing":
      if (changed) sayStatus("xt-summary", t("Extraction : dernière étape…"));
      return;
    default:
      break;
  }
  const ending = extractView.phase !== "ended";
  extractView.phase = "ended";
  $("xt-stop").hidden = true;
  $("xt-progress-row").hidden = true;
  if (e.state === "done") {
    renderExtractResult(e, ending);
    return;
  }
  if (!ending) return;
  $("xt-summary").classList.toggle("warn", e.state === "failed");
  let text;
  if (e.state === "canceled") text = t("Extraction annulée : rien n'a été gardé.");
  else if (e.state === "interrupted") text = t("Extraction interrompue par l'arrêt du moteur : rien n'a été gardé.");
  else {
    const key = extractFailure(e.error);
    text = key ? t(key) : t("Extraction en échec : {0}", e.error?.message ?? e.state);
  }
  sayStatus("xt-summary", text);
  $("xt-close").focus();
}

/// Résultat : chemin, bilan, corbeille ; « Ouvrir le dossier ». `ending` : la fin vient
/// d'arriver (annoncée, focus déplacé) ; sinon seule la corbeille, arrivée après, se dit.
function renderExtractResult(e, ending) {
  const report = e.report ?? {};
  $("xt-path").textContent = e.path ?? "";
  const lines = extractReport(report).map(({ count, text }) => t(text, count));
  let trashText = null;
  if (extractView.trash) {
    const note = trashNote(report);
    if (note) trashText = t(note.text, ...note.args);
    lines.push(trashText ?? t("Mise de l'archive à la corbeille…"));
  }
  $("xt-report").replaceChildren(...lines.map((text) => {
    const li = document.createElement("li");
    li.textContent = text;
    return li;
  }));
  $("xt-report").hidden = !lines.length;
  $("xt-result").hidden = false;
  $("xt-reveal").hidden = !e.path;
  if (ending) {
    const counts = t("{0} fichier(s), {1} dossier(s), {2}.", report.files ?? 0, report.dirs ?? 0,
      bytes(report.bytes ?? 0, lang, t));
    const finished = t("Extraction finie : {0}", counts);
    // La corbeille arrive parfois avant que la fin soit dite : les deux le sont alors ensemble.
    extractView.finished = finished;
    extractView.finishedAt = Date.now();
    sayStatus("xt-summary", finished, addSentence(finished, trashText));
    const reveal = $("xt-reveal");
    (reveal.hidden || reveal.classList.contains("lacks") ? $("xt-close") : reveal).focus();
  } else if (trashText) {
    const pending = Date.now() - extractView.finishedAt < LATER_MS + 200;
    sayStatus("xt-summary", trashText, pending ? addSentence(extractView.finished, trashText) : trashText);
  }
}

/// « Annuler l'extraction » : l'annonce `canceled` suivra.
async function stopExtract() {
  if (extractView.phase !== "running" || !extractView.extractId) return;
  try {
    await host.call("extract.cancel", { extractId: extractView.extractId });
  } catch (e) {
    // Déjà finie : son annonce est arrivée, ou arrive.
    if (e?.code !== "EXTRACT_NOT_FOUND") showError(refused(e));
  }
}

/// Après une resynchronisation (annonces perdues, reconnexion) : l'état relu
/// (`extract.list`, sinon la dernière extraction de la tâche).
async function refreshExtract() {
  const id = extractView.extractId;
  if (!id || extractView.phase !== "running" || !$("extract-dialog").open) return;
  try {
    const listed = await host.call("extract.list", {});
    const found = (listed.items ?? []).find((e) => e.extractId === id);
    if (found) {
      onExtractUpdated(found);
      return;
    }
    const taskId = extractView.source?.taskId;
    if (!taskId) return;
    const task = await host.call("task.get", { taskId });
    if (task.extract?.extractId === id) onExtractUpdated(task.extract);
  } catch {
    // Connexion perdue : la suivante relira.
  }
}

/// Fermée : l'extraction en cours continue dans le moteur ; le focus revient d'où elle a
/// été ouverte.
function closeExtract() {
  extractSeq++;
  $("xt-password").value = "";
  const back = extractView.returnTo;
  extractView = { ...extractView, phase: "ended", extractId: null, returnTo: null };
  if (back?.isConnected && !back.closest("[hidden], .lacks") && !back.disabled) back.focus();
  else (cursor ? rows.get(cursor) : null)?.focus();
}

async function exportHistory() {
  const filters = historyParams();
  const items = [];
  let cursor = null;
  try {
    do {
      const params = { ...filters, limit: 1000 };
      if (cursor) params.cursor = cursor;
      const page = await host.call("history.list", params);
      items.push(...page.items);
      cursor = page.nextCursor ?? null;
    } while (cursor);
    const csv = historyCsv(items, {
      headers: [t("Fini le"), t("État"), t("Taille (octets)"), t("Nom"), t("Site"), t("Chemin"), "SHA-256",
        t("Adresse"), t("Page source"), t("Tags"), t("Note")],
      stateLabel: (state) => stateText({ state }, t),
      sep: lang === "fr" ? ";" : ",",
    });
    const day = localStamp(Date.now()).slice(0, 10);
    const saved = await host.saveText(t("bibliotheque-{0}.csv", day), csv);
    if (saved) announceLater(t("Bibliothèque exportée : {0}", saved));
  } catch (e) {
    showError(refused(e));
  }
}

function openClearHistory() {
  if (!connected) return;
  const dialog = $("history-clear-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

async function closeClearHistory() {
  if ($("history-clear-dialog").returnValue !== "confirm") {
    $("h-clear").focus();
    return;
  }
  let done = "";
  try {
    const { removed } = await host.call("history.clear", {});
    done = t("{0} entrée(s) effacée(s)", removed);
  } catch (e) {
    showError(refused(e));
  }
  await loadHistory(true);
  $("h-query").focus();
  // Après la relecture, dont le nombre d'entrées prendrait sa place.
  if (done) announceLater(done);
}

// ---------- Limites de débit ----------

const LIMITS = [0, 128 << 10, 512 << 10, 1 << 20, 2 << 20, 5 << 20, 10 << 20, 25 << 20, 50 << 20, 100 << 20];

/// Remplit une liste de limites : « Aucune limite », les paliers, et la valeur courante
/// si elle n'en est pas un.
function fillLimits(select, current) {
  const values = new Set(LIMITS);
  if (current) values.add(current);
  select.replaceChildren(...[...values].sort((a, b) => a - b).map((v) => {
    const option = document.createElement("option");
    option.value = String(v);
    option.textContent = v ? rate(v) : t("Aucune limite");
    return option;
  }));
  select.value = String(current ?? 0);
}

/// Limite globale : suivie par l'instantané et `limits.updated`, dans la barre d'état et
/// dans les options.
function renderLimit() {
  for (const id of ["limit", "pref-limit"]) {
    fillLimits($(id), store.limits?.downloadBps ?? null);
    $(id).disabled = !connected;
  }
}

// ---------- BitTorrent (SPEC §7.16) ----------

/// Ratios proposés ; `null` : sans limite, jusqu'à l'arrêt du partage.
const RATIOS = [0, 0.5, 1, 2, 3, null];
/// Durées de partage proposées, en secondes (F-20, SPEC §7.32) ; `null` : sans limite.
const SEED_TIMES = [0, 3600, 6 * 3600, 24 * 3600, 3 * 86400, 7 * 86400, null];
/// Interfaces réseau de la machine (`torrent.interfaces`), lues à l'ouverture de la rubrique.
let interfaces = [];

function ratioOption(value) {
  const option = document.createElement("option");
  option.value = value === null ? "none" : String(value);
  option.textContent = value === null
    ? t("Sans limite, jusqu'à ce que je l'arrête")
    : value === 0
      ? t("Ne pas partager")
      : value === 1
        ? t("Jusqu'à avoir envoyé autant que reçu (ratio 1)")
        : t("Jusqu'au ratio {0}", value.toLocaleString(lang));
  return option;
}

function seedTimeOption(value) {
  if (value === null) return new Option(t("Sans limite de durée"), "none");
  if (value === 0) return new Option(t("Ne pas partager"), "0");
  // Une durée réglée ailleurs (CLI) peut porter des secondes.
  return new Option(value % 60 ? duration(value, t) : interval(value / 60, t), String(value));
}

/// Réglages des torrents : suivis par l'instantané, `settings.updated`, `limits.updated` et
/// `engine.torrentInterface`.
function renderTorrentSettings() {
  const ratio = store.settings["torrent.ratioLimit"];
  const current = ratio === undefined ? 1 : ratio;
  const values = RATIOS.includes(current) ? RATIOS : [...RATIOS, current].sort((a, b) =>
    (a ?? Infinity) - (b ?? Infinity));
  $("pref-ratio").replaceChildren(...values.map(ratioOption));
  $("pref-ratio").value = current === null ? "none" : String(current);
  const seedTime = store.settings["torrent.seedLimitS"] ?? null;
  const times = SEED_TIMES.includes(seedTime) ? SEED_TIMES : [...SEED_TIMES, seedTime].sort((a, b) =>
    (a ?? Infinity) - (b ?? Infinity));
  $("pref-seed-time").replaceChildren(...times.map(seedTimeOption));
  $("pref-seed-time").value = seedTime === null ? "none" : String(seedTime);
  fillLimits($("pref-upload"), store.limits?.uploadBps ?? null);
  $("pref-upnp").checked = store.settings["torrent.upnp"] === true;
  const chosen = store.settings["torrent.interface"] ?? "";
  const names = [...interfaces];
  if (chosen && !names.includes(chosen)) names.push(chosen);
  const select = $("pref-interface");
  select.replaceChildren(
    new Option(t("Aucune : toutes les interfaces"), ""),
    ...names.map((name) => new Option(name, name)),
  );
  select.value = chosen;
  $("pref-interface-state").textContent = !chosen
    ? ""
    : store.torrentInterfaceUp
      ? t("{0} est là : les torrents ne passent que par elle.", chosen)
      : t("{0} est absente : les torrents attendent son retour.", chosen);
  $("pref-interface-state").classList.toggle("warn", Boolean(chosen) && !store.torrentInterfaceUp);
  for (const id of ["pref-ratio", "pref-seed-time", "pref-upload", "pref-upnp", "pref-interface", "pref-interface-refresh"]) {
    $(id).disabled = !connected;
  }
}

async function loadInterfaces() {
  try {
    interfaces = (await host.call("torrent.interfaces")).items ?? [];
  } catch {
    interfaces = [];
  }
  renderTorrentSettings();
}

/// Change des réglages du moteur ; le moteur les annonce (`settings.updated`), la réponse
/// les donne aussitôt. Chemin commun de tous les réglages de la page (audit W20).
async function setSettings(values) {
  const result = await host.call("settings.set", { values });
  Object.assign(store.settings, result.values);
}

/// Change un réglage des Options : `done` annoncé, l'erreur montrée, puis `render` redessine
/// la rubrique (la case revient à la valeur du moteur après un refus).
async function saveSetting(key, value, done, render = renderTorrentSettings) {
  try {
    await setSettings({ [key]: value });
    if (done) announce(done);
  } catch (e) {
    showError(refused(e));
  }
  render();
}

async function changeUploadLimit(event) {
  const value = Number(event.target.value);
  try {
    store.limits = await host.call("limits.set", { uploadBps: value > 0 ? value : null });
  } catch (e) {
    showError(refused(e));
  }
  renderTorrentSettings();
}

/// Association aux liens magnet et aux `.torrent` (option de l'application, désactivée par
/// défaut) ; absente d'un hôte qui ne la permet pas.
async function renderLinks() {
  const box = $("pref-links-box");
  if (!host.linksStatus) {
    box.hidden = true;
    return;
  }
  try {
    const status = await host.linksStatus();
    box.hidden = !status.available;
    $("pref-links").checked = status.enabled;
  } catch {
    box.hidden = true;
  }
}

async function changeLinks(event) {
  const wanted = event.target.checked;
  try {
    const status = await host.setLinks(wanted);
    event.target.checked = status.enabled;
    announce(status.enabled
      ? t("AuroDownloader ouvre les liens magnet et les fichiers .torrent")
      : t("Liens magnet et fichiers .torrent rendus au programme d'avant"));
  } catch (e) {
    event.target.checked = !wanted;
    showError(refused(e));
  }
}

async function changeLimit(event) {
  const value = Number(event.target.value);
  try {
    store.limits = await host.call("limits.set", { downloadBps: value > 0 ? value : null });
  } catch (e) {
    showError(refused(e));
  }
  renderLimit();
}

// ---------- Identifiants de sites ----------

/// Identifiants enregistrés (`login.list`, SPEC §7.14) : site et nom, jamais le mot de passe.
let logins = [];
/// Identifiants en cours de modification ; `null` : nouveaux.
let editingLogin = null;

async function loadLogins() {
  $("logins-error").hidden = true;
  try {
    logins = (await host.call("login.list")).items ?? [];
  } catch (e) {
    logins = [];
    $("logins-error").textContent = refused(e);
    $("logins-error").hidden = false;
  }
  renderLogins();
}

function renderLogins(select) {
  const list = $("logins");
  const keep = select ?? list.value;
  list.replaceChildren(...logins.map((login) => {
    const option = document.createElement("option");
    option.value = login.loginId;
    option.textContent = login.keyPath
      ? t("{0} — {1} (clé privée)", login.site, login.username)
      : `${login.site} — ${login.username}`;
    return option;
  }));
  if (logins.some((login) => login.loginId === keep)) list.value = keep;
  list.hidden = !logins.length;
  $("logins-empty").hidden = logins.length > 0;
  syncLoginButtons();
  renderSettingsEnter();
}

function syncLoginButtons() {
  describeChosen("logins");
  const chosen = !!$("logins").value;
  $("login-new").disabled = !connected;
  $("login-edit").disabled = !connected || !chosen;
  $("login-delete").disabled = !connected || !chosen;
}

/// `fresh` : identifiants préremplis (import des réglages), à créer avec leur mot de passe.
function openLogin(login, fresh = false) {
  editingLogin = fresh ? null : login?.loginId ?? null;
  $("login-site").value = login?.site ?? "";
  $("login-user").value = login?.username ?? "";
  $("login-password").value = "";
  $("login-key").value = login?.keyPath ?? "";
  $("login-plain").checked = login?.allowPlain === true;
  // Le choix d'un fichier : seulement avec un hôte qui sait le faire (bureau).
  $("login-key-pick").hidden = typeof host.pickKey !== "function";
  // Nouveaux identifiants : un mot de passe (une clé peut s'en passer) ; sinon, vide garde
  // celui enregistré.
  $("login-password").required = (!login || fresh) && !$("login-key").value.trim();
  $("login-keep-note").hidden = !login || fresh;
  $("login-error").hidden = true;
  const dialog = $("login-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  (login ? $("login-password") : $("login-site")).focus();
}

async function saveLogin() {
  const params = { site: $("login-site").value, username: $("login-user").value };
  if (editingLogin) params.loginId = editingLogin;
  const password = $("login-password").value;
  if (password) params.password = password;
  // Clé privée (SFTP) : un chemin, ou vide pour la retirer ; « sans chiffrement » (FTP).
  const key = $("login-key").value.trim();
  const editing = logins.find((l) => l.loginId === editingLogin);
  if (key || editing?.keyPath) params.keyPath = key;
  params.allowPlain = $("login-plain").checked;
  $("login-save").disabled = true;
  try {
    const saved = await host.call("login.set", params);
    $("login-dialog").close();
    await loadLogins();
    renderLogins(saved.loginId);
    $("logins").focus();
  } catch (e) {
    $("login-error").hidden = false;
    speak($("login-error"), e?.message ?? String(e));
  } finally {
    enableAgain("login-save");
  }
}

async function deleteLogin() {
  const login = logins.find((l) => l.loginId === $("logins").value);
  if (!login) return;
  let error = null;
  try {
    await host.call("login.delete", { loginId: login.loginId });
  } catch (e) {
    error = e;
  }
  // Liste relue, focus placé, puis le message : ni effacé par la relecture, ni coupé par
  // l'annonce du focus.
  await loadLogins();
  (logins.length ? $("logins") : $("login-new")).focus();
  if (error) {
    $("logins-error").hidden = false;
    speak($("logins-error"), refused(error));
  } else {
    announceLater(t("Identifiants de {0} supprimés", login.site));
  }
}

// ---------- Notifications du moteur (SPEC §7.24, phase 9, étape 4) ----------

/// Destinations (`notify.list`) : jamais leur jeton, seulement `hasToken`.
let notifyTargets = [];
/// Destination en cours de modification ; `null` : nouvelle.
let editingNotify = null;

const NOTIFY_EVENT_LABELS = {
  completed: "terminés",
  failed: "échecs",
  newItems: "nouveautés",
  queueDone: "plus rien à télécharger",
  diskFull: "place manquante",
  suspect: "suspects",
  tidied: "rangements selon l'âge",
};

const NOTIFY_KIND_NAMES = { ntfy: "ntfy", gotify: "Gotify", webhook: "webhook" };

/// Erreur d'un envoi, telle que le moteur la garde (`HTTP 401`, ou un code d'erreur).
function notifyFailureText(text) {
  return /^HTTP /.test(text ?? "") ? text : errorText(text, t);
}

async function loadNotify(select) {
  $("notify-error").hidden = true;
  try {
    notifyTargets = (await host.call("notify.list")).items ?? [];
  } catch (e) {
    notifyTargets = [];
    $("notify-error").textContent = refused(e);
    $("notify-error").hidden = false;
  }
  renderNotify(select);
}

function renderNotify(select) {
  const list = $("notify-targets");
  const keep = select ?? list.value;
  list.replaceChildren(...notifyTargets.map((target) => {
    const option = document.createElement("option");
    option.value = target.targetId;
    option.textContent = target.enabled ? target.name : t("{0} (désactivée)", target.name);
    return option;
  }));
  if (notifyTargets.some((target) => target.targetId === keep)) list.value = keep;
  else if (notifyTargets.length) list.selectedIndex = 0;
  list.hidden = !notifyTargets.length;
  $("notify-empty").hidden = notifyTargets.length > 0;
  syncNotifyButtons();
  renderSettingsEnter();
}

function chosenNotify() {
  return notifyTargets.find((target) => target.targetId === $("notify-targets").value) ?? null;
}

/// Résumé de la destination choisie : service, adresse, événements, dernier envoi.
function notifySummary(target) {
  if (!target) return "";
  const events = target.events.length
    ? target.events.map((e) => t(NOTIFY_EVENT_LABELS[e] ?? e)).join(", ")
    : t("rien");
  const parts = [t("{0}, {1} ; prévient pour : {2}.", NOTIFY_KIND_NAMES[target.kind] ?? target.kind, target.url, events)];
  if (target.discreet) parts.push(t("Discrète."));
  if (target.publicOnly) parts.push(t("Réseau public seulement."));
  if (target.lastError) parts.push(t("Dernière erreur : {0}.", notifyFailureText(target.lastError)));
  else if (target.lastOkAt) parts.push(t("Dernier envoi réussi : {0}.", dateText(target.lastOkAt)));
  return parts.join(" ");
}

function syncNotifyButtons() {
  describeChosen("notify-targets");
  const target = chosenNotify();
  $("notify-summary").textContent = notifySummary(target);
  $("notify-new").disabled = !connected || notifyTargets.length >= 10;
  for (const id of ["notify-edit", "notify-test", "notify-delete"]) $(id).disabled = !connected || !target;
}

/// Textes d'aide de l'adresse et du jeton, selon le service.
function syncNotifyKind() {
  const kind = $("notify-kind").value;
  const editing = notifyTargets.find((target) => target.targetId === editingNotify);
  $("notify-url-note").textContent = {
    ntfy: t("Le serveur et le sujet : https://ntfy.sh/un-sujet-difficile-a-deviner. Sans jeton, quiconque connaît le sujet lit les messages."),
    gotify: t("L'adresse du serveur Gotify : https://gotify.exemple.org."),
    webhook: t("Reçoit chaque message en JSON, par une requête POST."),
  }[kind];
  const tokenNote = {
    ntfy: t("Jeton d'accès, pour un sujet protégé (facultatif)."),
    gotify: t("Jeton de l'application, donné par Gotify (obligatoire)."),
    webhook: t("Facultatif : envoyé dans l'en-tête Authorization: Bearer."),
  }[kind];
  $("notify-token-note").textContent = editing?.hasToken
    ? `${tokenNote} ${t("Laisser vide pour garder le jeton enregistré.")}`
    : tokenNote;
  $("notify-token").required = kind === "gotify" && !editing?.hasToken;
  $("notify-drop-row").hidden = !editing?.hasToken;
}

function openNotify(target) {
  editingNotify = target?.targetId ?? null;
  $("notify-name").value = target?.name ?? "";
  $("notify-kind").value = target?.kind ?? "ntfy";
  $("notify-url").value = target?.url ?? "";
  $("notify-token").value = "";
  $("notify-drop-token").checked = false;
  const events = target?.events ?? NOTIFY_DEFAULT_EVENTS;
  for (const box of $("notify-events").querySelectorAll("input")) box.checked = events.includes(box.value);
  $("notify-language").value = target?.language ?? (lang === "en" ? "en" : "fr");
  $("notify-discreet").checked = target?.discreet === true;
  $("notify-enabled").checked = target?.enabled ?? true;
  syncNotifyKind();
  clearFieldErrors($("notify-dialog"));
  $("notify-form-error").hidden = true;
  const dialog = $("notify-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("notify-name").focus();
}

async function saveNotify() {
  const editing = notifyTargets.find((target) => target.targetId === editingNotify) ?? null;
  const params = notifyParams({
    name: $("notify-name").value,
    kind: $("notify-kind").value,
    url: $("notify-url").value,
    token: $("notify-token").value,
    dropToken: $("notify-drop-token").checked,
    events: [...$("notify-events").querySelectorAll("input:checked")].map((box) => box.value),
    discreet: $("notify-discreet").checked,
    enabled: $("notify-enabled").checked,
    language: $("notify-language").value,
  }, editing);
  $("notify-save").disabled = true;
  try {
    const saved = await host.call("notify.set", params);
    $("notify-dialog").close();
    await loadNotify(saved.targetId);
    $("notify-targets").focus();
    announceLater(t("Destination {0} enregistrée", saved.name));
  } catch (e) {
    // Le moteur dit ce qu'il refuse (`adresse : …`) : l'erreur liée à son champ, qui prend
    // le focus (leçon A15).
    const { field, text } = notifyError(e?.message ?? String(e), e?.code);
    if (field) {
      linkedError(field, "notify-form-error", text);
    } else {
      clearFieldErrors($("notify-dialog"));
      $("notify-form-error").hidden = false;
      speak($("notify-form-error"), text);
    }
  } finally {
    enableAgain("notify-save");
  }
}

/// « Envoyer un essai » : un seul envoi, sans nouvelle tentative ; le résultat est dit, et
/// gardé avec la destination (dernier envoi, dernière erreur).
async function testNotify() {
  const target = chosenNotify();
  if (!target) return;
  $("notify-error").hidden = true;
  $("notify-test").disabled = true;
  announceLater(t("Envoi de l'essai…"));
  let result = null;
  let error = null;
  try {
    result = await host.call("notify.test", { targetId: target.targetId });
  } catch (e) {
    error = e;
  }
  await loadNotify(target.targetId);
  clearTimeout(laterTimer);
  if (connected && chosenNotify()) enableAgain("notify-test");
  if (error) {
    $("notify-error").hidden = false;
    speak($("notify-error"), refused(error));
  } else if (result?.ok) {
    announceLater(t("Essai envoyé à {0}", target.name));
  } else {
    const why = result?.code === "HTTP_STATUS" ? result.error : errorText(result?.code, t);
    $("notify-error").hidden = false;
    speak($("notify-error"), t("Essai refusé : {0}", why));
  }
}

async function deleteNotify() {
  const target = chosenNotify();
  if (!target) return;
  let error = null;
  try {
    await host.call("notify.remove", { targetId: target.targetId });
  } catch (e) {
    error = e;
  }
  // Liste relue, focus placé, puis le message (comme pour les identifiants).
  await loadNotify();
  (notifyTargets.length ? $("notify-targets") : $("notify-new")).focus();
  if (error) {
    $("notify-error").hidden = false;
    speak($("notify-error"), refused(error));
  } else {
    announceLater(t("Destination {0} supprimée", target.name));
  }
}

// ---------- Analyse antivirus (SPEC §7.26, phase 9, étape 6, lot 3) ----------

const ANTIVIRUS_NAMES = { defender: "Microsoft Defender", clamav: "ClamAV" };
const SCAN_REASONS = {
  SCAN_UNAVAILABLE: "antivirus absent ou inutilisable",
  SCAN_TIMEOUT: "délai dépassé",
  SCAN_FAILED: "erreur de l'antivirus",
};

function antivirusName(name) {
  return name === "custom" ? t("programme choisi") : ANTIVIRUS_NAMES[name] ?? name ?? "";
}

/// Verdict lisible : « Sain (ClamAV, 16/12/2026 21:04) ».
function scanText(scan) {
  if (!scan) return t("Non analysé");
  if (scan.state === "pending") return t("Analyse en cours…");
  const by = scan.at ? t("{0}, {1}", antivirusName(scan.antivirus), dateText(scan.at)) : antivirusName(scan.antivirus);
  switch (scan.state) {
    case "clean": return t("Sain ({0})", by);
    case "suspect": return scan.detail ? t("Suspect : {0} ({1})", scan.detail, by) : t("Suspect ({0})", by);
    default: return t("Non analysé : {0} ({1})", t(SCAN_REASONS[scan.detail] ?? SCAN_REASONS.SCAN_FAILED), by);
  }
}

/// Rapport de VirusTotal lisible ; seule l'empreinte est partie.
function virustotalText(report) {
  if (!report.found) return t("VirusTotal ne connaît pas ce fichier : son empreinte n'y a jamais été analysée.");
  const total = report.malicious + report.suspicious + report.harmless + report.undetected;
  const head = t("VirusTotal : {0} antivirus sur {1} le jugent malveillant, {2} suspect.", report.malicious, total, report.suspicious);
  return report.lastAnalysis ? t("{0} Dernière analyse : {1}.", head, dateText(report.lastAnalysis)) : head;
}

function virustotalFailure(e) {
  const text = VIRUSTOTAL_ERRORS[e?.code];
  return text ? t(text) : refused(e);
}

/// Rapport VirusTotal montré dans les Propriétés et dans la bibliothèque : son lien.
let detailsReport = null;
let historyReport = null;

/// Section « Analyse antivirus » des Propriétés : fichier terminé ou en partage, pas une
/// copie de site (ses fichiers cochés ont leur verdict avec ses éléments).
function renderScanSection(task) {
  const shown = ["completed", "seeding"].includes(task.state) && task.kind !== "site" && !!task.fileName;
  $("d-scan").hidden = !shown;
  if (!shown) return;
  $("d-scan-text").textContent = scanText(task.scan);
  $("d-scan-text").classList.toggle("warn", isSuspect(task));
  $("d-scan-run").disabled = !connected || task.scan?.state === "pending";
  $("d-scan-vt").disabled = !connected;
  $("d-scan-vt-open").hidden = !(detailsReport?.taskId === task.taskId && detailsReport.link);
}

/// « Analyser » des Propriétés : le verdict arrive aussi par `task.updated`.
async function scanTask() {
  const taskId = detailsTask;
  if (!taskId) return;
  const box = $("d-scan-status");
  speak(box, t("Analyse en cours…"));
  try {
    const scan = await host.call("scan.run", { taskId });
    speak(box, t("Analyse terminée : {0}", scanText(scan)));
  } catch (e) {
    speak(box, "");
    showError(refused(e));
  }
}

async function virustotalTask() {
  const taskId = detailsTask;
  if (!taskId) return;
  const box = $("d-scan-status");
  speak(box, t("Recherche sur VirusTotal…"));
  try {
    const report = await host.call("scan.virustotal", { taskId });
    detailsReport = { taskId, link: report.link };
    speak(box, virustotalText(report));
  } catch (e) {
    detailsReport = null;
    speak(box, virustotalFailure(e));
  }
  renderDetails();
}

/// Fichier jugé suspect : la boîte le dit et propose son dossier, jamais de l'ouvrir.
let suspectFile = null;
let suspectReturn = null;
function showSuspect(dir, name, scan) {
  suspectFile = { dir, name };
  suspectReturn = document.activeElement;
  $("suspect-text").textContent = scan?.detail
    ? t("« {0} » a été jugé suspect par l'antivirus ({1}) : AuroDownloader ne l'ouvre pas.", name, scan.detail)
    : t("« {0} » a été jugé suspect par l'antivirus : AuroDownloader ne l'ouvre pas.", name);
  const dialog = $("suspect-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

async function revealSuspect() {
  const file = suspectFile;
  if (!file) return;
  // La boîte se ferme d'abord, fenêtre encore active : le focus revient à ce qui l'a
  // ouverte. Fermée après l'ouverture de l'Explorateur, fenêtre inactive, WebView2 rendait
  // le focus au bouton suivant à son retour (essai de l'interface du 2026-12-17).
  $("suspect-dialog").close();
  try {
    await host.revealFile(file.dir, file.name);
  } catch (e) {
    showError(refused(e));
  }
}

// Rubrique « Antivirus » des Options : réglages lus par `scan.get` (portée `admin`).
let scanSettings = null;

async function loadScan() {
  $("scan-error").hidden = true;
  try {
    scanSettings = await host.call("scan.get");
  } catch (e) {
    scanSettings = null;
    $("scan-error").textContent = refused(e);
    $("scan-error").hidden = false;
  }
  renderScan();
}

function renderScan() {
  const fields = scanFields(scanSettings);
  // Defender : sous Windows seulement (le moteur le refuse ailleurs).
  const defender = $("scan-antivirus").querySelector('option[value="defender"]');
  defender.hidden = defender.disabled = document.documentElement.dataset.platform !== "windows";
  $("scan-antivirus").value = fields.antivirus;
  $("scan-program").value = fields.program;
  $("scan-args").value = fields.args;
  $("scan-timeout").value = String(fields.minutes);
  $("scan-enabled").checked = fields.enabled;
  $("scan-vt-key").value = "";
  $("scan-vt-state").textContent = scanSettings?.hasVirustotalKey
    ? t("Une clé est enregistrée : laissez le champ vide pour la garder.")
    : t("Aucune clé enregistrée.");
  syncScanForm();
  renderSettingsEnter();
}

function syncScanForm() {
  const chosen = $("scan-antivirus").value;
  $("scan-custom").hidden = chosen !== "custom";
  $("scan-enabled").disabled = !connected || !chosen;
  if (!chosen) $("scan-enabled").checked = false;
  $("scan-save").disabled = !connected || !scanSettings;
  $("scan-test").disabled = !connected || !scanSettings || !chosen;
  $("scan-vt-save").disabled = !connected || !scanSettings;
  $("scan-vt-remove").disabled = !connected || !scanSettings?.hasVirustotalKey;
}

function readScanFields() {
  return {
    antivirus: $("scan-antivirus").value,
    program: $("scan-program").value,
    args: $("scan-args").value,
    minutes: $("scan-timeout").value,
    enabled: $("scan-enabled").checked,
  };
}

/// Erreur d'un réglage : liée au champ du programme pour un autre programme, sinon dite.
function scanFailure(e) {
  if ($("scan-antivirus").value === "custom" && e?.code === "INVALID_PARAMS") {
    linkedError("scan-program", "scan-error", refused(e));
  } else {
    $("scan-error").textContent = refused(e);
    $("scan-error").hidden = false;
  }
}

/// Paramètres lus ; délai illisible : erreur liée à son champ, `null`.
function scanFormParams(options) {
  $("scan-error").hidden = true;
  clearFieldErrors($("settings"));
  const params = scanParams(readScanFields(), options);
  if (!params) linkedError("scan-timeout", "scan-error", t("Délai : de 1 à 120 minutes."));
  return params;
}

async function saveScan() {
  const params = scanFormParams();
  if (!params) return;
  try {
    scanSettings = await host.call("scan.set", params);
    renderScan();
    speak($("scan-status"), t("Réglages de l'antivirus enregistrés."));
  } catch (e) {
    scanFailure(e);
  }
}

/// « Essayer » : les valeurs du formulaire, sans les enregistrer, sur un fichier sain.
async function testScan() {
  const params = scanFormParams({ withEnabled: false });
  if (!params) return;
  const box = $("scan-status");
  speak(box, t("Essai en cours…"));
  try {
    const verdict = await host.call("scan.test", params);
    speak(box, verdict.state === "clean"
      ? t("L'antivirus répond : fichier d'essai sain. Il est prêt.")
      : verdict.state === "suspect"
        ? t("L'antivirus juge suspect un fichier sans danger : vérifiez le programme et ses arguments.")
        : t("L'antivirus ne répond pas : {0}.", t(SCAN_REASONS[verdict.detail] ?? SCAN_REASONS.SCAN_FAILED)));
  } catch (e) {
    speak(box, "");
    scanFailure(e);
  }
}

/// Clé VirusTotal : au coffre, jamais relue (`hasVirustotalKey`).
async function saveVirustotalKey(remove) {
  const key = $("scan-vt-key").value.trim();
  $("scan-error").hidden = true;
  clearFieldErrors($("settings"));
  if (!remove && !key) {
    linkedError("scan-vt-key", "scan-error", t("Collez d'abord la clé de votre compte VirusTotal."));
    return;
  }
  try {
    scanSettings = await host.call("scan.set", { virustotalKey: remove ? null : key });
    renderScan();
    speak($("scan-status"), remove ? t("Clé VirusTotal retirée du coffre.") : t("Clé VirusTotal rangée dans le coffre."));
  } catch (e) {
    if (remove) scanFailure(e);
    else linkedError("scan-vt-key", "scan-error", refused(e));
  }
}

// ---------- Clés des serveurs SSH (SFTP, SPEC §7.22, étape 6d) ----------

/// Clés lues pour les Propriétés (`hostkey.list`) et la tâche (avec sa révision d'état) pour
/// laquelle : relues quand la tâche s'arrête de nouveau.
let detailsKeys = null;
let detailsKeysFor = null;
/// Section « Déjà dans la bibliothèque » des Propriétés (F-46, SPEC §7.23) : tâche arrêtée
/// à sa préparation devant un fichier de même nom et de même taille.
function renderDuplicate(task) {
  $("d-duplicate").hidden = !(task.state === "paused" && task.pauseReason === "duplicate");
  $("d-duplicate-go").disabled = !connected;
  $("d-duplicate-show").disabled = !connected;
}

/// Clé en attente proposée dans la boîte « Accepter la clé ».
let offeredKey = null;

/// Section « Clé du serveur SSH » des Propriétés, pour une tâche arrêtée par une clé inconnue
/// ou changée : l'empreinte vue par le moteur, et « Accepter la clé… ». Le moteur ne garde
/// la clé en attente qu'en mémoire : après son redémarrage, relancer la tâche la remontre.
function renderHostKey(task) {
  const section = $("d-hostkey");
  const url = detailsFull?.sources?.[0]?.url;
  section.hidden = !blockedByHostKey(task) || !url;
  if (section.hidden) return;
  const wanted = `${task.taskId}:${task.stateRev ?? ""}`;
  if (caps.admin && connected && detailsKeysFor !== wanted) {
    detailsKeysFor = wanted;
    host.call("hostkey.list").then((keys) => {
      detailsKeys = keys;
      if (detailsTask === task.taskId) renderHostKey(task);
    }).catch(() => {});
  }
  const key = pendingKeyFor(detailsKeys, url);
  const changed = task.errorCode === "HOST_KEY_CHANGED";
  $("d-hostkey-text").textContent = !key
    ? t("La clé n'est plus en attente (le moteur a redémarré) : relancer la tâche pour la revoir.")
    : changed
      ? t("La clé de ce serveur a changé depuis que vous l'avez acceptée. Quelqu'un pourrait se faire passer pour lui.")
      : t("Ce serveur n'est pas encore connu. Vérifiez son empreinte auprès de son administrateur avant de l'accepter.");
  $("d-hostkey-text").classList.toggle("warn", changed);
  $("d-hostkey-fingerprint").textContent = key ? `${key.algorithm} ${key.fingerprint}` : "";
  $("d-hostkey-fingerprint").hidden = !key;
  $("d-hostkey-accept").hidden = !key;
  $("d-hostkey-accept").disabled = !connected;
}

/// Boîte de confirmation : serveur, empreinte, et l'avertissement d'une clé changée.
function offerHostKey() {
  const task = store.tasks.get(detailsTask);
  const key = pendingKeyFor(detailsKeys, detailsFull?.sources?.[0]?.url);
  if (!task || !key) return;
  offeredKey = key;
  const server = joinListen(key.host, key.port);
  $("hostkey-text").textContent = t(
    "Serveur {0}. Les téléchargements SFTP de ce serveur ne se feront qu'avec cette clé ; ceux qu'elle bloquait repartiront.",
    server,
  );
  $("hostkey-fingerprint").textContent = `${key.algorithm} ${key.fingerprint}`;
  $("hostkey-warning").hidden = !key.changed;
  $("hostkey-error").hidden = true;
  const dialog = $("hostkey-dialog");
  describeBy(dialog, "hostkey-text", "hostkey-fingerprint", "hostkey-warning");
  dialog.returnValue = "";
  dialog.showModal();
  // Le choix sûr d'abord : Annuler.
  dialog.querySelector('button[value="cancel"]').focus();
}

async function acceptHostKey(event) {
  event.preventDefault();
  const key = offeredKey;
  if (!key) return;
  $("hostkey-confirm").disabled = true;
  try {
    const done = await host.call("hostkey.accept", {
      host: key.host,
      port: key.port,
      fingerprint: key.fingerprint,
    });
    $("hostkey-dialog").close();
    detailsKeysFor = null;
    const n = done.resumed?.length ?? 0;
    announceLater(n === 1
      ? t("Clé acceptée ; 1 téléchargement relancé")
      : t("Clé acceptée ; {0} téléchargements relancés", n));
    loadHostKeys();
  } catch (e) {
    $("hostkey-error").hidden = false;
    speak($("hostkey-error"), refused(e));
  } finally {
    enableAgain("hostkey-confirm");
  }
}

/// Clés acceptées, dans la rubrique « Identifiants de sites » des Options.
let hostKeys = [];

async function loadHostKeys() {
  $("hostkeys-error").hidden = true;
  try {
    hostKeys = (await host.call("hostkey.list")).items ?? [];
  } catch (e) {
    hostKeys = [];
    $("hostkeys-error").textContent = refused(e);
    $("hostkeys-error").hidden = false;
  }
  const list = $("hostkeys");
  const keep = list.value;
  list.replaceChildren(...hostKeys.map((key, i) => {
    const option = document.createElement("option");
    option.value = String(i);
    const server = joinListen(key.host, key.port);
    option.textContent = `${server} — ${key.algorithm} ${key.fingerprint}`;
    // L'empreinte dépasse souvent la largeur de la liste : entière au survol.
    option.title = option.textContent;
    return option;
  }));
  if (keep && Number(keep) < hostKeys.length) list.value = keep;
  list.hidden = !hostKeys.length;
  $("hostkeys-empty").hidden = hostKeys.length > 0;
  syncHostKeyButtons();
}

function syncHostKeyButtons() {
  describeChosen("hostkeys");
  $("hostkey-forget").disabled = !connected || !$("hostkeys").value;
}

async function forgetHostKey() {
  const key = hostKeys[Number($("hostkeys").value)];
  if (!key) return;
  let error = null;
  try {
    await host.call("hostkey.remove", { host: key.host, port: key.port });
  } catch (e) {
    error = e;
  }
  // Comme `deleteLogin` : liste relue, focus placé, puis le message.
  await loadHostKeys();
  (hostKeys.length ? $("hostkeys") : $("login-new")).focus();
  if (error) {
    $("hostkeys-error").hidden = false;
    speak($("hostkeys-error"), refused(error));
  } else {
    announceLater(t("Clé de {0} oubliée", key.host));
  }
}

// ---------- Règles de rangement (F-32, F-34, SPEC §7.21, étape 4c) ----------

/// Règles du moteur (`rules.list`), dans leur ordre. Une connexion à jeton les lit sans
/// leurs commandes et ne les écrit pas : ses boutons sont cachés (`data-needs="admin"`).
let rules = [];
/// Règle en cours de modification ; `null` : nouvelle.
let editingRule = null;

async function loadRules(select) {
  loadTidy();
  $("rules-error").hidden = true;
  try {
    rules = (await host.call("rules.list")).rules ?? [];
  } catch (e) {
    rules = [];
    $("rules-error").textContent = refused(e);
    $("rules-error").hidden = false;
  }
  renderRules(select);
}

// ---------- Rangement selon l'âge (SPEC §7.33, phase 11, étape 4, lot 3) ----------

let tidyCapable = false;
let tidySeq = 0;

/// Phrase d'un fichier rangé, à ranger ou laissé en place, avec sa raison.
function tidyText(file) {
  const s = tidySummary(file);
  if (!s) return "";
  const parts = [t(s.head, dateText(s.at, s.day ? dayFormat : dateFormat), s.place ?? "")];
  if (s.reason) {
    parts.push(s.error
      ? t(s.keepable ? "Repoussé : {0} ({1})." : "Raison : {0} ({1}).", t(s.reason), s.error)
      : t(s.keepable ? "Repoussé : {0}." : "Raison : {0}.", t(s.reason)));
  }
  return parts.join(" ");
}

/// Section « Rangement selon l'âge » des Propriétés : le fichier de la dernière fin, si une
/// règle le suit ou s'en est occupée.
function renderTidySection(task) {
  const file = detailsFull?.taskId === task.taskId ? detailsFull.tidy : null;
  $("d-tidy").hidden = !file;
  if (!file) return;
  const text = tidyText(file);
  $("d-tidy-rule").textContent = t("Règle : {0}.", file.ruleName || t("(sans nom)"));
  // Refait chaque seconde : écrit seulement s'il change.
  if ($("d-tidy-text").textContent !== text) $("d-tidy-text").textContent = text;
  $("d-tidy-keep").hidden = !tidySummary(file).keepable;
  $("d-tidy-keep").disabled = !connected;
}

/// Relit la tâche montrée, même finie (sa révision n'a pas changé).
async function rereadDetails() {
  if (detailsFull) detailsFull.stateRev = -1;
  await refreshDetails();
}

/// « Garder ce fichier » : la règle ne s'en occupera plus.
async function keepDetailsFile() {
  const taskId = detailsTask;
  if (!taskId) return;
  $("d-tidy-keep").disabled = true;
  const result = await act("tidy.keep", { taskId });
  if (detailsTask !== taskId) return;
  await rereadDetails();
  if (detailsTask !== taskId) return;
  if (result && !result.kept) showError(t("Trop tard : ce fichier n'est plus suivi, ou son rangement a commencé."));
  // Le bouton a disparu : le focus passe à la phrase, qui dit le résultat.
  if (result && $("d-tidy-keep").hidden) $("d-tidy-text").focus();
}

/// « Derniers rangements » sous la liste des règles (`tidy.list`) ; un moteur plus ancien, ou
/// qui n'a rien à ranger, n'a pas la section.
async function loadTidy() {
  const seq = ++tidySeq;
  if (!tidyCapable || !connected) {
    $("tidy-box").hidden = true;
    return;
  }
  let listed;
  try {
    listed = await host.call("tidy.list", {});
  } catch {
    return; // La liste des règles dit déjà le refus ou la panne.
  }
  if (seq !== tidySeq) return;
  const recent = listed.recent ?? [];
  const waiting = (listed.waiting ?? []).filter((f) => f.dueAt != null);
  $("tidy-box").hidden = !recent.length && !waiting.length;
  $("tidy-waiting").textContent = !waiting.length
    ? t("Aucun fichier à ranger.")
    : t("{0} fichier(s) à ranger, le premier à partir du {1}.", waiting.length, dateText(waiting[0].dueAt, dayFormat));
  fillLines($("tidy-recent"), recent.slice(0, TIDY_SHOWN).map((f) =>
    t("{0} (règle « {1} ») — {2}", f.name ?? "", f.ruleName || t("(sans nom)"), tidyText(f))));
  $("tidy-recent").hidden = !recent.length;
  $("tidy-more").textContent = recent.length > TIDY_SHOWN
    ? t("{0} autre(s) ces 30 derniers jours : « auro tidy » les montre tous.", recent.length - TIDY_SHOWN)
    : "";
}

/// Un passage est fini (`tidy.done`) : dit, et ce qui est ouvert est relu. La notification du
/// système vient de l'application (`notice.rs`).
function onTidyDone(report) {
  if (tidyWorthTelling(report)) {
    const parts = [];
    if (report.moved) parts.push(t("{0} déplacé(s)", report.moved));
    if (report.trashed) parts.push(t("{0} à la corbeille", report.trashed));
    if (report.refused) parts.push(t("{0} refusé(s) par la corbeille", report.refused));
    announceLater(t("Rangement selon l'âge : {0}.", parts.join(", ")));
  }
  if ($("details").open) rereadDetails();
  if ($("settings").open) loadTidy();
  refreshHistoryFiles();
}

/// Bibliothèque ouverte pendant un passage : l'emplacement et la présence des fichiers montrés
/// sont relus, sans toucher à la place dans la liste, au focus, ni aux tags et à la note en
/// cours de frappe (essai du 2026-12-29).
async function refreshHistoryFiles() {
  if (!$("history-dialog").open || !connected || !historyItems.length) return;
  const seq = historySeq;
  let page;
  try {
    page = await host.call("history.list", { ...historyParams(), limit: Math.min(1000, Math.max(HISTORY_PAGE, historyItems.length)) });
  } catch {
    return; // Connexion perdue : la prochaine ouverture relira.
  }
  if (seq !== historySeq || !$("history-dialog").open) return;
  const fresh = new Map((page.items ?? []).map((h) => [h.historyId, h]));
  let changed = false;
  for (const entry of historyItems) {
    const now = fresh.get(entry.historyId);
    if (!now || (now.finalPath === entry.finalPath && now.present === entry.present && now.trashed?.at === entry.trashed?.at)) continue;
    entry.finalPath = now.finalPath;
    entry.present = now.present;
    entry.trashed = now.trashed;
    changed = true;
  }
  if (!changed) return;
  const picks = () => [...$("h-table").querySelectorAll("button.pick")];
  const focused = document.activeElement;
  const at = picks().indexOf(focused);
  const typed = [$("hd-tags").value, $("hd-note").value];
  renderHistory();
  [$("hd-tags").value, $("hd-note").value] = typed;
  // La ligne refaite, ou un bouton devenu gris (« Ouvrir ») : le focus ne se perd pas.
  if (at >= 0) picks()[at]?.focus();
  else if (focused?.disabled) picks().find((b) => b.getAttribute("aria-pressed") === "true")?.focus();
}

/// Une ligne du résumé « si… alors… » d'une règle.
function ruleText(rule) {
  const { when, then } = ruleSummary(rule);
  const kind = (k) => t(CATEGORY_LABELS[k] ?? k);
  const parts = {
    // Une extension se lit avec son point : « type Archives, .bin ».
    type: (v) => t("type {0}", v.map((x) => (CATEGORY_LABELS[x] ? kind(x) : `.${x}`)).join(", ")),
    domain: (v) => t("site {0}", v.join(", ")),
    url: (v) => t("adresse ~ {0}", v),
    name: (v) => t("nom ~ {0}", v),
    folder: (v) => t("dossier {0}", v),
    rename: (v) => t("nom {0}", v),
    extract: (trash) => (trash ? t("extraire l'archive, puis la mettre à la corbeille") : t("extraire l'archive")),
    command: (v) => t("commande {0}", v),
    hasCommand: () => t("une commande de fin"),
    age: (a) => (a.action === "trash"
      ? t(a.days === 1 ? "après {0} jour, mettre à la corbeille" : "après {0} jours, mettre à la corbeille", a.days)
      : t(a.days === 1 ? "après {0} jour, déplacer vers {1}" : "après {0} jours, déplacer vers {1}", a.days, a.folder)),
  };
  const say = (list) => list.map(([k, v]) => parts[k](v)).join(" ; ");
  const ifPart = when.length ? say(when) : t("toute tâche");
  const thenPart = then.length ? say(then) : t("rien");
  return t("Si {0}, alors {1}.", ifPart, thenPart);
}

function renderRules(select) {
  const list = $("rules");
  const keep = select ?? list.value;
  list.replaceChildren(...rules.map((rule, i) => {
    const option = document.createElement("option");
    option.value = rule.ruleId;
    const name = rule.name || t("(sans nom)");
    option.textContent = rule.enabled
      ? `${i + 1}. ${name}`
      : t("{0}. {1} (désactivée)", i + 1, name);
    return option;
  }));
  if (rules.some((r) => r.ruleId === keep)) list.value = keep;
  else if (rules.length) list.selectedIndex = 0;
  list.hidden = !rules.length;
  $("rules-empty").hidden = rules.length > 0;
  syncRuleButtons();
}

function chosenRuleIndex() {
  return rules.findIndex((r) => r.ruleId === $("rules").value);
}

function syncRuleButtons() {
  describeChosen("rules");
  const i = chosenRuleIndex();
  const rule = rules[i];
  $("rule-summary").textContent = rule ? ruleText(rule) : "";
  $("rule-new").disabled = !connected;
  for (const id of ["rule-edit", "rule-delete", "rule-toggle"]) $(id).disabled = !connected || !rule;
  $("rule-up").disabled = !connected || i <= 0;
  $("rule-down").disabled = !connected || i < 0 || i >= rules.length - 1;
  $("rule-toggle").textContent = rule && !rule.enabled ? t("Activer") : t("Désactiver");
}

/// Enregistre toute la liste (`rules.set`), puis la relit ; `select` : la règle à garder
/// choisie (ou le rang d'une règle nouvelle).
async function saveRules(list, select) {
  const saved = (await host.call("rules.set", { rules: list.map(ruleForSet) })).rules ?? [];
  rules = saved;
  // Une règle changée peut déplacer le jour prévu, ou ne plus rien suivre.
  loadTidy();
  const id = typeof select === "number" ? saved[select]?.ruleId : select;
  renderRules(id);
}

function openRule(rule) {
  editingRule = rule?.ruleId ?? null;
  const m = rule?.match ?? {};
  const a = rule?.actions ?? {};
  $("rule-name").value = rule?.name ?? "";
  $("rule-enabled").checked = rule?.enabled ?? true;
  // Refaites à chaque ouverture : la langue a pu changer.
  renderRuleCategories();
  for (const box of $("rule-categories").querySelectorAll("input")) {
    box.checked = (m.categories ?? []).includes(box.value);
  }
  $("rule-extensions").value = (m.extensions ?? []).join(", ");
  $("rule-domains").value = (m.domains ?? []).join(", ");
  $("rule-url-regex").value = m.urlRegex ?? "";
  $("rule-name-regex").value = m.nameRegex ?? "";
  $("rule-folder").value = a.folder ?? "";
  $("rule-rename").value = a.rename ?? "";
  $("rule-program").value = a.command?.program ?? "";
  $("rule-args").value = (a.command?.args ?? []).join("\n");
  $("rule-timeout").value = a.command?.timeoutS ?? "";
  $("rule-extract").checked = Boolean(a.extract);
  $("rule-trash").checked = a.extract?.trash === true;
  $("rule-trash").disabled = !a.extract;
  $("rule-age").checked = Boolean(a.age);
  $("rule-age-days").value = a.age?.days ?? 30;
  $("rule-age-action").value = a.age?.action ?? "move";
  $("rule-age-folder").value = a.age?.folder ?? "";
  syncRuleAge();
  $("rule-error").hidden = true;
  const dialog = $("rule-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("rule-name").focus();
}

/// Les champs du rangement ne valent qu'avec sa case ; le dossier, que pour un déplacement.
function syncRuleAge() {
  const on = $("rule-age").checked;
  for (const id of ["rule-age-days", "rule-age-action", "rule-age-folder", "rule-age-folder-pick"]) $(id).disabled = !on;
  $("rule-age-folder-row").hidden = $("rule-age-action").value === "trash";
}

async function saveRule() {
  const fields = {
    ruleId: editingRule,
    name: $("rule-name").value,
    enabled: $("rule-enabled").checked,
    categories: [...$("rule-categories").querySelectorAll("input:checked")].map((b) => b.value),
    extensions: $("rule-extensions").value,
    domains: $("rule-domains").value,
    urlRegex: $("rule-url-regex").value,
    nameRegex: $("rule-name-regex").value,
    folder: $("rule-folder").value,
    rename: $("rule-rename").value,
    program: $("rule-program").value,
    args: $("rule-args").value,
    timeout: $("rule-timeout").value,
    extract: $("rule-extract").checked,
    trash: $("rule-trash").checked,
    age: $("rule-age").checked,
    ageDays: $("rule-age-days").value,
    ageAction: $("rule-age-action").value,
    ageFolder: $("rule-age-folder").value,
  };
  const rule = ruleFromFields(fields);
  const at = rules.findIndex((r) => r.ruleId === editingRule);
  const list = at >= 0 ? rules.map((r, i) => (i === at ? rule : r)) : [...rules, rule];
  $("rule-save").disabled = true;
  try {
    await saveRules(list, at >= 0 ? editingRule : list.length - 1);
    $("rule-dialog").close();
    announceLater(t("Règle enregistrée"));
    $("rules").focus();
  } catch (e) {
    // Le moteur dit quel champ il refuse (`rules[0] : actions.folder : …`) : le message
    // sans ce chemin, et le curseur dans le champ.
    const { field, text } = ruleError(e?.message ?? String(e));
    if (field) {
      fieldError($(field), text, $("rule-error"));
      $(field).focus();
    } else {
      clearFieldErrors($("rule-dialog"));
      $("rule-error").hidden = false;
      speak($("rule-error"), text);
      $("rule-save").disabled = false;
      $("rule-save").focus();
    }
  } finally {
    $("rule-save").disabled = false;
  }
}

/// Change la liste (ordre, activation, retrait) et l'enregistre ; un refus la relit.
async function changeRules(list, select, message) {
  $("rules-error").hidden = true;
  try {
    await saveRules(list, select);
    if (message) announceLater(message);
  } catch (e) {
    $("rules-error").textContent = refused(e);
    $("rules-error").hidden = false;
    await loadRules();
  }
}

async function moveChosenRule(delta) {
  const i = chosenRuleIndex();
  if (i < 0) return;
  const id = rules[i].ruleId;
  await changeRules(moveRule(rules, i, delta), id, t("Règle déplacée au rang {0}", i + delta + 1));
  $("rules").focus();
}

async function toggleChosenRule() {
  const i = chosenRuleIndex();
  if (i < 0) return;
  const on = !rules[i].enabled;
  const list = rules.map((r, j) => (j === i ? { ...r, enabled: on } : r));
  await changeRules(list, rules[i].ruleId, on ? t("Règle activée") : t("Règle désactivée"));
}

async function deleteChosenRule() {
  const i = chosenRuleIndex();
  if (i < 0) return;
  const name = rules[i].name || t("(sans nom)");
  const list = rules.filter((_, j) => j !== i);
  await changeRules(list, list[Math.min(i, list.length - 1)]?.ruleId, t("Règle {0} supprimée", name));
  (rules.length ? $("rules") : $("rule-new")).focus();
}

/// Cases des types de fichier de la boîte d'une règle, dans l'ordre de l'arborescence.
function renderRuleCategories() {
  $("rule-categories").replaceChildren(...CATEGORIES.map((cat) => checkLabel(t(CATEGORY_LABELS[cat]), { value: cat })));
}

/// Une case et son texte (`label.check`), pour les listes à cocher des boîtes : fichiers d'un
/// Metalink, liens d'un plugin, sous-titres, types d'une règle (audit W21). `chosen` et `key` :
/// la case suit l'appartenance de `key` à l'ensemble `chosen`, et le tient à jour.
function checkLabel(text, { value, path = false, title, chosen, key, mark } = {}) {
  const label = document.createElement("label");
  label.className = "check";
  const box = document.createElement("input");
  box.type = "checkbox";
  if (value !== undefined) box.value = value;
  if (chosen) {
    box.checked = chosen.has(key);
    box.addEventListener("change", () => {
      if (box.checked) chosen.add(key);
      else chosen.delete(key);
    });
  }
  const span = document.createElement("span");
  if (path) span.className = "path";
  if (title) span.title = title;
  span.textContent = text;
  label.append(box, span);
  // Marque lue avec le nom de la case (« Déjà téléchargé », SPEC §7.29) ; `title` : le détail.
  if (mark) {
    const badge = document.createElement("span");
    badge.className = "mark";
    badge.textContent = mark.text;
    if (mark.title) badge.title = mark.title;
    label.append(" ", badge);
  }
  return label;
}

// ---------- Plugins d'hébergeurs (SPEC §7.20, étape 4c) ----------

/// Plugins installés (`plugin.list`), lus à l'ouverture des Options et après chaque changement.
let plugins = [];
/// Fichier lu et vérifié par le moteur (`plugin.inspect`), en attente de l'accord :
/// `{name, data, inspected}`.
let pendingPlugin = null;

async function loadPlugins(select) {
  $("plugins-error").hidden = true;
  try {
    plugins = (await host.call("plugin.list")).plugins ?? [];
  } catch (e) {
    plugins = [];
    $("plugins-error").textContent = refused(e);
    $("plugins-error").hidden = false;
  }
  renderPlugins(select);
}

const pluginLabel = (p) => p.enabled ? t("{0} {1}", p.name, p.version) : t("{0} {1} (désactivé)", p.name, p.version);

function renderPlugins(select) {
  const list = $("plugins");
  const keep = select ?? list.value;
  list.replaceChildren(...plugins.map((p) => {
    const option = document.createElement("option");
    option.value = p.pluginId;
    option.textContent = pluginLabel(p);
    return option;
  }));
  if (plugins.some((p) => p.pluginId === keep)) list.value = keep;
  else if (plugins.length) list.value = plugins[0].pluginId;
  list.hidden = !plugins.length;
  $("plugins-empty").hidden = plugins.length > 0;
  describeChosen("plugins");
  const chosen = plugins.find((p) => p.pluginId === list.value);
  $("plugin-facts").hidden = !chosen;
  if (chosen) {
    $("pf-sites").textContent = chosen.sites.join(", ");
    $("pf-fetch").textContent = chosen.fetch.join(", ");
    $("pf-author").textContent = chosen.author ?? "";
    $("pf-author-row").hidden = !chosen.author;
    $("pf-description").textContent = chosen.description ?? "";
    $("pf-description-row").hidden = !chosen.description;
    $("pf-digest").textContent = chosen.digest;
    $("pf-installed").textContent = dateFormat.format(new Date(chosen.installedAt));
  }
  $("plugin-install").disabled = !connected;
  $("plugin-toggle").disabled = !connected || !chosen;
  $("plugin-remove").disabled = !connected || !chosen;
  $("plugin-toggle").textContent = chosen && !chosen.enabled ? t("Activer") : t("Désactiver");
}

/// Choix d'un fichier `.wasm`, lu par le moteur sans être installé, puis montré pour accord.
async function pickPlugin() {
  $("plugins-error").hidden = true;
  let file;
  try {
    const path = await host.pickPlugin();
    if (!path) return;
    file = await host.readPlugin(path);
  } catch (e) {
    $("plugins-error").textContent = refused(e);
    $("plugins-error").hidden = false;
    return;
  }
  let inspected;
  try {
    inspected = await host.call("plugin.inspect", { data: file.data });
  } catch (e) {
    $("plugins-error").textContent = t("{0} : {1}", file.name, e?.message ?? String(e));
    $("plugins-error").hidden = false;
    return;
  }
  pendingPlugin = { name: file.name, data: file.data, inspected };
  const fill = (id, text) => {
    $(id).textContent = text ?? "";
    const row = $(`${id}-row`);
    if (row) row.hidden = !text;
  };
  fill("pi-file", file.name);
  fill("pi-name", inspected.name);
  fill("pi-id", inspected.pluginId);
  fill("pi-version", inspected.version);
  fill("pi-author", inspected.author);
  fill("pi-description", inspected.description);
  fill("pi-sites", inspected.sites.join(", "));
  fill("pi-fetch", inspected.fetch.join(", "));
  fill("pi-size", bytes(inspected.size, lang, t));
  fill("pi-digest", inspected.digest);
  // Même identifiant : une mise à jour, que l'utilisateur voit comme telle.
  const installed = plugins.find((p) => p.pluginId === inspected.pluginId);
  $("pi-replace").textContent = !installed
    ? ""
    : installed.digest === inspected.digest
      ? t("Ce plugin est déjà installé, identique.")
      : t("Remplace la version {0} installée ; ses permissions sont celles montrées ici.", installed.version);
  $("pi-replace").hidden = !installed;
  $("plugin-error").hidden = true;
  const dialog = $("plugin-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("plugin-accept").focus();
}

/// Installe le fichier montré, sur l'empreinte que l'utilisateur vient d'accepter.
async function installPlugin() {
  if (!pendingPlugin) return;
  $("plugin-accept").disabled = true;
  try {
    const row = await host.call("plugin.install", {
      data: pendingPlugin.data,
      digest: pendingPlugin.inspected.digest,
    });
    $("plugin-dialog").close();
    announceLater(t("Plugin {0} installé", row.name));
    await loadPlugins(row.pluginId);
    $("plugins").focus();
  } catch (e) {
    $("plugin-error").hidden = false;
    speak($("plugin-error"), e?.message ?? String(e));
  } finally {
    enableAgain("plugin-accept");
  }
}

async function togglePlugin() {
  const chosen = plugins.find((p) => p.pluginId === $("plugins").value);
  if (!chosen) return;
  try {
    await host.call("plugin.enable", { pluginId: chosen.pluginId, enabled: !chosen.enabled });
    announceLater(chosen.enabled ? t("Plugin {0} désactivé", chosen.name) : t("Plugin {0} activé", chosen.name));
  } catch (e) {
    $("plugins-error").textContent = refused(e);
    $("plugins-error").hidden = false;
  }
  await loadPlugins(chosen.pluginId);
  $("plugin-toggle").focus();
}

async function removePlugin() {
  const chosen = plugins.find((p) => p.pluginId === $("plugins").value);
  if (!chosen) return;
  try {
    await host.call("plugin.remove", { pluginId: chosen.pluginId });
    announceLater(t("Plugin {0} retiré", chosen.name));
  } catch (e) {
    $("plugins-error").textContent = refused(e);
    $("plugins-error").hidden = false;
  }
  await loadPlugins();
  (plugins.length ? $("plugins") : $("plugin-install")).focus();
}

// ---------- Accès à distance (SPEC §7.19, étape 3d) ----------

/// État de l'écoute (`remote.status`) et jetons (`token.list`), lus à l'ouverture de la
/// rubrique et après chaque changement.
let remoteStatus = null;
let remoteTokens = [];
/// Une attente que l'écoute suive les réglages est en cours.
let remoteSettling = false;
/// Jeton de l'appareil qu'on vient d'ajouter, montré une fois puis oublié.
let deviceToken = null;

const SCOPE_LABELS = { read: "Regarder seulement", add: "Ajouter seulement", control: "Tout piloter" };

function remoteFailed(e) {
  $("r-error").textContent = refused(e);
  $("r-error").hidden = false;
}

async function loadRemote() {
  $("r-error").hidden = true;
  try {
    remoteStatus = await host.call("remote.status");
    remoteTokens = (await host.call("token.list")).tokens ?? [];
  } catch (e) {
    remoteFailed(e);
  }
  renderRemote();
}

function remoteStateText(status) {
  if (!status) return "";
  if (!status.enabled) return t("Accès coupé.");
  if (status.listening) return t("Ouvert. Adresses de la page : {0}", (status.urls ?? []).join(", "));
  if (status.error) return t("Activé, mais fermé : {0}", status.error);
  return t("Ouverture…");
}

function renderRemote() {
  const status = remoteStatus;
  const listen = splitListen(store.settings["remote.listen"]) ?? { host: "127.0.0.1", port: 7380 };
  $("r-enabled").checked = store.settings["remote.enabled"] === true;
  const options = [new Option(t("Cet ordinateur seulement ({0})", "127.0.0.1"), "127.0.0.1")];
  for (const choice of status?.addresses ?? []) {
    options.push(new Option(`${choice.interface} — ${choice.address}`, choice.address));
  }
  // Une adresse réglée ailleurs (CLI) ou d'une interface absente reste visible.
  if (!options.some((o) => o.value === listen.host)) {
    const all = listen.host === "0.0.0.0" || listen.host === "::";
    options.push(new Option(all ? t("Toutes les interfaces ({0})", listen.host) : t("{0} (absente)", listen.host), listen.host));
  }
  $("r-address").replaceChildren(...options);
  $("r-address").value = listen.host;
  if (document.activeElement !== $("r-port")) $("r-port").value = String(listen.port);
  const state = $("r-state");
  state.textContent = remoteStateText(status);
  state.classList.toggle("warn", Boolean(status?.enabled && !status.listening && status.error));
  const cert = status?.certificate;
  $("r-cert-box").hidden = !cert;
  if (cert) {
    $("r-cert-kind").textContent = cert.generated ? t("fabriqué par AuroDownloader") : t("fourni");
    $("r-fingerprint").textContent = cert.fingerprint;
    $("r-expires").textContent = longDateFormat.format(new Date(cert.expiresAt));
    $("r-cert-note").hidden = !cert.generated;
  }
  $("r-cert-generated").hidden = !store.settings["remote.tlsCert"];
  const list = $("r-tokens");
  const keep = list.value;
  list.replaceChildren(...remoteTokens.map((token) => {
    const used = token.lastUsedAt
      ? t("utilisé le {0}", dateFormat.format(new Date(token.lastUsedAt)))
      : t("jamais utilisé");
    return new Option(`${token.name} — ${t(SCOPE_LABELS[token.scope] ?? token.scope)} — ${used}`, token.id);
  }));
  if (remoteTokens.some((token) => token.id === keep)) list.value = keep;
  list.hidden = !remoteTokens.length;
  $("r-tokens-empty").hidden = remoteTokens.length > 0;
  for (const id of ["r-enabled", "r-address", "r-port", "r-refresh", "r-cert-provide", "r-cert-generated", "r-token-new"]) {
    $(id).disabled = !connected;
  }
  $("r-token-revoke").disabled = !connected || !list.value;
  describeChosen("r-tokens");
}

/// Attend que l'écoute suive les réglages enregistrés (au plus 5 s), en montrant l'état.
async function settleRemote() {
  if (remoteSettling) return;
  remoteSettling = true;
  try {
    for (let i = 0; i < 50; i++) {
      remoteStatus = await host.call("remote.status");
      renderRemote();
      if (remoteSettled(remoteStatus, store.settings)) break;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  } catch (e) {
    remoteFailed(e);
  } finally {
    remoteSettling = false;
  }
}

async function changeRemote(values, done) {
  $("r-error").hidden = true;
  try {
    await setSettings(values);
    if (done) announceLater(done);
  } catch (e) {
    remoteFailed(e);
  }
  renderRemote();
  await settleRemote();
}

function changeListen() {
  const port = Number($("r-port").value);
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    $("r-port").reportValidity();
    return;
  }
  const listen = joinListen($("r-address").value, port);
  if (listen !== store.settings["remote.listen"]) changeRemote({ "remote.listen": listen });
}

function openCertDialog() {
  $("cert-file").value = store.settings["remote.tlsCert"] ?? "";
  $("cert-key").value = store.settings["remote.tlsKey"] ?? "";
  $("cert-error").hidden = true;
  const dialog = $("cert-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("cert-file").focus();
}

/// Fichier de clé privée SSH des identifiants (SFTP) : choisi par l'hôte, le moteur le relit.
async function pickKey() {
  const path = await host.pickKey?.().catch(() => null);
  if (path) {
    $("login-key").value = path;
    $("login-password").required = false;
  }
  $("login-key").focus();
}

async function pickPem(field) {
  const path = await host.pickPem().catch(() => null);
  if (path) $(field).value = path;
  $(field).focus();
}

async function saveCert() {
  $("cert-save").disabled = true;
  try {
    await setSettings({ "remote.tlsCert": $("cert-file").value.trim(), "remote.tlsKey": $("cert-key").value.trim() });
    $("cert-dialog").close();
    await settleRemote();
    $("r-cert-provide").focus();
  } catch (e) {
    $("cert-error").hidden = false;
    speak($("cert-error"), e?.message ?? String(e));
  } finally {
    enableAgain("cert-save");
  }
}

async function revokeDevice() {
  const token = remoteTokens.find((x) => x.id === $("r-tokens").value);
  if (!token) return;
  try {
    await host.call("token.revoke", { tokenId: token.id });
    announceLater(t("Appareil « {0} » retiré : ses sessions sont fermées", token.name));
  } catch (e) {
    remoteFailed(e);
  }
  await loadRemote();
  (remoteTokens.length ? $("r-tokens") : $("r-token-new")).focus();
}

function openDevice() {
  forgetDevice();
  $("device-ask").hidden = false;
  $("device-show").hidden = true;
  $("device-create").hidden = false;
  $("device-cancel").hidden = false;
  $("device-done").hidden = true;
  $("device-name").value = "";
  $("device-scope").value = "control";
  $("device-error").hidden = true;
  const dialog = $("device-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  $("device-name").focus();
}

/// Le jeton ne reste pas dans la page une fois la boîte fermée.
function forgetDevice() {
  deviceToken = null;
  $("device-token").value = "";
  $("device-qr").replaceChildren();
  $("device-url").replaceChildren();
}

async function createDevice() {
  $("device-create").disabled = true;
  try {
    const made = await host.call("token.create", {
      name: $("device-name").value.trim(),
      scope: $("device-scope").value,
    });
    deviceToken = made.token;
    $("device-token").value = made.token;
    // L'écoute peut avoir changé depuis l'ouverture de la rubrique.
    remoteStatus = await host.call("remote.status").catch(() => remoteStatus);
    // Accès pas encore ouvert : l'adresse qu'aura la page, d'après les réglages.
    const urls = qrUrls(remoteStatus?.listening
      ? remoteStatus.urls
      : plannedUrls(store.settings, remoteStatus?.addresses));
    $("device-url").replaceChildren(...urls.map((url) => new Option(url, url)));
    $("device-url-field").hidden = urls.length < 2;
    $("device-ask").hidden = true;
    $("device-show").hidden = false;
    $("device-create").hidden = true;
    $("device-cancel").hidden = true;
    $("device-done").hidden = false;
    await drawDeviceQr();
    $("device-done").focus();
    announceLater(t("Appareil « {0} » ajouté", made.name));
    loadRemote();
  } catch (e) {
    $("device-error").hidden = false;
    speak($("device-error"), e?.message ?? String(e));
  } finally {
    enableAgain("device-create");
  }
}

async function drawDeviceQr() {
  const url = $("device-url").value;
  const box = $("device-qr");
  box.replaceChildren();
  const local = $("device-local");
  const notes = [];
  if (!remoteStatus?.listening) {
    notes.push(t("L'accès n'est pas encore ouvert : ce code servira dès que la case « Piloter les téléchargements depuis un autre appareil » sera cochée."));
  }
  if (!url || isLoopbackUrl(url)) {
    notes.push(t("L'écoute est réservée à cet ordinateur : choisissez une adresse du réseau local pour qu'un téléphone puisse joindre la page."));
  }
  local.textContent = notes.join(" ");
  local.hidden = !notes.length;
  box.hidden = !url;
  $("device-qr-note").hidden = !url;
  if (!url || !deviceToken) return;
  try {
    box.append(qrSvg(await host.qrCode(pageLink(url, deviceToken))));
  } catch (e) {
    $("device-error").textContent = e?.message ?? String(e);
    $("device-error").hidden = false;
  }
}

/// Le QR code dessiné en SVG, noir sur blanc, avec sa marge.
function qrSvg({ width, modules }) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  const size = width + 8;
  svg.setAttribute("viewBox", `0 0 ${size} ${size}`);
  svg.setAttribute("shape-rendering", "crispEdges");
  svg.setAttribute("aria-hidden", "true");
  const background = document.createElementNS(NS, "rect");
  background.setAttribute("width", String(size));
  background.setAttribute("height", String(size));
  background.setAttribute("fill", "#fff");
  const dark = document.createElementNS(NS, "path");
  dark.setAttribute("d", qrPath(width, modules));
  dark.setAttribute("fill", "#000");
  svg.append(background, dark);
  return svg;
}

async function copyDeviceToken() {
  const field = $("device-token");
  try {
    await navigator.clipboard.writeText(field.value);
    announce(t("Jeton copié"));
  } catch {
    field.focus();
    field.select();
  }
}

// ---------- Export et import des réglages (phase 9, SPEC §7.27, étape 7, lot 2) ----------

const IMPORT_KIND_LABELS = {
  setting: "Réglage",
  proxy: "Proxy",
  scan: "Antivirus",
  schedule: "Plage horaire",
  queue: "File",
  rule: "Règle",
  project: "Projet",
  notify: "Notification",
  login: "Identifiants",
  hostKey: "Clé SSH",
  entry: "Bibliothèque",
};

const IMPORT_ACTION_LABELS = {
  add: "Ajout",
  replace: "Remplacement",
  skip: "Écarté",
  failed: "Refusé",
};

/// Raisons d'un élément écarté et avertissements (codes de `settings.import`), comme la CLI.
const IMPORT_NOTE_LABELS = {
  INVALID: "valeur refusée",
  NOT_IMPORTED: "jamais importé",
  UNKNOWN_SETTING: "réglage inconnu de cette version",
  DIR_MISSING: "dossier absent de cette machine",
  PATH_OTHER_SYSTEM: "chemin d'un autre système",
  PATH_MISSING: "chemin absent de cette machine",
  PASSWORD_NEEDED: "mot de passe à saisir",
  TOKEN_NEEDED: "jeton à saisir",
  KEY_DIFFERENT: "une autre clé est déjà acceptée pour ce serveur",
  NOTE_KEPT: "note de cette machine gardée",
  KEEP_DAYS_SHORTER: "conservation plus courte qu'ici : à régler à la main (la bibliothèque serait abrégée)",
  PLAIN_NOT_IMPORTED: "envoi en clair non importé",
  COMMAND_DISABLED: "commande de fin désactivée, à revoir",
  TRASH_DISABLED: "mise à la corbeille non importée, à cocher à la main",
  AGE_NOT_IMPORTED: "rangement selon l'âge non importé, à régler à la main",
  ANTIVIRUS_DISABLED: "analyse de chaque fichier désactivée, à revoir",
  END_ACTION_DISABLED: "désactivée (veille ou extinction), à revoir",
  NOTIFY_DISABLED: "désactivée, à revoir avant de l'activer",
  PAUSED: "en pause, à reprendre dans « Projets »",
  QUEUE_MISSING: "file absente : file principale",
  SCHEDULE_MISSING: "plage absente : sans plage",
};

const IMPORT_GROUP_LABELS = {
  engine: "Réglages du moteur, plages horaires et files",
  rules: "Règles de rangement et projets",
  accounts: "Notifications, identifiants de sites et clés SSH",
  library: "Tags et notes de la bibliothèque",
};

const SYSTEM_NAMES = { windows: "Windows", linux: "Linux", macos: "macOS", android: "Android" };

const importNote = (code) => (IMPORT_NOTE_LABELS[code] ? t(IMPORT_NOTE_LABELS[code]) : code ?? "");

/// Fichier choisi et montré dans « Importer des réglages » : `{ name, document, preview,
/// done }` (`done` : le résultat, une fois importé).
let pendingImport = null;
/// Secrets à saisir après le dernier import (`{ toEnter, items }`), listés dans Options ›
/// Général jusqu'à ce qu'ils soient saisis, ou la liste effacée ; jamais gardés ailleurs.
let importSecrets = null;
/// Secrets montrés dans la liste, dans l'ordre de ses boutons.
let shownSecrets = [];

function openExport() {
  if (!connected) return;
  for (const box of document.querySelectorAll('input[name="ex-group"]')) box.checked = true;
  $("ex-error").hidden = true;
  const dialog = $("export-dialog");
  dialog.returnValue = "";
  dialog.showModal();
}

/// « Enregistrer… » : `settings.export` des groupes cochés, puis le fichier choisi dans la
/// boîte d'enregistrement du système ; la boîte ne se ferme qu'une fois le fichier écrit.
async function saveExport() {
  const groups = [...document.querySelectorAll('input[name="ex-group"]:checked')].map((box) => box.value);
  if (!groups.length) {
    $("ex-error").hidden = false;
    speak($("ex-error"), t("Cochez au moins un groupe."));
    return;
  }
  $("ex-error").hidden = true;
  $("ex-save").disabled = true;
  try {
    const exported = await host.call("settings.export", { groups });
    const path = await host.saveSettings(settingsFileName(), `${JSON.stringify(exported.document, null, 2)}\n`);
    if (!path) return;
    $("export-dialog").close();
    announceLater(t("Réglages exportés dans {0}", path));
  } catch (e) {
    $("ex-error").hidden = false;
    speak($("ex-error"), refused(e));
  } finally {
    enableAgain("ex-save");
  }
}

function settingsFileError(text) {
  $("settings-file-error").hidden = false;
  // Dit à part : la fenêtre revient à peine de la boîte de choix du système.
  sayStatus("settings-file-error", text);
}

function importRefusal(e) {
  return e?.code === "IMPORT_UNSUPPORTED"
    ? t("Ce fichier vient d'une version plus récente d'AuroDownloader : mettez d'abord l'application à jour.")
    : refused(e);
}

/// Origine du fichier : son nom, la date de l'export, le système et la version.
function importSourceText(name, doc) {
  const parts = [name];
  if (Number.isFinite(doc.exportedAt)) parts.push(t("exporté le {0}", dateText(doc.exportedAt)));
  const system = SYSTEM_NAMES[doc.platform] ?? (typeof doc.platform === "string" ? doc.platform : null);
  if (system) parts.push(t("depuis {0}", system));
  if (typeof doc.appVersion === "string") parts.push(t("version {0}", doc.appVersion));
  return parts.join(", ");
}

/// « Importer des réglages… » : un fichier choisi, lu, puis son aperçu (`settings.import`
/// sans `apply` : rien n'est écrit) montré dans la boîte.
async function pickImport() {
  $("settings-file-error").hidden = true;
  let file;
  try {
    const path = await host.pickSettings();
    if (!path) return;
    file = await host.readSettings(path);
  } catch (e) {
    settingsFileError(refused(e));
    return;
  }
  const read = readSettingsDocument(file.text);
  if (read.error) {
    settingsFileError(t("{0} : {1}", file.name, t(read.error)));
    return;
  }
  let preview;
  try {
    preview = await host.call("settings.import", { document: read.document });
  } catch (e) {
    settingsFileError(t("{0} : {1}", file.name, importRefusal(e)));
    return;
  }
  pendingImport = { name: file.name, document: read.document, preview, done: null };
  const present = settingsGroupsOf(read.document);
  for (const group of SETTINGS_GROUPS) {
    const box = $(`im-group-${group}`);
    box.checked = present.includes(group);
    box.disabled = false;
    $(`im-group-${group}-row`).hidden = !present.includes(group);
  }
  $("im-source").textContent = importSourceText(file.name, read.document);
  $("im-list-title").textContent = t("Ce qui changera");
  $("im-error").hidden = true;
  $("im-status").textContent = "";
  $("im-apply").hidden = false;
  $("im-close").textContent = t("Annuler");
  renderImport();
  const dialog = $("import-dialog");
  dialog.returnValue = "";
  dialog.showModal();
  ($("im-apply").disabled ? $("im-close") : $("im-apply")).focus();
}

function chosenImportGroups() {
  return SETTINGS_GROUPS.filter((group) => !$(`im-group-${group}-row`).hidden && $(`im-group-${group}`).checked);
}

/// Un élément de l'aperçu ou du résultat, en clair ; le programme d'une commande à part.
function importRow(row) {
  const li = document.createElement("li");
  const kind = t(IMPORT_KIND_LABELS[row.kind] ?? row.kind);
  const name = row.name || t("(sans nom)");
  const label = row.kind === "proxy" || row.kind === "scan" ? kind
    : row.kind === "setting" ? t("{0} {1}", kind, name)
      : t("{0} « {1} »", kind, name);
  let text = t("{0} — {1}", t(IMPORT_ACTION_LABELS[row.action] ?? row.action), label);
  const changes = row.changes ?? [];
  if (row.action === "replace" && row.kind === "setting" && changes[0]) {
    text = t("{0} : {1} → {2}", text, plainValue(changes[0].from, t("aucun")), plainValue(changes[0].to, t("aucun")));
  } else if (row.action === "replace" && changes.length) {
    text = t("{0} ({1})", text, changes.map((c) => c.field).join(", "));
  }
  const notes = row.action === "skip"
    ? [row.detail ? t("{0} : {1}", importNote(row.reason), row.detail) : importNote(row.reason)]
    : row.action === "failed"
      ? [row.detail ?? row.reason ?? ""]
      : (row.warnings ?? []).map(importNote);
  const said = notes.filter(Boolean).join(" ; ");
  li.textContent = said ? t("{0} ; {1}", text, said) : text;
  if (row.action === "failed") li.className = "failed";
  if (row.program) {
    const program = document.createElement("span");
    program.className = "program";
    program.textContent = t("programme : {0}", row.program);
    li.append(program);
  }
  // Les valeurs, et pas seulement les noms des champs (audit de la phase 9, P2).
  const details = importDetails(row);
  if (details.length) {
    const list = document.createElement("ul");
    list.className = "details";
    list.append(...details.map((d) => {
      const item = document.createElement("li");
      const label = t(IMPORT_FIELD_LABELS[d.field] ?? d.field);
      const shown = (value) =>
        d.field === "actions.extract" ? t(extractValue(value)) : detailValue(value, t("aucun"));
      item.textContent = "from" in d
        ? t("{0} : {1} → {2}", label, shown(d.from), shown(d.to))
        : t("{0} : {1}", label, shown(d.to));
      return item;
    }));
    li.append(list);
  }
  return li;
}

/// Un secret à saisir, en clair.
function toEnterText(entry) {
  switch (entry.kind) {
    case "proxyPassword": return t("Mot de passe du proxy");
    case "virustotalKey": return t("Clé VirusTotal");
    case "notifyToken": return t("Jeton de la destination « {0} »", entry.name);
    case "login": return entry.keyPath
      ? t("Identifiants de {0} sur {1}, clé {2}", entry.username, entry.site, entry.keyPath)
      : t("Mot de passe de {0} sur {1}", entry.username, entry.site);
    default: return entry.kind;
  }
}

/// Aperçu (ou résultat) par groupe coché, compte des changements de chaque groupe, secrets
/// à saisir ; « Importer » seulement s'il y a quelque chose à écrire.
function renderImport() {
  if (!pendingImport) return;
  const result = pendingImport.done ?? pendingImport.preview;
  const groups = importGroups(result);
  const chosen = new Set(chosenImportGroups());
  for (const group of SETTINGS_GROUPS) {
    const found = groups.find((g) => g.group === group);
    $(`im-group-${group}-count`).textContent = pendingImport.done && !chosen.has(group) ? t("(non importé)")
      : !found ? t("(rien)")
      : found.changes ? t("({0} changement(s))", found.changes) : t("(aucun changement)");
  }
  const shown = groups.filter((g) => pendingImport.done || chosen.has(g.group));
  const sections = shown.map((g) => {
    const section = document.createElement("section");
    const title = document.createElement("h4");
    title.textContent = t(IMPORT_GROUP_LABELS[g.group]);
    const list = document.createElement("ul");
    list.append(...g.rows.map(importRow));
    if (g.same) {
      const same = document.createElement("li");
      same.className = "same";
      same.textContent = t("{0} élément(s) identique(s), laissé(s) tel(s) quel(s)", g.same);
      list.append(same);
    }
    section.append(title, list);
    return section;
  });
  if (!sections.length) {
    const empty = document.createElement("p");
    empty.textContent = t("Rien à importer : ce fichier ne change rien à cette machine.");
    sections.push(empty);
  }
  $("im-list").replaceChildren(...sections);
  const toEnter = (result.toEnter ?? []).filter((entry) => pendingImport.done || chosen.has(toEnterGroup(entry)));
  $("im-enter").replaceChildren(...toEnter.map((entry) => {
    const li = document.createElement("li");
    li.textContent = toEnterText(entry);
    return li;
  }));
  $("im-enter-box").hidden = !toEnter.length;
  if (!pendingImport.done) {
    const changes = shown.reduce((n, g) => n + g.changes, 0);
    $("im-apply").disabled = !connected || !changes;
  }
}

/// « Importer » : les groupes cochés, élément par élément ; le résultat remplace l'aperçu,
/// la boîte reste ouverte pour le lire.
async function applyImport() {
  if (!pendingImport || pendingImport.done) return;
  const groups = chosenImportGroups();
  if (!groups.length) return;
  $("im-apply").disabled = true;
  $("im-error").hidden = true;
  let done;
  try {
    done = await host.call("settings.import", { document: pendingImport.document, groups, apply: true });
  } catch (e) {
    $("im-error").hidden = false;
    speak($("im-error"), importRefusal(e));
    enableAgain("im-apply");
    return;
  }
  pendingImport.done = done;
  for (const group of SETTINGS_GROUPS) $(`im-group-${group}`).disabled = true;
  $("im-list-title").textContent = t("Ce qui a changé");
  $("im-close").textContent = t("Fermer");
  renderImport();
  $("im-close").focus();
  $("im-apply").hidden = true;
  const count = (action) => done.items.filter((item) => item.action === action).length;
  const failed = count("failed");
  sayStatus("im-status", failed
    ? t("Import terminé : {0} ajout(s), {1} remplacement(s), {2} refusé(s).", count("add"), count("replace"), failed)
    : t("Import terminé : {0} ajout(s), {1} remplacement(s).", count("add"), count("replace")));
  if (done.toEnter?.length) importSecrets = { toEnter: done.toEnter, items: done.items };
  // Les listes des Options (les réglages, files, plages et projets arrivent par les
  // notifications du moteur).
  if (connected && caps.admin) {
    loadLogins();
    loadHostKeys();
    loadNotify();
    loadScan();
    loadProxy();
  }
  if (connected) loadRules();
  renderSettingsEnter();
}

/// Secrets encore à saisir après le dernier import, avec un bouton pour chacun (Options ›
/// Général) ; la liste disparaît quand tout est saisi.
function renderSettingsEnter() {
  shownSecrets = importSecrets
    ? pendingSecrets(importSecrets.toEnter, { logins, targets: notifyTargets, proxy: proxyView, scan: scanSettings })
    : [];
  const list = $("settings-enter");
  const focused = list.contains(document.activeElement);
  list.replaceChildren(...shownSecrets.map((entry, index) => {
    const li = document.createElement("li");
    const text = toEnterText(entry);
    li.textContent = text;
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.secret = String(index);
    button.textContent = t("Saisir…");
    button.setAttribute("aria-label", t("Saisir : {0}", text));
    button.disabled = !connected;
    li.append(button);
    return li;
  }));
  $("settings-enter-box").hidden = !shownSecrets.length;
  if (focused && !list.contains(document.activeElement)) {
    (list.querySelector("button") ?? $("settings-import")).focus();
  }
}

/// « Saisir… » : la rubrique du secret, et la boîte qui le prend quand il y en a une (site et
/// nom d'utilisateur préremplis) ; à sa fermeture, le focus revient dans cette rubrique.
function enterSecret(event) {
  const button = event.target.closest("button[data-secret]");
  const entry = button ? shownSecrets[Number(button.dataset.secret)] : null;
  if (!entry) return;
  switch (entry.kind) {
    case "proxyPassword":
      selectTab($("tab-connection"));
      ($("proxy-password").disabled ? $("proxy-manual") : $("proxy-password")).focus();
      break;
    case "virustotalKey":
      selectTab($("tab-scan"));
      $("scan-vt-key").focus();
      break;
    case "notifyToken": {
      selectTab($("tab-notify"));
      const target = notifyTargets.find((x) => x.name === entry.name);
      if (target) renderNotify(target.targetId);
      (notifyTargets.length ? $("notify-targets") : $("notify-new")).focus();
      // Écartée sans son jeton (Gotify) : à créer, avec ce que le fichier en disait.
      const item = importSecrets?.items.find((i) => i.kind === "notify" && i.name === entry.name);
      openNotify(target ?? { ...(item?.value ?? { name: entry.name }), enabled: false });
      $("notify-token").focus();
      break;
    }
    case "login":
      selectTab($("tab-logins"));
      (logins.length ? $("logins") : $("login-new")).focus();
      openLogin({ site: entry.site, username: entry.username, allowPlain: entry.allowPlain, keyPath: entry.keyPath }, true);
      break;
    default:
  }
}

// ---------- Options ----------

function selectTab(tab, focus = false) {
  for (const other of document.querySelectorAll('#settings [role="tab"]')) {
    const on = other === tab;
    other.setAttribute("aria-selected", String(on));
    other.tabIndex = on ? 0 : -1;
    $(other.getAttribute("aria-controls")).hidden = !on;
  }
  if (focus) tab.focus();
}

function onTabKey(event) {
  if (event.altKey) return;
  const tabs = [...document.querySelectorAll('#settings [role="tab"]')];
  const at = tabs.indexOf(event.target);
  const go = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: tabs.length - 1 }[event.key];
  if (go === undefined) return;
  event.preventDefault();
  selectTab(tabs[(go + tabs.length) % tabs.length], true);
}

function applyInfo(next) {
  info = next;
  lang = info.lang;
  t = translator(lang);
  dateFormat = new Intl.DateTimeFormat(lang, { dateStyle: "short", timeStyle: "short" });
  dayFormat = new Intl.DateTimeFormat(lang, { dateStyle: "short" });
  longDateFormat = new Intl.DateTimeFormat(lang, { dateStyle: "full", timeStyle: "short" });
  executables = new Set(info.executableExtensions);
  caps.extensions = info.extensions === true && typeof host.openExtensions === "function";
  // Sous Linux, pas d'animation : la page y est dessinée sans composition (style.css).
  document.documentElement.dataset.platform = info.platform;
  translatePage();
  renderBrowsers();
  speak($("browsers-status"), "");
  renderDest();
  $("pref-lang").value = info.prefs.lang;
  $("pref-tray").checked = info.prefs.closeToTray && info.tray;
  $("pref-tray").disabled = !info.tray;
  $("pref-no-tray").hidden = info.tray || !caps.app;
  // Absente d'un ancien fichier de préférences : activée, comme le défaut de l'application.
  $("pref-show-on-add").checked = info.prefs.showOnAdd !== false;
  $("pref-show-on-start").checked = info.prefs.showOnStart !== false;
  // Presse-papiers (F-30) : seulement avec un hôte qui sait le lire (pas l'interface distante).
  $("pref-clipboard").checked = info.prefs.watchClipboard === true;
  $("pref-clipboard-row").hidden = !host.watchesClipboard;
  $("pref-clipboard-note").hidden = !host.watchesClipboard;
  renderClipboardWarning();
  $("pref-autostart").checked = info.autostart;
  renderUpdates();
  $("grid").setAttribute("aria-label", t("Téléchargements : {0}", viewLabel(view)));
  renderAbout();
  renderLimit();
  renderTorrentSettings();
  renderAddTorrents();
  renderTools();
  renderPlanning();
  renderAll();
}

// Option du presse-papiers cochée alors que le système n'en affichera pas les notifications
// (Windows) : averti sous la case, relu à chaque ouverture des Options.
async function renderClipboardWarning() {
  let blocked = false;
  if (host.notificationsBlocked && $("pref-clipboard").checked) {
    try {
      blocked = await host.notificationsBlocked();
    } catch {
      blocked = false;
    }
  }
  $("pref-clipboard-off").hidden = !blocked;
}

function renderAbout() {
  if (info) $("about").textContent = t("AuroDownloader {0}, moteur {1}", info.version, engineVersion || "?");
}

function translatePage() {
  document.documentElement.lang = lang;
  document.title = t("AuroDownloader");
  for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
  for (const el of document.querySelectorAll("[data-i18n-label]")) el.setAttribute("aria-label", t(el.dataset.i18nLabel));
  for (const el of document.querySelectorAll("[data-i18n-title]")) el.title = t(el.dataset.i18nTitle);
  for (const el of document.querySelectorAll("[data-i18n-placeholder]")) el.placeholder = t(el.dataset.i18nPlaceholder);
}

async function savePrefs(change) {
  try {
    applyInfo(await host.savePrefs({ ...info.prefs, ...change }));
  } catch (e) {
    showError(refused(e));
  }
}

/// Change le dossier des téléchargements du moteur ; le moteur l'annonce
/// (`settings.updated`), la réponse le donne aussitôt.
async function chooseFolder(save) {
  const current = store.settings["downloads.dir"] ?? "";
  const folder = await host.pickFolder(current).catch(() => null);
  if (folder) {
    try {
      await setSettings({ "downloads.dir": folder });
      renderDest();
    } catch (e) {
      showError(refused(e));
    }
  }
  if (save) $(save).focus();
}

// ---------- Démarrage ----------

function wire() {
  $("tb-add").addEventListener("click", openAdd);
  if (host.logout) $("tb-logout").addEventListener("click", () => host.logout());
  $("tb-video").addEventListener("click", openVideo);
  // Analyse de liens (étape 2b).
  $("tb-links").addEventListener("click", openLinks);
  $("l-scan").addEventListener("click", scanSource);
  $("l-source").addEventListener("keydown", (event) => {
    // Ctrl+Entrée analyse ; Entrée seule passe à la ligne (texte de plusieurs adresses).
    if (event.key === "Enter" && event.ctrlKey) {
      event.preventDefault();
      scanSource();
    }
  });
  $("l-import").addEventListener("click", importLinks);
  for (const id of ["l-ext", "l-min", "l-max", "l-regex", "l-all"]) {
    $(id).addEventListener(id === "l-all" ? "change" : "input", () => {
      if (id === "l-ext") syncTemplate();
      renderLinkList();
      // Effet du filtre, une fois la frappe finie (sans liens, ou filtre illisible : rien).
      if (scanLinks.length && $("l-count").textContent) announceLater($("l-count").textContent);
      else clearTimeout(laterTimer);
      probeSizes();
    });
  }
  // Exploration d'un site (étape A2).
  $("l-template").addEventListener("change", applyTemplate);
  $("l-depth").addEventListener("input", syncTemplate);
  $("l-stop").addEventListener("click", stopCrawl);
  $("l-site").addEventListener("change", syncSiteChoice);
  $("l-check-all").addEventListener("click", () => checkShownLinks(true));
  $("l-check-none").addEventListener("click", () => checkShownLinks(false));
  $("l-links").addEventListener("change", (event) => {
    const url = event.target.dataset?.url;
    if (!url) return;
    if (event.target.checked) linkUnchecked.delete(url);
    else linkUnchecked.add(url);
    renderLinkCount();
  });
  $("links-form").addEventListener("submit", (event) => {
    const value = event.submitter?.value;
    if (value !== "start" && value !== "later") return;
    // Ajoutés d'abord ; la boîte ne se ferme que si tout est ajouté.
    event.preventDefault();
    addLinks(value);
  });
  $("links-dialog").addEventListener("close", closeLinks);
  // Projets (étape C3).
  $("tb-projects").addEventListener("click", openProjects);
  $("l-project").addEventListener("click", () => enterProjectMode(null));
  $("l-p-back").addEventListener("click", () => {
    leaveProjectMode();
    $("l-project").focus();
  });
  $("l-p-save").addEventListener("click", saveProject);
  // Entrée dans le nom enregistre (sinon le premier bouton du formulaire, « Annuler »).
  $("l-p-name").addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    saveProject();
  });
  for (const prefix of ["l-p", "fd"]) {
    for (const mode of ["manual", "at", "interval"]) {
      $(`${prefix}-${mode}`).addEventListener("change", () => syncRunSchedule(prefix));
    }
  }
  $("l-watch").addEventListener("click", () => enterProjectMode(null, { watch: true }));
  $("l-site").addEventListener("change", () => {
    $("l-p-new-only").disabled = siteChosen();
  });
  $("pj-table").addEventListener("click", projectAction);
  $("pj-new").addEventListener("click", () => editProject(null));
  $("pj-feed").addEventListener("click", () => openFeed(null));
  $("fd-save").addEventListener("click", saveFeed);
  $("fd-take").addEventListener("change", renderFeedTake);
  $("fd-tools-install").addEventListener("click", () => installTools(false));
  // Entrée dans un champ enregistre (sinon le premier bouton du formulaire, « Annuler »).
  $("feed-form").addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.target.tagName !== "INPUT") return;
    event.preventDefault();
    saveFeed();
  });
  $("feed-dialog").addEventListener("close", closeFeed);
  $("projects-dialog").addEventListener("close", () => {
    if (!$("links-dialog").open) $("tb-projects").focus();
  });
  $("v-probe").addEventListener("click", probeVideo);
  $("v-page").addEventListener("keydown", (event) => {
    // Entrée analyse la page, au lieu d'actionner le premier bouton du formulaire.
    if (event.key === "Enter") {
      event.preventDefault();
      probeVideo();
    }
  });
  $("v-tools-install").addEventListener("click", () => {
    probeAfterInstall = true;
    installTools(false);
  });
  $("v-formats").addEventListener("change", (event) => {
    if (event.target.name === "v-format") chooseExactFormat(event.target.value);
  });
  $("v-list-items").addEventListener("change", renderVideoListCount);
  $("v-list-all").addEventListener("click", () => checkListVideos(true));
  $("v-list-none").addEventListener("click", () => checkListVideos(false));
  $("video-form").addEventListener("submit", (event) => {
    const value = event.submitter?.value;
    if (value !== "start" && value !== "later") return;
    // Ajoutée d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    addVideo(value);
  });
  $("video-dialog").addEventListener("close", () => {
    if ($("video-dialog").returnValue === "added") resetVideo();
    closeVideo();
  });
  $("m-install").addEventListener("click", () => installTools(false));
  $("m-reinstall").addEventListener("click", () => installTools(true));
  $("pref-ytdlp-update").addEventListener("change", async (e) => {
    await saveSetting("media.autoUpdate", e.target.checked,
      e.target.checked ? t("yt-dlp se mettra à jour de lui-même") : t("yt-dlp ne se mettra plus à jour de lui-même"),
      renderTools);
  });
  $("tb-resume").addEventListener("click", () => resume(selectedTasks()));
  $("tb-pause").addEventListener("click", () => pause(selectedTasks()));
  $("tb-resume-all").addEventListener("click", () => resume([...store.tasks.values()]));
  $("tb-pause-all").addEventListener("click", () => pause([...store.tasks.values()]));
  $("tb-remove").addEventListener("click", openRemove);
  $("tb-clear").addEventListener("click", clearFinished);
  $("tb-properties").addEventListener("click", () => cursor && openDetails(cursor));
  $("tb-schedule").addEventListener("click", openSchedule);
  $("tb-history").addEventListener("click", openHistory);
  $("pref-preallocate").addEventListener("change", savePreallocate);
  // Proxy (F-07).
  for (const mode of ["system", "none", "manual"]) $(`proxy-${mode}`).addEventListener("change", syncProxyFields);
  $("proxy-apply").addEventListener("click", saveProxy);
  // Journaux et diagnostic (N-12).
  $("pref-logs-level").addEventListener("change", saveLogsLevel);
  $("diagnostic-export").addEventListener("click", openDiagnostic);
  $("diagnostic-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistré d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveDiagnostic();
  });
  $("diagnostic-dialog").addEventListener("close", () => { pendingDiagnostic = null; });
  $("pref-neighbor").addEventListener("change", saveNeighbor);
  $("h-query").addEventListener("input", () => {
    // Recherche pendant la frappe, une fois la saisie posée.
    clearTimeout(historyTimer);
    historyTimer = setTimeout(() => loadHistory(true), 250);
  });
  $("h-query").addEventListener("keydown", (event) => {
    // Sans cela, Entrée actionnerait le premier bouton du formulaire, qui ferme.
    if (event.key === "Enter") {
      event.preventDefault();
      clearTimeout(historyTimer);
      loadHistory(true);
    }
  });
  // Filtres de la bibliothèque : relus aussitôt, le site après la frappe.
  for (const id of ["h-type", "h-size", "h-date", "h-state", "h-dups"]) {
    $(id).addEventListener("change", () => loadHistory(true));
  }
  $("hd-trash").addEventListener("click", openTrash);
  $("history-trash-dialog").addEventListener("close", closeTrash);
  $("hd-remove").addEventListener("click", openRemoveHistory);
  $("history-remove-dialog").addEventListener("close", closeRemoveHistory);
  $("h-site").addEventListener("input", () => {
    clearTimeout(historyTimer);
    historyTimer = setTimeout(() => loadHistory(true), 250);
  });
  for (const id of ["h-site", "hd-tags"]) {
    $(id).addEventListener("keydown", (event) => {
      if (event.key === "Enter") event.preventDefault();
    });
  }
  for (const [id, action] of [["hd-open", "open"], ["hd-reveal", "reveal"], ["hd-open-page", "page"],
    ["hd-copy", "copy"], ["hd-redo", "redo"], ["hd-locate", "locate"], ["hd-save", "save"],
    ["hd-scan-run", "scan"], ["hd-vt", "virustotal"], ["hd-vt-open", "vt-open"]]) {
    $(id).addEventListener("click", () => historyAction(action));
  }
  $("h-more").addEventListener("click", () => loadHistory(false));
  $("h-export").addEventListener("click", exportHistory);
  $("h-stats").addEventListener("click", openStats);
  $("h-clear").addEventListener("click", openClearHistory);
  $("history-clear-dialog").addEventListener("close", closeClearHistory);
  $("history-dialog").addEventListener("close", () => {
    clearTimeout(historyTimer);
    historySeq++;
    const back = historyReturn?.isConnected && !historyReturn.hidden ? historyReturn : $("tb-history");
    historyReturn = null;
    back.focus();
    // Tags, notes ou effacement ont pu changer ce que la recherche y trouve.
    renderSearchStatus();
  });
  $("sch-queue").addEventListener("change", (e) => fillSchedule(e.target.value));
  $("sch-enabled").addEventListener("change", syncScheduleForm);
  $("sch-add-window").addEventListener("click", () => {
    const item = windowRow(NEW_WINDOW);
    $("sch-windows").append(item);
    item.querySelector("input").focus();
  });
  $("schedule-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistrée d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveSchedule();
  });
  $("schedule-dialog").addEventListener("close", () => {
    scheduleQueue = null;
    $("tb-schedule").focus();
  });
  $("end-action-cancel").addEventListener("click", cancelEndAction);
  $("tb-settings").addEventListener("click", () => openSettings());
  // Boîtes déplaçables par leur titre, ou par Alt+flèches (2026-11-26).
  makeDialogsMovable();
  // Menu « Aide » (2026-11-26) : guide, raccourcis clavier, À propos.
  const helpMenu = $("help-menu");
  $("tb-help").addEventListener("click", () => (helpMenu.hidden ? openHelpMenu() : closeHelpMenu()));
  $("tb-help").addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      openHelpMenu(event.key === "ArrowUp");
    }
  });
  helpMenu.addEventListener("keydown", onHelpMenuKey);
  helpMenu.addEventListener("click", (event) => {
    const item = event.target.closest("[data-help]");
    if (item) runHelp(item.dataset.help);
  });
  document.addEventListener("pointerdown", (event) => {
    if (!helpMenu.hidden && !helpMenu.contains(event.target) && !$("tb-help").contains(event.target)) {
      closeHelpMenu(false);
    }
  });
  addEventListener("blur", () => closeHelpMenu(false));
  addEventListener("resize", () => closeHelpMenu(false));
  // Accès à distance (étape 3d).
  $("r-enabled").addEventListener("change", (e) => changeRemote(
    { "remote.enabled": e.target.checked },
    e.target.checked ? t("Accès à distance ouvert") : t("Accès à distance coupé"),
  ));
  $("r-address").addEventListener("change", changeListen);
  $("r-port").addEventListener("change", changeListen);
  $("r-refresh").addEventListener("click", loadRemote);
  $("r-cert-provide").addEventListener("click", openCertDialog);
  $("r-cert-generated").addEventListener("click", () => changeRemote(
    { "remote.tlsCert": null, "remote.tlsKey": null },
    t("Certificat d'AuroDownloader rétabli"),
  ));
  $("cert-file-pick").addEventListener("click", () => pickPem("cert-file"));
  $("cert-key-pick").addEventListener("click", () => pickPem("cert-key"));
  $("cert-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    event.preventDefault();
    saveCert();
  });
  $("r-tokens").addEventListener("change", renderRemote);
  $("r-token-new").addEventListener("click", openDevice);
  $("r-token-revoke").addEventListener("click", revokeDevice);
  $("device-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "create") return;
    event.preventDefault();
    createDevice();
  });
  $("device-url").addEventListener("change", drawDeviceQr);
  $("device-copy").addEventListener("click", copyDeviceToken);
  $("device-dialog").addEventListener("close", () => {
    forgetDevice();
    $("r-token-new").focus();
  });
  // Export et import des réglages (SPEC §7.27).
  $("settings-export").addEventListener("click", openExport);
  $("export-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistré d'abord ; la boîte ne se ferme qu'une fois le fichier écrit.
    event.preventDefault();
    saveExport();
  });
  $("settings-import").addEventListener("click", pickImport);
  for (const box of document.querySelectorAll('input[name="im-group"]')) box.addEventListener("change", renderImport);
  $("import-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "import") return;
    // Importé d'abord ; la boîte reste ouverte sur le résultat.
    event.preventDefault();
    applyImport();
  });
  // Le document lu ne reste pas dans la page ; les secrets à saisir restent listés.
  $("import-dialog").addEventListener("close", () => { pendingImport = null; });
  $("settings-enter").addEventListener("click", enterSecret);
  $("settings-enter-clear").addEventListener("click", () => {
    importSecrets = null;
    renderSettingsEnter();
    $("settings-import").focus();
  });
  // Plugins (étape 4c).
  $("plugins").addEventListener("change", () => renderPlugins());
  $("plugin-install").addEventListener("click", pickPlugin);
  $("plugin-toggle").addEventListener("click", togglePlugin);
  $("plugin-remove").addEventListener("click", removePlugin);
  $("plugin-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "install") return;
    // Installé d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    installPlugin();
  });
  // Le fichier lu ne reste pas dans la page ; la boîte rend elle-même le focus au bouton.
  $("plugin-dialog").addEventListener("close", () => { pendingPlugin = null; });
  // Règles de rangement (SPEC §7.21).
  $("rules").addEventListener("change", () => {
    syncRuleButtons();
    // Le résumé de la règle choisie, une fois les flèches lâchées.
    announceLater($("rule-summary").textContent);
  });
  $("rules").addEventListener("dblclick", () => {
    const rule = rules[chosenRuleIndex()];
    if (rule && caps.admin) openRule(rule);
  });
  $("rule-new").addEventListener("click", () => openRule(null));
  $("rule-edit").addEventListener("click", () => {
    const rule = rules[chosenRuleIndex()];
    if (rule) openRule(rule);
  });
  $("rule-up").addEventListener("click", () => moveChosenRule(-1));
  $("rule-down").addEventListener("click", () => moveChosenRule(1));
  $("rule-toggle").addEventListener("click", toggleChosenRule);
  $("rule-delete").addEventListener("click", deleteChosenRule);
  // La corbeille ne vaut qu'avec l'extraction.
  $("rule-extract").addEventListener("change", () => {
    $("rule-trash").disabled = !$("rule-extract").checked;
  });
  $("rule-folder-pick").addEventListener("click", async () => {
    const folder = await host.pickFolder($("rule-folder").value || undefined).catch(() => null);
    if (folder) $("rule-folder").value = folder;
  });
  $("rule-age").addEventListener("change", syncRuleAge);
  $("rule-age-action").addEventListener("change", syncRuleAge);
  $("rule-age-folder-pick").addEventListener("click", async () => {
    const folder = await host.pickFolder($("rule-age-folder").value || undefined).catch(() => null);
    if (folder) $("rule-age-folder").value = folder;
  });
  $("rule-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistrée d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveRule();
  });
  $("rule-dialog").addEventListener("close", () => { editingRule = null; });
  $("logins").addEventListener("change", syncLoginButtons);
  $("logins").addEventListener("dblclick", () => {
    const login = logins.find((l) => l.loginId === $("logins").value);
    if (login) openLogin(login);
  });
  $("login-new").addEventListener("click", () => openLogin(null));
  $("login-edit").addEventListener("click", () => {
    const login = logins.find((l) => l.loginId === $("logins").value);
    if (login) openLogin(login);
  });
  $("login-delete").addEventListener("click", deleteLogin);
  $("login-key-pick").addEventListener("click", pickKey);
  $("login-key").addEventListener("input", () => {
    $("login-password").required = !editingLogin && !$("login-key").value.trim();
  });
  $("notify-targets").addEventListener("change", () => {
    syncNotifyButtons();
    // Le résumé de la destination choisie, une fois les flèches lâchées.
    announceLater($("notify-summary").textContent);
  });
  $("notify-targets").addEventListener("dblclick", () => {
    const target = chosenNotify();
    if (target) openNotify(target);
  });
  $("notify-new").addEventListener("click", () => openNotify(null));
  $("notify-edit").addEventListener("click", () => {
    const target = chosenNotify();
    if (target) openNotify(target);
  });
  $("notify-test").addEventListener("click", testNotify);
  $("notify-delete").addEventListener("click", deleteNotify);
  $("notify-kind").addEventListener("change", syncNotifyKind);
  $("notify-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistrée d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveNotify();
  });
  $("notify-dialog").addEventListener("close", () => {
    // Le jeton ne reste pas dans la page.
    $("notify-token").value = "";
    editingNotify = null;
  });
  $("hostkeys").addEventListener("change", syncHostKeyButtons);
  $("hostkey-forget").addEventListener("click", forgetHostKey);
  $("d-hostkey-accept").addEventListener("click", offerHostKey);
  $("d-duplicate-go").addEventListener("click", async () => {
    const task = store.tasks.get(detailsTask);
    if (!task) return;
    try {
      await host.call("task.resume", { taskIds: [task.taskId] });
      announce(t("« {0} » sera téléchargé", taskName(task)));
    } catch (e) {
      showError(refused(e));
    }
  });
  $("d-duplicate-show").addEventListener("click", () => {
    const task = store.tasks.get(detailsTask);
    $("details").close();
    // Le focus sur sa ligne d'abord : la bibliothèque le lui rendra.
    if (task) rows.get(task.taskId)?.focus();
    openHistory(task ? searchPhrase(taskFileName(task)) : "");
  });
  $("hostkey-dialog").querySelector("form").addEventListener("submit", (event) => {
    if (event.submitter?.value === "accept") acceptHostKey(event);
  });
  $("hostkey-dialog").addEventListener("close", () => { offeredKey = null; });
  $("login-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistrés d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveLogin();
  });
  $("login-dialog").addEventListener("close", () => {
    // Le mot de passe ne reste pas dans la page.
    $("login-password").value = "";
    editingLogin = null;
  });

  body.addEventListener("click", onGridClick);
  body.addEventListener("dblclick", (event) => {
    const row = rowOf(event);
    if (row) openDetails(row.dataset.taskId);
  });
  body.addEventListener("keydown", onGridKey);
  body.addEventListener("contextmenu", (event) => {
    const row = rowOf(event);
    if (!row) return;
    event.preventDefault();
    const id = row.dataset.taskId;
    if (!selected.has(id)) moveTo(id);
    else {
      cursor = id;
      renderSelection();
      row.focus();
    }
    openMenu(event.clientX, event.clientY);
  });
  // Un clic dans le vide du tableau désélectionne.
  document.querySelector("main").addEventListener("click", (event) => {
    if (event.target.closest("tr, thead")) return;
    selected.clear();
    renderSelection();
  });
  // Le menu du navigateur n'a rien à faire ailleurs dans la page.
  document.addEventListener("contextmenu", (event) => {
    if (!event.target.closest("textarea, input")) event.preventDefault();
  });

  const menu = $("menu");
  menu.addEventListener("keydown", onMenuKey);
  menu.addEventListener("click", (event) => {
    const item = event.target.closest("[data-command]");
    if (item && !item.disabled) runCommand(item.dataset.command);
  });
  document.addEventListener("pointerdown", (event) => {
    if (!menu.hidden && !menu.contains(event.target)) closeMenu(false);
  });
  addEventListener("blur", () => closeMenu(false));
  addEventListener("resize", () => closeMenu(false));

  // « Démarrer » et « Télécharger plus tard » ajoutent, la boîte ouverte ; « Annuler » et
  // Échap la ferment.
  $("add-form").addEventListener("submit", (event) => {
    const choice = event.submitter?.value;
    if (choice !== "start" && choice !== "later") return;
    event.preventDefault();
    submitAdd(choice);
  });
  $("add-dialog").addEventListener("close", () => $("tb-add").focus());
  // Plugins des adresses saisies (étape 4c) : `plugin.match` seulement, sans requête aux sites.
  $("urls").addEventListener("input", schedulePluginMatch);
  $("urls").addEventListener("input", syncAddArchive);
  // Contenu d'une archive (SPEC 7.25, étape 5b) : avant le téléchargement, par-dessus « Ajouter ».
  $("add-archive").addEventListener("click", () => {
    const url = archiveAddress($("urls").value);
    if (url) openArchive({ url }, url, $("add-archive"));
  });
  $("d-scan-run").addEventListener("click", scanTask);
  $("d-scan-vt").addEventListener("click", virustotalTask);
  $("d-scan-vt-open").addEventListener("click", () => {
    if (detailsReport?.link) host.openPage(detailsReport.link).catch((e) => showError(refused(e)));
  });
  $("suspect-reveal").addEventListener("click", revealSuspect);
  $("suspect-dialog").addEventListener("close", () => {
    suspectFile = null;
    if (suspectReturn?.isConnected) suspectReturn.focus();
    suspectReturn = null;
  });
  $("scan-antivirus").addEventListener("change", syncScanForm);
  $("scan-save").addEventListener("click", saveScan);
  $("scan-test").addEventListener("click", testScan);
  $("scan-vt-save").addEventListener("click", () => saveVirustotalKey(false));
  $("scan-vt-remove").addEventListener("click", () => saveVirustotalKey(true));
  $("d-archive-show").addEventListener("click", () => {
    const task = store.tasks.get(detailsTask);
    if (task) openArchive({ taskId: task.taskId }, taskName(task), $("d-archive-show"));
  });
  $("hd-archive").addEventListener("click", () => {
    const entry = chosenEntry();
    if (entry) openArchive({ historyId: entry.historyId }, entry.finalPath ?? entry.displayName, $("hd-archive"));
  });
  $("ar-filter").addEventListener("input", () => {
    archiveView.filter = $("ar-filter").value;
    archiveView.shown = ARCHIVE_PAGE;
    renderArchiveRows();
  });
  $("ar-filter").addEventListener("keydown", (event) => {
    // Entrée fermerait la boîte (envoi implicite du formulaire).
    if (event.key === "Enter") event.preventDefault();
  });
  for (const th of $("ar-table").tHead.rows[0].cells) {
    th.firstElementChild.addEventListener("click", () => {
      const column = th.dataset.sort;
      archiveView.descending = archiveView.column === column ? !archiveView.descending : column !== "name";
      archiveView.column = column;
      renderArchiveHead();
      renderArchiveRows();
    });
  }
  $("ar-more").addEventListener("click", () => {
    archiveView.shown += ARCHIVE_PAGE;
    renderArchiveRows();
    if ($("ar-more").hidden) $("ar-box").focus();
  });
  $("archive-dialog").addEventListener("close", closeArchive);
  // Extraction d'une archive (phase 10, SPEC §7.28, lot 4).
  $("d-archive-extract").addEventListener("click", () => {
    const task = store.tasks.get(detailsTask);
    if (task) openExtract({ taskId: task.taskId }, taskName(task), { returnTo: $("d-archive-extract") });
  });
  $("d-tidy-keep").addEventListener("click", keepDetailsFile);
  $("d-extract-reveal").addEventListener("click", () => {
    const task = store.tasks.get(detailsTask);
    revealPath(task ? detailsExtraction(task)?.path : null);
  });
  $("hd-extract-reveal").addEventListener("click", () => revealPath(chosenEntry()?.extract?.path));
  $("hd-extract").addEventListener("click", () => {
    const entry = chosenEntry();
    if (entry) {
      openExtract({ historyId: entry.historyId }, entry.finalPath ?? entry.displayName,
        { torrent: entry.kind === "torrent", returnTo: $("hd-extract") });
    }
  });
  $("ar-extract").addEventListener("click", () => {
    const wanted = archiveView.extract;
    const back = archiveView.returnTo;
    if (!wanted) return;
    // Une boîte à la fois : la liste se ferme, l'extraction s'ouvre ; le focus reviendra d'où
    // la liste avait été ouverte.
    $("archive-dialog").close();
    openExtract(wanted.source, wanted.label, { torrent: wanted.torrent, returnTo: back });
  });
  $("xt-go").addEventListener("click", startExtract);
  $("xt-stop").addEventListener("click", stopExtract);
  // « Ouvrir le dossier » : le dossier extrait (ou le fichier) montré dans son dossier.
  $("xt-reveal").addEventListener("click", () => revealPath($("xt-path").textContent));
  $("xt-form").addEventListener("keydown", (event) => {
    // Entrée fermerait la boîte (envoi implicite du formulaire) : elle extrait.
    if (event.key !== "Enter" || event.target.tagName !== "INPUT") return;
    event.preventDefault();
    startExtract();
  });
  $("extract-dialog").addEventListener("close", closeExtract);
  $("urls").addEventListener("keydown", (event) => {
    // Entrée démarre ; Maj+Entrée passe à la ligne.
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      submitAdd("start");
    }
  });
  // Sans cela, Entrée dans un champ actionnerait le premier bouton du formulaire.
  $("add-checksum").addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitAdd("start");
    }
  });
  $("d-checksum-input").addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      applyChecksum();
    }
  });
  $("dest-change").addEventListener("click", () => chooseFolder("dest-change"));
  $("remove-dialog").addEventListener("close", closeRemove);
  $("restart-dialog").addEventListener("close", closeRestart);
  $("move-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    // Enregistré d'abord ; la boîte ne se ferme qu'en cas de succès.
    event.preventDefault();
    saveMove();
  });
  $("move-dir-change").addEventListener("click", chooseMoveDir);
  $("move-dialog").addEventListener("close", () => {
    moving = null;
    (cursor ? rows.get(cursor) : null)?.focus();
  });
  $("refresh-form").addEventListener("submit", (event) => {
    if (event.submitter?.value !== "save") return;
    event.preventDefault();
    saveRefresh();
  });
  $("refresh-open").addEventListener("click", openOriginPage);
  $("refresh-wait-cancel").addEventListener("click", cancelLinkWait);
  $("mismatch-dialog").addEventListener("close", closeMismatch);
  $("refresh-dialog").addEventListener("close", () => {
    refreshing = null;
    (cursor ? rows.get(cursor) : null)?.focus();
  });

  $("details").addEventListener("close", closeDetails);
  $("d-toggle").addEventListener("click", () => {
    const task = store.tasks.get(detailsTask);
    if (!task) return;
    if (canResume(task.state)) resume([task]);
    else pause([task]);
  });
  $("d-cancel").addEventListener("click", () => {
    // Une tâche annulée ne reprend jamais : son fichier partiel ne servirait plus.
    if (detailsTask) act("task.cancel", { taskIds: [detailsTask], deleteFiles: true });
  });
  $("d-open").addEventListener("click", () => detailsTask && withFile(detailsTask, openTask));
  $("d-reveal").addEventListener("click", () => detailsTask && withFile(detailsTask, host.revealFile));
  $("d-limit-apply").addEventListener("click", applyTaskLimit);
  $("d-checksum-apply").addEventListener("click", applyChecksum);
  $("d-mirror-add").addEventListener("click", addMirror);
  $("d-mirror-input").addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      addMirror();
    }
  });
  $("d-files-apply").addEventListener("click", applyFileChoice);
  $("d-files").addEventListener("change", (event) => {
    const box = event.target.closest("input[type=checkbox]");
    if (!box) return;
    fileChoice.set(Number(box.dataset.index), box.checked);
    box.closest("tr").classList.toggle("skipped", !box.checked);
    $("d-files-apply").disabled = !connected;
  });
  $("add-torrent-pick").addEventListener("click", pickTorrentFiles);
  $("pref-ratio").addEventListener("change", (e) => {
    const value = e.target.value === "none" ? null : Number(e.target.value);
    saveSetting("torrent.ratioLimit", value, t("Partage des torrents réglé"));
  });
  $("pref-seed-time").addEventListener("change", (e) => {
    const value = e.target.value === "none" ? null : Number(e.target.value);
    saveSetting("torrent.seedLimitS", value, t("Durée de partage réglée"));
  });
  $("pref-upload").addEventListener("change", changeUploadLimit);
  $("pref-upnp").addEventListener("change", (e) =>
    saveSetting("torrent.upnp", e.target.checked, e.target.checked ? t("UPnP activé") : t("UPnP désactivé")));
  $("pref-interface").addEventListener("change", (e) =>
    saveSetting("torrent.interface", e.target.value || null, t("Interface des torrents réglée")));
  $("pref-interface-refresh").addEventListener("click", loadInterfaces);
  $("pref-links").addEventListener("change", changeLinks);

  for (const tab of document.querySelectorAll('#settings [role="tab"]')) {
    tab.addEventListener("click", () => selectTab(tab));
    tab.addEventListener("keydown", onTabKey);
  }
  $("pref-dest-change").addEventListener("click", () => chooseFolder("pref-dest-change"));
  $("error-close").addEventListener("click", () => showError(""));
  $("limit").addEventListener("change", changeLimit);
  $("pref-limit").addEventListener("change", changeLimit);
  $("pref-lang").addEventListener("change", (e) => savePrefs({ lang: e.target.value }));
  $("pref-tray").addEventListener("change", (e) => savePrefs({ closeToTray: e.target.checked }));
  $("pref-show-on-add").addEventListener("change", (e) => savePrefs({ showOnAdd: e.target.checked }));
  $("pref-show-on-start").addEventListener("change", (e) => savePrefs({ showOnStart: e.target.checked }));
  // Mises à jour (étape 8b).
  $("pref-updates").addEventListener("change", (e) => savePrefs({ checkUpdates: e.target.checked }));
  $("update-check-now").addEventListener("click", checkUpdatesNow);
  $("open-extensions").addEventListener("click", () => host.openExtensions().catch((e) => showError(refused(e))));
  $("update-install").addEventListener("click", installUpdate);
  $("update-page").addEventListener("click", () => {
    if (proposedUpdate) host.updateOpenPage(proposedUpdate.version).catch((e) => showError(refused(e)));
  });
  $("update-notice").addEventListener("close", () => {
    const off = $("update-notice").returnValue === "off";
    savePrefs({ updateNoticeShown: true, checkUpdates: !off });
    $("tb-add").focus();
  });
  $("pref-clipboard").addEventListener("change", (e) => {
    savePrefs({ watchClipboard: e.target.checked });
    renderClipboardWarning();
  });
  $("pref-autostart").addEventListener("change", async (e) => {
    try {
      e.target.checked = await host.setAutostart(e.target.checked);
    } catch (err) {
      e.target.checked = !e.target.checked;
      showError(refused(err));
    }
  });
  $("stop-engine").addEventListener("click", () => host.quit(true));

  document.addEventListener("keydown", (event) => {
    const key = event.key.toLowerCase();
    if ((event.ctrlKey || event.metaKey) && !event.altKey && (key === "n" || key === "l")) {
      event.preventDefault();
      openAdd();
    }
    // Recherche (étape 8.3c) : celle de la liste, ou celle de la bibliothèque ouverte ; le
    // guide a la sienne (`guide-dialog`).
    if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && key === "f") {
      const open = document.querySelector("dialog[open]");
      if (open?.id === "guide-dialog") return;
      event.preventDefault();
      if (open?.id === "history-dialog") {
        $("h-query").focus();
        $("h-query").select();
      } else if (!open && !$("list-search").classList.contains("lacks")) {
        focusListSearch();
      }
    }
    // Guide de l'utilisateur (étape 9d), de partout.
    if (event.key === "F1" && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey) {
      event.preventDefault();
      openGuide();
    }
  });
  $("ls-query").addEventListener("input", (event) => searchList(event.target.value));
  $("ls-query").addEventListener("keydown", (event) => {
    if (event.key === "Escape" && event.target.value) {
      // Échap vide le champ (et ne ferme rien d'autre).
      event.preventDefault();
      event.target.value = "";
      searchList("");
    } else if (event.key === "Enter" || event.key === "ArrowDown") {
      // Vers la première ligne trouvée.
      const first = visibleIds()[0];
      if (!first) return;
      event.preventDefault();
      moveTo(first);
      // La ligne lue couvre le nombre à peine dit, ou pas encore : il se dit après elle.
      if (listSearchTimer || Date.now() - listSaidAt < 3000) {
        listSaid = "";
        searchStatusSoon();
      }
    }
  });
  $("ls-library").addEventListener("click", () => openHistory(listQuery.trim()));
  // « ? » : la rubrique de la syntaxe dans le guide, par-dessus la bibliothèque s'il le faut
  // (comme F1) ; le focus revient au bouton à sa fermeture.
  for (const id of ["ls-help", "h-help"]) {
    $(id).addEventListener("click", () => openGuide(GUIDE_SEARCH[lang === "en" ? "en" : "fr"]));
  }
  $("guide-open").addEventListener("click", openGuide);
  $("guide-content").addEventListener("click", followGuideLink);
  // Recherche et impression du guide (2026-11-26).
  let searchTimer = null;
  $("guide-search").addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => searchGuide($("guide-search").value), 200);
  });
  $("guide-search").addEventListener("keydown", (event) => {
    // Entrée ne ferme pas la boîte (formulaire « dialog ») : elle passe au résultat suivant.
    if (event.key !== "Enter") return;
    event.preventDefault();
    clearTimeout(searchTimer);
    if (fold($("guide-search").value.trim()) !== guideQuery) searchGuide($("guide-search").value);
    else stepGuide(event.shiftKey ? -1 : 1);
  });
  $("guide-dialog").addEventListener("keydown", (event) => {
    if (event.key === "F3") {
      event.preventDefault();
      stepGuide(event.shiftKey ? -1 : 1);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      $("guide-search").focus();
      $("guide-search").select();
    }
  });
  $("guide-prev").addEventListener("click", () => stepGuide(-1));
  $("guide-next").addEventListener("click", () => stepGuide(1));
  $("guide-print").addEventListener("click", printGuide);
  $("guide-dialog").addEventListener("close", () => $("print-area").replaceChildren());
}

/// Page distante (étape 3c) : la session de ce navigateur, ouverte au besoin avec le jeton de
/// l'ancre de l'adresse (QR code du bureau) ou celui saisi ; rend sa portée.
async function signIn() {
  const fromHash = host.tokenFromHash();
  if (fromHash) await host.login(fromHash).catch(() => null);
  const who = await host.session();
  if (who) return who.scope;
  const dialog = $("remote-login");
  const field = $("rl-token");
  const box = $("rl-error");
  dialog.addEventListener("cancel", (event) => event.preventDefault());
  // La boîte reste ouverte jusqu'à la connexion : une erreur se montre liée au champ, sans
  // fermer puis rouvrir la boîte (leçon A15 de docs/ACCESSIBILITE.md, audit W5).
  const found = await new Promise((resolve) => {
    let busy = false;
    $("rl-form").addEventListener("submit", async (event) => {
      event.preventDefault();
      if (busy) return;
      const pasted = field.value;
      const token = pastedToken(pasted);
      field.value = "";
      const fail = (text) => {
        fieldError(field, text, box);
        field.focus();
      };
      // Un texte sans jeton complet n'est pas envoyé : le dire, sans le montrer.
      if (!isToken(token)) {
        fail(t("Pas de jeton dans le texte collé ({0} caractères) : un jeton commence par auro_, suivi de 43 lettres, chiffres, - ou _.", pasted.length));
        return;
      }
      busy = true;
      try {
        const session = await host.login(token);
        clearFieldErrors(dialog);
        box.hidden = true;
        dialog.close();
        resolve(session);
      } catch (e) {
        fail(e.code === "TOO_MANY_ATTEMPTS"
          ? t("Trop d'essais refusés : réessayez dans une minute.")
          : e.code === "UNAUTHORIZED"
            ? t("Jeton inconnu du moteur, ou révoqué.")
            : refused(e));
      } finally {
        busy = false;
      }
    });
    dialog.showModal();
    field.focus();
  });
  return found.scope;
}

async function start() {
  wire();
  applyInfo(await host.info());
  applyScope(host.remote ? await signIn() : "admin");
  // S'abonner d'abord, puis demander l'état de la connexion : rien n'est manqué.
  await host.listen(onEngine);
  onStatus(await host.status());
  // Liens magnet et .torrent ouverts avec l'application (étape 5b) : ceux du lancement,
  // puis ceux d'une relance ou d'un glisser-déposer.
  if (host.onOpened) {
    await host.onOpened(takeOpened);
    takeOpened();
  }
  (cursor ? rows.get(cursor) : $("tb-add"))?.focus();
  // Après le focus de la fenêtre : l'avis du premier lancement le prend à son tour.
  await setupUpdates();
}

// ---------- Mises à jour de l'application (SPEC §4.6, étape 8b) ----------

/// État tenu par l'hôte (`updateStatus`) ; `null` sans mises à jour (page distante).
let updateStatus = null;
/// Version proposée par la boîte « Nouvelle version ».
let proposedUpdate = null;
/// Version trouvée par la recherche de fond pendant qu'une autre boîte était ouverte.
let waitingUpdate = null;
let updateChecking = false;

async function setupUpdates() {
  if (typeof host.updateStatus !== "function") return;
  await host.onUpdate(async (found) => {
    await refreshUpdateStatus();
    proposeUpdate(found);
  });
  await host.onUpdateProgress(showUpdateProgress);
  await refreshUpdateStatus();
  // Avis du premier lancement, une fois : la recherche, et comment la couper.
  if (caps.updates && updateStatus.configured && info.prefs.updateNoticeShown !== true
    && !document.querySelector("dialog[open]")) {
    $("update-notice").returnValue = "";
    $("update-notice").showModal();
  } else if (updateStatus?.found) {
    // Trouvée par la recherche du lancement avant que la page l'écoute.
    proposeUpdate(updateStatus.found);
  }
}

async function refreshUpdateStatus() {
  try {
    updateStatus = await host.updateStatus();
  } catch {
    updateStatus = null;
  }
  caps.updates = Boolean(updateStatus) && updateStatus.kind !== "none";
  markNeeds(document);
  renderUpdates();
}

/// Rubrique « Mises à jour » d'Options › Général.
function renderUpdates() {
  if (!updateStatus) return;
  $("pref-updates").checked = info.prefs.checkUpdates !== false;
  $("pref-updates").disabled = !updateStatus.configured;
  $("update-check-now").disabled = !updateStatus.configured || updateChecking;
  if (updateChecking) return;
  const text = !updateStatus.configured
    ? t("Mises à jour non configurées dans cette version.")
    : updateStatus.found
      ? t("Version {0} disponible.", updateStatus.found.version)
      : updateStatus.lastCheck
        ? t("Dernière recherche : {0}.", dateText(updateStatus.lastCheck * 1000))
        : t("Aucune recherche faite pour l'instant.");
  if ($("update-state").textContent !== text) $("update-state").textContent = text;
}

/// « Rechercher maintenant » : sans attendre un jour.
async function checkUpdatesNow() {
  if (updateChecking) return;
  updateChecking = true;
  renderUpdates();
  $("update-state").textContent = t("Recherche d'une version nouvelle…");
  let found = null;
  let failure = null;
  try {
    found = (await host.updateCheck(true))?.found ?? null;
  } catch (e) {
    failure = e?.message ?? String(e);
  }
  updateChecking = false;
  await refreshUpdateStatus();
  if (failure) $("update-state").textContent = t("Recherche impossible : {0}", failure);
  else if (found) proposeUpdate(found);
  else $("update-state").textContent = t("AuroDownloader est à jour (version {0}).", info.version);
}

/// Propose une version : tout de suite si rien n'est ouvert, ou par-dessus les Options
/// (« Rechercher maintenant ») ; sinon à la fermeture de la boîte ouverte.
function proposeUpdate(found) {
  const open = [...document.querySelectorAll("dialog[open]")];
  if (open.some((dialog) => dialog.id === "update-dialog")) return;
  if (open.length && !(open.length === 1 && open[0].id === "settings")) {
    waitingUpdate = found;
    return;
  }
  waitingUpdate = null;
  proposedUpdate = found;
  const install = updateStatus?.kind === "install";
  $("update-text").textContent = t("AuroDownloader {0} est disponible ; vous avez la version {1}.", found.version, found.current);
  // Notes de la publication : du texte, jamais du HTML.
  const notes = (found.notes ?? "").trim();
  $("update-notes").textContent = notes;
  $("update-notes-field").hidden = !notes;
  $("update-install").hidden = !install;
  $("update-install").disabled = false;
  $("update-install-note").hidden = !install;
  $("update-page-note").hidden = install;
  $("update-progress-row").hidden = true;
  const dialog = $("update-dialog");
  describeBy(dialog, "update-text", "update-install-note", "update-page-note");
  dialog.returnValue = "";
  dialog.showModal();
  (install ? $("update-install") : $("update-page")).focus();
}

document.addEventListener("close", (event) => {
  if (waitingUpdate && event.target?.tagName === "DIALOG") setTimeout(() => waitingUpdate && proposeUpdate(waitingUpdate), 0);
}, true);

async function installUpdate() {
  if (!proposedUpdate) return;
  $("update-install").disabled = true;
  $("update-progress").removeAttribute("value");
  $("update-progress-label").textContent = "";
  $("update-progress-row").hidden = false;
  announceLater(t("Téléchargement de la version {0}…", proposedUpdate.version));
  try {
    // L'application se ferme ou redémarre d'elle-même une fois la version installée.
    await host.updateInstall();
  } catch (e) {
    $("update-progress-row").hidden = true;
    enableAgain("update-install");
    showError(t("Mise à jour impossible : {0}", e?.message ?? String(e)));
  }
}

/// Avancement du téléchargement : la barre seule (pas d'annonce à chaque morceau).
function showUpdateProgress({ done, total }) {
  const bar = $("update-progress");
  if (total) {
    bar.max = total;
    bar.value = done;
    $("update-progress-label").textContent = t("{0} sur {1}", bytes(done, lang, t), bytes(total, lang, t));
  } else {
    $("update-progress-label").textContent = bytes(done, lang, t);
  }
}

// ---------- Boîtes déplaçables ----------

/// Pas d'un déplacement au clavier (Alt+flèche), en pixels.
const MOVE_STEP = 24;
/// Part de la boîte qui reste toujours à l'écran : de quoi la reprendre par son titre.
const KEEP_VISIBLE = 80;

/// Chaque boîte se déplace par son titre (celui de `aria-labelledby`), à la souris ou au
/// doigt, ou par Alt+flèches ; Alt+Début la remet au centre. Son décalage reste sur elle
/// (`data-offset`, appliqué par la propriété `translate`) : rouverte, elle reprend sa place, jusqu'à la fermeture de
/// l'application. Jamais hors de l'écran : bornée au déplacement, à l'ouverture et quand la
/// fenêtre change de taille.
function makeDialogsMovable() {
  const dialogs = [...document.querySelectorAll("dialog")];
  for (const dialog of dialogs) {
    const handle = $(dialog.getAttribute("aria-labelledby") ?? "");
    if (!handle) continue;
    handle.classList.add("drag-handle");
    handle.addEventListener("pointerdown", (event) => startDrag(event, dialog, handle));
    // Rouverte : bornée à la fenêtre telle qu'elle est maintenant.
    new window.MutationObserver(() => { if (dialog.open) placeDialog(dialog, ...offsetOf(dialog)); })
      .observe(dialog, { attributes: true, attributeFilter: ["open"] });
  }
  addEventListener("resize", () => {
    for (const dialog of dialogs) if (dialog.open) placeDialog(dialog, ...offsetOf(dialog));
  });
  // À la capture : avant les éléments de la boîte (onglets, tableaux), qui ont leurs flèches.
  document.addEventListener("keydown", (event) => {
    if (!event.altKey || event.ctrlKey || event.metaKey) return;
    const dialog = document.activeElement?.closest?.("dialog[open]");
    if (!dialog) return;
    // Alt+flèche haut ou bas ouvre une liste déroulante : on la lui laisse.
    if (document.activeElement.tagName === "SELECT" && (event.key === "ArrowUp" || event.key === "ArrowDown")) return;
    const [x, y] = offsetOf(dialog);
    const step = { ArrowLeft: [-MOVE_STEP, 0], ArrowRight: [MOVE_STEP, 0], ArrowUp: [0, -MOVE_STEP], ArrowDown: [0, MOVE_STEP] }[event.key];
    if (step) placeDialog(dialog, x + step[0], y + step[1]);
    else if (event.key === "Home") placeDialog(dialog, 0, 0);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }, { capture: true });
}

/// Décalage de la boîte par rapport à sa place au centre, en pixels.
function offsetOf(dialog) {
  const [x = "0", y = "0"] = (dialog.dataset.offset || "").split(" ");
  return [Number(x) || 0, Number(y) || 0];
}

/// Pose la boîte au décalage voulu, borné pour que son titre reste à l'écran.
function placeDialog(dialog, x, y) {
  const [ox, oy] = offsetOf(dialog);
  const box = dialog.getBoundingClientRect();
  // Sans mise en page (boîte cachée), rien à borner.
  if (box.width && box.height) {
    const left = box.left - ox;
    const top = box.top - oy;
    x = Math.min(Math.max(x, KEEP_VISIBLE - left - box.width), innerWidth - KEEP_VISIBLE - left);
    y = Math.min(Math.max(y, -top), innerHeight - KEEP_VISIBLE / 2 - top);
  }
  x = Math.round(x);
  y = Math.round(y);
  if (x || y) dialog.dataset.offset = `${x} ${y}`;
  else delete dialog.dataset.offset;
  dialog.style.translate = x || y ? `${x}px ${y}px` : "";
}

function startDrag(event, dialog, handle) {
  if (event.button !== 0) return;
  event.preventDefault();
  const [x0, y0] = offsetOf(dialog);
  const startX = event.clientX;
  const startY = event.clientY;
  handle.setPointerCapture?.(event.pointerId);
  dialog.classList.add("dragging");
  const move = (e) => placeDialog(dialog, x0 + e.clientX - startX, y0 + e.clientY - startY);
  const stop = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", stop);
    handle.removeEventListener("pointercancel", stop);
    dialog.classList.remove("dragging");
  };
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", stop);
  handle.addEventListener("pointercancel", stop);
}

// ---------- Options et menu « Aide » ----------

/// Ouvre les Options sur une rubrique (Général par défaut).
function openSettings(tab = "tab-general") {
  selectTab($(tab));
  $("settings").showModal();
  // Identifiants et interfaces : portée `admin` (SPEC §6.9) ; demandés sans elle, ils
  // n'obtenaient qu'un refus (audit W15).
  if (connected && caps.admin) loadLogins();
  if (connected && caps.admin) loadHostKeys();
  if (connected && caps.admin) loadNotify();
  if (connected && caps.admin) loadScan();
  if (connected) loadRules();
  if (connected && caps.admin) loadInterfaces();
  if (connected && caps.qr && caps.admin) loadRemote();
  if (connected && caps.plugins && caps.admin) loadPlugins();
  if (connected && caps.admin) loadProxy();
  renderLinks();
  loadTools();
  renderClipboardWarning();
  loadBrowsers();
}

// Rubrique « Navigateurs » (SPEC §7.34) : l'extension installée depuis ici dans Firefox, qui
// demande l'accord de l'utilisateur ; à la main ailleurs, dossier ouvert et étapes dites.
const BROWSER_NAMES = { firefox: "Firefox", edge: "Microsoft Edge", chrome: "Google Chrome" };
let browsers = [];

async function loadBrowsers() {
  if (!caps.extensions || typeof host.browsers !== "function") return;
  speak($("browsers-status"), "");
  try {
    browsers = await host.browsers();
  } catch {
    // Dossier disparu : « Ouvrir le dossier des extensions » le dit quand on le demande.
    browsers = [];
  }
  renderBrowsers();
}

function renderBrowsers() {
  $("browsers").hidden = browsers.length === 0;
  $("browsers").replaceChildren(...browsers.map((browser) => {
    const name = BROWSER_NAMES[browser.id] ?? browser.id;
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.textContent = t("{0} : {1}", name, t(browser.found ? "Trouvé sur cet ordinateur" : "Non trouvé"));
    item.append(label);
    // Edge garde aussi le chargement à la main : la page de sa boutique peut manquer.
    const ways = !browser.found ? [] : !browser.install ? [true] : browser.id === "edge" ? [false, true] : [false];
    for (const byHand of ways) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.browser = browser.id;
      button.textContent = t(byHand ? "Installer à la main" : "Installer l'extension");
      button.setAttribute("aria-label", t("{0} : {1}", button.textContent, name));
      button.addEventListener("click", () => installInBrowser(browser, byHand));
      item.append(button);
    }
    return item;
  }));
}

function browserSteps(browser, byHand) {
  if (!byHand && browser.id === "edge") return t("Edge s'ouvre sur la page de l'extension : cliquez sur « Obtenir ». Si vous l'aviez chargée depuis le dossier, retirez l'ancienne dans edge://extensions. Page introuvable : l'extension n'est pas encore dans la boutique, choisissez « Installer à la main ».");
  if (!byHand) return t("Firefox s'ouvre : confirmez l'ajout d'AuroDownloader. Puis, dans about:addons, AuroDownloader, Permissions, autorisez l'accès à tous les sites.");
  if (browser.id === "edge") return t("Dossier ouvert. Dans Edge, ouvrez edge://extensions, activez le « Mode développeur », choisissez « Charger l'élément décompressé », puis le dossier AuroDownloader.");
  if (browser.id === "chrome") return t("Dossier ouvert. Dans Chrome, ouvrez chrome://extensions, activez le « Mode développeur », choisissez « Charger l'extension non empaquetée », puis le dossier AuroDownloader.");
  return t("Dossier ouvert. Suivez les étapes de Firefox dans le fichier README.txt.");
}

async function installInBrowser(browser, byHand) {
  showError("");
  speak($("browsers-status"), "");
  try {
    await (byHand ? host.openExtensions() : host.installExtension(browser.id));
    speak($("browsers-status"), browserSteps(browser, byHand));
  } catch (e) {
    showError(refused(e));
  }
}

let helpReturn = null;

/// Ouvre le menu « Aide » sous son bouton ; le focus va à la première entrée (à la dernière
/// avec la flèche vers le haut).
function openHelpMenu(last = false) {
  const menu = $("help-menu");
  const button = $("tb-help");
  helpReturn = button;
  menu.hidden = false;
  button.setAttribute("aria-expanded", "true");
  const box = button.getBoundingClientRect();
  const { width } = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(box.left, innerWidth - width - 4))}px`;
  menu.style.top = `${box.bottom + 2}px`;
  const items = [...menu.querySelectorAll("[data-help]")];
  (last ? items[items.length - 1] : items[0]).focus();
}

function closeHelpMenu(restore = true) {
  const menu = $("help-menu");
  if (menu.hidden) return;
  menu.hidden = true;
  $("tb-help").setAttribute("aria-expanded", "false");
  if (restore) helpReturn?.focus();
  helpReturn = null;
}

function onHelpMenuKey(event) {
  const items = [...$("help-menu").querySelectorAll("[data-help]")];
  const at = items.indexOf(document.activeElement);
  switch (event.key) {
    case "ArrowDown": items[(at + 1) % items.length]?.focus(); break;
    case "ArrowUp": items[(at - 1 + items.length) % items.length]?.focus(); break;
    case "Home": items[0]?.focus(); break;
    case "End": items[items.length - 1]?.focus(); break;
    case "Escape": closeHelpMenu(); break;
    case "Tab": closeHelpMenu(); break;
    default: return;
  }
  event.preventDefault();
}

/// Entrée du menu « Aide » : le focus revient d'abord au bouton, que la boîte ouverte
/// rendra en se fermant.
function runHelp(choice) {
  closeHelpMenu();
  switch (choice) {
    case "guide": openGuide(); break;
    case "keys": openGuide(GUIDE_KEYS[lang === "en" ? "en" : "fr"]); break;
    case "about": openSettings("tab-about"); break;
  }
}

/// Section des raccourcis clavier dans chaque guide (chapitre 13, « Accessibilité ») ;
/// leur présence est vérifiée par les tests de la page.
const GUIDE_KEYS = {
  fr: "guide-13-accessibilite-clavier-dans-la-fenêtre",
  en: "guide-13-accessibility-keyboard-in-the-window",
};

/// Rubrique de la syntaxe de la recherche dans chaque guide (chapitre 7, phase 9).
const GUIDE_SEARCH = {
  fr: "guide-07-organisation-syntaxe-de-la-recherche",
  en: "guide-07-organising-search-syntax",
};

// ---------- Guide de l'utilisateur (étape 9d) ----------

/// Copies du guide (ui/src/guide/<langue>.html, faites par scripts/guide.mjs), lues une fois.
const guides = new Map();

/// Ouvre le guide, dans la langue de la page ; par-dessus une boîte ouverte (Options).
/// `section` : identifiant d'un titre du guide, qui défile en vue et prend le focus.
async function openGuide(section) {
  const dialog = $("guide-dialog");
  if (dialog.open) return;
  const want = lang === "en" ? "en" : "fr";
  const content = $("guide-content");
  if (content.dataset.lang !== want) {
    let html = guides.get(want);
    if (html === undefined) {
      try {
        const response = await fetch(`guide/${want}.html`);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        html = await response.text();
        guides.set(want, html);
      } catch (e) {
        showError(t("Guide introuvable : {0}", e?.message ?? String(e)));
        return;
      }
    }
    // Fragment de l'application elle-même, sans script, tout son texte échappé.
    content.innerHTML = html;
    content.dataset.lang = want;
  }
  // Chaque ouverture repart d'une recherche vide.
  clearGuideMarks();
  $("guide-search").value = "";
  showGuideCount();
  dialog.showModal();
  content.scrollTop = 0;
  const target = typeof section === "string" ? $(section) : null;
  if (target) {
    target.scrollIntoView({ block: "start" });
    target.focus();
  } else {
    content.focus();
  }
}

/// `NodeFilter.SHOW_TEXT` : nœuds de texte seulement (valeur du DOM, partout la même).
const SHOW_TEXT = 4;

/// Résultats de la recherche dans le guide : marques dans l'ordre du texte.
let guideHits = [];
let guideAt = -1;
let guideQuery = "";

function clearGuideMarks() {
  const content = $("guide-content");
  for (const mark of content.querySelectorAll("mark.guide-hit")) mark.replaceWith(mark.textContent);
  content.normalize();
  guideHits = [];
  guideAt = -1;
  guideQuery = "";
}

/// Surligne chaque occurrence (deux caractères au moins) et montre la première.
function searchGuide(query) {
  clearGuideMarks();
  const wanted = fold(query.trim());
  guideQuery = wanted;
  if (wanted.length >= 2) {
    const content = $("guide-content");
    const walker = document.createTreeWalker(content, SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    for (const node of nodes) {
      const text = node.nodeValue;
      const folded = fold(text);
      let at = folded.indexOf(wanted);
      if (at === -1) continue;
      const parts = [];
      let last = 0;
      for (; at !== -1; at = folded.indexOf(wanted, at + wanted.length)) {
        parts.push(text.slice(last, at));
        const mark = document.createElement("mark");
        mark.className = "guide-hit";
        mark.textContent = text.slice(at, at + wanted.length);
        parts.push(mark);
        guideHits.push(mark);
        last = at + wanted.length;
      }
      parts.push(text.slice(last));
      node.replaceWith(...parts);
    }
  }
  if (guideHits.length) showGuideHit(0);
  else showGuideCount();
}

/// Résultat suivant (1) ou précédent (-1), en boucle.
function stepGuide(step) {
  if (!guideHits.length) return;
  showGuideHit((guideAt + step + guideHits.length) % guideHits.length);
}

function showGuideHit(index) {
  guideHits[guideAt]?.classList.remove("current");
  guideAt = index;
  const mark = guideHits[index];
  mark.classList.add("current");
  mark.scrollIntoView({ block: "center" });
  showGuideCount();
}

/// « 3 sur 12 », « Aucun résultat », ou rien sans recherche ; annoncé (zone `status`).
function showGuideCount() {
  const count = $("guide-count");
  const none = guideQuery.length >= 2 && !guideHits.length;
  count.textContent = guideHits.length
    ? t("{0} sur {1}", guideAt + 1, guideHits.length)
    : none ? t("Aucun résultat") : "";
  for (const id of ["guide-prev", "guide-next"]) $(id).disabled = guideHits.length < 2;
}

/// Imprime tout le guide, dans la langue montrée : une copie sans identifiants (ils sont
/// déjà dans la boîte) est la seule partie de la page imprimée (style.css, @media print).
async function printGuide() {
  const copy = $("guide-content").cloneNode(true);
  for (const el of [copy, ...copy.querySelectorAll("[id]")]) el.removeAttribute("id");
  copy.removeAttribute("tabindex");
  $("print-area").replaceChildren(...copy.childNodes);
  try {
    await (host.print ? host.print() : window.print());
  } catch (e) {
    showError(String(e?.message ?? e));
  }
}

/// Lien interne du guide : le titre visé défile en vue et prend le focus (le lecteur d'écran
/// le lit) ; l'adresse de la page ne change pas.
function followGuideLink(event) {
  const link = event.target.closest?.('a[href^="#guide-"]');
  if (!link) return;
  event.preventDefault();
  const target = $(link.getAttribute("href").slice(1));
  if (!target) return;
  target.scrollIntoView({ block: "start" });
  target.focus();
}

start().catch((e) => showError(String(e?.message ?? e)));
