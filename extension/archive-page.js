// Page « Contenu de l'archive » de l'extension (phase 9, SPEC §7.25, étape 5c), ouverte par
// le menu d'un lien d'archive dans un nouvel onglet. Elle ne connaît que la clé de la
// demande (`?id=`) : l'arrière-plan garde l'adresse, la page du lien et son magasin de
// cookies, lit le contenu par le relais (message `archive`) et confie le fichier à
// AuroDownloader. Même présentation que la boîte de l'application : résumé, alertes,
// tableau trié et filtré, 500 lignes puis « Afficher plus ».
const { ARCHIVE_PAGE, ARCHIVE_FORMATS, archiveName, archivePath, archiveRows, archiveFailure, archiveAlerts } =
  globalThis.AuroArchive;
const { formatSize } = globalThis.AuroVideo;
const t = (key, ...subs) => chrome.i18n.getMessage(key, subs.map(String)) || key;
const $ = (id) => document.getElementById(id);
const lang = chrome.i18n.getUILanguage();
const dateFormat = new Intl.DateTimeFormat(lang, { dateStyle: "short", timeStyle: "short" });
const requestId = new URLSearchParams(location.search).get("id") ?? "";

for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
for (const el of document.querySelectorAll("[data-i18n-label]")) el.setAttribute("aria-label", t(el.dataset.i18nLabel));
document.documentElement.lang = lang;

/// Marques d'une entrée, dans la cellule de son nom.
const MARKS = {
  executable: "archiveMarkExecutable",
  unsafePath: "archiveMarkUnsafePath",
  link: "archiveMarkLink",
  encrypted: "archiveMarkEncrypted",
};

/// Liste reçue, filtre, tri et lignes montrées.
const view = { entries: [], filter: "", column: null, descending: false, shown: ARCHIVE_PAGE };

function say(text, warn = false) {
  $("summary").textContent = text;
  $("summary").classList.toggle("warn", warn);
}

/// Texte d'un refus de l'arrière-plan, du relais ou du moteur.
function refusal(reply) {
  if (reply?.code === "RELAY_MISSING") return t("popupRelayMissing");
  if (reply?.code === "GONE") return t("archiveGone");
  const failure = archiveFailure(reply?.code);
  if (failure) return t(failure.key);
  return t("popupFailed", `${reply?.message ?? ""} [${reply?.code ?? "?"}]`);
}

/// Lit le contenu par l'arrière-plan ; rend la réponse, ou un refus si l'extension ne
/// répond pas.
async function ask(message) {
  try {
    return (await chrome.runtime.sendMessage(message)) ?? { ok: false, code: "GONE", message: "" };
  } catch (e) {
    return { ok: false, code: "RELAY_MISSING", message: String(e?.message ?? e) };
  }
}

async function load() {
  say(t("archiveReading"));
  for (const id of ["body", "alerts", "retry", "download"]) $(id).hidden = true;
  $("result").textContent = "";
  const reply = await ask({ type: "archiveList", id: requestId });
  if (reply?.url) {
    const name = archiveName(reply.url) || reply.url;
    $("name").textContent = name;
    document.title = `${name} — ${t("archiveTitle")}`;
  }
  if (!reply?.ok) {
    const failure = archiveFailure(reply?.code);
    say(refusal(reply), !failure?.info);
    // Réessayer a un sens quand rien n'a été jugé (relais, moteur, réseau) ; le fichier
    // reste téléchargeable tant que la demande est connue et AuroDownloader joignable.
    $("retry").hidden = Boolean(failure) || reply?.code === "GONE";
    $("download").hidden = reply?.code === "GONE" || reply?.code === "RELAY_MISSING";
    return;
  }
  render(reply);
  $("download").hidden = false;
}

/// En-tête : format, nombre d'entrées, tailles ; puis les alertes, et le tableau.
function render(listing) {
  const parts = [
    t("archiveFormat", ARCHIVE_FORMATS[listing.format] ?? listing.format),
    listing.entryCount == null ? t("archiveCountUnknown") : t("archiveCount", listing.entryCount),
    listing.totalSize == null ? t("archiveSizeUnknown") : t("archiveSize", formatSize(listing.totalSize, lang)),
    t("archiveOf", formatSize(listing.archiveSize, lang)),
  ];
  const alerts = archiveAlerts(listing).map(([key, ...subs]) => t(key, ...subs));
  // « Tout voir après le téléchargement » complète la ligne « Liste coupée » : une alerte
  // de moins dans le compte.
  const counted = alerts.length - (listing.truncated ? 1 : 0);
  let summary = `${parts.join(", ")}.`;
  if (counted) summary = t("archiveAlertsBelow", summary, counted);
  $("alerts").replaceChildren(...alerts.map((text) => {
    const li = document.createElement("li");
    li.textContent = text;
    return li;
  }));
  $("alerts").hidden = !alerts.length;
  view.entries = listing.entries ?? [];
  $("body").hidden = !view.entries.length;
  say(summary);
  renderHead();
  renderRows();
}

/// Flèche et `aria-sort` de la colonne triée ; ordre de l'archive tant qu'aucune ne l'est.
function renderHead() {
  for (const th of $("table").tHead.rows[0].cells) {
    const button = th.firstElementChild;
    if (th.dataset.sort === view.column) {
      th.setAttribute("aria-sort", view.descending ? "descending" : "ascending");
      button.dataset.arrow = view.descending ? "▼" : "▲";
    } else {
      th.removeAttribute("aria-sort");
      delete button.dataset.arrow;
    }
    button.setAttribute("aria-label", t("archiveSortBy", button.textContent));
  }
}

/// Lignes après le filtre et le tri, par 500 (« Afficher plus »).
function renderRows() {
  const { rows: shown, matched } = archiveRows(view.entries, view, view.shown);
  $("table").tBodies[0].replaceChildren(...shown.map((entry) => {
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
      mark.textContent = t(MARKS[key]);
      name.append(" ", mark);
    }
    const size = document.createElement("td");
    size.className = "num";
    size.textContent = entry.dir || entry.size == null ? t("archiveUnknown") : formatSize(entry.size, lang);
    const date = document.createElement("td");
    date.textContent = entry.modified ? dateFormat.format(new Date(entry.modified)) : t("archiveUnknown");
    row.append(name, size, date);
    return row;
  }));
  const total = view.entries.length;
  // Le sens du tri se dit dans cette ligne polie : NVDA ne relit pas l'`aria-sort` de l'en-tête
  // quand le focus reste sur son bouton (essai réel du 2026-12-16).
  const sorted = view.column
    ? $("table").tHead.querySelector(`th[data-sort="${view.column}"] button`).textContent
    : null;
  const filtered = view.filter.trim();
  const way = view.descending ? "Down" : "Up";
  let count;
  if (!sorted) count = filtered ? t("archiveMatched", matched, total) : t("archiveTotal", total);
  else count = filtered ? t(`archiveMatched${way}`, matched, total, sorted) : t(`archiveTotal${way}`, total, sorted);
  if (shown.length < matched) count = t("archiveShown", count, shown.length);
  $("count").textContent = total ? count : "";
  $("more").hidden = shown.length >= matched;
}

$("filter").addEventListener("input", () => {
  view.filter = $("filter").value;
  view.shown = ARCHIVE_PAGE;
  renderRows();
});
for (const th of $("table").tHead.rows[0].cells) {
  th.firstElementChild.addEventListener("click", () => {
    const column = th.dataset.sort;
    view.descending = view.column === column ? !view.descending : column !== "name";
    view.column = column;
    renderHead();
    renderRows();
  });
}
$("more").addEventListener("click", () => {
  view.shown += ARCHIVE_PAGE;
  renderRows();
  if ($("more").hidden) $("box").focus();
});
$("retry").addEventListener("click", () => load());

// « Télécharger avec AuroDownloader » : le chemin du menu du même nom (page d'origine,
// cookies de l'onglet du lien, bibliothèque vérifiée), une demande neuve à chaque clic.
$("download").addEventListener("click", async () => {
  const button = $("download");
  button.disabled = true;
  $("result").textContent = t("popupAdding");
  const reply = await ask({ type: "archiveDownload", id: requestId });
  button.disabled = false;
  if (reply?.ok) $("result").textContent = t("archiveAdded");
  else if (reply?.code === "ALREADY_DOWNLOADED") $("result").textContent = t("archiveAlready");
  else $("result").textContent = refusal(reply);
});

load();
