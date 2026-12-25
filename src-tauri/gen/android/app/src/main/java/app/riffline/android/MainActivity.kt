package app.riffline.android

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class MainActivity : TauriActivity() {
  private val main = Handler(Looper.getMainLooper())
  private var web: WebView? = null
  private var askedAt = 0L
  private val mic = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { got ->
    val on = hasMic(); Native.mic(on)
    // Once it's been refused twice, Android stops asking and answers straight away. Settings is then the only way.
    if (!on && got.containsKey(Manifest.permission.RECORD_AUDIO) && SystemClock.elapsedRealtime() - askedAt < 500) startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
  }
  private var picked: Uri? = null
  private var picking: CountDownLatch? = null
  private val pick = registerForActivityResult(ActivityResultContracts.GetContent()) { picked = it; picking?.countDown() }
  private val tick = object : Runnable { override fun run() {
    Devices.call(); val on = Native.state() and 3 != 0
    if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    // Android only lets the guitar through with the screen off if the service started after the microphone was allowed.
    if (on && SystemClock.elapsedRealtime() - RiffService.offAt > 3000 && (!RiffService.running || (!RiffService.withMic && hasMic()))) try { startForegroundService(Intent(this@MainActivity, RiffService::class.java)) } catch (e: Exception) { Log.w("Riffline", "start", e) }
    main.postDelayed(this, 1000)
  } }

  override fun onCreate(savedInstanceState: Bundle?) {
    // The engine starts inside super.onCreate, so it needs its folders and devices first.
    Native.app = applicationContext; Native.activity = this
    Native.init(filesDir.path, File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC), "Riffline").path)
    Native.mic(hasMic()); Devices.start(applicationContext)
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    WindowCompat.getInsetsController(window, window.decorView).run { isAppearanceLightStatusBars = false; isAppearanceLightNavigationBars = false }
    ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { v, i ->
      val b = i.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(b.left, b.top, b.right, b.bottom); WindowInsetsCompat.CONSUMED
    }
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() { val w = web; if (w == null) moveTaskToBack(true) else w.evaluateJavascript("!!(window.riffBack && window.riffBack())") { if (it != "true") moveTaskToBack(true) } }
    })
  }
  @SuppressLint("ClickableViewAccessibility")
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView); web = webView
    webView.overScrollMode = View.OVER_SCROLL_NEVER; webView.isVerticalScrollBarEnabled = false; webView.isHapticFeedbackEnabled = true
    webView.setOnLongClickListener { webView.hitTestResult.type != WebView.HitTestResult.EDIT_TEXT_TYPE } // No text-selection pop-ups while holding a pedal.
    webView.settings.textZoom = minOf(webView.settings.textZoom, 115)
  }
  override fun onStart() { super.onStart(); Native.activity = this; Native.mic(hasMic()); Native.visible(true); main.removeCallbacks(tick); main.post(tick) }
  override fun onStop() { main.removeCallbacks(tick); Native.visible(false); super.onStop() }
  override fun onDestroy() { if (Native.activity === this) Native.activity = null; super.onDestroy() }

  private fun hasMic() = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
  fun askForMic() {
    if (hasMic()) { Native.mic(true); return }
    askedAt = SystemClock.elapsedRealtime()
    mic.launch(if (Build.VERSION.SDK_INT >= 33) arrayOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.POST_NOTIFICATIONS) else arrayOf(Manifest.permission.RECORD_AUDIO))
  }
  fun bars(color: String) { val c = Color.parseColor(color); findViewById<View>(android.R.id.content).setBackgroundColor(c); window.decorView.setBackgroundColor(c) }
  fun buzz(kind: String) { web?.performHapticFeedback(when (kind) { "on" -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.TOGGLE_ON else HapticFeedbackConstants.CONFIRM; "off" -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.TOGGLE_OFF else HapticFeedbackConstants.CLOCK_TICK; "edge" -> HapticFeedbackConstants.CONTEXT_CLICK; else -> HapticFeedbackConstants.CLOCK_TICK }) }

  /** Waits for the player to choose, then copies the file somewhere Riffline can read again later. */
  fun pickCabinet(): String {
    val l = CountDownLatch(1); picked = null; picking = l; runOnUiThread { try { pick.launch("audio/*") } catch (e: Exception) { l.countDown() } }
    if (!l.await(10, TimeUnit.MINUTES)) return ""; val u = picked ?: return ""
    val name = contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "Cabinet.wav"
    if (!name.endsWith(".wav", true)) return "!Cabinet files need to be WAV files."
    val to = File(File(filesDir, "cabinets").apply { mkdirs() }, name.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").takeLast(100))
    val from = contentResolver.openInputStream(u) ?: return "!That file couldn't be opened."
    from.use { i -> to.outputStream().use { o -> val b = ByteArray(65536); var n = 0L; while (true) { val r = i.read(b); if (r < 0) break; n += r; if (n > 40_000_000) { to.delete(); return "!That file is too big to be a cabinet." }; o.write(b, 0, r) } } }
    return to.path
  }
}
