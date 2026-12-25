# Riffline

A Windows app for playing guitar through a USB amp sim. Plug it in, pick your headphones or speakers, and play.

## Download

Get `Riffline-Setup.exe` from the [latest release](https://github.com/tommyboyle2610-eng/riffline/releases/latest). Riffline checks for new versions by itself and asks before installing them.

Windows may say "unknown publisher" the first time, because the app isn't code-signed. Choose **More info**, then **Run anyway**.

## What it does

- Plays your amp sim through any output, with low lag
- Adds effects, or replaces the amp sim's tone with Riffline's own amps and cabinets
- Stomp box page for your mouse, number keys or a USB foot pedal that types numbers, with fuzz, overdrive boost, high gain, metalcore and tremolo pedals
- Presets, including ones made from a description with your own Google Gemini key
- Tuner, metronome, recorder and a looper with editable layers
- Three looks, each with Simple and Advanced controls
- For amp sims that identify as `AMP-SIM`: change the level and save sounds to its slots over USB

Riffline backs up a slot before replacing it. Saving to the amp sim has only been tested on one device, so use it at your own risk.

## Privacy

Audio and recordings stay on your PC. Riffline goes online for two things: checking this page for updates, which you can turn off, and Gemini, only when you ask it for a sound. Gemini gets the words you type and your knob settings. Your key is kept in Windows Credential Manager.

## Build it yourself

Needs Windows, Node.js and Rust.

```
npm install
npx tauri dev
npx tauri build --config "{\"bundle\":{\"createUpdaterArtifacts\":false}}"
```

Engine tests: `cd src-tauri` then `cargo test --lib`.

Riffline isn't affiliated with or endorsed by the maker of any amp sim, pedal or amplifier.
