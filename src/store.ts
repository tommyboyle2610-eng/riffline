import { useEffect, useRef, useSyncExternalStore } from 'react'
import { flushSync } from 'react-dom'
import { AmpSave, AmpState, Boot, Idea, News, OnAmp, call, Chain, Layer, Look, Meter, native, on, Preset, Settings, Status, win } from './api'

export type Page = 'play' | 'stomp' | 'tuner' | 'looper' | 'metronome' | 'recordings' | 'presets' | 'settings'
export interface State { settings: Settings; status: Status; presets: Preset[]; amp: AmpState; folder: string; layers: Layer[]; page: Page; draft: string; heard: boolean; asking: boolean; tour: boolean; ampBackups: number[]; toAmp: boolean; saved: AmpSave | null; failed: { slot: number; text: string } | null; names: Record<number, string>; onAmp: OnAmp | null; gemini: boolean; update: News; version: string; made: { name: string; why: string } | null; gem: { busy: 'new' | 'change' | null; text: string; bad: string | null }; toast: { id: number; text: string; bad: boolean; action?: Action } | null }
interface AmpSaved { backups: number[]; playing: boolean }
/** With Riffline's amp on, the amp sim's own amp goes off, as long as the amp sim is what's being played. */
const ampMode = (mode: number) => mode === 2 && !S.status.input?.isAmp ? 1 : mode
const sendFollow = latest((v: { mode: number; fresh: boolean }) => { pending++; return call('amp_follow', v).finally(() => { pending-- }).catch(e => { if (v.mode === 2) toast(`${e} If this sounds harsh, turn off its amp and cabinet`, true) }) })
const follow = (mode: number, fresh: boolean) => { if (win.label !== 'mini' && S.amp.state === 'ready') sendFollow({ mode: ampMode(mode), fresh }) }
let going: { p?: Preset; patch?: Partial<Chain> } | null = null
export interface Action { l: string; f: () => void }
let S: State
const subs = new Set<() => void>()
const set = (p: Partial<State>) => { S = { ...S, ...p }; subs.forEach(f => f()) }
export const put = set
export const get = () => S
export function useS<T>(sel: (s: State) => T): T { return useSyncExternalStore(f => { subs.add(f); return () => subs.delete(f) }, () => sel(S)) }

export const idle: Meter = { input: 0, l: 0, r: 0, gate: 1, limit: 1, wave: [], loopState: 0, loopPos: 0, loopSecs: 0, loopTurn: 0, loopGone: false, beat: 0, beatInBar: 0, recSecs: 0, playPos: 0, pitch: null }
let M = idle, meterAt = 0
const msubs = new Set<() => void>()
/** Re-renders only when the selected number or string changes, so 30 updates a second stay cheap. */
export function useMeter<T extends string | number | boolean | null>(sel: (m: Meter) => T): T { return useSyncExternalStore(f => { msubs.add(f); return () => msubs.delete(f) }, () => sel(M)) }
/** Smoothed levels, 0 to 1, for animation frames. */
export const fx = { in: 0, out: 0, limit: 0, m: idle, hist: new Float32Array(512), head: 0 }
const unit = (x: number) => x < 0.001 ? 0 : Math.min(1, Math.max(0, (20 * Math.log10(x) + 60) / 60))
const frames = new Set<(dt: number, t: number) => void>()
let last = 0
function tick(t: number) {
  if (t - last < 12.5) { requestAnimationFrame(tick); return } // about 60 a second, whatever the screen runs at
  const dt = Math.min(0.05, (t - last) / 1000); last = t; const stale = t - meterAt > 250
  const a = stale ? 0 : unit(M.input), b = stale ? 0 : unit(Math.max(M.l, M.r)), k = (v: number, g: number) => g + (v - g) * (1 - Math.exp(-dt * (v > g ? 38 : 5)))
  fx.in = k(a, fx.in); fx.out = k(b, fx.out); fx.limit = stale ? 0 : Math.max(1 - M.limit, fx.limit * Math.exp(-dt * 6)); fx.m = M
  frames.forEach(f => f(dt, t)); requestAnimationFrame(tick)
}
export function useFrame(cb: (dt: number, t: number) => void) { const r = useRef(cb); r.current = cb; useEffect(() => { const f = (d: number, t: number) => r.current(d, t); frames.add(f); return () => { frames.delete(f) } }, []) }

let tn = 0
export const toast = (text: string, bad = false, action?: Action) => { const id = ++tn; set({ toast: { id, text, bad, action } }); setTimeout(() => { if (S.toast?.id === id) set({ toast: null }) }, action ? 8000 : bad ? 6500 : 3000) }
let gemJob = 0
export const closeToast = () => set({ toast: null })
export const run = async <T,>(cmd: string, a: Record<string, unknown> = {}) => { try { return await call<T>(cmd, a) } catch (e) { toast(String(e), true); return undefined } }

export async function start() {
  const b = await call<Boot>('boot'); S = { ...b, page: (!native && new URLSearchParams(location.search).get('page') as Page) || 'play', toast: null, draft: '', heard: false, asking: false, tour: false, toAmp: false, saved: null, failed: null, made: null, gem: { busy: null, text: '', bad: null }, names: b.onAmp ? { [b.onAmp.slot]: b.onAmp.name } : {} }; look(b.settings.theme)
  let warned = false
  on('update', (u: News) => { const was = S.update.state; set({ update: u }); if (u.state === 'ready' && was !== 'ready') toast(`Riffline ${u.version} is ready`, false, { l: 'See update', f: () => act.page('settings') }) })
  on('ask-close', () => set({ asking: true }))
  on('status', (s: Status) => { const swapped = !!s.input?.isAmp !== !!S.status.input?.isAmp; if (swapped) setTimeout(() => follow(S.settings.chain.mode, false)); if (!s.running && S.heard) set({ heard: false }); if (!warned && s.running && s.underruns >= 4 && !steady(S.settings)) { warned = true; toast('Hearing crackles?', false, { l: 'Fix crackling', f: () => act.steady(true) }) } if (s.error && s.error !== S.status.error) toast(s.error, true); set({ status: hold.volume ? { ...s, volume: S.status.volume } : s }) })
  on('settings', ({ src, settings }: { src: string; settings: Settings }) => { if (src !== win.label) { look(settings.theme); set({ settings }) } })
  const ready = () => { if (S.amp.state === 'ready') follow(S.settings.chain.mode, false) }; setTimeout(ready, 0)
  on('amp', (amp: AmpState) => { const was = S.amp.state; set({ amp: hold.amp ? { ...amp, volume: S.amp.volume } : amp }); if (was !== 'ready') ready() })
  on('meter', (m: Meter) => { M = m; meterAt = performance.now(); if (!S.heard && m.input > 0.01 && S.status.running) set({ heard: true }); for (const v of m.wave) { fx.hist[fx.head] = v; fx.head = (fx.head + 1) % 512 } msubs.forEach(f => f()) })
  on('layers', (l: Layer[]) => set({ layers: l.map(x => { const e = editing[x.id]; return e && e.until > performance.now() ? { ...x, [e.key]: e.v } : x }) }))
  on('saved', (n: string) => toast(`Saved ${n}`)); on('problem', (p: string) => toast(p, true)); requestAnimationFrame(tick)
}
/** Sends only the newest value while something is being dragged. */
export function latest(send: (v: any) => Promise<unknown>) { let busy = false, next: { v: any } | null = null; const go = async (v: any) => { if (busy) { next = { v }; return } busy = true; await send(v); busy = false; if (next) { const n = next.v; next = null; go(n) } }; return go }
const hold = { volume: false, amp: false }
const holder = (k: 'volume' | 'amp', ms: number) => { let t = 0; return () => { hold[k] = true; clearTimeout(t); t = window.setTimeout(() => { hold[k] = false }, ms) } }
const hv = holder('volume', 400), ha = holder('amp', 900)
let pending = 0
const sent = async () => { while (pending) await new Promise(r => setTimeout(r, 10)) }
const sendChain = latest(async v => { pending++; try { await run('set_chain', v) } finally { pending-- } }), sendVol = latest(v => run('set_volume', { v })), sendAmp = latest(v => run('amp_volume', { v }))
/** Keeps a dragged layer control under the pointer while the engine catches up. */
const editing: Record<number, { key: string; v: number; until: number }> = {}, sendLayer = latest(v => run('layer', v))
/** Safer buffering, at the cost of a little lag. */
export const steady = (s: Settings) => !s.lowLatency && s.extraBuffer >= 10
export const same = (a: Chain, b: Chain) => (Object.keys(a) as (keyof Chain)[]).every(k => k === 'eq' ? a.eq.every((x, i) => Math.abs(x - b.eq[i]) < 0.01) : typeof a[k] === 'number' ? Math.abs((a[k] as number) - (b[k] as number)) < 0.01 : a[k] === b[k])
/** The picked preset, and whether the sound has moved away from it. */
export const current = (s: State) => s.presets.find(p => p.name === s.settings.preset)
/** The Riffline sound the amp sim is playing on its own, if that's what's being heard. */
export const playingOnAmp = (s: State) => s.onAmp && s.settings.chain.mode < 2 && s.amp.slot === s.onAmp.slot ? s.onAmp : null
export const changed = (s: State) => { const p = current(s); return !!p && !same(p.chain, s.settings.chain) }
const calm = () => S.settings.reduceMotion || matchMedia('(prefers-reduced-motion: reduce)').matches
function transit(kind: 'look' | 'fade', go: () => void) { const d = document as any; if (!d.startViewTransition || calm()) return go(); document.documentElement.dataset.vt = kind; d.startViewTransition(go) }
const look = (l: Look) => { document.documentElement.dataset.look = l }

export const act = {
  page: (page: Page, draft = '') => set({ page, draft }),
  asking: (asking: boolean) => set({ asking }),
  tour: (tour: boolean) => set(tour ? { tour, page: 'play' } : { tour }),
  level: (advanced: boolean) => { if (advanced !== S.settings.advanced) transit('fade', () => flushSync(() => { act.option('advanced', advanced) })) },
  steady(on: boolean) { set({ settings: { ...S.settings, lowLatency: !on, extraBuffer: on ? 10 : 0 } }); run('set_option', { key: 'steady', value: on }) },
  /** Applies a change that has a side effect the player didn't ask for, and offers a way back. */
  chainWithUndo(p: Partial<Chain>, text: string) { const c = S.settings.chain, back = Object.fromEntries(Object.keys(p).map(k => [k, c[k as keyof Chain]])) as Partial<Chain>; act.chain(p); toast(text, false, { l: 'Undo', f: () => act.chain(back) }) },
  async loopGone(cmd: string, a: Record<string, unknown> = {}) { await run(cmd, a); toast('Loop cleared', false, { l: 'Undo', f: () => run('looper', { cmd: 'restore' }) }) },
  chain(p: Partial<Chain>, preset: string | null = S.settings.preset) { const chain = { ...S.settings.chain, ...p }, picked = preset !== S.settings.preset; if (picked || chain.mode !== S.settings.chain.mode) follow(chain.mode, picked && chain.mode > 0 && !S.onAmp); set({ settings: { ...S.settings, chain, preset } }); sendChain({ chain, preset }) },
  volume(v: number) { hv(); set({ status: { ...S.status, volume: v } }); sendVol(v) },
  ampVolume(v: number) { ha(); const n = Math.round(v); if (n !== S.amp.volume) { set({ amp: { ...S.amp, volume: n } }); sendAmp(n) } },
  layer(id: number, key: 'vol' | 'nudge', v: number) { editing[id] = { key, v, until: performance.now() + 250 }; set({ layers: S.layers.map(l => l.id === id ? { ...l, [key]: v } : l) }); sendLayer({ id, key, value: v }) },
  async option<K extends keyof Settings>(key: K, value: Settings[K]) { const old = S.settings[key]; set({ settings: { ...S.settings, [key]: value } }); try { await call('set_option', { key, value }) } catch (e) { set({ settings: { ...S.settings, [key]: old } }); toast(String(e), true) } },
  look(l: Look, at?: { x: number; y: number }) {
    if (l === S.settings.theme) return; const go = () => { look(l); flushSync(() => { act.option('theme', l) }) }
    const r = document.documentElement.style; r.setProperty('--vx', `${at?.x ?? innerWidth / 2}px`); r.setProperty('--vy', `${at?.y ?? innerHeight / 2}px`); transit('look', go)
  },
  revert() { const p = current(S); if (!p) return; const was = S.settings.chain; act.chain(p.chain); toast(`Back to ${p.name}`, false, { l: 'Undo', f: () => act.chain(was, p.name) }) },
  step(d: number) { const l = S.presets; if (!l.length) return; const i = l.findIndex(p => p.name === S.settings.preset), c = S.settings.chain, n = S.settings.preset; if (n && changed(S) && !S.onAmp) toast(`Your changes to ${n} weren't saved`, false, { l: 'Undo', f: () => act.chain(c, n) }); act.preset(l[i < 0 ? 0 : (i + d + l.length) % l.length]) },
  async keep() { const p = current(S); if (!p || p.factory) { let n = 2; const base = (p?.name ?? 'My sound').replace(/ \d+$/, ''); while (S.presets.some(x => x.name.toLowerCase() === `${base} ${n}`.toLowerCase())) n++; act.page('presets', p ? `${base} ${n}` : base) } else { const old = p.chain, c = S.settings.chain; if (await act.savePreset(p.name, p.ampVolume, true)) toast(`Updated ${p.name}`, false, { l: 'Undo', f: async () => { act.chain(old, p.name); await sent(); if (await act.savePreset(p.name, p.ampVolume, true)) act.chain(c, p.name) } }) } },
  toAmp: (toAmp: boolean) => set(toAmp ? { toAmp, page: 'presets', draft: '' } : { toAmp, saved: null, failed: null }),
  another: () => set({ saved: null }),
  /** Puts Riffline's sound (or the amp sim's own) in a slot. Afterwards Riffline steps aside, so the sound isn't processed twice. */
  async saveToAmp(slot: number, own: boolean, name: string) {
    await sent(); const c = S.settings.chain, p = S.settings.preset; let r: AmpSaved
    try { r = await call<AmpSaved>('save_to_amp', { slot, own, name }) } catch (e) { toast(String(e), true); const b = await call<number[]>('amp_backups').catch(() => S.ampBackups); set({ ampBackups: b, failed: { slot, text: String(e) } }); return }
    const direct = S.presets.find(x => x.factory && x.chain.mode === 0), what = { name, slot, own, playing: r.playing }, was = S.onAmp
    set({ ampBackups: r.backups, saved: what, failed: null, names: { ...S.names, [slot]: name }, onAmp: own ? was && r.playing ? { ...was, slot } : was : { ...what, chain: was?.chain ?? c, preset: was ? was.preset : p }, amp: r.playing ? { ...S.amp, slot } : S.amp })
    if (!own) { if (direct) act.chain(direct.chain, direct.name); else act.chain({ mode: 0, gateOn: false }, null) }
    toast(`${name} saved to slot ${slot + 1}`, false, { l: 'Undo', f: () => act.undoAmpSave(slot) })
  },
  async undoAmpSave(slot: number) {
    const r = await run<AmpSaved>('undo_amp_save', { slot }); if (!r) return; const o = S.onAmp?.slot === slot ? S.onAmp : null, { [slot]: _, ...names } = S.names
    set({ ampBackups: r.backups, saved: null, failed: null, names, onAmp: o ? null : S.onAmp }); if (o && S.settings.chain.mode < 2) act.chain(o.chain, o.preset)
    toast(r.playing ? `Slot ${slot + 1} is back as it was` : `Slot ${slot + 1} is back as it was. Choose your slot again on the amp sim`)
  },
  /** Back to playing through Riffline: the amp sim returns to the sound it had, so two amps don't stack up. If more is picked while that happens, the last pick wins. */
  async back(p?: Preset, patch?: Partial<Chain>) {
    const o = S.onAmp; if (!o) return; const busy = going; going = { p, patch }; if (busy) return
    let r = false, bad = false; try { r = await call<boolean>('amp_follow', { mode: ampMode(going.p?.chain.mode ?? going.patch?.mode ?? o.chain.mode), fresh: true }) } catch { bad = true }
    const n = going; going = null; set({ onAmp: null, saved: null }); if (n.p) act.preset(n.p); else act.chain({ ...o.chain, ...n.patch }, o.preset)
    if (bad) toast(`The amp sim didn't go back, so it may still be playing ${o.name}. If this sounds harsh, choose your usual slot on it`, true); else toast(r ? `Playing through Riffline. ${o.name} is still in slot ${o.slot + 1}` : 'Playing through Riffline')
  },
  preset(p: Preset) { if (S.onAmp && (p.chain.mode > 0 || going)) { act.back(p); return } if (p.name === S.settings.preset && changed(S)) return act.revert(); act.chain(p.chain, p.name); if (p.ampVolume != null && S.amp.state === 'ready') act.ampVolume(p.ampVolume) },
  async geminiKey(key: string | null) { const r = await run<boolean>('gemini_key', { key }); if (r === undefined) return false; set({ gemini: r }); toast(key ? 'Gemini is ready' : 'Gemini key removed'); return true },
  /** Gemini's sound is saved under Yours and played straight away. With `change`, it adjusts the sound that's playing. Resolves with an error to show, or null. */
  /** Keeps going if the player leaves the page to play while they wait. */
  async makeSound(text: string, change: boolean) {
    if (!text.trim() || S.gem.busy) return; const j = ++gemJob; set({ gem: { busy: change ? 'change' : 'new', text, bad: null } }); const bad = await act.gemini(text, change, () => gemJob === j); if (gemJob !== j) return
    set({ gem: { busy: null, text: bad ? text : '', bad } }); if (bad && S.page !== 'presets') toast(bad, true)
  },
  stopGemini() { gemJob++; set({ gem: { ...S.gem, busy: null } }) },
  async gemini(text: string, change: boolean, live: () => boolean): Promise<string | null> {
    await sent(); const old = current(S); let i: Idea; try { i = await call<Idea>('gemini_make', { text, change }) } catch (e) { return live() ? String(e) : null } if (!live()) return null
    await sent(); const was = S.settings.chain, p = S.settings.preset, before = S.made
    const same = change && old && !old.factory, taken = (n: string) => S.presets.some(x => x.name.toLowerCase() === n.toLowerCase()); let name = same ? old.name : i.name; for (let n = 2; !same && taken(name); n++) name = `${i.name} ${n}`
    const tmp: Preset = { name: '', style: 'Yours', factory: false, ampVolume: null, chain: i.chain }; if (S.onAmp) await act.back(tmp); else act.chain(i.chain, '')
    if (!await act.savePreset(name, same ? old.ampVolume : null, true)) { act.chain(was, p); return 'The sound couldn\'t be saved.' }
    set({ made: { name, why: i.why } }); toast(same ? `Changed ${name}` : `Made ${name}`, false, { l: 'Undo', f: async () => { set({ made: same ? before : null }); if (same) { act.chain(old.chain, old.name); await act.savePreset(old.name, old.ampVolume, true); act.chain(was, p) } else { await run<Preset[]>('delete_preset', { name }).then(r => r && set({ presets: r })); act.chain(was, p) } } }); return null
  },
  async savePreset(name: string, ampVolume: number | null, quiet = false) { await sent(); const r = await run<Preset[]>('save_preset', { name, ampVolume }); if (r) { set({ presets: r, settings: { ...S.settings, preset: name.trim() } }); if (!quiet) toast(`Saved ${name.trim()}`) } return !!r },
  async deletePreset(name: string) { const r = await run<Preset[]>('delete_preset', { name }); if (r) { set({ presets: r, settings: { ...S.settings, preset: S.settings.preset === name ? null : S.settings.preset } }); toast(`Deleted ${name}`) } },
  async record() { const on = !S.status.recording; const r = await run<string | null>('record', { on }); if (r) toast(`Saved ${r}`) },
}
