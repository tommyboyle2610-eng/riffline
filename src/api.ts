import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

export type Look = 'amp' | 'studio' | 'glass'
export interface Chain {
  mode: number; trim: number; gateOn: boolean; gate: number; compOn: boolean; comp: number
  driveOn: boolean; drive: number; driveTone: number; driveLevel: number
  odOn: boolean; od: number; odTone: number; odLevel: number; hgOn: boolean; hg: number; hgTone: number; hgLevel: number; fzOn: boolean; fz: number; fzTone: number; fzLevel: number
  mcOn: boolean; mc: number; mcLow: number; mcHigh: number; mcLevel: number; trOn: boolean; trRate: number; trDepth: number
  amp: number; gain: number; bass: number; mid: number; treble: number; presence: number; master: number; cabOn: boolean; cab: number
  eqOn: boolean; eq: number[]; chorusOn: boolean; chorusRate: number; chorusDepth: number; chorusMix: number
  delayOn: boolean; delayMs: number; delayFb: number; delayMix: number; reverbOn: boolean; reverbSize: number; reverbMix: number
}
export interface Settings {
  chain: Chain; theme: Look; onboarded: boolean; advanced: boolean; autoConnect: boolean; tray: boolean; closeAsked: boolean; mini: boolean; hotkeys: boolean; autostart: boolean
  autoUpdate: boolean; ampControl: boolean; lowLatency: boolean; reduceMotion: boolean; extraBuffer: number; bpm: number; beats: number; metroVol: number; loopVol: number; tunerMute: boolean
  inputId: string | null; outputId: string | null; preset: string | null
}
export interface Dev { id: string; name: string; isDefault: boolean; bluetooth: boolean; isAmp: boolean; virt: boolean }
export interface Status {
  inputs: Dev[]; outputs: Dev[]; input: Dev | null; output: Dev | null; live: boolean; running: boolean; outRunning: boolean; muted: boolean; volume: number; error: string | null
  latencyMs: number; inRate: number; outRate: number; low: boolean; underruns: number; recording: boolean; metro: boolean; playing: string | null; playSecs: number; irName: string | null; tuner: boolean; feedbackRisk: boolean; mic: boolean
  /** Phone only: paused for a call, stopped because the headphones went, and on with nothing to play yet. */
  held: boolean; lost: boolean; waiting: boolean
}
export interface Pitch { hz: number; note: string; octave: number; cents: number }
export interface Meter { input: number; l: number; r: number; gate: number; limit: number; wave: number[]; loopState: number; loopPos: number; loopSecs: number; loopTurn: number; loopGone: boolean; beat: number; beatInBar: number; recSecs: number; playPos: number; pitch: Pitch | null }
export interface Layer { id: number; order: number; rec: boolean; vol: number; mute: boolean; speed: number; rev: boolean; nudge: number; peaks: number[] }
export interface AmpState { state: 'off' | 'missing' | 'busy' | 'unknown' | 'ready'; name: string; volume: number; slot: number }
export interface Preset { name: string; style: string; chain: Chain; ampVolume: number | null; factory: boolean }
export interface Rec { name: string; path: string; secs: number; modified: number }
export interface Idea { name: string; why: string; chain: Chain }
export interface News { state: 'idle' | 'checking' | 'downloading' | 'ready' | 'current' | 'failed' | 'installing'; version: string; notes: string; error: string; portable: boolean }
export interface Boot { /** What to say if saved files couldn't be read. */ lost?: string | null; update: News; version: string; gemini: boolean; settings: Settings; status: Status; presets: Preset[]; amp: AmpState; folder: string; layers: Layer[] }

export const native = '__TAURI_INTERNALS__' in window
export const isMini = location.search.includes('mini')
/** Riffline for Android. In a browser, ?phone shows the same layout. */
export const phone = native ? /Android/.test(navigator.userAgent) : new URLSearchParams(location.search).has('phone')
let buzzed = 0
/** A small tap from the phone's motor. */
export const buzz = (kind: 'on' | 'off' | 'edge' | 'tick') => { if (!phone || !native || performance.now() - buzzed < 45) return; buzzed = performance.now(); call('buzz', { kind }).catch(() => {}) }
let mock: typeof import('./mock') | null = null
export async function init() { if (!native) mock = await import('./mock') }
export const call = <T = void>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => native ? invoke<T>(cmd, args) : mock!.call(cmd, args) as Promise<T>
export const on = (ev: string, f: (p: any) => void) => { if (native) listen(ev, e => f(e.payload)); else mock!.on(ev, f) }
export const win = {
  label: native ? getCurrentWindow().label : 'main',
  min: () => native && getCurrentWindow().minimize(), max: () => native && getCurrentWindow().toggleMaximize(), close: () => native && getCurrentWindow().close(),
}
