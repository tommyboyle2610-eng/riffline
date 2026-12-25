import '@fontsource-variable/figtree'
import '@fontsource-variable/familjen-grotesk'
import '@fontsource/barlow-condensed/500.css'
import '@fontsource/barlow-condensed/600.css'
import './styles.css'
import './looks.css'
import './phone.css'
import { AnimatePresence, motion, MotionConfig } from 'motion/react'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { call, init, isMini, phone, win } from './api'
import { Fader, fmt, Icon, Logo, spring, Toggle } from './controls'
import { AmpLook, GlassLook, StudioLook } from './looks'
import { Phone } from './phone'
import { Tour } from './tour'
import { act, closeToast, get, run, start, useS } from './store'
import { LevelSwitch, LookPicker, Meter, MuteBtn, useStatus, VOL_TIP } from './tools'

function Welcome() {
  const [o, setO] = useState({ autoConnect: true, tray: true, mini: false, hotkeys: true, autostart: false }), [more, setMore] = useState(false), found = useS(s => s.status.inputs.some(d => d.isAmp)), btn = useRef<HTMLButtonElement>(null), t = (k: keyof typeof o, l: string, h: string) => <Toggle key={k} label={l} hint={h} on={o[k]} onChange={v => setO({ ...o, [k]: v })} />
  useEffect(() => btn.current?.focus(), [])
  const go = async (tour: boolean) => { for (const [k, v] of Object.entries(o)) if (v !== get().settings[k as keyof typeof o]) await act.option(k as any, v as never); // only what they changed, so closing the window still asks what to do
    act.option('onboarded', true); if (phone) run('allow_mic'); if (tour) act.tour(true) }
  return <motion.div className="welcome" role="dialog" aria-modal="true" aria-label="Set up Riffline" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, transition: { duration: 0.35 } }}><motion.div className="welcome-card" initial={{ y: 40, scale: 0.96 }} animate={{ y: 0, scale: 1 }} exit={{ y: -30, scale: 1.03 }} transition={{ type: 'spring', stiffness: 200, damping: 24 }}>
    <h1><Logo size={34} />Set up your rig</h1><p>Choose a look. You can switch at any time in Settings.</p><LookPicker /><div className="level"><span><b>Controls</b><small>Simple keeps one control per effect. Advanced shows every setting.</small></span><LevelSwitch /></div><p className={`found ${found ? 'yes' : ''}`} role="status"><i />{found ? 'Amp sim connected' : phone ? 'Plug your amp sim into the USB-C port' : 'Plug in your amp sim with its USB cable'}</p>{phone && <p className="dim">Next, Android asks to use the microphone. That's how it hands over your amp sim's sound. It also asks to show a notification, which keeps the sound on when your screen is off.</p>}{!phone && <button className="more" aria-expanded={more} onClick={() => setMore(!more)}>{more ? 'Fewer options' : 'More options'}</button>}{more && <div className="welcome-opts">{t('autoConnect', 'Connect automatically', 'Turns on when your amp sim is plugged in')}{t('tray', 'Keep running in the tray', 'Closing the window keeps the sound on')}{t('mini', 'Mini player', 'A small volume window that stays on top')}{t('hotkeys', 'Global shortcuts', 'Ctrl+Alt+M mutes, Ctrl+Alt+R records')}{t('autostart', 'Start with Windows', 'Opens quietly in the tray')}</div>}<div className="row"><button ref={btn} className="btn primary big" onClick={() => go(true)}>Show me around</button><button className="btn big" onClick={() => go(false)}>Skip the tour</button></div></motion.div></motion.div>
}
const Toast = () => { const t = useS(s => s.toast); return <div className="toasts" role="status" aria-live="polite"><AnimatePresence>{t && <motion.div key={t.id} className={`toast ${t.bad ? 'bad' : ''}`} initial={{ y: -12, opacity: 0 }} animate={{ y: 0, opacity: 1 }} exit={{ y: -8, opacity: 0, transition: { duration: 0.14 } }} transition={spring}><span>{t.text}</span>{t.action && <button onClick={() => { closeToast(); t.action!.f() }}>{t.action.l}</button>}</motion.div>}</AnimatePresence></div> }
function AskClose() {
  const b = useRef<HTMLButtonElement>(null); useEffect(() => b.current?.focus(), [])
  const pick = (keep: boolean) => { act.asking(false); run('close_choice', { keep }) }
  return <motion.div className="welcome" role="dialog" aria-modal="true" aria-label="Keep Riffline running?" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.16 }} onKeyDown={e => e.key === 'Escape' && act.asking(false)}><motion.div className="welcome-card ask" initial={{ y: 14 }} animate={{ y: 0 }} transition={spring}><h2>Keep Riffline running?</h2><p>Your guitar keeps playing while the window is hidden. You'll find Riffline by the clock.</p><p className="dim">Riffline will remember this. You can change it in Settings.</p><div className="row"><button ref={b} className="btn primary" onClick={() => pick(true)}>Keep running</button><button className="btn" onClick={() => pick(false)}>Quit</button></div></motion.div></motion.div>
}
function Mini() { const v = useS(s => s.status.volume), l = useStatus(); return <div className="mini" data-tauri-drag-region><div className="mini-top" data-tauri-drag-region><Logo size={18} /><b data-tauri-drag-region>{l.t}</b><button aria-label="Open Riffline" title="Open Riffline" onClick={() => run('show_main')}><Icon n="open" size={16} /></button><button aria-label="Close mini player" onClick={win.close}><Icon n="close" size={16} /></button></div><div className="mini-row"><MuteBtn /><Fader label="Volume" title={VOL_TIP} value={v * 100} min={0} max={100} step={1} format={fmt.pct} onChange={x => act.volume(x / 100)} /></div><Meter src="out" /></div> }
function App() {
  const s = useS(s => s.settings), asking = useS(s => s.asking), tour = useS(s => s.tour), calm = s.reduceMotion; useLayoutEffect(() => { document.documentElement.dataset.level = s.advanced ? 'adv' : 'simple' }, [s.advanced]); useEffect(() => { document.documentElement.classList.toggle('calm', calm) }, [calm])
  return <MotionConfig reducedMotion={calm ? 'always' : 'user'}>{isMini ? <Mini /> : <><div className="app" inert={!s.onboarded || asking || tour}>{phone ? <Phone /> : { amp: <AmpLook />, studio: <StudioLook />, glass: <GlassLook /> }[s.theme]}</div><AnimatePresence>{!s.onboarded ? <Welcome key="w" /> : asking ? <AskClose key="a" /> : tour && <Tour key="t" />}</AnimatePresence></>}<Toast /></MotionConfig>
}
if (phone) document.documentElement.classList.add('phone')
;(async () => { await init(); await Promise.all([start(), ...['500 16px "Barlow Condensed"', '600 16px "Barlow Condensed"', '500 16px "Figtree Variable"', '500 16px "Familjen Grotesk Variable"'].map(f => document.fonts.load(f).catch(() => []))]); createRoot(document.getElementById('root')!).render(<App />); await document.fonts.ready; requestAnimationFrame(() => requestAnimationFrame(() => call('ready'))) })().catch(e => { const r = document.getElementById('root')!; r.textContent = `Riffline couldn't start: ${e}. Close it and open it again.`; r.style.padding = '40px'; call('ready') })
