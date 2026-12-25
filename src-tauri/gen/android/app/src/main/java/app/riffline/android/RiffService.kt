package app.riffline.android

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log

/** Keeps the guitar playing with the screen off or another app open, and says so in a notification. */
class RiffService : Service() {
  private val main = Handler(Looper.getMainLooper())
  private var wake: PowerManager.WakeLock? = null
  private var shown = -1
  private var quiet = 0
  private val tick = object : Runnable { override fun run() {
    val s = Native.state()
    // Unplugging the amp sim stops the sound. Wait a while, in case it comes straight back.
    if (s == 0) { if (++quiet > WAIT) { stopSelf(); return } } else quiet = 0
    if (s != shown) { shown = s; getSystemService(NotificationManager::class.java).notify(ID, note(s)) }
    main.postDelayed(this, 1000)
  } }

  override fun onBind(i: Intent?): IBinder? = null
  override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
    // Nothing to do if Android brings this back on its own: the sound engine went with the old process.
    if (Native.activity == null && i == null) { stopSelf(); return START_NOT_STICKY }
    val mic = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
    val play = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
    try { startForeground(ID, note(Native.state()), if (mic) play or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else play); withMic = mic }
    catch (e: Exception) {
      // The microphone type is refused if the app has just left the screen. Android ends the app if nothing is started at all.
      Log.w("Riffline", "service", e); withMic = false
      try { startForeground(ID, note(Native.state()), play) } catch (e: Exception) { Log.w("Riffline", "service", e); stopSelf(); return START_NOT_STICKY }
    }
    if (i?.action == OFF) { offAt = SystemClock.elapsedRealtime(); Native.silence(); stopForeground(STOP_FOREGROUND_REMOVE); stopSelf(); return START_NOT_STICKY }
    if (wake == null) wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Riffline:sound").apply { setReferenceCounted(false); acquire() }
    running = true; quiet = 0; main.removeCallbacks(tick); main.post(tick); return START_NOT_STICKY
  }
  override fun onDestroy() { running = false; withMic = false; main.removeCallbacks(tick); wake?.release(); wake = null; super.onDestroy() }
  /** Swiped away from the recent apps list. */
  override fun onTaskRemoved(i: Intent?) { Thread { Native.quit(); stopSelf(); android.os.Process.killProcess(android.os.Process.myPid()) }.start() }

  private fun note(s: Int): Notification {
    val nm = getSystemService(NotificationManager::class.java)
    nm.createNotificationChannel(NotificationChannel("on", "While Riffline is on", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
    val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
    val off = PendingIntent.getService(this, 1, Intent(this, RiffService::class.java).setAction(OFF), PendingIntent.FLAG_IMMUTABLE)
    return Notification.Builder(this, "on").setSmallIcon(R.drawable.ic_note).setContentTitle(if (s and 2 != 0) "Riffline is recording" else if (s == 0) "Waiting for your amp sim" else "Riffline is on")
      .setContentText("Tap to open").setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true).setCategory(Notification.CATEGORY_TRANSPORT).setVisibility(Notification.VISIBILITY_PUBLIC)
      .setForegroundServiceBehavior2().addAction(Notification.Action.Builder(null, "Turn off", off).build()).build()
  }
  private fun Notification.Builder.setForegroundServiceBehavior2() = if (android.os.Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) else this

  companion object { const val ID = 1; const val OFF = "off"; const val WAIT = 300; @Volatile var running = false; @Volatile var withMic = false; @Volatile var offAt = -10000L }
}
