package org.aurodownloader

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.net.Uri
import android.os.Bundle
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.content.FileProvider
import org.aurodownloader.engine.HistoryEntry
import org.aurodownloader.engine.Task
import org.aurodownloader.ui.AuroScreens
import org.aurodownloader.ui.EntryActions
import org.aurodownloader.ui.AuroTheme
import java.io.File

/**
 * Fenêtre de l'application (SPEC §4.4, F-38) : la liste des téléchargements, leurs détails
 * et les réglages (Compose). Ajoute aussi un lien partagé depuis une autre application
 * (« Partager »), ouvert avec elle, ou donné par adb (`--es url <adresse>`, essais : APK de
 * débogage seulement).
 */
class MainActivity : ComponentActivity() {
    private val app get() = application as AuroApp

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        askLegacyStorage()
        askNotifications()
        if (savedInstanceState == null) addFrom(intent)
        setContent {
            AuroTheme {
                AuroScreens(app, open = ::openFile, entryActions = EntryActions(::openEntry, ::shareEntry, ::openPage))
            }
        }
    }

    // À l'écran, l'application protège elle-même ses téléchargements ; elle demande aussi la
    // protection d'Android pour la suite ([Background]).
    override fun onStart() {
        super.onStart()
        if (app.running) {
            app.background.visible = true
            app.updates.onScreen()
        }
    }

    override fun onStop() {
        if (app.running) app.background.visible = false
        super.onStop()
    }

    // Android 8 à 10 : au retour de la demande de permission d'écriture, le dossier par
    // défaut, que le premier démarrage n'a pas pu créer, est créé et réglé aussitôt.
    override fun onResume() {
        super.onResume()
        if (app.running && Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q) app.ensureDefaultFolder()
    }

    // Fenêtre déjà ouverte : la nouvelle demande lui arrive ici.
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        addFrom(intent)
    }

    /**
     * Adresse donnée par adb (`--es url`, ou `--es update` pour un `latest.json` d'essai) ; les liens partagés ou ouverts passent par
     * [ShareActivity]. Seulement dans l'APK de débogage : l'activité est ouverte à toutes les
     * applications, qui pourraient sinon ajouter un téléchargement sans rien montrer (audit C15).
     */
    private fun addFrom(intent: Intent) {
        if (!debuggable()) return
        if (!app.running) return
        intent.getStringExtra("update")?.let(app.updates::checkTrial)
        val url = intent.getStringExtra("url") ?: return
        app.add(url) { error ->
            val text = if (error == null) getString(R.string.added) else getString(R.string.refused, error.message ?: "")
            Toast.makeText(this, text, Toast.LENGTH_LONG).show()
        }
    }

    /** APK de débogage (essais), jamais celui de publication. */
    private fun debuggable() = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    /**
     * Ouvre un fichier terminé avec l'application qui sait le lire ; jamais un programme ni
     * un paquet d'installation (SPEC §8.1).
     */
    private fun openFile(task: Task) {
        // L'APK d'une mise à jour : par sa boîte, seule à ouvrir l'installateur (SPEC §7.35).
        if (app.updates.isOurs(task)) return app.updates.show()
        // Copiée vers une destination document (SPEC §7.5 bis) : le document, dont
        // l'application garde la permission, et qu'elle prête en lecture.
        if (task.exportLabel != null) {
            app.document(task.id) { found ->
                if (found == null) {
                    Toast.makeText(this, R.string.document_unknown, Toast.LENGTH_LONG).show()
                } else {
                    val (uri, name) = found
                    view(uri, name, runCatching { contentResolver.getType(uri) }.getOrNull())
                }
            }
            return
        }
        val name = task.fileName ?: return
        view(FileProvider.getUriForFile(this, "$packageName.files", File(task.destDir, name)), name, null)
    }

    /**
     * Fichier d'une entrée de la bibliothèque (SPEC §7.23) : par son chemin, ou le document
     * d'une destination document ; `null` (avec un message) s'il ne peut pas être confié.
     */
    private fun entryUri(entry: HistoryEntry): Uri? {
        val path = entry.finalPath ?: return null
        if (entry.isDocument) return Uri.parse(path)
        return try {
            FileProvider.getUriForFile(this, "$packageName.files", File(path))
        } catch (e: IllegalArgumentException) {
            // Hors des dossiers que l'application peut confier (res/xml/shared_files.xml).
            Toast.makeText(this, R.string.not_shareable, Toast.LENGTH_LONG).show()
            null
        }
    }

    /** « Ouvrir » d'une entrée : jamais un fichier jugé suspect ni introuvable. */
    private fun openEntry(entry: HistoryEntry) {
        if (!entry.canOpen) return
        val uri = entryUri(entry) ?: return
        val name = File(entry.finalPath ?: entry.name).name
        view(uri, if (entry.isDocument) entry.name else name, if (entry.isDocument) runCatching { contentResolver.getType(uri) }.getOrNull() else null)
    }

    /** « Partager » d'une entrée : le menu « Partager » d'Android ; jamais un fichier suspect. */
    private fun shareEntry(entry: HistoryEntry) {
        if (!entry.canOpen) return
        val uri = entryUri(entry) ?: return
        val extension = entry.name.substringAfterLast('.', "").lowercase()
        val type = (if (entry.isDocument) runCatching { contentResolver.getType(uri) }.getOrNull() else null)
            ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
        val send = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(Intent.createChooser(send, entry.name))
        } catch (e: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_app_to_open, Toast.LENGTH_LONG).show()
        } catch (e: SecurityException) {
            Toast.makeText(this, R.string.document_unknown, Toast.LENGTH_LONG).show()
        }
    }

    /** Page d'origine d'une entrée, dans le navigateur : `http` ou `https` seulement. */
    private fun openPage(page: String) {
        if (!page.startsWith("http://", true) && !page.startsWith("https://", true)) return
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(page)).addCategory(Intent.CATEGORY_BROWSABLE))
        } catch (e: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_browser, Toast.LENGTH_LONG).show()
        }
    }

    /** Ouvre [uri] (nom [name]) avec l'application choisie ; jamais un programme. */
    private fun view(uri: Uri, name: String, known: String?) {
        val extension = name.substringAfterLast('.', "").lowercase()
        if (extension in EXECUTABLE) {
            Toast.makeText(this, R.string.not_opened_program, Toast.LENGTH_LONG).show()
            return
        }
        val type = known ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
        val view = Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(Intent.createChooser(view, name))
        } catch (e: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_app_to_open, Toast.LENGTH_LONG).show()
        } catch (e: SecurityException) {
            // Permission du dossier retirée entre-temps.
            Toast.makeText(this, R.string.document_unknown, Toast.LENGTH_LONG).show()
        }
    }

    /**
     * Android 8 à 10 : écrire dans le dossier public demande les permissions de lecture et
     * d'écriture (et, sous Android 10, `requestLegacyExternalStorage`). Inutile à partir
     * d'Android 11. Essayé sur les émulateurs de la CI (8.0 et 10), pas sur un appareil.
     */
    private fun askLegacyStorage() {
        if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q &&
            STORAGE.any { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        ) {
            requestPermissions(STORAGE, 1)
        }
    }

    /** Android 13 et plus : la notification de progression demande la permission. */
    private fun askNotifications() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }
    }

    companion object {
        /** Stockage partagé sous Android 8 à 10 : lecture et écriture, demandées ensemble. */
        val STORAGE = arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE)

        /** Programmes et paquets d'installation : jamais ouverts depuis l'application. */
        private val EXECUTABLE = setOf("apk", "apks", "xapk", "apkm", "aab", "exe", "msi", "bat", "cmd", "sh", "jar")
    }
}
