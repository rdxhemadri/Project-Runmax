package ai.runmax

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Notification action bridge: pause, resume and stop without opening the app. */
class RecordReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        val svc = Intent(context, RecordService::class.java).setAction(action)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            context.startForegroundService(svc)
        } else {
            context.startService(svc)
        }
    }
}
