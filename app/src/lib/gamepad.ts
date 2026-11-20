// A game controller (a PS5 DualSense paired in the TV's Bluetooth settings, or any pad Chromium gives the "standard" mapping) drives
// Lumen as the remote does: each button is turned into the remote key Lumen already handles (docs/gamepad.md).
//
// Recent webOS firmware may already turn a pad into remote keys by itself (a virtual "Smart Remote"). To never act twice, each button
// is first watched: if a real key with the same code arrives around its press, webOS does that button, and Lumen leaves it alone from
// then on; if none does, Lumen sends the key itself. The answer is kept per button, so only the first presses wait (WATCH_MS).
//
// The loop runs on requestAnimationFrame only while a pad is connected and Lumen is in front.

/** what a button turns into: a remote key code, or the menu (Control Center) */
export type Action = {code: number; repeats: boolean} | 'menu';

/** W3C standard mapping (DualSense: 0 Cross, 1 Circle, 4 L1, 5 R1, 9 Options, 12-15 the cross pad) */
export const BUTTONS: Record<string, {button: number; action: Action}> = {
	'pad-up': {button: 12, action: {code: 38, repeats: true}},
	'pad-down': {button: 13, action: {code: 40, repeats: true}},
	'pad-left': {button: 14, action: {code: 37, repeats: true}},
	'pad-right': {button: 15, action: {code: 39, repeats: true}},
	cross: {button: 0, action: {code: 13, repeats: false}},
	circle: {button: 1, action: {code: 461, repeats: false}},
	l1: {button: 4, action: {code: 33, repeats: true}},
	r1: {button: 5, action: {code: 34, repeats: true}},
	options: {button: 9, action: 'menu'}
};
/** the left stick, as four more "buttons" */
export const STICK: Record<string, {axis: number; sign: 1 | -1; code: number}> = {
	'stick-up': {axis: 1, sign: -1, code: 38},
	'stick-down': {axis: 1, sign: 1, code: 40},
	'stick-left': {axis: 0, sign: -1, code: 37},
	'stick-right': {axis: 0, sign: 1, code: 39}
};

/** the stick counts as pushed past this, and as let go under the lower one (so it does not flicker at the edge) */
export const STICK_ON = 0.6;
export const STICK_OFF = 0.35;
/** a held direction repeats after this, then every REPEAT_MS (useKeys skips repeats faster than 90 ms) */
export const REPEAT_DELAY_MS = 400;
export const REPEAT_MS = 110;
/** how long a button not yet known waits for webOS's own key before Lumen sends one */
export const WATCH_MS = 120;
/** a real key this long before the press still counts as webOS's (it can come first) */
export const EARLY_MS = 60;
/** a real key this long after a press Lumen already answered still shows webOS does that button */
export const LATE_MS = 400;

const STORE = 'lumen-gamepad-v1';

type Verdict = 'webos' | 'lumen';

export interface Env {
	getGamepads: () => ArrayLike<Gamepad | null>;
	addEventListener: (type: string, fn: (e: Event) => void, capture?: boolean) => void;
	removeEventListener: (type: string, fn: (e: Event) => void, capture?: boolean) => void;
	dispatch: (type: 'keydown' | 'keyup', code: number, repeat: boolean) => void;
	raf: (fn: (t: number) => void) => number;
	caf: (id: number) => void;
	now: () => number;
	hidden: () => boolean;
	load: () => string | null;
	save: (v: string) => void;
	log: (line: string) => void;
}

interface Held {
	since: number;
	/** waiting for webOS's key: no key sent yet */
	watching: boolean;
	/** a keydown was sent, so a keyup is owed */
	down: boolean;
	nextRepeat: number;
}

/** Starts listening for pads. Returns the stop function. `onMenu` is Options. */
export function startGamepad (env: Env, onMenu: () => void): () => void {
	let verdicts: Record<string, Verdict> = {};
	try { verdicts = JSON.parse(env.load() || '{}') || {}; } catch { verdicts = {}; }
	const held: Record<string, Held> = {};
	/** the last real (trusted) keydown of each code */
	const realAt: Record<number, number> = {};
	const stickOn: Record<string, boolean> = {};
	let frame = 0;
	let logged = '';

	const codeOf = (name: string): number => {
		if (STICK[name]) return STICK[name].code;
		const a = BUTTONS[name].action;
		return a === 'menu' ? 0 : a.code;
	};
	const repeats = (name: string): boolean => !!STICK[name] || (BUTTONS[name].action !== 'menu' && (BUTTONS[name].action as {repeats: boolean}).repeats);

	const decide = (name: string, v: Verdict) => {
		if (verdicts[name] === v) return;
		verdicts[name] = v;
		try { env.save(JSON.stringify(verdicts)); } catch { /* storage full or off: decided again next time */ }
		env.log(`${name} ${v === 'webos' ? 'sent by webOS' : 'sent by Lumen'}`);
	};

	const press = (name: string, t: number) => {
		const code = codeOf(name);
		if (!code) { onMenu(); held[name] = {since: t, watching: false, down: false, nextRepeat: Infinity}; return; }
		const h: Held = {since: t, watching: false, down: false, nextRepeat: t + REPEAT_DELAY_MS};
		held[name] = h;
		if (verdicts[name] === 'webos') return;
		if (verdicts[name] === 'lumen') { env.dispatch('keydown', code, false); h.down = true; return; }
		// not known yet: a real key just before the press means webOS sent it
		if (realAt[code] !== undefined && t - realAt[code] <= EARLY_MS) { decide(name, 'webos'); return; }
		h.watching = true;
	};

	const keep = (name: string, t: number) => {
		const h = held[name];
		const code = codeOf(name);
		if (!code || verdicts[name] === 'webos') return;
		if (h.watching) {
			if (realAt[code] !== undefined && realAt[code] >= h.since - EARLY_MS) { h.watching = false; decide(name, 'webos'); return; }
			if (t - h.since < WATCH_MS) return;
			h.watching = false;
			decide(name, 'lumen');
			env.dispatch('keydown', code, false);
			h.down = true;
			h.nextRepeat = h.since + REPEAT_DELAY_MS;
			return;
		}
		if (h.down && repeats(name) && t >= h.nextRepeat) {
			env.dispatch('keydown', code, true);
			h.nextRepeat = t + REPEAT_MS;
		}
	};

	const release = (name: string) => {
		const h = held[name];
		delete held[name];
		const code = codeOf(name);
		if (!code || verdicts[name] === 'webos') return;
		if (h.watching) {
			// a press shorter than WATCH_MS: no real key came, so it is Lumen's; the key goes now, down and up
			const r = realAt[code];
			if (r !== undefined && r >= h.since - EARLY_MS) { decide(name, 'webos'); return; }
			decide(name, 'lumen');
			env.dispatch('keydown', code, false);
			env.dispatch('keyup', code, false);
			return;
		}
		if (h.down) env.dispatch('keyup', code, false);
	};

	const pads = (): Gamepad[] => {
		const out: Gamepad[] = [];
		let list: ArrayLike<Gamepad | null> = [];
		try { list = env.getGamepads() || []; } catch { return out; }
		for (let i = 0; i < list.length; i++) { const p = list[i]; if (p && p.connected) out.push(p); }
		return out;
	};

	const tick = () => {
		frame = 0;
		const list = pads();
		if (!list.length) { releaseAll(); return; }   // gone: wait for the next gamepadconnected
		if (env.hidden()) { releaseAll(); frame = env.raf(tick); return; }
		const t = env.now();
		const on: Record<string, boolean> = {};
		for (const p of list) {
			if (p.mapping !== 'standard') continue;
			for (const name in BUTTONS) { const b = p.buttons[BUTTONS[name].button]; if (b && b.pressed) on[name] = true; }
			for (const name in STICK) {
				const s = STICK[name];
				const v = (p.axes[s.axis] || 0) * s.sign;
				// the stronger axis wins, so a diagonal push moves one way only
				const other = Math.abs(p.axes[s.axis === 0 ? 1 : 0] || 0);
				const was = stickOn[name];
				if (v >= (was ? STICK_OFF : STICK_ON) && (was || v > other)) on[name] = true;
			}
		}
		for (const name in STICK) stickOn[name] = !!on[name];
		for (const name in held) if (!on[name]) release(name);
		for (const name in on) { if (!held[name]) press(name, t); else keep(name, t); }
		frame = env.raf(tick);
	};

	const releaseAll = () => { for (const name in held) release(name); for (const name in STICK) stickOn[name] = false; };

	const start = () => { if (!frame) frame = env.raf(tick); };

	const onConnected = (e: Event) => {
		const p = (e as GamepadEvent).gamepad;
		const line = p ? `connected ${p.id.slice(0, 80)} mapping=${p.mapping || 'none'} buttons=${p.buttons.length}` : 'connected';
		if (line !== logged) { logged = line; env.log(line); }
		start();
	};
	const onKey = (e: Event) => {
		const k = e as KeyboardEvent;
		if (!k.isTrusted) return;
		const t = env.now();
		realAt[k.keyCode] = t;
		// webOS's key came later than WATCH_MS, after Lumen had sent its own: one double press, then that button is left to webOS
		for (const name in held) {
			if (verdicts[name] === 'lumen' && codeOf(name) === k.keyCode && t - held[name].since <= LATE_MS) {
				if (held[name].down) env.dispatch('keyup', k.keyCode, false);
				held[name].down = false;
				decide(name, 'webos');
			}
		}
	};

	env.addEventListener('gamepadconnected', onConnected);
	env.addEventListener('keydown', onKey, true);
	if (pads().length) start();   // a pad already there (seen after a press, before this page loaded)

	return () => {
		env.removeEventListener('gamepadconnected', onConnected);
		env.removeEventListener('keydown', onKey, true);
		if (frame) env.caf(frame);
		frame = 0;
	};
}

/** The real window: keys are sent as the wheel's are (app.tsx), so every screen's key handler sees them. */
export function startGamepadOnWindow (onMenu: () => void, log: (line: string) => void): () => void {
	if (typeof navigator === 'undefined' || typeof navigator.getGamepads !== 'function') return () => undefined;
	return startGamepad({
		getGamepads: () => navigator.getGamepads(),
		addEventListener: (type, fn, capture) => window.addEventListener(type, fn, capture),
		removeEventListener: (type, fn, capture) => window.removeEventListener(type, fn, capture),
		dispatch: (type, code, repeat) => { window.dispatchEvent(new KeyboardEvent(type, {keyCode: code, which: code, repeat, bubbles: true, cancelable: true})); },
		raf: (fn) => window.requestAnimationFrame(fn),
		caf: (id) => window.cancelAnimationFrame(id),
		now: () => Date.now(),
		hidden: () => document.hidden,
		load: () => { try { return localStorage.getItem(STORE); } catch { return null; } },
		save: (v) => { try { localStorage.setItem(STORE, v); } catch { /* full or off */ } },
		log
	}, onMenu);
}
