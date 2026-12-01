package app.isctcompanion

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.isctcompanion.design.IsctTheme
import java.io.File

/**
 * The app's own print screen, "Print to campus printer" in the share sheet.
 *
 * A shared PDF or image opens here instead of in the system's print dialog,
 * so the campus printer is reached the same way on every phone, whatever
 * the maker did to that dialog (HyperOS lists only its built-in printers
 * in its own). The person picks pages from the thumbnails or by number,
 * copies, sides and colour; Core checks the account and the printer as the
 * screen opens, keeps only the chosen pages, bills the student ID and
 * sends. The send outlives the screen ([CampusPrintRun]): the person may
 * leave, and a notification tells how it ended.
 *
 * The shared file is copied into the cache first: the sender's read grant
 * ends with this activity, and the thumbnails and the send read it later.
 */
open class CampusPrintActivity : ComponentActivity() {
    protected open val readerFile: File? get() = null
    protected open val readerName: String? get() = null
    private val model get() = (application as IsctApplication).model

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val uri = if (readerFile != null) null else sharedUri(intent)?.takeIf {
            it.scheme == "content" && it.authority?.substringAfterLast('@') != "${packageName}.files" &&
                checkUriPermission(it, android.os.Process.myPid(), android.os.Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED
        }
        setContent {
            IsctTheme(model.records.settings.optString("theme").ifEmpty { "warm" }) {
                CampusPrintScreen(uri, readerFile, readerName, onClose = ::finish)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        CampusPrintRun.visibleScreens++
        CampusPrintRun.refresh(model)
    }

    override fun onStop() {
        CampusPrintRun.visibleScreens--
        super.onStop()
    }

    private fun sharedUri(intent: Intent): Uri? =
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            ?: intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
            ?: intent.data

    companion object {
        fun print(context: Context, file: File, name: String) {
            context.startActivity(Intent(context, ReaderPrintActivity::class.java)
                .putExtra(Intent.EXTRA_STREAM, file.path).putExtra(Intent.EXTRA_TITLE, name))
        }
    }
}

/** Only the non-exported activity accepts a path in the app's own storage. */
class ReaderPrintActivity : CampusPrintActivity() {
    override val readerFile get() = intent.getStringExtra(Intent.EXTRA_STREAM)?.let(::File)
    override val readerName get() = intent.getStringExtra(Intent.EXTRA_TITLE)
}
