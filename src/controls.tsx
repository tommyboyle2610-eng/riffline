import { AnimatePresence, motion, useMotionValue, useSpring, useTransform } from 'motion/react'
import { CSSProperties, FocusEvent, KeyboardEvent, PointerEvent, ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { useS } from './store'

const os = matchMedia('(prefers-reduced-motion: reduce)')
export const useCalm = () => useS(s => s.settings.reduceMotion) || os.matches
export const spring = { type: 'spring', stiffness: 420, damping: 32 } as const
const P: Record<string, ReactNode> = {
  edit: <><path d="M4 20l1-4.500L16 4.500l3.500 3.500L8.500 19zM13.500 7l3.500 3.500" /></>, play: <><path d="M4 9v6M8 5v14M12 8v8M16 3v18M20 9v6" /></>, stomp: <><rect x="5" y="3" width="14" height="18" rx="2.5" /><circle cx="12" cy="15.5" r="2.8" /><path d="M9 7h.01M15 7h.01" /></>, spark: <><path d="M12 3c.6 5.4 3.6 8.4 9 9-5.4.6-8.4 3.6-9 9-.6-5.4-3.6-8.4-9-9 5.4-.6 8.4-3.6 9-9z" /></>, tuner: <><path d="M12 20V9M8 3v4a4 4 0 0 0 8 0V3" /></>, looper: <><path d="M17 3l3 3-3 3M4 12V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 12v3a3 3 0 0 1-3 3H4" /></>,
  metronome: <><path d="M9 3h6l4 18H5zM12 15l6-9M7 15h10" /></>, recordings: <><circle cx="12" cy="12" r="8.5" /><circle cx="12" cy="12" r="3.2" fill="currentColor" stroke="none" /></>, presets: <><path d="M5 4h14v17l-7-5-7 5z" /></>,
  settings: <><path d="M4 7h9M17 7h3M4 17h3M11 17h9" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="17" r="2" /></>, min: <path d="M5 12h14" />, max: <rect x="6" y="6" width="12" height="12" rx="1.5" />, close: <path d="M6 6l12 12M18 6L6 18" />,
  mute: <><path d="M4 10v4h4l5 4V6L8 10zM17 9l4 6M21 9l-4 6" /></>, sound: <><path d="M4 10v4h4l5 4V6L8 10zM16.5 9a4 4 0 0 1 0 6M19 6.5a8 8 0 0 1 0 11" /></>, down: <path d="M7 10l5 5 5-5" />, check: <path d="M5 12.5l4.5 4.5L19 7.5" />, folder: <path d="M3 6h6l2 2h10v11H3z" />, trash: <path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13" />,
  back: <path d="M20 8H5M9 4L5 8l4 4M4 16h15M15 12l4 4-4 4" />, plus: <path d="M12 5v14M5 12h14" />, left: <path d="M14 6l-6 6 6 6" />, right: <path d="M10 6l6 6-6 6" />,
  start: <path d="M8 5l11 7-11 7z" fill="currentColor" />, stop: <rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" />, undo: <path d="M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12h-3" />, open: <path d="M14 4h6v6M20 4l-9 9M10 5H5v14h14v-5" />,
}
export const Icon = ({ n, size = 20 }: { n: string; size?: number }) => <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden>{P[n]}</svg>
export const Logo = ({ size = 22 }: { size?: number }) => <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden className="logo"><path d="M6.4 3.5h19.2c3.4 0 5.5 3.3 4.1 6.4L20.3 26.6c-1.9 3.5-6.700 3.500-8.600 0L2.300 9.900C.9 6.800 3 3.500 6.400 3.500z" fill="var(--logo)" /><path d="M8.500 11.500v3M12.200 9v9M16 6.500v15M19.800 9v9M23.500 11.500v3" stroke="var(--logo-ink)" strokeWidth="2" strokeLinecap="round" /></svg>

export const fmt = { pct: (v: number) => `${Math.round(v)}%`, ten: (v: number) => v.toFixed(1), db: (v: number) => `${v > 0 ? '+' : ''}${v.toFixed(v % 1 ? 1 : 0)} dB`, ms: (v: number) => `${Math.round(v)} ms`, hz: (v: number) => `${v.toFixed(1)} Hz`, int: (v: number) => String(Math.round(v)) }
interface Num { value: number; min: number; max: number; /** Left out where a sudden jump could be loud. */ reset?: number; title?: string; step?: number; label: string; format?: (v: number) => string; onChange: (v: number) => void; disabled?: boolean }
const snap = (v: number, p: Num) => { const s = p.step ?? (p.max - p.min) / 100; return Math.min(p.max, Math.max(p.min, Math.round((Math.round((v - p.min) / s) * s + p.min) * 1000) / 1000)) }
/** Click a value to type an exact one. */
function Val({ p, edit, setEdit }: { p: Num; edit: boolean; setEdit: (v: boolean) => void }) {
  if (!edit) return <span className="val" title="Double-click to type a value" onDoubleClick={() => !p.disabled && setEdit(true)}>{(p.format ?? fmt.ten)(p.value)}</span>
  const done = (e: { currentTarget: HTMLInputElement }) => { const v = parseFloat(e.currentTarget.value.replace(',', '.')); if (Number.isFinite(v)) p.onChange(snap(v, p)); setEdit(false) }
  return <input className="val num-in" autoFocus aria-label={`${p.label} value`} defaultValue={String(Math.round(p.value * 100) / 100)} onFocus={e => e.currentTarget.select()} onBlur={done} onKeyDown={e => { e.stopPropagation(); if (e.key === 'Enter') done(e); if (e.key === 'Escape') setEdit(false) }} />
}
/** Drag, wheel, arrow keys, Enter to type and double-click to reset, shared by knobs and faders. Faders follow the pointer along their track. */
function useDrag(p: Num, setEdit: (v: boolean) => void, axis: 'y' | 'x' = 'y', fader = false) {
  const px = useRef(170), ref = useRef<HTMLDivElement>(null), [drag, setDrag] = useState(false), raw = useRef({ v: 0, at: 0 }), cur = useRef(p); cur.current = p
  useEffect(() => { const el = ref.current!; const w = (e: WheelEvent) => { const c = cur.current; if (c.disabled || fader && document.activeElement !== el && !e.ctrlKey) return; e.preventDefault(); c.onChange(snap(c.value - Math.sign(e.deltaY) * Math.max(c.step ?? 0, (c.max - c.min) / 50), c)) }; el.addEventListener('wheel', w, { passive: false }); return () => el.removeEventListener('wheel', w) }, [])
  return { ref, drag, props: {
    role: 'slider', tabIndex: p.disabled ? -1 : 0, 'aria-label': p.label, 'aria-valuemin': p.min, 'aria-valuemax': p.max, 'aria-valuenow': Math.round(p.value * 100) / 100, 'aria-valuetext': (p.format ?? fmt.ten)(p.value), 'aria-disabled': p.disabled, 'aria-orientation': axis === 'y' ? 'vertical' as const : 'horizontal' as const,
    title: p.title ?? 'Drag to change. Hold Shift for fine control.' + (p.reset === undefined ? '' : ' Double-click to reset.'),
    onPointerDown: (e: PointerEvent) => { if (p.disabled || e.button) return; e.currentTarget.setPointerCapture(e.pointerId); const at = axis === 'y' ? e.clientY : e.clientX; let v = p.value
      if (fader) { const r = e.currentTarget.querySelector('.fader-track')!.getBoundingClientRect(), len = axis === 'y' ? r.height : r.width, t = axis === 'y' ? (r.bottom - at) / len : (at - r.left) / len, to = p.min + Math.min(1, Math.max(0, t)) * (p.max - p.min); px.current = len; if (Math.abs(to - v) / (p.max - p.min) * len > 13) { v = p.reset === undefined ? v + Math.sign(to - v) * Math.min(Math.abs(to - v), (p.max - p.min) * 0.05) : to; p.onChange(snap(v, p)) } }
      raw.current = { v, at }; setDrag(true) },
    onPointerMove: (e: PointerEvent) => { if (!drag) return; const at = axis === 'y' ? e.clientY : e.clientX, d = (axis === 'y' ? raw.current.at - at : at - raw.current.at) * (e.shiftKey ? 0.2 : 1); raw.current = { v: Math.min(p.max, Math.max(p.min, raw.current.v + d / px.current * (p.max - p.min))), at }; const n = snap(raw.current.v, p); if (n !== p.value) p.onChange(n) },
    onPointerUp: () => setDrag(false), onPointerCancel: () => setDrag(false), onDoubleClick: () => { if (!p.disabled && p.reset !== undefined) p.onChange(p.reset) },
    onKeyDown: (e: KeyboardEvent) => { if (p.disabled) return; const s = p.step ?? (p.max - p.min) / 100, d = ({ ArrowUp: s, ArrowRight: s, ArrowDown: -s, ArrowLeft: -s, PageUp: s * 10, PageDown: -s * 10 } as any)[e.key]; if (e.key === 'Enter') setEdit(true); else if (d) p.onChange(snap(p.value + d, p)); else if (e.key === 'Home') p.onChange(p.min); else if (e.key === 'End') p.onChange(p.max); else return; e.preventDefault() },
  } }
}
const arc = (a: number, b: number, r = 44) => { const f = (d: number) => [50 + r * Math.sin(d * Math.PI / 180), 50 - r * Math.cos(d * Math.PI / 180)]; const [x, y] = f(a), [u, v] = f(b); return `M${x} ${y}A${r} ${r} 0 ${b - a > 180 ? 1 : 0} 1 ${u} ${v}` }
export function Knob(p: Num & { size?: number }) {
  const [edit, setEdit] = useState(false), { ref, drag, props } = useDrag(p, setEdit), calm = useCalm(), t = (p.value - p.min) / (p.max - p.min), mv = useMotionValue(t), sp = useSpring(mv, { stiffness: 320, damping: 34 })
  useEffect(() => { mv.set(t); if (drag || calm) sp.jump(t) }, [t, drag, calm])
  const rot = useTransform(sp, v => -135 + v * 270), len = useTransform(sp, v => Math.max(0.0001, Math.min(1, v)))
  return <div className={`knob ${drag ? 'drag' : ''} ${p.disabled ? 'off' : ''}`} style={{ '--k': `${p.size ?? 62}px` } as CSSProperties}>
    <div className="knob-dial" ref={ref} {...props}>
      <svg className="knob-ring" viewBox="0 0 100 100" aria-hidden><path d={arc(-135, 135)} className="ring-bg" /><motion.path d={arc(-135, 135)} className="ring-on" style={{ pathLength: len }} />{Array.from({ length: 11 }, (_, i) => <line key={i} className="tick" x1="50" y1="1" x2="50" y2="6" transform={`rotate(${-135 + i * 27} 50 50)`} />)}</svg>
      <motion.div className="knob-cap" style={{ rotate: rot }}><i /></motion.div>
    </div>
    <div className={`knob-text ${edit ? 'edit' : ''}`}><span className="lab">{p.label}</span><Val p={p} edit={edit} setEdit={setEdit} /></div>
  </div>
}
export function Fader(p: Num & { vertical?: boolean; hideLabel?: boolean }) {
  const [edit, setEdit] = useState(false), { ref, drag, props } = useDrag(p, setEdit, p.vertical ? 'y' : 'x', true), t = (p.value - p.min) / (p.max - p.min)
  return <div className={`fader ${p.vertical ? 'v' : 'h'} ${drag ? 'drag' : ''} ${p.disabled ? 'off' : ''}`}>{!p.hideLabel && <span className="lab">{p.label}</span>}<div className="fader-hit" ref={ref} {...props}><div className="fader-track" style={{ '--t': t } as CSSProperties}><div className="fader-fill" /><div className="fader-cap" /></div></div>{!p.hideLabel && <Val p={p} edit={edit} setEdit={setEdit} />}</div>
}
export function Toggle({ on, onChange, label, hint, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  return <button className={`toggle-row ${on ? 'on' : ''}`} role="switch" aria-checked={on} disabled={disabled} onClick={() => onChange(!on)}><span><b>{label}</b>{hint && <small>{hint}</small>}</span><span className="switch"><motion.i layout transition={spring} /></span></button>
}
export function Segment<T extends string | number>({ value, items, onChange, label, disabled }: { value: T; items: { v: T; l: string }[]; onChange: (v: T) => void; label: string; disabled?: boolean }) {
  const id = useId(); return <div className="segment" role="radiogroup" aria-label={label}>{items.map(i => <button key={i.v} role="radio" disabled={disabled} aria-checked={i.v === value} className={i.v === value ? 'on' : ''} onClick={() => onChange(i.v)}>{i.v === value && <motion.span layoutId={id} className="seg-pill" transition={spring} />}<span>{i.l}</span></button>)}</div>
}
export interface Opt { v: string; l: string; note?: string }
export function Select({ value, items, onChange, label, empty, action, up }: { value: string | null; items: Opt[]; onChange: (v: string) => void; label: string; empty?: string; action?: { l: string; f: () => void }; up?: boolean }) {
  const [open, setOpen] = useState(false), ref = useRef<HTMLDivElement>(null), list = useRef<HTMLDivElement>(null), cur = items.find(i => i.v === value)
  useEffect(() => { if (!open) return; const f = (e: Event) => { if (!ref.current?.contains(e.target as Node)) setOpen(false) }; document.addEventListener('pointerdown', f); return () => document.removeEventListener('pointerdown', f) }, [open])
  useLayoutEffect(() => { if (open) (list.current?.querySelector('[aria-selected=true]') as HTMLElement ?? list.current?.querySelector('button'))?.focus() }, [open])
  const key = (e: KeyboardEvent) => { if (!open) return; if (e.key === 'Escape') { setOpen(false); ref.current?.querySelector('button')?.focus() } const b = [...(list.current?.querySelectorAll('button') ?? [])], i = b.indexOf(document.activeElement as HTMLButtonElement); if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); b[(i + (e.key === 'ArrowDown' ? 1 : -1) + b.length) % b.length]?.focus() } }
  return <div className={`select ${open ? 'open' : ''}`} ref={ref} onKeyDown={key} onBlur={(e: FocusEvent) => { if (open && e.relatedTarget && !ref.current?.contains(e.relatedTarget as Node)) setOpen(false) }}>
    <button className="select-btn" title={cur?.l} aria-haspopup="listbox" aria-expanded={open} aria-label={`${label}: ${cur?.l ?? empty ?? 'none'}`} onClick={() => setOpen(!open)}><span className="lab">{label}</span><span className="select-val">{cur?.l ?? empty}</span><motion.i animate={{ rotate: open ? 180 : 0 }}><Icon n="down" size={16} /></motion.i></button>
    <AnimatePresence>{open && <motion.div ref={list} className={`menu ${up ? 'up' : ''}`} role="listbox" aria-label={label} initial={{ opacity: 0, y: up ? 8 : -8, scale: 0.97 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, y: up ? 6 : -6, scale: 0.98, transition: { duration: 0.12 } }} transition={spring}>
      {items.map(i => <button key={i.v} role="option" aria-selected={i.v === value} onClick={() => { onChange(i.v); setOpen(false) }}><span>{i.l}{i.note && <small>{i.note}</small>}</span>{i.v === value && <Icon n="check" size={16} />}</button>)}
      {action && <button className="menu-action" onClick={() => { setOpen(false); action.f() }}>{action.l}</button>}
    </motion.div>}</AnimatePresence></div>
}
