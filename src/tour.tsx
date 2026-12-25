import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { motion } from 'motion/react'
import { useCalm } from './controls'
import { phone } from './api'
import { act, useS } from './store'

type Box = { x: number; y: number; w: number; h: number }
type Step = { t: string; d: string; at: Record<string, string> }
const PAD = 8, GAP = 16, EDGE = 14

/** Each stop points at the real control, wherever the current look puts it. */
const steps = (adv: boolean, auto: boolean): Step[] => [
  { t: 'Turn the sound on', d: `${auto ? 'Riffline turns on by itself when you plug in your amp sim.' : 'Plug in your amp sim first.'} This button turns the sound on and off.`, at: { amp: '.rocker', studio: '.live-btn', glass: '.orb-btn' } },
  { t: 'Choose where you hear it', d: 'Your amp sim is the input. Pick your headphones or speakers as the output. Wired ones have the least lag.', at: { amp: '.foot .select', studio: '.mixer>.select', glass: '.gdevices' } },
  { t: 'Set your volume', d: 'Output volume is how loud Riffline is. Amp sim level changes the amp sim itself. Drag up to turn up, down to turn down.', at: { amp: '.plate-out .knob', studio: '.mixer-main,.mixer>.knob', glass: '.gout .knob' } },
  adv ? { t: 'Pick a sound', d: 'Use the arrows to step through presets, or click the name to see them all. Save your own from the Presets page.', at: { amp: '.preset-wrap', studio: '.preset-wrap', glass: '.preset-wrap' } }
    : { t: 'Pick a sound', d: 'These are ready-made sounds. Change anything you like, then press Save to keep it as your own.', at: { amp: '.quick', studio: '.quick', glass: '.quick' } },
  { t: 'Choose what makes your tone', d: adv ? 'Direct is your amp sim alone. Effects adds pedals. Full amp uses Riffline\'s own amp and cabinet, and switches your amp sim\'s off meanwhile.' : 'Amp sim is your amp sim alone. Effects adds pedals. Riffline amp uses Riffline\'s own amp, and switches your amp sim\'s off meanwhile.', at: { amp: '.plate-left', studio: '.ampstrip', glass: '.gleft' } },
  { t: 'Add effects', d: `Each effect has its own switch and ${adv ? 'knobs' : 'knob'}. Drag a knob to turn it, or double-click it to reset it.`, at: { amp: '.pedals', studio: '.strips', glass: '.gright' } },
  { t: 'Tune up, loop and more', d: 'Stomp box has five more pedals. The tuner, looper and metronome are here too, and Presets can make a sound from your description.', at: { amp: '.nav', studio: '.nav', glass: '.nav' } },
  { t: adv ? 'Want fewer controls?' : 'Want more control?', d: 'Simple shows the main controls and Advanced shows every setting. Switch whenever you like. To see this tour again, open Settings.', at: { amp: '.bar-end .segment', studio: '.bar-end .segment', glass: '.bar-end .segment' } },
]

const all = (s: string) => ({ amp: s, studio: s, glass: s })
const phoneSteps = (adv: boolean, auto: boolean): Step[] => [
  { t: 'Turn the sound on', d: `${auto ? 'Riffline turns on by itself when you plug in your amp sim.' : 'Plug in your amp sim first.'} This button turns the sound on and off.`, at: all('.power') },
  { t: 'Choose where you hear it', d: 'This switches between Bluetooth, wired headphones and your phone\'s speaker, and shows the lag.', at: all('.out') },
  { t: 'Pick a sound', d: 'Swipe the name, or tap an arrow, to try the next one. Change anything you like, then tap Save to keep it.', at: all('.hero') },
  { t: 'Shape your tone', d: `${adv ? 'Direct is your amp sim alone. Effects adds pedals. Full amp uses Riffline\'s own amp, and switches your amp sim\'s off meanwhile.' : 'Amp sim is your amp sim alone. Effects adds pedals. Riffline amp uses Riffline\'s own amp, and switches your amp sim\'s off meanwhile.'} Slide a knob sideways to turn it, or tap it for an exact value.`, at: all('.amp-card') },
  { t: 'Add effects', d: 'Tap one to switch it on or off. Tap its sliders to adjust it.', at: all('.tiles') },
  { t: 'Volume and recording', d: 'These stay here on every page. The red button records what you hear.', at: all('.vol') },
  { t: 'Pedals, loops and more', d: 'The tuner, metronome, recordings and settings are under More. You can switch to Advanced controls in Settings, and see this tour again.', at: all('.tabs') },
]

/** Outline of everything a stop points at, cut to the part that's actually on screen. */
function measure(sel: string): Box | null {
  let l = Infinity, t = Infinity, r = -Infinity, b = -Infinity
  for (const e of document.querySelectorAll<HTMLElement>(sel)) { const q = e.getBoundingClientRect(); if (!q.width) continue; const s = e.parentElement?.closest('.scroll')?.getBoundingClientRect(); l = Math.min(l, q.left); r = Math.max(r, q.right); t = Math.min(t, Math.max(q.top, s?.top ?? 0)); b = Math.max(b, Math.min(q.bottom, s?.bottom ?? innerHeight)) }
  if (l === Infinity || b <= t) return null
  const x = Math.max(4, l - PAD), y = Math.max(4, t - PAD); return { x, y, w: Math.min(innerWidth - 4, r + PAD) - x, h: Math.min(innerHeight - 4, b + PAD) - y }
}
/** Below if it fits, otherwise above, right, left, and over the control as a last resort. */
function place(b: Box | null, w: number, h: number) {
  const W = innerWidth, H = innerHeight, cx = (x: number) => Math.min(W - w - EDGE, Math.max(EDGE, x)), cy = (y: number) => Math.min(H - h - EDGE, Math.max(EDGE, y))
  if (!b) return { x: (W - w) / 2, y: (H - h) / 2 }
  const mx = cx(b.x + b.w / 2 - w / 2), my = cy(b.y + b.h / 2 - h / 2)
  if (b.y + b.h + GAP + h + EDGE <= H) return { x: mx, y: b.y + b.h + GAP }
  if (b.y - GAP - h >= EDGE) return { x: mx, y: b.y - GAP - h }
  if (b.x + b.w + GAP + w + EDGE <= W) return { x: b.x + b.w + GAP, y: my }
  if (b.x - GAP - w >= EDGE) return { x: b.x - GAP - w, y: my }
  return { x: mx, y: cy(b.y + b.h - h - GAP) }
}

export function Tour() {
  const look = useS(s => s.settings.theme), adv = useS(s => s.settings.advanced), auto = useS(s => s.settings.autoConnect), calm = useCalm()
  const [n, setN] = useState(0), [box, setBox] = useState<Box | null>(null), [pos, setPos] = useState<{ x: number; y: number } | null>(null), card = useRef<HTMLDivElement>(null), next = useRef<HTMLButtonElement>(null)
  const list = (phone ? phoneSteps : steps)(adv, auto), s = list[n], last = n === list.length - 1, sel = s.at[look], end = () => act.tour(false), go = (d: number) => n + d >= list.length ? end() : setN(Math.max(0, n + d))
  const fit = useCallback(() => { const b = measure(sel), c = card.current; setBox(b); if (c) setPos(place(b, c.offsetWidth, c.offsetHeight)) }, [sel])
  useLayoutEffect(() => { const el = document.querySelector(sel), pg = phone ? el?.closest('.scroll') : null; if (!phone) el?.scrollIntoView({ block: 'nearest' }); else if (el && pg) { const a = el.getBoundingClientRect(), b = pg.getBoundingClientRect(); pg.scrollTop += a.top + a.height / 2 - b.top - b.height / 2 } fit(); next.current?.focus({ preventScroll: true })
    // The page behind may still be settling into place.
    const t = [120, 300, 600].map(ms => setTimeout(fit, ms)); addEventListener('resize', fit); return () => { t.forEach(clearTimeout); removeEventListener('resize', fit) } }, [fit, n])
  useEffect(() => { const f = (e: KeyboardEvent) => { if (e.key === 'Escape') end(); else if (e.key === 'ArrowRight') go(1); else if (e.key === 'ArrowLeft') go(-1); else return; e.preventDefault() }; addEventListener('keydown', f); return () => removeEventListener('keydown', f) })
  useEffect(() => () => { if (phone) document.querySelector('.home-scroll')?.scrollTo(0, 0) }, []) // leave Play showing its start
  const move = calm ? { duration: 0 } : { type: 'spring' as const, stiffness: 260, damping: 32 }
  return <motion.div className="tour" role="dialog" aria-modal="true" aria-labelledby="tour-t" aria-describedby="tour-d" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.2 }}>
    {box ? <motion.div className="tour-spot" initial={false} animate={{ left: box.x, top: box.y, width: box.w, height: box.h }} transition={move} /> : <div className="tour-dim" />}
    <motion.div ref={card} className="tour-card" initial={false} animate={pos ? { x: pos.x, y: pos.y, opacity: 1 } : { opacity: 0 }} transition={pos ? { ...move, opacity: { duration: 0.15 } } : { duration: 0 }}>
      <motion.div key={n} initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.2 }} aria-live="polite"><h2 id="tour-t">{s.t}</h2><p id="tour-d">{s.d}</p></motion.div>
      <div className="tour-foot"><span className="tour-n">{n + 1} of {list.length}</span>{!last && <button className="more" onClick={end}>Skip tour</button>}<span className="tour-go">{n > 0 && <button className="btn" onClick={() => go(-1)}>Back</button>}<button ref={next} className="btn primary" onClick={() => go(1)}>{last ? 'Start playing' : 'Next'}</button></span></div>
    </motion.div>
  </motion.div>
}
