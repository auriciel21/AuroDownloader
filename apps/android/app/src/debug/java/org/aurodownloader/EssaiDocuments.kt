package org.aurodownloader

import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract.Document
import android.provider.DocumentsContract.Root
import android.provider.DocumentsProvider
import java.io.File
import java.io.FileNotFoundException

/**
 * Fournisseur de documents d'essai (APK de débogage seulement ; SPEC §7.5 bis, étape B4) :
 * un vrai `DocumentsProvider` d'Android, dont les documents sont des fichiers de
 * `files/essai-documents` de l'application. Les tests instrumentés y copient des
 * téléchargements par le même chemin que vers une carte SD ou un service en ligne
 * (`DocumentsContract`, descripteur ouvert par le `ContentResolver`), sans passer par le
 * sélecteur du système. Identifiants : chemins relatifs, la racine de l'arbre est
 * [ROOT]. Sans racine déclarée, il n'apparaît pas dans le sélecteur.
 */
class EssaiDocuments : DocumentsProvider() {
    private val base: File get() = File(context!!.filesDir, "essai-documents")

    override fun onCreate(): Boolean = true

    override fun queryRoots(projection: Array<out String>?): Cursor = MatrixCursor(projection ?: ROOT_COLUMNS)

    override fun queryDocument(documentId: String, projection: Array<out String>?): Cursor {
        val file = file(documentId)
        if (!file.exists()) throw FileNotFoundException()
        return MatrixCursor(projection ?: DOCUMENT_COLUMNS).also { row(it, documentId, file) }
    }

    override fun queryChildDocuments(parentDocumentId: String, projection: Array<out String>?, sortOrder: String?): Cursor {
        val cursor = MatrixCursor(projection ?: DOCUMENT_COLUMNS)
        file(parentDocumentId).listFiles()?.sortedBy { it.name }?.forEach { row(cursor, "$parentDocumentId/${it.name}", it) }
        return cursor
    }

    override fun openDocument(documentId: String, mode: String, signal: CancellationSignal?): ParcelFileDescriptor {
        val file = file(documentId)
        if (!file.isFile) throw FileNotFoundException()
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.parseMode(mode))
    }

    /** Jamais d'écrasement : « nom (1).ext » si le nom est pris, comme les vrais fournisseurs. */
    override fun createDocument(parentDocumentId: String, mimeType: String, displayName: String): String {
        if (refuseCreate) throw FileNotFoundException("création refusée (essai)")
        val dir = file(parentDocumentId)
        if (!dir.isDirectory) throw FileNotFoundException()
        val dot = displayName.lastIndexOf('.')
        val (stem, ext) = if (dot > 0) displayName.substring(0, dot) to displayName.substring(dot) else displayName to ""
        for (n in 0 until 1000) {
            val name = if (n == 0) displayName else "$stem ($n)$ext"
            val candidate = File(dir, name)
            val made = if (mimeType == Document.MIME_TYPE_DIR) candidate.mkdir() else candidate.createNewFile()
            if (made) return "$parentDocumentId/$name"
        }
        throw FileNotFoundException("trop de documents de ce nom")
    }

    /**
     * Renomme un document ou un dossier (nom final d'une extraction, SPEC §7.28, lot 5) ; un
     * nom pris est refusé, comme le fournisseur de la carte SD ne remplace jamais.
     */
    override fun renameDocument(documentId: String, displayName: String): String {
        val file = file(documentId)
        if (!file.exists() || displayName.isEmpty() || '/' in displayName) throw FileNotFoundException()
        val target = File(file.parentFile, displayName)
        if (target.exists() || !file.renameTo(target)) throw IllegalStateException("nom pris (essai)")
        return documentId.substringBeforeLast('/') + "/" + displayName
    }

    override fun deleteDocument(documentId: String) {
        val file = file(documentId)
        if (!file.exists()) throw FileNotFoundException()
        file.deleteRecursively()
    }

    override fun isChildDocument(parentDocumentId: String, documentId: String): Boolean =
        documentId.startsWith("$parentDocumentId/")

    /** Fichier d'un identifiant, sous la racine seulement. */
    private fun file(documentId: String): File {
        val parts = documentId.split('/')
        if (parts.first() != ROOT || parts.any { it.isEmpty() || it == "." || it == ".." }) throw FileNotFoundException()
        return File(base, documentId)
    }

    private fun row(cursor: MatrixCursor, id: String, file: File) {
        val dir = file.isDirectory
        cursor.newRow()
            .add(Document.COLUMN_DOCUMENT_ID, id)
            .add(Document.COLUMN_DISPLAY_NAME, file.name)
            .add(Document.COLUMN_MIME_TYPE, if (dir) Document.MIME_TYPE_DIR else "application/octet-stream")
            .add(Document.COLUMN_SIZE, if (dir) null else file.length())
            .add(Document.COLUMN_LAST_MODIFIED, file.lastModified())
            .add(
                Document.COLUMN_FLAGS,
                if (dir) Document.FLAG_DIR_SUPPORTS_CREATE or Document.FLAG_SUPPORTS_DELETE or Document.FLAG_SUPPORTS_RENAME
                else Document.FLAG_SUPPORTS_WRITE or Document.FLAG_SUPPORTS_DELETE or Document.FLAG_SUPPORTS_RENAME,
            )
    }

    companion object {
        /** Nom propre à chaque identifiant : la variante d'essai s'installe à côté d'un APK de débogage. */
        fun authority(context: Context): String = "${context.packageName}.essai.documents"

        /** Identifiant de la racine des arbres d'essai (`files/essai-documents/racine`). */
        const val ROOT = "racine"

        /** Panne simulée : la création d'un document est refusée. */
        @Volatile
        var refuseCreate = false

        private val ROOT_COLUMNS = arrayOf(Root.COLUMN_ROOT_ID, Root.COLUMN_FLAGS, Root.COLUMN_TITLE, Root.COLUMN_DOCUMENT_ID)
        private val DOCUMENT_COLUMNS = arrayOf(
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS,
        )
    }
}
