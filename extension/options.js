// Réglages de l'extension : capture, taille minimale, types de fichiers, sites exclus, navigation privée,
// cookies de la page, liens magnet ; état de la liaison avec AuroDownloader (relais de
// messagerie native) ; accès aux sites, pour les cookies.
const { DEFAULTS, settings, normalizeExtensions } = globalThis.AuroDecide;
const HOST = "org.aurodownloader.relay";
const t = (key, ...subs) => chrome.i18n.getMessage(key, subs) || key;
const $ = (id) => document.getElementById(id);

for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
for (const el of document.querySelectorAll("[data-i18n-placeholder]")) el.placeholder = t(el.dataset.i18nPlaceholder);
document.documentElement.lang = chrome.i18n.getUILanguage();
$("privacy").href = t("privacyUrl");

async function load() {
  const s = settings(await chrome.storage.sync.get(null));
  $("capture").checked = s.capture;
  $("minSizeMiB").value = String(s.minSizeMiB);
  for (const radio of document.querySelectorAll('input[name="typeMode"]')) radio.checked = radio.value === s.typeMode;
  for (const box of categoryBoxes()) box.checked = s.typeCategories.includes(box.value);
  $("typeExtensions").value = s.typeExtensions.join(", ");
  showTypes();
  $("excludedSites").value = s.excludedSites.join("\n");
  $("captureIncognito").checked = s.captureIncognito;
  $("sendCookies").checked = s.sendCookies;
  $("captureMagnet").checked = s.captureMagnet;
  $("sniffVideos").checked = s.sniffVideos;
}

const categoryBoxes = () => document.querySelectorAll('input[name="typeCategory"]');
const typeMode = () => document.querySelector('input[name="typeMode"]:checked')?.value ?? DEFAULTS.typeMode;
const chosenCategories = () => [...categoryBoxes()].filter((box) => box.checked).map((box) => box.value);

/// Types choisis grisés avec « Tous les types » ; avertissement si « Seulement » n'a rien,
/// dans une zone annoncée créée d'avance (docs/ACCESSIBILITE.md).
function showTypes() {
  const mode = typeMode();
  $("typeChoice").disabled = mode === "all";
  const none = chosenCategories().length === 0 && normalizeExtensions($("typeExtensions").value).length === 0;
  $("typesNone").textContent = mode === "only" && none ? t("optTypesNone") : "";
}

let savedTimer = 0;
async function save() {
  const value = Number($("minSizeMiB").value);
  showTypes();
  await chrome.storage.sync.set({
    capture: $("capture").checked,
    minSizeMiB: Number.isFinite(value) && value >= 0 ? value : DEFAULTS.minSizeMiB,
    typeMode: typeMode(),
    typeCategories: chosenCategories(),
    typeExtensions: normalizeExtensions($("typeExtensions").value),
    excludedSites: $("excludedSites").value.split(/[\s,]+/).filter(Boolean),
    captureIncognito: $("captureIncognito").checked,
    sendCookies: $("sendCookies").checked,
    captureMagnet: $("captureMagnet").checked,
    sniffVideos: $("sniffVideos").checked,
  });
  $("saved").textContent = t("saved");
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => { $("saved").textContent = ""; }, 2000);
}

async function check() {
  $("link").textContent = "…";
  try {
    const reply = await chrome.runtime.sendNativeMessage(HOST, { type: "ping" });
    $("link").textContent = reply?.ok ? t("linkOk", reply.version ?? "?") : t("linkBad", reply?.message ?? "");
  } catch (e) {
    $("link").textContent = t("linkMissing", String(e?.message ?? e));
  }
}

async function showLast() {
  const { last } = await chrome.storage.local.get("last");
  if (!last) return;
  const when = new Date(last.at).toLocaleString(chrome.i18n.getUILanguage());
  $("last").textContent = last.ok
    ? t("lastOk", when, last.url)
    : last.code === "ALREADY_DOWNLOADED"
      ? t("lastAlready", when, last.url)
      : t("lastBad", when, last.url, `${last.message} [${last.code}]`);
}

$("form").addEventListener("change", save);
$("form").addEventListener("submit", (e) => e.preventDefault());
$("check").addEventListener("click", check);
load();
showLast();
check();

/// Accès aux cookies des sites : accordé à l'installation sous Chrome et Edge ; Firefox
/// peut le laisser à accorder ici.
const ALL_SITES = { origins: ["<all_urls>"] };
async function showAccess() {
  const granted = await chrome.permissions.contains(ALL_SITES).catch(() => true);
  $("access").hidden = granted;
}
$("grant").addEventListener("click", async () => {
  await chrome.permissions.request(ALL_SITES).catch(() => false);
  showAccess();
});
showAccess();
