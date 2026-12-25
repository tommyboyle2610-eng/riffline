<div align="center">

<img src="docs/icon.png" width="96" alt="">

# Riffline

**Plug in your USB amp sim, pick your headphones and play.**

A free guitar app for Windows, with its own amps, pedals, looper and tuner.

[**Download Riffline for Windows**](https://github.com/tommyboyle2610-eng/riffline/releases/latest/download/Riffline-Setup.exe)

[What's new](https://github.com/tommyboyle2610-eng/riffline/releases) &nbsp;&nbsp; [Get started](#get-started) &nbsp;&nbsp; [Questions](#questions)

<img src="docs/studio.webp" width="900" alt="Riffline's Play page in the Studio look, with a live waveform above the amp knobs and effects">

</div>

## What you can do with it

### Get a good sound quickly

Start with a ready-made sound, from sparkling clean to doom metal, then turn the knobs until it's yours. You can keep your amp sim's own tone and add effects, or switch to one of Riffline's eight amps.

### Stomp on some pedals

Fuzz, Overdrive boost, High gain, Metalcore and Tremolo each have a big switch. Click them, press 1 to 5 on your keyboard, or use a USB foot pedal that types numbers.

<img src="docs/stomp-box.webp" width="820" alt="The Stomp box page, with Overdrive boost and Tremolo switched on">

### Build up a loop

Record a riff, then keep adding layers. Every layer can be turned up or down, muted, reversed, sped up, slowed down or deleted without touching the others.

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

## Get started

1. **[Download the installer](https://github.com/tommyboyle2610-eng/riffline/releases/latest/download/Riffline-Setup.exe)** and open it.
2. If Windows says "unknown publisher", choose **More info**, then **Run anyway**. It says this because the app doesn't have a paid security certificate.
3. **Plug in your amp sim** with its USB cable. Riffline looks for an input called "USB Audio", and you can choose another one.
4. **Choose your headphones or speakers** under Output, and play.

A short tour shows you round the first time. You can watch it again from Settings.

**For the least delay, use wired headphones or speakers.** Bluetooth adds a delay that no app can remove.

## Questions

**Which amp sims does it work with?**
It should work with any that Windows lists as a sound input. Riffline was made for a Gear4music amp sim that calls itself `AMP-SIM`. With that one it can also change the amp sim's level, and switch the amp sim's own amp off while you use Riffline's. It has only been tested with one unit.

**I'm hearing crackles. What can I do?**
Turn on **Fix crackling** in Settings. It adds a little delay in exchange for a steadier sound.

**It sounds harsh or doubled.**
Two amps are probably running at once. Choose **Amp sim** to hear only your amp sim, or turn off the amp and cabinet on it while you use **Riffline amp**.

**Does it work on a Mac, or inside recording software?**
No. It's a Windows app that runs on its own.

**How do updates work?**
Riffline checks for new versions and asks before installing one. You can turn the check off in Settings.

## Your privacy

Your playing and recordings stay on your PC. Riffline goes online for two things:

- **Updates:** it checks this page for new versions.
- **Gemini:** only when you ask it for a sound. Google gets the words you type and your knob settings. With a free key, Google may use them to improve its products. Your key is kept in Windows' own password store.

<details>
<summary><b>For developers: build it yourself</b></summary>

<br>

You'll need Windows, Node.js and Rust.

```
npm install
npx tauri dev
npx tauri build --config "{\"bundle\":{\"createUpdaterArtifacts\":false}}"
```

To run the sound engine's tests, go to `src-tauri` and run `cargo test --lib`.

</details>

---

Riffline isn't affiliated with or endorsed by the maker of any amp sim, pedal or amplifier.
