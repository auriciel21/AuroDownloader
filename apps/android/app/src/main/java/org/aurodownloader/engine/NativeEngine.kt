package org.aurodownloader.engine

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.system.ErrnoException
import android.system.OsConstants
import android.util.Log
import android.webkit.MimeTypeMap
import org.aurodownloader.R
import java.io.FileNotFoundException
import java.util.concurrent.CopyOnWriteArrayList

/**
 * Le moteur, dans le processus de l'application (bibliothèque native `auro_android`,
 * SPEC §4.4). On lui parle JSON-RPC, un message par appel de [send] ; ses réponses et ses
 * notifications arrivent aux écouteurs, une ligne JSON chacune, depuis un fil du moteur.
 *
 * Le moteur n'ouvre jamais un document lui-même (destinations documents, SPEC §7.5 bis) :
 * il appelle [createDocument], [deleteDocument], [documentSize], [openDocument],
 * [documentExists], et pour l'extraction d'une archive (SPEC §7.28, lot 5)
 * [createDirectory], [renameDocument] et [findDocument], depuis ses fils bloquants. Leurs réponses (lues par
 * `crates/android/src/reply.rs`) ne citent jamais l'adresse d'un document (SPEC §8.2).
 */
object NativeEngine {
    init {
        System.loadLibrary("auro_android")
    }

    private val listeners = CopyOnWriteArrayList<(String) -> Unit>()

    /** L'application, pour son `ContentResolver` et ses textes ; réglée par [start]. */
    @Volatile
    private var app: Context? = null

    /**
     * Démarre le moteur sur la base [db], avec le dossier d'attente [staging] des
     * destinations documents (`null` : stockage de l'application absent, pas de
     * destination document) et la clé [vaultKey] de son coffre en fichier ([VaultKey],
     * SPEC §4.4 ; `null` : secrets en mémoire), effacée ici après l'appel ; rend `""`, ou la
     * raison d'un échec. Sans effet s'il tourne déjà.
     */
    fun start(context: Context, db: String, staging: String?, vaultKey: ByteArray?): String {
        app = context.applicationContext
        try {
            return startEngine(context, db, staging ?: "", vaultKey)
        } finally {
            vaultKey?.fill(0)
        }
    }

    /**
     * Initialise la vérification des certificats d'Android puis démarre le moteur sur la
     * base [db] ; [staging] vide : pas de destination document ; [vaultKey] `null` : secrets
     * en mémoire.
     */
    @JvmStatic
    private external fun startEngine(context: Context, db: String, staging: String, vaultKey: ByteArray?): String

    /**
     * Vrai si la clé de l'application n'ouvrait plus le coffre du moteur, mis de côté au
     * démarrage : les mots de passe enregistrés sont à saisir de nouveau (SPEC §4.4).
     */
    @JvmStatic
    external fun vaultSetAside(): Boolean

    /** Un message JSON-RPC pour le moteur. */
    @JvmStatic
    external fun send(message: String)

    fun listen(listener: (String) -> Unit) {
        listeners.add(listener)
    }

    /** Appelée par le moteur pour chaque message ; depuis l'un de ses fils. */
    @JvmStatic
    fun onMessage(message: String) {
        for (listener in listeners) {
            listener(message)
        }
    }

    // ---------- Documents (SPEC §7.5 bis), appelés par le moteur ----------

    /**
     * Crée dans l'arbre [tree] (ou dans un dossier de l'arbre, rendu par [createDirectory])
     * un document au nom [name] (le fournisseur ajoute « (1) » si le nom est pris) et
     * l'ouvre en écriture. Rend `"ok\n<descripteur>\n<adresse>\n<nom>"`,
     * le descripteur détaché, que le moteur ferme ; sinon `"<sorte>\n<raison>"`.
     */
    @JvmStatic
    fun createDocument(tree: String, name: String): String {
        val context = app ?: return refusal("autre", null)
        val resolver = context.contentResolver
        var created: Uri? = null
        return try {
            val parent = parentOf(tree)
            val extension = name.substringAfterLast('.', "").lowercase()
            val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
            val document = DocumentsContract.createDocument(resolver, parent, type, name)
                ?: return refusal("autre", context.getString(R.string.doc_create_refused))
            created = document
            val realName = displayName(context, document) ?: name
            val file = resolver.openFileDescriptor(document, "w")
                ?: throw FileNotFoundException()
            val fd = file.detachFd()
            created = null
            "ok\n$fd\n$document\n$realName"
        } catch (e: Exception) {
            // Créé mais pas ouvert : effacé, pour ne pas laisser de document vide.
            created?.let { try { DocumentsContract.deleteDocument(resolver, it) } catch (_: Exception) {} }
            refusalOf(context, e)
        }
    }

    /** Efface un document ; `""` si c'est fait ou s'il n'existe plus, sinon `"<sorte>\n<raison>"`. */
    @JvmStatic
    fun deleteDocument(uri: String): String {
        val context = app ?: return refusal("autre", null)
        return try {
            if (DocumentsContract.deleteDocument(context.contentResolver, Uri.parse(uri))) {
                ""
            } else {
                refusal("autre", context.getString(R.string.doc_delete_refused))
            }
        } catch (e: FileNotFoundException) {
            ""
        } catch (e: Exception) {
            refusalOf(context, e)
        }
    }

    /**
     * Taille d'un document, ou `-1` si le fournisseur ne la donne pas de façon sûre : seuls
     * les fournisseurs du stockage de l'appareil (mémoire, carte SD, clé USB) écrivent avant
     * la fermeture du descripteur ; un fournisseur en ligne envoie le fichier ensuite, et sa
     * taille peut ne pas être encore à jour.
     */
    @JvmStatic
    fun documentSize(uri: String): Long {
        val context = app ?: return -1
        val document = Uri.parse(uri)
        if (document.authority != EXTERNAL_STORAGE) return -1
        return runCatching {
            context.contentResolver.query(document, arrayOf(DocumentsContract.Document.COLUMN_SIZE), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getLong(0) else -1L
                }
        }.getOrNull() ?: -1
    }

    /**
     * Le document existe-t-il encore (`present` de la bibliothèque, phase 10, SPEC §6.5) ?
     * `1` oui, `0` non, `-1` inconnu. Seul le stockage de l'appareil répond, comme
     * [documentSize] : son fournisseur rend un curseur vide, ou aucun, pour un document effacé
     * (carte retirée comprise) ; une permission perdue reste inconnue.
     */
    @JvmStatic
    fun documentExists(uri: String): Int {
        val context = app ?: return -1
        val document = Uri.parse(uri)
        if (document.authority != EXTERNAL_STORAGE) return -1
        return try {
            context.contentResolver.query(document, arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID), null, null, null)
                ?.use { cursor -> if (cursor.moveToFirst()) 1 else 0 } ?: 0
        } catch (e: SecurityException) {
            -1
        } catch (e: FileNotFoundException) {
            0
        } catch (e: IllegalArgumentException) {
            0
        } catch (e: Exception) {
            -1
        }
    }

    /**
     * Ouvre un document en lecture, pour sa relecture après la copie (SPEC §7.5 bis,
     * décision du 2026-12-14) : `"ok\n<descripteur>"`, le descripteur détaché, que le moteur
     * ferme ; `""` hors du stockage de l'appareil (pas de relecture, comme [documentSize]) ;
     * sinon `"<sorte>\n<raison>"`.
     */
    @JvmStatic
    fun openDocument(uri: String): String {
        val context = app ?: return refusal("autre", null)
        val document = Uri.parse(uri)
        if (document.authority != EXTERNAL_STORAGE) return ""
        return try {
            val file = context.contentResolver.openFileDescriptor(document, "r")
                ?: throw FileNotFoundException()
            "ok\n${file.detachFd()}"
        } catch (e: Exception) {
            refusalOf(context, e)
        }
    }

    /**
     * Crée dans l'arbre ou le dossier [parent] un dossier au nom [name] (extraction d'une
     * archive, SPEC §7.28, lot 5) : `"ok\n<adresse>\n<nom réel>"`, sinon `"<sorte>\n<raison>"`.
     */
    @JvmStatic
    fun createDirectory(parent: String, name: String): String {
        val context = app ?: return refusal("autre", null)
        return try {
            val folder = DocumentsContract.createDocument(
                context.contentResolver, parentOf(parent), DocumentsContract.Document.MIME_TYPE_DIR, name,
            ) ?: return refusal("autre", context.getString(R.string.doc_create_refused))
            "ok\n$folder\n${displayName(context, folder) ?: name}"
        } catch (e: Exception) {
            refusalOf(context, e)
        }
    }

    /**
     * Renomme le document ou le dossier [uri] en [name] (nom final d'une extraction, lot 5) :
     * `"ok\n<nouvelle adresse>\n<nom réel>"` (le fournisseur peut numéroter un nom pris),
     * sinon `"<sorte>\n<raison>"`.
     */
    @JvmStatic
    fun renameDocument(uri: String, name: String): String {
        val context = app ?: return refusal("autre", null)
        return try {
            val before = Uri.parse(uri)
            val after = DocumentsContract.renameDocument(context.contentResolver, before, name) ?: before
            "ok\n$after\n${displayName(context, after) ?: name}"
        } catch (e: Exception) {
            refusalOf(context, e)
        }
    }

    /**
     * Adresse de l'enfant au nom [name] de l'arbre ou du dossier [parent] (lot 5 : nom libre,
     * dossier caché laissé par un arrêt) : `"ok\n<adresse>"`, `""` s'il n'existe pas, sinon
     * `"<sorte>\n<raison>"`.
     */
    @JvmStatic
    fun findDocument(parent: String, name: String): String {
        val context = app ?: return refusal("autre", null)
        return try {
            val folder = parentOf(parent)
            val children = DocumentsContract.buildChildDocumentsUriUsingTree(folder, DocumentsContract.getDocumentId(folder))
            val columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            context.contentResolver.query(children, columns, null, null, null)?.use { cursor ->
                while (cursor.moveToNext()) {
                    if (cursor.getString(1) == name) {
                        return "ok\n${DocumentsContract.buildDocumentUriUsingTree(folder, cursor.getString(0))}"
                    }
                }
            }
            ""
        } catch (e: Exception) {
            refusalOf(context, e)
        }
    }

    /**
     * Le dossier désigné par [parent] : la racine d'un arbre (`content://…/tree/<arbre>`), ou
     * un dossier de l'arbre (`…/tree/<arbre>/document/<dossier>`), tel quel.
     */
    private fun parentOf(parent: String): Uri {
        val uri = Uri.parse(parent)
        return if (uri.pathSegments.size == 2) {
            DocumentsContract.buildDocumentUriUsingTree(uri, DocumentsContract.getTreeDocumentId(uri))
        } else {
            uri
        }
    }

    private fun displayName(context: Context, document: Uri): String? = runCatching {
        context.contentResolver.query(document, arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
    }.getOrNull()?.takeIf { it.isNotEmpty() }

    /** Raison d'un refus, sans l'adresse (le texte d'une exception peut la citer). */
    private fun refusalOf(context: Context, e: Exception): String {
        Log.w(TAG, "document : ${e.javaClass.simpleName}")
        val errno = (e.cause as? ErrnoException)?.errno
        return when {
            e is SecurityException -> refusal("permission", context.getString(R.string.doc_permission))
            errno == OsConstants.ENOSPC -> refusal("place", context.getString(R.string.doc_full))
            e is FileNotFoundException || e is IllegalArgumentException ->
                refusal("absent", context.getString(R.string.doc_missing))
            else -> refusal("autre", context.getString(R.string.doc_failed))
        }
    }

    private fun refusal(kind: String, reason: String?) = "$kind\n${reason ?: ""}"

    private const val TAG = "AuroDownloader"

    /** Fournisseur du stockage de l'appareil : mémoire interne, carte SD, clé USB. */
    const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"
}
