package app.riffline.android

import android.content.Context
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.midi.MidiDevice
import android.media.midi.MidiDeviceInfo
import android.media.midi.MidiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import org.json.JSONArray
import org.json.JSONObject

/** Keeps the engine told about what's plugged in or paired, and opens the amp sim's control port. */
object Devices {
  private const val VID = 0x4C4A
  private const val PID = 0xC755
  private lateinit var audio: AudioManager
  private lateinit var usb: UsbManager
  private val main = Handler(Looper.getMainLooper())
  private var midi: MidiDevice? = null
  private var midiId = -1
  private var power: PowerManager.WakeLock? = null
  private var hadAmp = false

  fun start(c: Context) {
    if (::audio.isInitialized) return
    audio = c.getSystemService(AudioManager::class.java); usb = c.getSystemService(UsbManager::class.java)
    power = c.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Riffline:plugged").apply { setReferenceCounted(false) }
    tell(); call()
    if (Build.VERSION.SDK_INT >= 31) audio.addOnModeChangedListener(c.mainExecutor) { call() }
    audio.registerAudioDeviceCallback(object : AudioDeviceCallback() {
      override fun onAudioDevicesAdded(d: Array<out AudioDeviceInfo>?) = tell()
      override fun onAudioDevicesRemoved(d: Array<out AudioDeviceInfo>?) = tell()
    }, main)
    val m = c.getSystemService(MidiManager::class.java) ?: return
    val cb = object : MidiManager.DeviceCallback() {
      override fun onDeviceAdded(i: MidiDeviceInfo) = open(m, i)
      override fun onDeviceRemoved(i: MidiDeviceInfo) { if (i.id == midiId) close() }
    }
    if (Build.VERSION.SDK_INT >= 33) {
      m.registerDeviceCallback(MidiManager.TRANSPORT_MIDI_BYTE_STREAM, c.mainExecutor, cb)
      m.getDevicesForTransport(MidiManager.TRANSPORT_MIDI_BYTE_STREAM).forEach { open(m, it) }
    } else {
      @Suppress("DEPRECATION") m.registerDeviceCallback(cb, main)
      @Suppress("DEPRECATION") m.devices.forEach { open(m, it) }
    }
  }

  /** Ringing counts, so the phone can be heard. Also checked every second, for phones that can't say when this changes. */
  fun call() { if (::audio.isInitialized) Native.call(when (audio.mode) { AudioManager.MODE_RINGTONE, AudioManager.MODE_IN_CALL, AudioManager.MODE_IN_COMMUNICATION -> true; else -> false }) }

  private fun isAmp(d: UsbDevice) = d.vendorId == VID && d.productId == PID
  private fun plain(s: String) = s.lowercase().filter { it.isLetterOrDigit() }

  private fun open(m: MidiManager, i: MidiDeviceInfo) {
    if (midiId != -1 || i.type != MidiDeviceInfo.TYPE_USB || i.inputPortCount < 1 || i.outputPortCount < 1) return
    @Suppress("DEPRECATION") val d = i.properties.getParcelable<UsbDevice>(MidiDeviceInfo.PROPERTY_USB_DEVICE)
    val name = plain(i.properties.getString(MidiDeviceInfo.PROPERTY_NAME) ?: "")
    // Riffline also asks the device to identify itself before it does anything else.
    if (if (d != null) !isAmp(d) else !name.contains("ampsim")) return
    midiId = i.id
    m.openDevice(i, { dev -> if (dev == null || midiId != i.id) { dev?.close(); if (midiId == i.id) midiId = -1 } else if (Native.midiOpen(dev)) midi = dev else { dev.close(); midiId = -1 } }, main)
  }
  private fun close() { Native.midiClose(); try { midi?.close() } catch (_: Exception) {}; midi = null; midiId = -1 }

  /** Android puts "USB-Audio - " in front of every USB device's name. */
  private fun name(d: AudioDeviceInfo) = d.productName?.toString().orEmpty().removePrefix("USB-Audio - ").trim()
  private fun isUsb(d: AudioDeviceInfo) = d.type == AudioDeviceInfo.TYPE_USB_DEVICE || d.type == AudioDeviceInfo.TYPE_USB_HEADSET

  private fun tell() {
    val ins = audio.getDevices(AudioManager.GET_DEVICES_INPUTS); val outs = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
    val plugged = try { usb.deviceList.values.any { isAmp(it) } } catch (_: Exception) { false }
    val usbIns = ins.filter { isUsb(it) }
    val amp = usbIns.firstOrNull { plain(name(it)).let { n -> n.contains("usbaudio") || n.contains("ampsim") } } ?: usbIns.singleOrNull()?.takeIf { plugged }
    val list = JSONArray(); val seen = HashSet<String>()
    fun add(d: AudioDeviceInfo, kind: String, label: String, input: Boolean, first: Boolean) {
      val key = "$kind:$label"; if (seen.add("$key$input")) list.put(JSONObject().put("key", key).put("id", d.id).put("name", label).put("kind", kind).put("input", input).put("first", first))
    }
    for (d in ins) when {
      d.id == amp?.id -> add(d, "amp", "Amp sim", true, true)
      isUsb(d) -> add(d, "usb", name(d).ifEmpty { "USB input" }, true, false)
      d.type == AudioDeviceInfo.TYPE_BUILTIN_MIC -> add(d, "mic", "Phone microphone", true, false)
    }
    val kinds = outs.mapNotNull { d -> when {
      isUsb(d) && amp != null && name(d) == name(amp) -> Triple(d, "amp", "Amp sim headphones")
      isUsb(d) -> Triple(d, "wired", name(d).ifEmpty { "USB headphones" })
      d.type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || d.type == AudioDeviceInfo.TYPE_WIRED_HEADSET || d.type == AudioDeviceInfo.TYPE_LINE_ANALOG -> Triple(d, "wired", "Wired headphones")
      d.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP || d.type == AudioDeviceInfo.TYPE_HEARING_AID || (Build.VERSION.SDK_INT >= 31 && (d.type == AudioDeviceInfo.TYPE_BLE_HEADSET || d.type == AudioDeviceInfo.TYPE_BLE_SPEAKER)) -> Triple(d, "bt", name(d).ifEmpty { "Bluetooth" })
      d.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> Triple(d, "speaker", "Phone speaker")
      else -> null
    } }
    // Wired has the least lag. The phone's own speaker is the last resort.
    val best = listOf("wired", "bt", "speaker").firstNotNullOfOrNull { k -> kinds.firstOrNull { it.second == k } }
    for (k in kinds) add(k.first, k.second, k.third, false, k == best)
    Native.devices(list.toString())
    // Plugged back in with the screen off: stay awake long enough for the sound to start.
    if (amp != null && !hadAmp) power?.acquire(10_000)
    hadAmp = amp != null
  }
}
