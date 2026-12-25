import { AnimatePresence, motion, PanInfo } from 'motion/react'
import { ReactNode, RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { buzz } from './api'
import { backs, Fader, fmt, Icon, Knob, Segment, Sheet, spring, useBack, useCalm } from './controls'
import { EqFaders, Orb, Valve, Wave } from './looks'
import { act, changed, current, fx, get, Page, run, toast, useFrame, useMeter, useS } from './store'
import * as T from './tools'

/** Riffline on a phone: one hand, one column, the volume always in reach. All three looks share this layout. */
const TABS: { id: Page | 'more'; l: string }[] = [{ id: 'play', l: 'Play' }, { id: 'stomp', l: 'Pedals' }, { id: 'looper', l: 'Looper' }, { id: 'presets', l: 'Presets' }, { id: 'more', l: 'More' }]
const MORE: { id: Page; d: string }[] = [{ id: 'tuner', d: 'Get in tune before you play' }, { id: 'metronome', d: 'Keep time, or tap your own' }, { id: 'recordings', d: 'Listen back and share' }, { id: 'settings', d: 'Look, sound, Bluetooth and updates' }]
const ORDER: Page[] = ['play', 'stomp', 'looper', 'presets', 'tuner', 'metronome', 'recordings', 'settings']

/** Light spreads from the power button as the sound comes on. */
function Bloom() {
  const live = T.useLive(), was = useRef(live), [n, setN] = useState(0), calm = useCalm()
  useEffect(() => { if (live === 'live' && was.current !== 'live') setN(n => n + 1); was.current = live }, [live])
  return n > 0 && !calm ? <motion.i key={n} className="bloom" aria-hidden initial={{ scale: 0, opacity: 0.55 }} animate={{ scale: 1, opacity: 0 }} transition={{ duration: 1.1, ease: [0.16, 1, 0.3, 1], opacity: { duration: 1.1, ease: 'easeIn' } }} /> : null
}
/** Feeds the sound's level to a style, and only when it has moved enough to see. */
function useLevel(r: RefObject<HTMLElement | null>, off = false) { const was = useRef(''); useFrame(() => { const l = (off ? 0 : fx.out).toFixed(2); if (l !== was.current && r.current) r.current.style.setProperty('--l', was.current = l) }) }
/** Follows the height of what's inside, so what's below slides instead of jumping. */
function Grow({ children }: { children: ReactNode }) {
  const r = useRef<HTMLDivElement>(null), [h, setH] = useState<number | 'auto'>('auto'), [busy, setBusy] = useState(false), calm = useCalm()
  useLayoutEffect(() => { const o = new ResizeObserver(() => setH(r.current!.offsetHeight)); o.observe(r.current!); return () => o.disconnect() }, [])
  return <motion.div className={`grow ${busy ? 'busy' : ''}`} initial={false} animate={{ height: h }} onAnimationStart={() => setBusy(true)} onAnimationComplete={() => setBusy(false)} transition={calm ? { duration: 0 } : { duration: 0.24, ease: [0.2, 0, 0, 1] }}><div ref={r}>{children}</div></motion.div>
}
/* ---------- Top ---------- */
/** On, off and what's wrong, in one button. A ring spreads from it while your guitar is coming through. */
function Power() {
  const st = T.useStatus(), live = T.useLive(), ring = useRef<HTMLElement>(null), calm = useCalm()
  useLevel(ring, calm)
  return <button className={`power ${st.k}`} disabled={live === 'none'} aria-label={`${st.t}. ${st.k === 'none' ? '' : st.k === 'muted' ? 'Tap to unmute' : st.k === 'mic' ? 'Tap to allow' : st.k === 'zero' ? 'Tap to turn it up' : st.k === 'tuning' ? 'Tap to hear yourself' : st.k === 'lost' ? 'Tap to use the speaker' : st.k === 'call' ? 'Tap to play anyway' : live === 'off' ? 'Tap to start' : 'Tap to stop'}`} onClick={() => { buzz(live === 'off' || st.k === 'call' ? 'on' : 'off'); T.pressStatus(st.k) }}><span className="power-ic" ref={ring as any}><i /><Icon n="power" size={18} /></span><AnimatePresence mode="popLayout" initial={false}><motion.b key={st.t} initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -8 }} transition={{ duration: 0.18 }}>{st.t}</motion.b></AnimatePresence></button>
}
const kind = (id?: string) => ({ bt: 'bt', wired: 'wired' }[id?.split(':')[0] ?? ''] ?? 'sound')
/** Where the sound goes, and how late it gets there. */
function Out() {
  const s = useS(s => s.status), [open, setOpen] = useState(false), o = s.output, bt = !!o?.bluetooth
  return <><button className="out" aria-label={`Output: ${o?.name ?? 'none'}. Tap to change`} onClick={() => setOpen(true)}><Icon n={kind(o?.id)} size={17} /><span>{o?.name ?? 'No output'}</span></button>
    <Sheet open={open} close={() => setOpen(false)} title="Where you hear it"><div className="picks" role="listbox" aria-label="Output">{s.outputs.map(d => <button key={d.id} role="option" aria-selected={d.id === o?.id} className={d.id === o?.id ? 'on' : ''} onClick={() => { buzz('tick'); run('select_device', { input: false, id: d.id }) }}><Icon n={kind(d.id)} /><span><b>{d.name}</b><small>{T.note(d) ?? (d.isAmp ? 'May feed back' : '')}</small></span>{d.id === o?.id && <Icon n="check" />}</button>)}</div>
      <div className="lag"><b>{s.running ? `About ${s.latencyMs} ms from string to ear` : 'Play something to measure the lag'}</b><p>{bt ? 'Bluetooth makes every note arrive late, and your headphones can add more than your phone can see. Turn on their gaming or low-latency mode if they have one. For fast playing, use wired headphones on a USB-C hub.' : 'Under about 20 ms feels instant. Bluetooth headphones are usually well over 100 ms.'}</p></div>
      <p className="dim">To add Bluetooth headphones, pair them in your phone's settings. They'll show up here.</p></Sheet></>
}

/* ---------- Play ---------- */
/** The big name. Swipe it, or use the arrows, to move through the sounds. */
function Hero() {
  const look = useS(s => s.settings.theme), p = useS(s => current(s)?.name ?? null), edited = useS(changed), live = T.useLive(), dir = useRef(1), step = (d: number) => { dir.current = d; buzz('tick'); act.step(d) }
  const end = (_: unknown, i: PanInfo) => { if (Math.abs(i.offset.x) > 50 || Math.abs(i.velocity.x) > 400) step(i.offset.x < 0 ? 1 : -1) }
  return <section className={`hero h-${look} ${live}`} aria-label="Current sound">
    {look === 'studio' ? <Wave /> : look === 'glass' ? <Orb /> : <div className="grille"><div className="valves">{[0, 1, 2, 3].map(i => <Valve key={i} i={i} />)}</div></div>}
    <div className="hero-row"><button className="hero-step" aria-label="Previous sound" onClick={() => step(-1)}><Icon n="left" size={24} /></button>
      <motion.div className="hero-name" drag="x" dragConstraints={{ left: 0, right: 0 }} dragElastic={0.35} dragSnapToOrigin onDragEnd={end}><AnimatePresence mode="popLayout" initial={false} custom={dir.current}><motion.b key={p ?? ''} custom={dir.current} variants={{ in: (d: number) => ({ x: d * 70, opacity: 0 }), on: { x: 0, opacity: 1 }, out: (d: number) => ({ x: d * -70, opacity: 0 }) }} initial="in" animate="on" exit="out" className={(p?.length ?? 0) > 15 ? 'long' : ''} transition={{ type: 'spring', stiffness: 520, damping: 38, opacity: { duration: 0.1 } }}>{p ?? 'Custom'}</motion.b></AnimatePresence></motion.div>
      <button className="hero-step" aria-label="Next sound" onClick={() => step(1)}><Icon n="right" size={24} /></button></div>
    <div className="hero-foot"><AnimatePresence>{(edited || !p) && <motion.span className="hero-acts" initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.9 }} transition={{ duration: 0.15 }}><button onClick={act.keep}>Save</button>{edited && <button onClick={act.revert}>Undo changes</button>}</motion.span>}</AnimatePresence><T.Delay /></div></section>
}
function AmpCard() {
  const c = T.useChain(), adv = T.useAdv(), tone = T.useTone(), full = c.mode === 2
  return <article className="ph-card amp-card"><T.ModeSwitch />
    <Grow><AnimatePresence mode="popLayout" initial={false}>{full ? <motion.div key="amp" className="amp-in" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, transition: { duration: 0.08 } }} transition={{ duration: 0.18 }}><div className="amp-picks"><T.AmpSelect />{adv && <T.CabSelect />}</div><div className={`tone n${tone.length}`}>{tone.map(p => <T.CKnob key={p.k} p={p} size={adv ? 68 : 62} />)}</div></motion.div>
      : <motion.p key="off" className="amp-off" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.08 } }}>{T.modeHint[c.mode]}</motion.p>}</AnimatePresence></Grow></article>
}
const SimLevel = () => { const a = useS(s => s.amp); return a.state === 'ready' ? <article className="ph-card"><Fader label="Amp sim level" value={a.volume} min={0} max={100} step={1} format={fmt.int} onChange={act.ampVolume} /></article> : null }
/** Shown until the amp sim is found. */
const PlugIn = () => { const live = T.useLive(); return <AnimatePresence initial={false}>{live === 'none' && <motion.article className="ph-card plug" initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: 'auto' }} exit={{ opacity: 0, height: 0 }} transition={{ duration: 0.25, ease: [0.2, 0, 0, 1] }}><b>Plug your amp sim into the USB-C port</b><p>Switch it on and use a cable that carries data. Some only charge. If your phone asks, let Riffline use it.</p></motion.article>}</AnimatePresence> }
type M = (typeof T.MODULES)[0]
/** Tap to switch it on or off. The sliders button opens its controls. */
function Tile({ name, tip, sum, on, tap, tune, cls }: { name: string; tip: string; sum: string; on: boolean; tap: () => void; tune: () => void; cls: string }) {
  return <motion.div className={`tile ${cls} ${on ? 'on' : ''}`} whileTap={{ scale: 0.97 }} transition={spring}><button className="tile-main" role="switch" aria-checked={on} aria-label={name} onClick={tap}><i className="led"><AnimatePresence>{on && <motion.em key="r" initial={{ scale: 1, opacity: 0.8 }} animate={{ scale: 5, opacity: 0 }} transition={{ duration: 0.55, ease: 'easeOut' }} />}</AnimatePresence></i><span><b>{name}</b><small>{on ? sum : tip}</small></span></button><button className="tile-tune" aria-label={`Adjust ${name}`} onClick={tune}><Icon n="settings" size={18} /></button></motion.div>
}
const SHORT: Record<string, string> = { gate: 'Cuts hum', comp: 'Evens it out', drive: 'Adds grit', chorus: 'Shimmer', delay: 'Repeats', reverb: 'Room sound' }
const FxTile = ({ m, tune }: { m: M; tune: () => void }) => { const c = T.useChain(), ps = T.useParams(m), name = T.useName(m), p = ps.length > 1 ? m.p[m.main] : ps[0]; return <Tile cls={m.id} name={name} tip={SHORT[m.id] ?? m.tip} sum={`${p.l.length > 8 ? '' : p.l + ' '}${(p.f ?? fmt.ten)(c[p.k] as number)}`} on={!!c[m.on] && c.mode >= m.needs} tap={() => T.flip(m)} tune={tune} /> }
const FxSheet = ({ m }: { m: M }) => { const ps = T.useParams(m), c = T.useChain(), on = !!c[m.on] && c.mode >= m.needs; return <><p className="dim">{m.tip}.{on ? '' : ' It\'s off, so you won\'t hear changes yet.'}</p><div className={`big-knobs n${ps.length}`}>{ps.map(p => <T.CKnob key={p.k} p={p} size={ps.length === 1 ? 132 : 92} />)}</div></> }
const Switch = ({ on, flip, l }: { on: boolean; flip: () => void; l: string }) => <button className={`sheet-switch ${on ? 'on' : ''}`} role="switch" aria-checked={on} aria-label={l} onClick={flip}><span className="switch"><motion.i layout transition={spring} /></span></button>
function Play() {
  const [open, setOpen] = useState<string | null>(null), last = useRef('gate'), c = T.useChain(), eq = T.useEq(), adv = T.useAdv(); if (open) last.current = open
  const m = T.MODULES.find(m => m.id === last.current), name = m ? adv ? m.l : m.easy ?? m.l : 'Equaliser', on = m ? !!c[m.on] && c.mode >= m.needs : eq.on
  return <><div className="hero-wrap"><Hero /></div><div className="home-scroll scroll"><div className="ph-play"><PlugIn /><T.QuickSounds /><AmpCard /><div className="tiles">{T.MODULES.map(m => <FxTile key={m.id} m={m} tune={() => setOpen(m.id)} />)}<Tile cls="eqp" name="Equaliser" tip="Low, mid, high" sum={c.eq.some(x => x) ? 'Shaped' : 'Flat'} on={eq.on} tap={() => { buzz(eq.on ? 'off' : 'on'); eq.flip() }} tune={() => setOpen('eq')} /></div><SimLevel />
    <Sheet open={!!open} close={() => setOpen(null)} title={name} side={<Switch on={on} l={name} flip={() => m ? T.flip(m) : (buzz(eq.on ? 'off' : 'on'), eq.flip())} />}>{m ? <FxSheet m={m} /> : <><p className="dim">Shapes low, middle and high notes.{eq.on ? '' : ' It\'s off, so you won\'t hear changes yet.'}</p><EqFaders /></>}</Sheet></div></div></>
}

/* ---------- Pedals ---------- */
/** One big pedal at a time, with all five footswitches along the bottom. */
function Pedals() {
  const c = T.useChain(), row = useRef<HTMLDivElement>(null), [at, setAt] = useState(() => Math.max(0, T.PEDALS.findIndex(m => c[m.on] && c.mode >= m.needs))), calm = useCalm(), go = (i: number, jump = false) => { const el = row.current?.children[i] as HTMLElement | undefined; if (el) row.current!.scrollTo({ left: el.offsetLeft - (row.current!.clientWidth - el.clientWidth) / 2, behavior: jump || calm ? 'auto' : 'smooth' }) }
  useEffect(() => go(at, true), [])
  const scroll = () => { const r = row.current!, mid = r.scrollLeft + r.clientWidth / 2; let b = 0, d = Infinity; [...r.children].forEach((e, i) => { const x = Math.abs((e as HTMLElement).offsetLeft + (e as HTMLElement).clientWidth / 2 - mid); if (x < d) { d = x; b = i } }); setAt(b) }
  return <div className="ph-pedals"><p className="dim">{c.mode < 2 ? 'Every pedal except Tremolo turns on Riffline\'s amp.' : 'Tap below to switch one. Swipe for its knobs.'}</p>
    <div className="floor" ref={row} onScroll={scroll}>{T.PEDALS.map((m, i) => <BigPedal key={m.id} m={m} here={at === i} />)}</div>
    <div className="minis" role="group" aria-label="Pedals">{T.PEDALS.map((m, i) => { const on = !!c[m.on] && c.mode >= m.needs; return <button key={m.id} className={`mini-ped pad ${m.id} ${on ? 'on' : ''} ${at === i ? 'here' : ''}`} aria-label={m.l} aria-pressed={on} onClick={() => { T.flip(m); go(i) }}><i className="pad-led" /><b>{{ fz: 'Fuzz', od: 'Boost', hg: 'Gain', mc: 'Metal', tr: 'Trem' }[m.id]}</b></button> })}</div></div>
}
function BigPedal({ m, here }: { m: M; here: boolean }) {
  const c = T.useChain(), ps = T.useParams(m), on = !!c[m.on] && c.mode >= m.needs
  return <motion.article className={`big-pedal pad ${m.id} ${on ? 'on' : ''}`} animate={{ scale: here ? 1 : 0.92, opacity: here ? 1 : 0.6 }} transition={spring}><div className={`bp-knobs n${ps.length}`}>{ps.map(p => <T.CKnob key={p.k} p={p} size={ps.length === 1 ? 104 : ps.length === 2 ? 84 : ps.length === 3 ? 64 : 56} />)}</div>
    <span className="pad-name"><b>{m.l}</b><small>{m.tip}</small></span><button className="bp-stomp" aria-pressed={on} aria-label={`${m.l} ${on ? 'on' : 'off'}`} onClick={() => T.flip(m)}><i className="pad-led" /><motion.span className="pad-switch" aria-hidden whileTap={{ scale: 0.9, y: 4 }} transition={spring}><AnimatePresence>{on && <motion.i key="ring" initial={{ scale: 0.7, opacity: 0.9 }} animate={{ scale: 2.4, opacity: 0 }} transition={{ duration: 0.6, ease: [0.2, 0, 0, 1] }} />}</AnimatePresence></motion.span></button></motion.article>
}

/* ---------- Bottom ---------- */
function Volume() {
  const v = useS(s => s.status.volume), bar = useRef<HTMLDivElement>(null), rec = useS(s => s.status.recording), secs = useMeter(m => Math.floor(m.recSecs))
  useLevel(bar); useFrame(() => { bar.current?.classList.toggle('hot', fx.limit > 0.03) })
  return <div className="vol" ref={bar}><T.MuteBtn /><Fader label="Volume" value={v * 100} min={0} max={100} step={1} format={fmt.pct} onChange={x => act.volume(x / 100)} /><button className={`rec-btn ${rec ? 'on' : ''}`} aria-pressed={rec} aria-label={rec ? `Stop recording, ${T.time(secs)}` : 'Record'} onClick={() => { buzz(rec ? 'off' : 'on'); act.record() }}><motion.i layout transition={spring} style={{ borderRadius: rec ? 5 : 20 }} /><span>{rec ? T.time(secs) : 'Rec'}</span></button></div>
}
function Dock() {
  const page = useS(s => s.page), id = useId(), [more, setMore] = useState(false), up = useS(s => s.update.state === 'ready'), inMore = MORE.some(m => m.id === page)
  return <footer className="ph-dock"><div className="ph-running"><T.Running /></div><Volume /><nav className="tabs" aria-label="Sections">{TABS.map(t => { const on = t.id === 'more' ? inMore : page === t.id; return <button key={t.id} aria-current={on ? 'page' : undefined} className={on ? 'on' : ''} onClick={() => { buzz('tick'); t.id === 'more' ? setMore(true) : act.page(t.id) }}>{on && <motion.span layoutId={id} className="tab-pill" transition={spring} />}<motion.span className="tab-ic" animate={{ y: on ? -1 : 0, scale: on ? 1.08 : 1 }} transition={spring}><Icon n={t.id} size={23} /></motion.span><span>{t.l}</span>{t.id === 'more' ? up && <i className="nav-dot" /> : <T.NavDot id={t.id} />}</button> })}</nav>
    <Sheet open={more} close={() => setMore(false)} title="More"><div className="picks more-picks">{MORE.map(m => <button key={m.id} className={page === m.id ? 'on' : ''} onClick={() => { buzz('tick'); act.page(m.id); setMore(false) }}><Icon n={m.id} size={24} /><span><b>{T.PAGES.find(p => p.id === m.id)!.l}</b><small>{m.id === 'settings' && up ? 'An update is ready' : m.d}</small></span><Icon n="right" size={18} /></button>)}</div></Sheet></footer>
}

export function Phone() {
  const page = useS(s => s.page), look = useS(s => s.settings.theme), adv = T.useAdv(), tour = useS(s => s.tour), bt = useS(s => !!s.status.output?.bluetooth && s.status.running), was = useRef(page), dir = useRef(1), bg = useRef<HTMLDivElement>(null), calm = useCalm()
  if (was.current !== page) { dir.current = ORDER.indexOf(page) > ORDER.indexOf(was.current) ? 1 : -1; was.current = page }
  useLevel(bg)
  useBack(page !== 'play', () => act.page('play')); useBack(tour, () => act.tour(false))
  useEffect(() => { (window as any).riffBack = () => { const f = backs[backs.length - 1]; if (f) f(); return !!f } }, [])
  useEffect(() => { if (!bt || tour || localStorage.getItem('bt-told')) return; const t = setTimeout(() => { if (!get().settings.onboarded || get().toast) return; localStorage.setItem('bt-told', '1'); toast('Bluetooth makes notes arrive a little late', false, { l: 'Why?', f: () => document.querySelector<HTMLElement>('.out')?.click() }) }, 6000); return () => clearTimeout(t) }, [bt, tour])
  const x = calm ? 0 : 36
  let body: ReactNode = page === 'play' ? <Play /> : page === 'stomp' ? <Pedals /> : <T.ToolPage page={page} />
  return <div className={`ph ph-${look} ${adv ? 'adv' : 'simple'} at-${page}`}>{look === 'glass' && <div className="aurora" ref={bg} aria-hidden><i /><i /><i /><i /></div>}
    <Bloom /><header className="ph-top"><Power /><Out /></header>
    <main className="ph-main"><AnimatePresence mode="popLayout" initial={false} custom={dir.current}><motion.div key={page} className={`ph-page ${page === 'stomp' ? '' : page === 'play' ? 'home' : 'scroll'}`} custom={dir.current} variants={{ in: (d: number) => ({ x: d * x, opacity: 0 }), on: { x: 0, opacity: 1 }, out: (d: number) => ({ x: d * -x, opacity: 0, transition: { duration: 0.1, opacity: { duration: 0.08 } } }) }} initial="in" animate="on" exit="out" transition={{ type: 'spring', stiffness: 420, damping: 38, opacity: { delay: 0.06, duration: 0.14 } }}>{body}</motion.div></AnimatePresence></main>
    <Dock /></div>
}
