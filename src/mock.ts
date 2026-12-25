// Stand-in backend for viewing the interface in a browser. Not used by the installed app.
import type { Layer, AmpState, Boot, Chain, Meter, Preset, Settings, Status } from './api'
let recs = [{ name: 'Riff 2026-12-25 14.02.11', path: 'a', secs: 42, modified: Date.now() / 1000 - 300 }, { name: 'Riff 2026-12-24 21.15.40', path: 'b', secs: 187, modified: Date.now() / 1000 - 60000 }]
const q0 = new URLSearchParams(location.search)
const b: Chain = { mode: 2, trim: 0, gateOn: true, gate: -62, compOn: false, comp: 4, driveOn: false, drive: 4, driveTone: 5, driveLevel: 5, odOn: false, od: 3, odTone: 5, odLevel: 6, hgOn: false, hg: 5, hgTone: 5, hgLevel: 5, fzOn: q0.has('fz'), fz: 6, fzTone: 5, fzLevel: 5, mcOn: false, mc: 6, mcLow: 5, mcHigh: 5, mcLevel: 5, trOn: q0.has('fz'), trRate: 5, trDepth: 6, amp: 3, gain: 5, bass: 5, mid: 6.5, treble: 5, presence: 5, master: 5, cabOn: true, cab: 2, eqOn: false, eq: [0, 0, 0, 0, 0], chorusOn: false, chorusRate: 0.8, chorusDepth: 5, chorusMix: 40, delayOn: true, delayMs: 380, delayFb: 35, delayMix: 25, reverbOn: true, reverbSize: 5, reverbMix: 20 }
const q = new URLSearchParams(location.search)
const settings: Settings = { chain: b, theme: (q.get('look') as any) || 'amp', onboarded: !q.has('new'), advanced: q.has('adv'), autoConnect: true, tray: true, closeAsked: false, mini: false, hotkeys: true, autostart: false, autoUpdate: true, ampControl: true, lowLatency: true, reduceMotion: false, extraBuffer: 0, bpm: 100, beats: 4, metroVol: 0.5, loopVol: 0.9, tunerMute: true, inputId: null, outputId: null, preset: 'Pub rock' }
const d = (id: string, name: string, x = {}) => ({ id, name, isDefault: false, bluetooth: false, isAmp: false, virt: false, ...x })
const inputs = [d('i1', 'Microphone (USB-Audio)', { isAmp: true }), d('i2', 'Microphone (K66)')], outputs = [d('o1', 'Speakers (High Definition Audio Device)', { isDefault: true }), d('o2', 'Headphones (WH-1000XM5)', { bluetooth: true }), d('o3', 'SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)', { virt: true })]
const off = q.has('off')
let status: Status = { inputs: off ? [inputs[1]] : inputs, outputs, input: off ? null : inputs[0], output: outputs[0], live: !off, running: !off, outRunning: !off, muted: false, volume: 0.6, error: null, latencyMs: 24, inRate: 48000, outRate: 48000, low: true, underruns: 0, recording: false, metro: false, playing: null, playSecs: 0, irName: null, tuner: false, feedbackRisk: false }
let amp: AmpState = off ? { state: 'missing', name: '', volume: 0, slot: 0 } : { state: 'ready', name: 'AMP-SIM_019', volume: 100, slot: 6 }
let presets: Preset[] = [['Straight through', 'Direct'], ['Quiet room', 'Effects'], ['Wide chorus', 'Effects'], ['Sunday clean', 'Clean'], ['Late jazz', 'Clean'], ['Porch blues', 'Crunch'], ['Pub rock', 'Crunch'], ['Stadium lead', 'Lead'], ['Tight metal', 'Metal'], ['Doom wall', 'Metal'], ['Slow tide', 'Ambient'], ['Round bass', 'Bass']].map(([name, style], i) => ({ name, style, factory: true, ampVolume: null, chain: name === 'Pub rock' ? b : { ...b, mode: i === 0 ? 0 : i < 3 ? 1 : 2, gain: 2 + i * 0.6, amp: i % 8, chorusOn: i % 3 === 2 } }))
if (q.has('sent')) { settings.preset = 'Straight through'; settings.chain = presets[0].chain }
const ls: Record<string, ((p: any) => void)[]> = {}
const emit = (e: string, p: any) => ls[e]?.forEach(f => f(p))
export const on = (e: string, f: (p: any) => void) => { (ls[e] ??= []).push(f) }
let loop = 0, loopAt = 0, len = 0 , ly: Layer[] = [], gone: Layer[] = [], kept: Layer[] = [], chain = b, backups: number[] = q.has('backs') ? [0, 11] : [], home = 6, beat = 0, rec = 0
export async function call(cmd: string, a: any): Promise<any> {
  const st = (x: Partial<Status>) => { status = { ...status, ...x }; setTimeout(() => emit('status', status)) }
  switch (cmd) {
    case 'set_chain': chain = a.chain; return
    case 'save_to_amp': await new Promise(r => setTimeout(r, 300)); if (q.has('fail')) throw 'Saving to slot 7 may not have worked: no reply. What was there is backed up, so you can put it back.'; backups = [...new Set([...backups, a.slot])]; home = amp.slot; amp = { ...amp, slot: a.slot }; setTimeout(() => emit('amp', amp), 80); return { backups, playing: !q.has('noswitch') }
    case 'amp_backups': return q.has('fail') ? [6] : backups
    case 'amp_follow': if (!a.fresh || amp.slot === home) return false; await new Promise(r => setTimeout(r, 500)); if (q.has('failback')) throw 'the amp sim could not be reached'; amp = { ...amp, slot: home }; setTimeout(() => emit('amp', amp), 80); return true
    case 'undo_amp_save': if (q.has('failundo')) throw 'Couldn\'t put slot 7 back: no reply. The backup is still here.'; backups = backups.filter(x => x !== a.slot); amp = { ...amp, slot: home }; setTimeout(() => emit('amp', amp), 80); return { backups, playing: true }
    case 'gemini_key': return !!a.key
    case 'gemini_make': await new Promise(r => setTimeout(r, q.has('slow') ? 6000 : 900)); if (q.has('gemfail')) throw 'Gemini is busy right now. Try again in a minute.'; return { name: 'Porch glow', why: 'A warm, early-breaking amp with a small room around it, so it stays soft until you dig in.', chain: { ...b, amp: 1, cab: 0, gain: a.change ? 6 : 5, delayOn: false } }
    case 'boot': return { version: '1.1.0', update: { state: q.has('upd') ? 'ready' : 'idle', version: '1.2.0', notes: 'New pedals and small fixes.', error: '', portable: q.has('portable') }, gemini: q.has('gem'), onAmp: q.has('sent') ? { name: 'Tight metal', slot: 6, own: false, playing: true, chain: presets[8].chain, preset: 'Tight metal' } : null, ampBackups: backups, settings, status, presets, amp, layers: ly, folder: 'C:\\Users\\you\\Music\\Riffline' } as Boot
    case 'set_volume': return st({ volume: a.v }); case 'set_mute': return st({ muted: a.on }); case 'set_live': return st({ live: a.on, running: a.on && !!status.input })
    case 'select_device': { const l = a.input ? inputs : outputs, x = l.find(z => z.id === a.id) ?? l[0]; return st(a.input ? { input: x } : { output: x }) }
    case 'set_metro': return st({ metro: a.on }); case 'set_tuner': return st({ tuner: a.on }); case 'amp_volume': amp = { ...amp, volume: a.v }; return setTimeout(() => emit('amp', amp), 80)
    case 'record': rec = a.on ? Date.now() : 0; st({ recording: a.on }); return a.on ? null : 'Riff 2026-12-25 14.02.11'
    case 'rename_recording': if (/[\\/:*?"<>|]/.test(a.name)) throw 'Names can\'t use \\ / : * ? " < > or |'; recs = recs.map(r => r.path === a.path ? { ...r, name: a.name } : r); return recs
    case 'delete_recording': recs = recs.filter(r => r.path !== a.path); return recs
    case 'recordings': return recs
    case 'play': return st({ playing: a.path, playSecs: a.path === 'b' ? 187 : 42 })
    case 'looper': { const now = Date.now(), nl = (rec: boolean): Layer => { const n = Math.max(0, ...ly.map(l => l.order)) + 1; return { id: [0, 1, 2, 3, 4, 5, 6, 7].find(i => !ly.some(l => l.id === i))!, order: n, rec, vol: 1, mute: false, speed: 1, rev: false, nudge: 0, peaks: Array.from({ length: 48 }, (_, i) => Math.abs(Math.sin(i * 0.9 * n) * Math.exp(-(i % (12 / n + 4)) / 6)) * 0.7) } }
      if (a.cmd === 'clear') { loop = 0; kept = ly; ly = []; gone = [] } else if (a.cmd === 'stop') loop = 4; else if (a.cmd === 'undo') { gone.push(ly[ly.length - 1]); ly = ly.slice(0, -1) } else if (a.cmd === 'restore') { if (loop === 0) { ly = kept; kept = []; loop = 2; loopAt = now } else { const g = gone.pop(); if (g) ly = [...ly, g].sort((x, y) => x.order - y.order) } }
      else { if (loop === 1) { len = (now - loopAt) / 1000; loopAt = now } if (loop === 0) { loopAt = now; ly = [nl(true)] } if (loop === 2 && ly.length < 8) ly = [...ly, nl(true)]; loop = loop === 2 && ly.length >= 8 && !ly[7].rec ? 2 : [1, 2, 3, 2, 2][loop]; if (loop === 2) ly = ly.map(l => ({ ...l, rec: false })) } return emit('layers', ly) }
    case 'layer': { if (a.key === 'delete') { const g = ly.find(l => l.id === a.id)!; if (ly.length === 1) { kept = ly; loop = 0 } else gone.push(g); ly = ly.filter(l => l.id !== a.id) } else ly = ly.map(l => l.id === a.id ? { ...l, [a.key]: a.key === 'mute' || a.key === 'rev' ? a.value > 0.5 : a.value } : l); return emit('layers', ly) }
    case 'save_preset': presets = [...presets.filter(p => p.name !== a.name), { name: a.name, style: 'Yours', factory: false, ampVolume: a.ampVolume, chain }]; return presets
    case 'delete_preset': presets = presets.filter(p => p.name !== a.name); return presets
  }
}
if (q.has('loop')) for (const c of ['main', 'main', 'main', 'main', 'main', 'main']) call('looper', { cmd: c }), len = 3.2
let ph = 0, env = 0
if (!off) setInterval(() => {
  const t = Date.now() / 1000; if (Math.random() < 0.05) env = 0.5 + Math.random() * 0.4; env *= 0.965
  const wave = Array.from({ length: 64 }, () => { ph += 0.55; return Math.sin(ph) * env * (0.6 + 0.4 * Math.sin(ph * 0.37)) }); beat = Math.floor(t / 0.6)
  emit('meter', { input: env * 0.7, l: env * 0.8, r: env * 0.75, gate: 1, limit: 1, wave, loopState: loop, loopPos: loop > 1 && len ? ((Date.now() - loopAt) / 1000 % len) / len : 0, loopSecs: loop === 1 ? (Date.now() - loopAt) / 1000 : loop ? len : 0, loopTurn: len ? Math.floor((Date.now() - loopAt) / 1000 / len) % 4 : 0, loopGone: loop === 0 ? kept.length > 0 : gone.length > 0, beat: status.metro ? beat : 0, beatInBar: beat % 4, recSecs: rec ? (Date.now() - rec) / 1000 : 0, playPos: status.playing ? t % 42 : 0, pitch: status.tuner ? { hz: 110.3, note: 'A', octave: 2, cents: Math.sin(t) * 14 } : null } as Meter)
}, 33)
