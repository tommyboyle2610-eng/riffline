package app.riffline.android

import android.content.Context
import android.content.Intent
import android.media.midi.MidiDevice
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The Kotlin half of the bridge. `phone.rs` is the other half, and `ask` is what it calls. */
object Native {
  init { System.loadLibrary("riffline_lib") }
  @JvmStatic external fun init(files: String, music: String)
  @JvmStatic external fun devices(json: String)
  @JvmStatic external fun mic(on: Boolean)
  @JvmStatic external fun visible(on: Boolean)
  /** A phone call has started or ended. */
  @JvmStatic external fun call(on: Boolean)
  /** Adds up 1 while there's sound to keep going, 2 while recording, 4 while on but waiting, 8 during a phone call. */
  @JvmStatic external fun state(): Int
  @JvmStatic external fun silence()
  /** Saves everything and lets go of the amp sim. The process has to end afterwards. */
  @JvmStatic external fun quit()
  @JvmStatic external fun midiOpen(device: MidiDevice): Boolean
  @JvmStatic external fun midiClose()

  lateinit var app: Context
  @Volatile var activity: MainActivity? = null

  /** Called from Rust, never on the main thread. An answer starting with "!" is an error to show. */
  @JvmStatic fun ask(op: String, arg: String): String = try {
    when (op) {
      "ready" -> ""
      "mic" -> ui { it.askForMic() }
      "bars" -> ui { it.bars(arg) }
      "buzz" -> ui { it.buzz(arg) }
      "pick" -> activity?.pickCabinet() ?: ""
      "open" -> ui { it.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(arg))) }
      "share" -> share(File(arg))
      "key-get" -> readKey()
      "key-set" -> { writeKey(arg); "" }
      "quit" -> { app.stopService(Intent(app, RiffService::class.java)); ui { it.finishAndRemoveTask() }; Thread.sleep(250); android.os.Process.killProcess(android.os.Process.myPid()); "" }
      else -> "!Your phone doesn't know how to do that."
    }
  } catch (e: Exception) { Log.w("Riffline", op, e); "!Your phone couldn't do that." }

  private fun ui(f: (MainActivity) -> Unit): String {
    val a = activity ?: return ""
    a.runOnUiThread { try { f(a) } catch (e: Exception) { Log.w("Riffline", "ui", e) } }
    return ""
  }

  private fun share(f: File): String {
    val uri = FileProvider.getUriForFile(app, "${app.packageName}.fileprovider", f)
    val send = Intent(Intent.ACTION_SEND).setType("audio/wav").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = android.content.ClipData.newRawUri(f.name, uri)
    return ui { it.startActivity(Intent.createChooser(send, f.nameWithoutExtension)) }
  }

  /* The player's Gemini key is encrypted with one that never leaves Android's Keystore. */
  private const val ALIAS = "riffline"
  private fun prefs() = app.getSharedPreferences("secret", Context.MODE_PRIVATE)
  private fun secret(): SecretKey {
    val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
      init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
      generateKey()
    }
  }
  private fun writeKey(k: String) {
    if (k.isEmpty()) { prefs().edit().clear().commit(); return }
    val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, secret()) }
    prefs().edit().putString("gemini", Base64.encodeToString(c.iv + c.doFinal(k.toByteArray()), Base64.NO_WRAP)).commit()
  }
  private fun readKey(): String {
    val b = Base64.decode(prefs().getString("gemini", null) ?: return "", Base64.NO_WRAP)
    return try { String(Cipher.getInstance("AES/GCM/NoPadding").run { init(Cipher.DECRYPT_MODE, secret(), GCMParameterSpec(128, b, 0, 12)); doFinal(b, 12, b.size - 12) }) }
    catch (e: Exception) { prefs().edit().clear().commit(); "" } // Restored from another phone, whose Keystore we don't have.
  }
}
