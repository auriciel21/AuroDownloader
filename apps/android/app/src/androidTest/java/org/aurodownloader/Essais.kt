package org.aurodownloader

import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket

// Outils communs des tests instrumentés : serveur HTTP local et contenu calculé.

/** Ce que sert [Server] : [size] octets, écrits par morceaux. */
internal interface Body {
    val size: Long

    /** Écrit les octets de `from` (compris) à `to` (exclu). */
    fun writeTo(out: OutputStream, from: Long, to: Long)
}

/** Octets donnés tels quels (une archive fabriquée par le test). */
internal class Bytes(private val bytes: ByteArray) : Body {
    override val size get() = bytes.size.toLong()

    override fun writeTo(out: OutputStream, from: Long, to: Long) = out.write(bytes, from.toInt(), (to - from).toInt())
}

/** Serveur HTTP/1.1 minimal : `HEAD`, `GET`, plages `bytes=a-b` ; une connexion par requête. */
internal class Server(private val body: Body, private val type: String = "application/octet-stream") : AutoCloseable {
    private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val port get() = socket.localPort

    @Volatile
    var ranges = 0
        private set

    /** Requêtes reçues, toutes sortes confondues. */
    @Volatile
    var requests = 0
        private set

    init {
        Thread {
            while (!socket.isClosed) {
                val client = try { socket.accept() } catch (_: Exception) { break }
                Thread { serve(client) }.start()
            }
        }.start()
    }

    private fun serve(client: Socket): Unit = client.use {
        val reader = client.getInputStream().bufferedReader(Charsets.ISO_8859_1)
        val request = reader.readLine() ?: return
        synchronized(this) { requests += 1 }
        var range: String? = null
        while (true) {
            val line = reader.readLine() ?: return
            if (line.isEmpty()) break
            if (line.startsWith("range:", ignoreCase = true)) range = line.substringAfter(':').trim()
        }
        var start = 0L
        var end = body.size - 1L
        val partial = range?.startsWith("bytes=") == true
        if (partial) {
            val (a, b) = range.removePrefix("bytes=").split('-', limit = 2)
            start = a.toLong()
            if (b.isNotEmpty()) end = minOf(b.toLong(), end)
            ranges += 1
        }
        val length = end - start + 1
        val head = buildString {
            append(if (partial) "HTTP/1.1 206 Partial Content\r\n" else "HTTP/1.1 200 OK\r\n")
            append("Content-Type: $type\r\n")
            append("Accept-Ranges: bytes\r\n")
            append("ETag: \"essai\"\r\n")
            append("Content-Length: $length\r\n")
            if (partial) append("Content-Range: bytes $start-$end/${body.size}\r\n")
            append("Connection: close\r\n\r\n")
        }
        val out = client.getOutputStream()
        try {
            out.write(head.toByteArray(Charsets.ISO_8859_1))
            if (!request.startsWith("HEAD ")) body.writeTo(out, start, end + 1)
            out.flush()
        } catch (_: Exception) {
            // Connexion fermée par le moteur (segment redécoupé) : rien à faire.
        }
    }

    override fun close() = socket.close()
}

/** Contenu de [size] octets, chacun calculé depuis sa position et [seed]. */
internal class Content(override val size: Long, private val seed: Int) : Body {
    fun at(position: Long): Byte {
        var x = position * -0x61c8864680b583ebL + seed
        x = (x xor (x ushr 29)) * -0x4b47d5b1a5b5f9a7L
        return (x xor (x ushr 32)).toByte()
    }

    /** Écrit les octets de `from` (compris) à `to` (exclu), par morceaux de 64 Kio. */
    override fun writeTo(out: OutputStream, from: Long, to: Long) {
        val chunk = ByteArray(64 * 1024)
        var position = from
        while (position < to) {
            val n = minOf(chunk.size.toLong(), to - position).toInt()
            for (i in 0 until n) chunk[i] = at(position + i)
            out.write(chunk, 0, n)
            position += n
        }
    }

    /** Position du premier octet du fichier différent du contenu, sinon -1. */
    fun firstDifference(file: File): Long = file.inputStream().use { firstDifference(it) }

    /** Position du premier octet lu différent du contenu, sinon -1 ; ne ferme pas [input]. */
    fun firstDifference(input: InputStream): Long {
        val chunk = ByteArray(64 * 1024)
        var position = 0L
        while (true) {
            val n = input.read(chunk)
            if (n < 0) return -1
            for (i in 0 until n) if (chunk[i] != at(position + i)) return position + i
            position += n
        }
    }
}

/** Archive ZIP d'essai : un texte, un programme (alerte « programme ») et un dossier. */
internal fun essaiZip(): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    java.util.zip.ZipOutputStream(out).use { zip ->
        zip.putNextEntry(java.util.zip.ZipEntry("doc/"))
        zip.closeEntry()
        for ((name, text) in listOf("doc/lisez-moi.txt" to "Bonjour", "outil.exe" to "MZ")) {
            zip.putNextEntry(java.util.zip.ZipEntry(name))
            zip.write(text.toByteArray())
            zip.closeEntry()
        }
    }
    return out.toByteArray()
}
