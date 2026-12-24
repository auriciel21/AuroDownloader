// Fenêtre de l'extension (étape 5d, SPEC 4.5) : la vidéo de la page ouverte. À
// l'ouverture, la page est décrite par le moteur (`probe`, par l'arrière-plan et le relais,
// avec les en-têtes de la page) ; l'utilisateur choisit la qualité et les sous-titres, puis
// l'ajout passe par l'arrière-plan, qui le montre sur l'icône et le note pour les options.
// Détection des vidéos (2026-12-08) : si l'onglet a des flux repérés, ils sont proposés
// d'abord, chacun décrit à la demande ; « Analyser la page » garde l'ancien chemin.
// « Liens de cette page » (SPEC §7.30) : les liens de la page et de ses cadres envoyés à la
// boîte « Liens » de l'application, par l'arrière-plan ; le résultat dans sa propre ligne.
const { qualityChoices, formatSize, formatDuration, languageName } = globalThis.AuroVideo;
const { streamName } = globalThis.AuroSniff;
const { linksOutcome } = globalThis.AuroLinks;
const t = (key, ...subs) => chrome.i18n.getMessage(key, subs) || key;
const $ = (id) => document.getElementById(id);
const lang = chrome.i18n.getUILanguage();

for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
document.documentElement.lang = lang;

/// Vidéo décrite, et ce qu'elle est : `{pageUrl, tabId, stream, title}` (une page, ou un
/// flux repéré dans l'onglet `tabId`).
let probe = null;
let target = null;
/// Onglet ouvert.
let tab = null;

/// Texte d'un refus du relais ou du moteur.
function refusalText(reply) {
  switch (reply?.code) {
    case "RELAY_MISSING":
      return t("popupRelayMissing");
    case "TOOLS_MISSING":
      return t("popupToolsMissing");
    case "CAPABILITY_MISSING":
      return t("popupUnsupported");
    case "EXTRACTOR_FAILED":
      return t("popupNoVideo", reply.message ?? "");
    default:
      return t("popupFailed", `${reply?.message ?? ""} [${reply?.code ?? "?"}]`);
  }
}

function status(text) {
  $("status").textContent = text;
}

function failed(text) {
  status(text);
  $("choice").hidden = true;
  $("retry").hidden = false;
}

function qualityLabel(choice) {
  if (choice.key === "best") return t("popupBest");
  if (choice.key === "audio") return t("popupAudio");
  return `${choice.height}p`;
}

function sizeLabel(size) {
  if (!size) return "";
  const text = formatSize(size.bytes, lang);
  return size.approx ? `≈ ${text}` : text;
}

function show() {
  $("title").textContent = target.title || probe.title || target.pageUrl;
  $("duration").textContent = formatDuration(probe.durationS);
  const qualities = $("qualities");
  qualities.replaceChildren();
  qualityChoices(probe).forEach((choice, i) => {
    const label = document.createElement("label");
    const input = document.createElement("input");
    input.type = "radio";
    input.name = "quality";
    input.value = choice.format ?? "";
    input.checked = i === 0;
    const name = document.createElement("span");
    name.textContent = qualityLabel(choice);
    const size = document.createElement("span");
    size.className = "size";
    size.textContent = sizeLabel(choice.size);
    label.append(input, name, size);
    qualities.append(label);
  });
  const subs = probe.subtitles ?? [];
  $("subs").replaceChildren(
    ...subs.map((code) => {
      const label = document.createElement("label");
      const input = document.createElement("input");
      input.type = "checkbox";
      input.value = code;
      const name = document.createElement("span");
      name.textContent = languageName(code, lang);
      label.append(input, name);
      return label;
    }),
  );
  $("subs-box").hidden = subs.length === 0;
  $("choice").hidden = false;
  $("retry").hidden = true;
  status("");
  qualities.querySelector("input")?.focus();
}

/// Sorte d'un flux repéré, montrée à côté de son nom.
function kindLabel(stream) {
  if (stream.kind === "hls") return "HLS";
  if (stream.kind === "dash") return "DASH";
  return stream.size ? formatSize(stream.size, lang) : "";
}

/// Les flux repérés de l'onglet, chacun avec son bouton.
function showStreams(streams) {
  $("streams").replaceChildren(
    ...streams.map((stream) => {
      const name = streamName(stream.url);
      const item = document.createElement("li");
      const label = document.createElement("span");
      label.className = "name";
      label.textContent = name;
      label.title = stream.url;
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = kindLabel(stream);
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = t("popupStreamChoose");
      button.setAttribute("aria-label", t("popupStreamChooseLabel", name));
      button.addEventListener("click", () =>
        describe({ pageUrl: stream.url, tabId: tab.id, stream: true, title: tab.title || null }),
      );
      item.append(label, kind, button);
      return item;
    }),
  );
  $("streams-box").hidden = streams.length === 0;
}

/// Ouverture : les flux repérés de l'onglet s'il en a, sinon la page.
async function read() {
  $("retry").hidden = true;
  $("choice").hidden = true;
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => []);
  const pageUrl = tab?.url ?? "";
  if (!/^https?:/i.test(pageUrl)) {
    status(t("popupNoPage"));
    return;
  }
  const answer = await chrome.runtime.sendMessage({ type: "streams", tabId: tab.id }).catch(() => null);
  const streams = answer?.streams ?? [];
  if (streams.length) {
    showStreams(streams);
    status("");
    $("streams").querySelector("button")?.focus();
    return;
  }
  await describe({ pageUrl, tabId: tab.id, stream: false, title: null });
}

/// Décrit une page ou un flux repéré (`probe`, par l'arrière-plan qui y joint les en-têtes),
/// puis montre ses qualités.
async function describe(chosen) {
  target = chosen;
  $("retry").hidden = true;
  $("choice").hidden = true;
  status(t("popupReading"));
  let reply;
  try {
    reply = await chrome.runtime.sendMessage({
      type: "probe",
      pageUrl: chosen.pageUrl,
      tabId: chosen.tabId,
      stream: chosen.stream,
    });
  } catch (e) {
    reply = { ok: false, code: "EXTENSION", message: String(e?.message ?? e) };
  }
  if (!reply?.ok) {
    failed(refusalText(reply));
    return;
  }
  // Liste de lecture (SPEC §7.29) : seulement dite ; ses vidéos se choisissent dans
  // l'application.
  if (reply.playlist) {
    const count = `${reply.playlist.count ?? "?"}${reply.playlist.truncated ? "+" : ""}`;
    status(t("popupPlaylist", reply.playlist.title ?? "", count));
    return;
  }
  const formats = reply.formats ?? [];
  if (!formats.length) {
    failed(t("popupNoVideo", ""));
    return;
  }
  if (!formats.some((f) => !f.drm)) {
    failed(t("popupProtected"));
    return;
  }
  probe = reply;
  show();
}

$("choice").addEventListener("submit", async (event) => {
  event.preventDefault();
  const format = document.querySelector('input[name="quality"]:checked')?.value || null;
  const subtitles = [...$("subs").querySelectorAll("input:checked")].map((b) => b.value);
  $("download").disabled = true;
  status(t("popupAdding"));
  let reply;
  try {
    reply = await chrome.runtime.sendMessage({
      type: "video",
      pageUrl: target.pageUrl,
      tabId: target.tabId,
      stream: target.stream,
      format,
      subtitles,
      title: target.title || probe.title || null,
    });
  } catch (e) {
    reply = { ok: false, code: "EXTENSION", message: String(e?.message ?? e) };
  }
  $("download").disabled = false;
  if (reply?.ok) {
    status(t("popupAdded"));
    $("choice").hidden = true;
  } else if (reply?.code === "ALREADY_DOWNLOADED") {
    // Déjà dans la bibliothèque (SPEC §7.29) : rangée dans « Déjà téléchargés », comme une
    // capture, avec « Télécharger quand même ».
    $("choice").hidden = true;
    await readAlready();
    status(t("popupVideoAlready"));
    ($("already").querySelector("button") ?? $("options")).focus();
  } else {
    status(refusalText(reply));
  }
});

/// Nom montré d'une adresse : dernier segment du chemin, `dn` d'un lien magnet, sinon
/// l'adresse.
function shortName(url) {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "magnet:") return parsed.searchParams.get("dn") || url;
    return decodeURIComponent(parsed.pathname.split("/").pop() || "") || parsed.hostname;
  } catch {
    return url;
  }
}

function smallButton(text, label, onClick) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = text;
  button.setAttribute("aria-label", label);
  button.addEventListener("click", onClick);
  return button;
}

/// Téléchargements captés déjà dans la bibliothèque (F-46, étape 8.4c), notés par
/// l'arrière-plan : « Télécharger quand même » ou « Oublier ». Ceux d'une fenêtre privée,
/// gardés en mémoire, seulement dans une fenêtre privée (SPEC §7.31).
async function readAlready() {
  const [active] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => []);
  const answer = await chrome.runtime
    .sendMessage({ type: "already", incognito: active?.incognito === true })
    .catch(() => null);
  const items = Array.isArray(answer?.items) ? answer.items : [];
  $("already").replaceChildren(...items.map((entry) => {
    const name = (entry.kind === "video" && entry.video?.title) || shortName(entry.url);
    const item = document.createElement("li");
    const label = document.createElement("span");
    label.className = "name";
    label.textContent = name;
    label.title = entry.url;
    const act = async (type) => {
      if (type === "force") status(t("popupAdding"));
      let reply;
      try {
        reply = await chrome.runtime.sendMessage({ type, id: entry.id });
      } catch (e) {
        reply = { ok: false, code: "EXTENSION", message: String(e?.message ?? e) };
      }
      if (type === "force") status(reply?.ok ? t("popupAdded") : refusalText(reply));
      await readAlready();
      ($("already").querySelector("button") ?? $("options")).focus();
    };
    item.append(
      label,
      smallButton(t("popupForce"), t("popupForceLabel", name), () => act("force")),
      smallButton(t("popupForget"), t("popupForgetLabel", name), () => act("forget")),
    );
    return item;
  }));
  $("already-box").hidden = items.length === 0;
}

/// Texte du résultat d'un envoi de liens.
function linksText(reply) {
  const count = String(reply?.count ?? 0);
  const cut = reply?.cut ? ` ${t("popupLinksCut")}` : "";
  switch (linksOutcome(reply)) {
    case "listening":
      return t("popupLinksSent", count) + cut;
    case "started":
      return t("popupLinksStarted", count) + cut;
    case "missing":
      return t("popupLinksMissing", count) + cut;
    case "none":
      return t("popupLinksNone");
    default:
      return reply?.code === "PAGE_UNREADABLE" ? t("popupLinksUnreadable") : refusalText(reply);
  }
}

$("send-links").addEventListener("click", async () => {
  const button = $("send-links");
  button.disabled = true;
  $("links-status").textContent = t("popupLinksSending");
  if (!tab) [tab] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => []);
  let reply;
  try {
    reply = await chrome.runtime.sendMessage({ type: "links", tabId: tab?.id });
  } catch (e) {
    reply = { ok: false, code: "EXTENSION", message: String(e?.message ?? e) };
  }
  button.disabled = false;
  $("links-status").textContent = linksText(reply);
});
$("retry").addEventListener("click", () => (target ? describe(target) : read()));
$("read-page").addEventListener("click", () => {
  if (tab?.url) describe({ pageUrl: tab.url, tabId: tab.id, stream: false, title: null });
});
$("options").addEventListener("click", (event) => {
  event.preventDefault();
  chrome.runtime.openOptionsPage();
  window.close();
});
read();
readAlready();
