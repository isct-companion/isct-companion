package app.isctcompanion.features.print

import app.isctcompanion.R
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.util.Log
import app.isctcompanion.design.t

/**
 * Keeps the app awake while a print job is read and sent. HyperOS freezes an
 * app in the background within seconds (as it does a browser sign-in, see
 * `SignInService`): the job would wait, half sent, until the app is opened
 * again. Android ends a short service after three minutes at most.
 */
class CampusPrintSending : Service() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, t("tools.campusPrinter.campusPrinter"), NotificationManager.IMPORTANCE_LOW),
        )
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(t("tools.campusPrinter.campusPrinter"))
            .setContentText(t("campusPrint.window.sending"))
            .setOngoing(true)
            .build()
        startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int) = stopSelf()

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val CHANNEL = "campus-print"
        private const val ID = 7302
        private const val TAG = "isct-print"
        private var held = 0

        @Synchronized
        fun hold(context: Context) {
            held += 1
            if (held > 1) return
            try {
                context.startForegroundService(Intent(context, CampusPrintSending::class.java))
            } catch (error: Exception) {
                // Not allowed now: the job still runs, only without the guard.
                Log.w(TAG, "Could not keep the app awake for printing", error)
            }
        }

        @Synchronized
        fun release(context: Context) {
            held -= 1
            if (held == 0) context.stopService(Intent(context, CampusPrintSending::class.java))
        }
    }
}
