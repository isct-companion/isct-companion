package app.isctcompanion.core

import android.app.DownloadManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.isctcompanion.design.t
import java.io.File

/** Downloads Core's selected APK and hands it to the system installer. */
class AppUpdater(private val context: Context) {
    private var update: AppUpdate? by mutableStateOf(null)
    val available: AppRelease? get() = update?.release
    var offer: AppRelease? by mutableStateOf(null)
        private set
    val upToDate: Boolean get() = update?.upToDate == true
    val checkFailed: Boolean get() = update?.checkFailed == true
    var checking: Boolean by mutableStateOf(false)
        private set
    var downloading: Boolean by mutableStateOf(false)
        private set

    fun apply(update: AppUpdate) {
        this.update = update
        offer = update.release.takeIf { update.prompt }
    }

    suspend fun check(session: Session) {
        checking = true
        try {
            session.checkAppUpdate().value()
        } catch (_: SdkException) {
            // Core reports a failed check in `checkFailed`.
        } finally {
            checking = false
        }
    }

    /** The prompt was answered; Core's next event confirms it. */
    fun answered(version: String) {
        if (offer?.version == version) offer = null
    }

    /** Downloads the APK, then opens the system installer on it. */
    fun install(release: AppRelease? = available) {
        release ?: return
        // The system asks once whether this app may install packages.
        if (!context.packageManager.canRequestPackageInstalls()) {
            context.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            return
        }
        val name = "IsctCompanion_${release.version}.apk"
        val file = File(context.getExternalFilesDir("updates"), name)
        file.delete()
        val downloads = context.getSystemService(DownloadManager::class.java)
        val id = downloads.enqueue(
            DownloadManager.Request(Uri.parse(release.url))
                .setTitle(t("appUpdater.isctcompanionVersion", "version" to release.version))
                .setMimeType(APK)
                .setDestinationInExternalFilesDir(context, "updates", name)
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED),
        )
        downloading = true
        ContextCompat.registerReceiver(
            context,
            object : BroadcastReceiver() {
                override fun onReceive(receiver: Context, intent: Intent) {
                    if (intent.getLongExtra(DownloadManager.EXTRA_DOWNLOAD_ID, -1) != id) return
                    context.unregisterReceiver(this)
                    downloading = false
                    if (succeeded(downloads, id) && file.exists()) open(file)
                }
            },
            IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE),
            ContextCompat.RECEIVER_EXPORTED,
        )
    }

    private fun succeeded(downloads: DownloadManager, id: Long): Boolean =
        downloads.query(DownloadManager.Query().setFilterById(id)).use { cursor ->
            cursor.moveToFirst() &&
                cursor.getInt(cursor.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)) == DownloadManager.STATUS_SUCCESSFUL
        }

    private fun open(file: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        context.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, APK)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    private companion object {
        const val APK = "application/vnd.android.package-archive"
    }
}
