<div align="center">

<img src="docs/icon.png" width="96" alt="">

# Riffline

**Plug in your USB amp sim, pick your headphones and play.**

A free guitar app for Windows and Android, with its own amps, pedals, looper and tuner.

[**Download for Windows**](https://github.com/tommyboyle2610-eng/riffline/releases/latest/download/Riffline-Setup.exe) &nbsp;&nbsp; [**Download for Android**](https://github.com/tommyboyle2610-eng/riffline/releases/download/android-v1.1.0/Riffline-Android.apk)

[What's new](https://github.com/tommyboyle2610-eng/riffline/releases) &nbsp;&nbsp; [Set up](#set-up) &nbsp;&nbsp; [Bluetooth delay](#bluetooth-delay) &nbsp;&nbsp; [Troubleshooting](#troubleshooting)

<img src="docs/studio.webp" width="900" alt="Riffline's Play page on Windows in the Studio look, with a live waveform above the amp knobs and effects">

</div>

## On your phone

<p align="center">
<img src="docs/phone-play.webp" width="160" alt="Play page on a phone">
<img src="docs/phone-amp.webp" width="160" alt="Amp head look on a phone">
<img src="docs/phone-stomp.webp" width="160" alt="Pedals page on a phone">
<img src="docs/phone-looper.webp" width="160" alt="Looper on a phone">
<img src="docs/phone-glass.webp" width="160" alt="Glass look on a phone">
</p>

Plug the amp sim into your phone's USB-C port and Riffline looks for it by itself. It's laid out for one hand, with the volume, mute and record buttons on every page.

- **Change sounds** by swiping the name at the top.
- **Turn a knob** by sliding it sideways, or tap it for plus and minus buttons and an exact value.
- **Switch pedals** with the five buttons along the bottom of the Pedals page.
- **Keep playing with the screen off.** A notification shows Riffline is on and lets you turn it off.
- **No surprises.** If your headphones disconnect, the sound stops instead of coming out of the phone's speaker.

Recordings are saved to `Music/Riffline` on the phone, and you can share them from the app.

If something goes wrong, please [open an issue](https://github.com/tommyboyle2610-eng/riffline/issues) and say which phone you have.

## What you can do with it

### Get a good sound quickly

Start with a ready-made sound, from sparkling clean to doom metal, then turn the knobs until it's yours. You can keep your amp sim's own tone and add effects, or switch to one of Riffline's eight amps.

### Stomp on some pedals

Fuzz, Overdrive boost, High gain, Metalcore and Tremolo each have a big switch. On a PC you can also press 1 to 5 on your keyboard, or use a USB foot pedal that types numbers.

<img src="docs/stomp-box.webp" width="820" alt="The Stomp box page, with Overdrive boost and Tremolo switched on">

### Build up a loop

Record a riff, then keep adding layers, up to eight. Every layer can be turned up or down, muted, reversed, sped up, slowed down or deleted without touching the others.

<img src="docs/looper.webp" width="820" alt="The looper with three layers, each with its own level and speed">

### Describe a sound and let Gemini set the knobs

Type something like "warm blues that just breaks up" and Google Gemini turns it into a preset. If it's not quite right, ask for a change such as "a bit brighter, less echo". You can rename or delete any preset you've made. You'll need your own Google key, which is free to get.

<img src="docs/gemini.webp" width="820" alt="A preset called Porch glow that Gemini made from a description">

### Tune, practise and record

There's a tuner that can mute you while you use it, a metronome, and a recorder. You can play back, rename and delete your recordings inside the app.

<img src="docs/tuner.webp" width="820" alt="The tuner showing an A string in tune">

## Three looks, two levels of detail

Switch looks whenever you like. **Simple** shows the controls you'll use most, and **Advanced** adds the rest.

| Studio | Amp head | Glass |
| :---: | :---: | :---: |
| <img src="docs/studio.webp" alt="Studio look, in Advanced"> | <img src="docs/amp-head.webp" alt="Amp head look"> | <img src="docs/glass.webp" alt="Glass look"> |

## Set up

### Windows

1. **[Download the installer](https://github.com/tommyboyle2610-eng/riffline/releases/latest/download/Riffline-Setup.exe)** and open it.
2. If Windows says "unknown publisher", choose **More info**, then **Run anyway**. It says this because the app doesn't have a paid security certificate.
3. **Plug in your amp sim** with its USB cable. Riffline looks for an input called "USB Audio", and you can choose another one.
4. **Choose your headphones or speakers** under Output, and play.

A short tour shows you round the first time. You can watch it again from Settings.

For the least delay, use wired headphones or speakers.

### Android

You need Android 11 or later on a 64-bit phone. The screens are laid out for the Samsung Galaxy S26 and similar phones, held upright. Riffline isn't on Google Play.

1. **[Download the APK](https://github.com/tommyboyle2610-eng/riffline/releases/download/android-v1.1.0/Riffline-Android.apk)** on your phone.
2. Open it. When asked, **allow your browser to install unknown apps**, then install.
3. Open Riffline and **allow the microphone** (this is how Android delivers the amp sim's sound) and **notifications**.
4. **Plug the amp sim** into the phone's USB-C port.
5. Connect your headphones or speaker, and play. Tap the output at the top right to switch between them.

While Riffline's amp is on, it switches the amp sim's built-in amp off. It also controls the amp sim's level. Nothing is saved to the amp sim.

Riffline pauses for phone calls and carries on afterwards. If your headphones disconnect, the sound stops until they're back, so your guitar doesn't suddenly play out of the phone's speaker.

## Bluetooth delay

The amp sim uses the phone's USB-C port, so the Android app is designed around Bluetooth output. Bluetooth typically adds **100 to 300 milliseconds**, which means you hear each note noticeably after you play it. No app can remove this.

- If your headphones have a low-latency or gaming mode, turn it on. It helps.
- For tight live playing, use a wired output: a USB-C hub that has room for the amp sim and your headphones, or your phone's headphone jack if it has one.
- If a loop layer sounds late, open it and slide **Timing** to the left.

The same applies on a PC: wired is best.

## Permissions and privacy

Your playing and recordings stay on your PC or phone unless you share them.

| On Android | Why |
| --- | --- |
| Microphone | It's how Android delivers the amp sim's sound |
| Notifications | So you can see Riffline is playing with the screen off, and stop it |
| Installing unknown apps (your browser) | Needed once per browser to install an APK from outside Google Play |

Riffline goes online for two things:

- **Updates:** it checks this GitHub page for new versions. On Android, an update opens the download page for you to install it yourself.
- **Gemini:** only when you ask it for a sound. Google gets the words you type and your knob settings. With a free key, Google may use them to improve its products. Your key is kept encrypted on your device (in Windows' own password store on a PC).

## Questions

**Which amp sims does it work with?**
It should work with any that your PC or phone lists as a sound input. Riffline was made for a Gear4music amp sim that calls itself `AMP-SIM`. With that one it can also change the amp sim's level, and switch the amp sim's own amp off while you use Riffline's. It has only been tested with one unit, on Windows and a Samsung Galaxy S26.

**Does it work on a Mac or iPhone, or inside recording software?**
No. It runs on its own, on Windows and Android.

**How do updates work?**
Riffline checks for new versions. On Windows it asks before installing one, and you can turn the check off in Settings. On Android it opens the download page.

## Troubleshooting

| Problem | What to try |
| --- | --- |
| Crackles or pops | Turn on **Fix crackling** in Settings. It adds a little delay for a steadier sound. |
| Harsh or doubled sound | Two amps are probably running. Choose **Amp sim** to hear only your amp sim, or turn on **Control the amp sim over USB** in Settings so Riffline can switch its amp off while you use **Riffline amp**. |
| Notes are heard late | Bluetooth adds delay. See [Bluetooth delay](#bluetooth-delay). |
| Phone doesn't find the amp sim | Unplug it and plug it back in, check the cable carries data, and check Riffline has microphone permission in Android's settings. |
| APK won't install | Check your phone runs Android 11 or later, and that your browser is allowed to install unknown apps. |
| Feedback or howling | Use headphones, and don't send sound back to the amp sim. |

## Build it yourself

<details>
<summary><b>For developers</b></summary>

<br>

Both builds need [Node.js](https://nodejs.org) and [Rust](https://rustup.rs). Start with:

```
npm ci
```

**Windows**

```
npx tauri dev
npx tauri build --config "{\"bundle\":{\"createUpdaterArtifacts\":false}}"
```

The `--config` part skips the signed update files, which need a private key.

**Android**

You also need a JDK, the Android SDK and NDK r28, with `ANDROID_HOME` and `NDK_HOME` set, and the Rust target:

```
rustup target add aarch64-linux-android
npx tauri android build --apk --target aarch64
```

A phone only installs a signed APK. Put your own key's details in `src-tauri/gen/android/keystore.properties`, with `storeFile`, `password` and `keyAlias`, and the build signs it for you. Keep the key itself outside the project.

To see the phone layout in a browser, run `npx vite` and open `http://localhost:5199/?phone`.

**Tests**

To run the sound engine's tests, go to `src-tauri` and run `cargo test --lib`.

</details>

---

Riffline isn't affiliated with or endorsed by Gear4music, Samsung, Google or the maker of any amp sim, pedal or amplifier.
