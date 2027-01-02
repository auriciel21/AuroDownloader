package org.aurodownloader

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.FileProvider
import org.aurodownloader.engine.Task
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** Publications du projet : seule origine d'une mise à jour. */
internal const val RELEASES = "https://github.com/auriciel21/AuroDownloader/releases"

/** Le fichier déjà lu par l'application de bureau ; son champ `android` décrit l'APK. */
private const val LATEST = "$RELEASES/latest/download/latest.json"
private const val MAX_LATEST = 256 * 1024
private const val MAX_APK = 1L shl 30
private const val DAY_MS = 24L * 3600 * 1000

/** L'APK d'une publication. */
data class ReleaseApk(val url: String, val sha256: String, val size: Long)

/** Une publication ; [apk] : `null` si `latest.json` ne le décrit pas (page à ouvrir). */
data class Release(val version: String, val notes: String, val apk: ReleaseApk?) {
    val page get() = "$RELEASES/tag/v$version"
}

private val VERSION = Regex("""\d{1,4}\.\d{1,4}\.\d{1,4}""")

/** [version] est plus récente que [than] ; faux si l'une des deux est illisible. */
internal fun isNewer(version: String, than: String): Boolean {
    if (!VERSION.matches(version) || !VERSION.matches(than)) return false
    val a = version.split('.').map { it.toInt() }
    val b = than.split('.').map { it.toInt() }
    for (i in 0 until 3) if (a[i] != b[i]) return a[i] > b[i]
    return false
}

/**
 * Lit `latest.json`. L'APK n'est gardé que s'il vient de la publication de cette version
 * ([trial] : serveur d'un essai, APK de débogage seulement), avec son empreinte et sa taille.
 */
internal fun parseRelease(text: String, trial: Boolean = false): Release {
    val json = JSONObject(text)
    val version = json.getString("version")
    require(VERSION.matches(version)) { "version illisible" }
    val apk = json.optJSONObject("android")?.let {
        val url = it.optString("url")
        val sha256 = it.optString("sha256").lowercase()
        val size = it.optLong("size")
        val ours = trial || (url.startsWith("$RELEASES/download/v$version/") && ".." !in url)
        if (ours && Regex("[0-9a-f]{64}").matches(sha256) && size in 1..MAX_APK) ReleaseApk(url, sha256, size) else null
    }
    return Release(version, json.optString("notes").trim(), apk)
}

/**
 * Nouvelle version de l'application (SPEC §7.35) : cherchée à l'ouverture, une fois par jour
 * au plus, signalée par un bandeau ; l'APK est un téléchargement ordinaire du moteur
 * (reprise, « Wi-Fi seulement », empreinte), rangé dans le dossier privé de l'application et
 * confié à l'installateur d'Android, qui demande l'accord de l'utilisateur et refuse une
 * autre signature. Fil principal seulement.
 */
class Updates(private val app: AuroApp) {
    private val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
    private val main = Handler(Looper.getMainLooper())
    private val debuggable = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    /** Adresse d'essai (`--es update`) : APK de débogage seulement. */
    private var trial: String? = null

    /** Version plus récente que celle-ci, gardée d'une ouverture à l'autre. */
    val found = mutableStateOf<Release?>(null)

    /** Version repoussée par « Plus tard » : plus de bandeau pour elle. */
    private val later = mutableStateOf(prefs.getString(LATER, null))

    /** La boîte « Nouvelle version » est ouverte. */
    val shown = mutableStateOf(false)
    val enabled = mutableStateOf(prefs.getBoolean(ENABLED, true))
    val checking = mutableStateOf(false)

    /** Résultat de « Rechercher maintenant » ; `null` : rien à dire. */
    val outcome = mutableStateOf<String?>(null)

    /** Refus du téléchargement ou de l'installation, dit dans la boîte. */
    val error = mutableStateOf<String?>(null)
    private val taskId = mutableStateOf(prefs.getString(TASK, null))
    private val starting = mutableStateOf(false)

    /** Android laisse l'application ouvrir son installateur ; relu à chaque retour à l'écran. */
    val allowed = mutableStateOf(canInstall())

    /** L'installateur s'ouvre de lui-même à la fin du téléchargement demandé dans la boîte. */
    private var openWhenReady = false

    val banner: Release? get() = found.value?.takeIf { it.version != later.value }

    /** Téléchargement de la version trouvée, s'il y en a un dans la liste. */
    val task: Task? get() = taskId.value?.takeIf { prefs.getString(TASK_VERSION, null) == found.value?.version }
        ?.let { app.downloads.tasks[it] }
    val busy get() = starting.value

    init {
        val current = app.appVersion()
        val known = prefs.getString(FOUND, null)?.let { runCatching { parseRelease(it, debuggable) }.getOrNull() }
        if (known != null && isNewer(known.version, current)) found.value = known else prefs.edit().remove(FOUND).apply()
        // Mise à jour faite : son téléchargement, son fichier et son entrée ne servent plus.
        val got = prefs.getString(TASK_VERSION, null)
        if (got != null && !isNewer(got, current)) forgetTask {
            // Dossiers de version vides seulement : `delete` refuse les autres.
            app.filesDir.resolve("updates").listFiles()?.forEach { it.delete() }
        }
    }

    fun isOurs(task: Task) = task.id == taskId.value

    fun setEnabled(on: Boolean) {
        prefs.edit().putBoolean(ENABLED, on).apply()
        enabled.value = on
    }

    /** L'application vient à l'écran : recherche du jour. Jamais pour un APK de débogage. */
    fun onScreen() {
        allowed.value = canInstall()
        if (!enabled.value || debuggable) return
        val now = System.currentTimeMillis()
        val last = prefs.getLong(CHECKED, 0)
        // Horloge qui recule : la recherche se refait.
        if (now < last || now - last >= DAY_MS) check(manual = false)
    }

    /** Recherche à l'adresse d'un essai (APK de débogage). */
    fun checkTrial(address: String) {
        if (!debuggable) return
        trial = address
        check(manual = true)
    }

    fun check(manual: Boolean) {
        if (checking.value) return
        checking.value = true
        if (manual) outcome.value = null
        val address = trial ?: LATEST
        Thread {
            val result = runCatching {
                val text = fetch(address)
                text to parseRelease(text, trial != null)
            }
            main.post { checked(result, manual) }
        }.start()
    }

    private fun checked(result: Result<Pair<String, Release>>, manual: Boolean) {
        checking.value = false
        val (text, release) = result.getOrElse {
            // Sans réseau par exemple : retenté à la prochaine ouverture, dit seulement si demandé.
            Log.i(AuroApp.TAG, "recherche d'une nouvelle version : échec (${it.javaClass.simpleName})")
            if (manual) outcome.value = app.getString(R.string.update_check_failed)
            return
        }
        prefs.edit().putLong(CHECKED, System.currentTimeMillis()).apply()
        if (!isNewer(release.version, app.appVersion())) {
            found.value = null
            prefs.edit().remove(FOUND).apply()
            if (manual) outcome.value = app.getString(R.string.update_none)
            return
        }
        prefs.edit().putString(FOUND, text).apply()
        found.value = release
        if (manual) {
            outcome.value = app.getString(R.string.update_available, release.version)
            show()
        }
    }

    fun show() {
        error.value = null
        allowed.value = canInstall()
        shown.value = true
    }

    fun close() {
        shown.value = false
        openWhenReady = false
    }

    /** « Plus tard » : plus de bandeau jusqu'à la version suivante. */
    fun postpone() {
        val version = found.value?.version ?: return
        prefs.edit().putString(LATER, version).apply()
        later.value = version
        close()
    }

    /** Ajoute l'APK au moteur ; un téléchargement d'une version précédente est retiré. */
    fun download() {
        val release = found.value ?: return
        val apk = release.apk ?: return
        if (starting.value) return
        starting.value = true
        error.value = null
        forgetTask {
            val dir = app.filesDir.resolve("updates").resolve(release.version)
            dir.mkdirs()
            val params = JSONObject()
                .put("sources", JSONArray().put(JSONObject().put("url", apk.url)))
                .put("destDir", dir.path)
                .put("checksum", JSONObject().put("algo", "sha256").put("value", apk.sha256))
            app.engine.call("task.add", params) { reply ->
                starting.value = false
                val id = reply.getOrNull()?.optString("taskId").orEmpty()
                if (id.isEmpty()) {
                    error.value = app.getString(R.string.refused, reply.exceptionOrNull()?.message ?: "")
                } else {
                    openWhenReady = shown.value
                    prefs.edit().putString(TASK, id).putString(TASK_VERSION, release.version).apply()
                    taskId.value = id
                }
            }
        }
    }

    /** L'APK téléchargé de la version trouvée, s'il est encore là. */
    fun ready(): File? {
        val task = task?.takeIf { it.state == "completed" } ?: return null
        return File(task.destDir, task.fileName ?: return null).takeIf { it.isFile }
    }

    /** Fin du téléchargement, boîte ouverte et application à l'écran : suite directe. */
    fun readyNow(activity: Activity) {
        if (!openWhenReady || !app.background.visible) return
        openWhenReady = false
        if (canInstall()) install(activity)
    }

    /** Confie l'APK à l'installateur d'Android, après l'avoir relu hors du fil principal. */
    fun install(activity: Activity) {
        val file = ready() ?: return
        error.value = null
        if (!canInstall()) return askPermission(activity)
        Thread {
            val refusal = refusal(file)
            main.post {
                if (refusal != null) {
                    error.value = app.getString(refusal)
                } else {
                    val uri = FileProvider.getUriForFile(app, "${app.packageName}.files", file)
                    open(
                        activity,
                        Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                    )
                }
            }
        }.start()
    }

    /** Réglage d'Android « Installer des applis inconnues » de cette application. */
    private fun askPermission(activity: Activity) =
        open(activity, Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}")))

    private fun open(activity: Activity, intent: Intent) {
        try {
            activity.startActivity(intent)
        } catch (e: ActivityNotFoundException) {
            error.value = app.getString(R.string.update_no_installer)
        } catch (e: SecurityException) {
            error.value = app.getString(R.string.update_no_installer)
        }
    }

    private fun canInstall() = runCatching { app.packageManager.canRequestPackageInstalls() }.getOrDefault(false)

    /**
     * Pourquoi cet APK ne s'installerait pas par-dessus l'application, ou `null`. Android refait
     * ces contrôles lui-même : ceux-ci ne servent qu'à le dire clairement.
     */
    internal fun refusal(apk: File): Int? {
        val packages = app.packageManager
        val offered = packages.getPackageArchiveInfo(apk.path, SIGNERS) ?: return R.string.update_unreadable
        val current = packages.getPackageInfo(app.packageName, SIGNERS)
        if (offered.packageName != app.packageName) return R.string.update_unreadable
        val ours = signers(current)
        val theirs = signers(offered)
        // Certains Android ne lisent pas les signatures d'un APK non installé : l'installateur juge.
        if (ours.isNotEmpty() && theirs.isNotEmpty() && ours.intersect(theirs).isEmpty()) return R.string.update_other_key
        if (code(offered) <= code(current)) return R.string.update_not_newer
        return null
    }

    @Suppress("DEPRECATION")
    private fun code(info: PackageInfo) =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) info.longVersionCode else info.versionCode.toLong()

    @Suppress("DEPRECATION")
    private fun signers(info: PackageInfo): Set<String> = (
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) info.signingInfo?.apkContentsSigners else info.signatures
        ).orEmpty().map { it.toCharsString() }.toSet()

    /** Retire le téléchargement précédent : sa tâche, son fichier, son entrée de bibliothèque. */
    private fun forgetTask(then: () -> Unit) {
        val id = prefs.getString(TASK, null) ?: return then()
        prefs.edit().remove(TASK).remove(TASK_VERSION).apply()
        taskId.value = null
        val files = { JSONObject().put("deleteFiles", true) }
        // Une tâche finie ne s'annule pas, une tâche en cours ne se retire pas : refus sans suite.
        app.act("task.cancel", id, files()) {
            app.entryOfTask(id) { entry ->
                app.act("task.remove", id, files()) {
                    if (entry == null) then() else app.removeEntry(entry.id) { then() }
                }
            }
        }
    }

    private fun fetch(address: String): String {
        val connection = URL(address).openConnection() as HttpURLConnection
        try {
            connection.connectTimeout = 15_000
            connection.readTimeout = 15_000
            connection.useCaches = false
            // Sans lui, Android enverrait le modèle de l'appareil.
            connection.setRequestProperty("User-Agent", "AuroDownloader")
            check(connection.responseCode == 200) { "réponse ${connection.responseCode}" }
            val out = ByteArrayOutputStream()
            connection.inputStream.use { input ->
                val buffer = ByteArray(16 * 1024)
                while (true) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    out.write(buffer, 0, n)
                    check(out.size() <= MAX_LATEST) { "réponse trop longue" }
                }
            }
            return out.toString("UTF-8")
        } finally {
            connection.disconnect()
        }
    }

    private companion object {
        const val ENABLED = "enabled"
        const val CHECKED = "checked"
        const val FOUND = "found"
        const val LATER = "later"
        const val TASK = "task"
        const val TASK_VERSION = "taskVersion"

        @Suppress("DEPRECATION")
        val SIGNERS = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) PackageManager.GET_SIGNING_CERTIFICATES
        else PackageManager.GET_SIGNATURES
    }
}
