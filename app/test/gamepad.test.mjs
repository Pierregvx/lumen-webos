// A game controller drives Lumen as the remote does (src/lib/gamepad.ts), with a fake navigator.getGamepads and a fake clock.
// Run: npm --prefix app test (Node 22.6 or later).
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {startGamepad, REPEAT_DELAY_MS, REPEAT_MS, WATCH_MS} from '../src/lib/gamepad.ts';

/** a fake TV: one pad, a clock moved by hand, frames run by step() */
function tv ({mapping = 'standard', stored = null} = {}) {
	const pad = {id: 'DualSense Wireless Controller (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)', connected: true, mapping,
		buttons: Array.from({length: 17}, () => ({pressed: false, value: 0})), axes: [0, 0, 0, 0]};
	const listeners = {};
	const sent = [];
	const logs = [];
	let pads = [];
	let frame = null;
	let saved = stored;
	const env = {
		now: () => env.t,
		t: 1000,
		getGamepads: () => pads,
		addEventListener: (type, fn) => { (listeners[type] ||= []).push(fn); },
		removeEventListener: (type, fn) => { listeners[type] = (listeners[type] || []).filter((f) => f !== fn); },
		dispatch: (type, code, repeat) => sent.push(`${type === 'keydown' ? (repeat ? 'repeat' : 'down') : 'up'} ${code}`),
		raf: (fn) => { frame = fn; return 1; },
		caf: () => { frame = null; },
		hidden: () => false,
		load: () => saved,
		save: (v) => { saved = v; },
		log: (line) => logs.push(line)
	};
	let menus = 0;
	const stop = startGamepad(env, () => { menus++; });
	const fire = (type, e) => (listeners[type] || []).forEach((fn) => fn(e));
	return {
		pad, sent, logs, env, stop,
		get menus () { return menus; },
		get saved () { return saved; },
		get running () { return !!frame; },
		connect () { pads = [pad]; fire('gamepadconnected', {gamepad: pad}); },
		unplug () { pads = []; },
		/** runs frames for ms milliseconds, one every 16 ms */
		step (ms = 16) { const end = env.t + ms; do { env.t = Math.min(end, env.t + 16); const f = frame; frame = null; if (f) f(env.t); } while (env.t < end); },
		btn (i, on) { pad.buttons[i].pressed = on; pad.buttons[i].value = on ? 1 : 0; },
		/** a real key from the TV (webOS's own) */
		realKey (code) { fire('keydown', {isTrusted: true, keyCode: code}); }
	};
}

test('no loop before a pad is connected, and it stops once the pad is gone', () => {
	const t = tv();
	assert.equal(t.running, false);
	t.connect();
	assert.equal(t.running, true);
	assert.match(t.logs[0], /^connected DualSense .* mapping=standard buttons=17$/);
	t.unplug();
	t.step();
	assert.equal(t.running, false);
});

test('a button webOS does not send: Lumen sends it after the watch, then at once next time', () => {
	const t = tv();
	t.connect();
	t.btn(0, true); t.step(WATCH_MS - 20);
	assert.deepEqual(t.sent, []);                   // still watching for webOS's key
	t.step(40);
	assert.deepEqual(t.sent, ['down 13']);
	t.btn(0, false); t.step();
	assert.deepEqual(t.sent, ['down 13', 'up 13']);
	assert.deepEqual(JSON.parse(t.saved), {cross: 'lumen'});
	t.sent.length = 0;
	t.btn(0, true); t.step();
	assert.deepEqual(t.sent, ['down 13']);           // known: no wait
});

test('a short tap during the watch still gives a whole press', () => {
	const t = tv();
	t.connect();
	t.btn(1, true); t.step(32);
	t.btn(1, false); t.step();
	assert.deepEqual(t.sent, ['down 461', 'up 461']);
});

test('a button webOS already sends is left to webOS: no double press', () => {
	const t = tv();
	t.connect();
	t.btn(12, true); t.step();
	t.realKey(38);
	t.step(WATCH_MS + 500);
	t.btn(12, false); t.step();
	assert.deepEqual(t.sent, []);
	assert.deepEqual(JSON.parse(t.saved), {'pad-up': 'webos'});
	t.btn(12, true); t.step(WATCH_MS + 50); t.btn(12, false); t.step();
	assert.deepEqual(t.sent, []);
});

test("webOS's key coming just before the press also counts", () => {
	const t = tv();
	t.connect();
	t.realKey(13);
	t.step(16);
	t.btn(0, true); t.step(WATCH_MS + 50);
	assert.deepEqual(t.sent, []);
});

test('webOS late: one double, then the button is handed over', () => {
	const t = tv();
	t.connect();
	t.btn(14, true); t.step(WATCH_MS + 20);
	assert.deepEqual(t.sent, ['down 37']);
	t.realKey(37);
	assert.deepEqual(t.sent, ['down 37', 'up 37']);
	t.step(REPEAT_DELAY_MS);
	t.btn(14, false); t.step();
	assert.deepEqual(t.sent, ['down 37', 'up 37']);  // no repeats and no second keyup
	assert.equal(JSON.parse(t.saved)['pad-left'], 'webos');
});

test('a held direction repeats after the delay, OK does not', () => {
	const t = tv({stored: JSON.stringify({'pad-down': 'lumen', cross: 'lumen'})});
	t.connect();
	t.btn(13, true); t.btn(0, true);
	t.step(REPEAT_DELAY_MS + 3 * REPEAT_MS + 8);
	const downs = t.sent.filter((s) => s.endsWith(' 40'));
	assert.equal(downs[0], 'down 40');
	assert.ok(downs.length >= 4 && downs.length <= 5, downs.join());
	assert.ok(downs.slice(1).every((s) => s === 'repeat 40'));
	assert.deepEqual(t.sent.filter((s) => s.endsWith(' 13')), ['down 13']);
});

test('the stick has a dead zone, picks the stronger axis, and lets go below the lower line', () => {
	const t = tv({stored: JSON.stringify({'stick-right': 'lumen', 'stick-down': 'lumen'})});
	t.connect();
	t.pad.axes[0] = 0.5; t.step(50);
	assert.deepEqual(t.sent, []);                    // inside the dead zone
	t.pad.axes[0] = 0.8; t.pad.axes[1] = 0.65; t.step();
	assert.deepEqual(t.sent, ['down 39']);           // a diagonal goes the stronger way only
	t.pad.axes[0] = 0.45; t.pad.axes[1] = 0; t.step();
	assert.deepEqual(t.sent, ['down 39']);           // still held: above the release line
	t.pad.axes[0] = 0.2; t.step();
	assert.deepEqual(t.sent, ['down 39', 'up 39']);
});

test('L1 and R1 are Page Up and Page Down; Options is the menu, once per press', () => {
	const t = tv({stored: JSON.stringify({l1: 'lumen', r1: 'lumen'})});
	t.connect();
	t.btn(4, true); t.step(); t.btn(4, false); t.step();
	t.btn(5, true); t.step(); t.btn(5, false); t.step();
	assert.deepEqual(t.sent, ['down 33', 'up 33', 'down 34', 'up 34']);
	t.btn(9, true); t.step(200); t.btn(9, false); t.step();
	assert.equal(t.menus, 1);
});

test('a pad without the standard mapping is ignored', () => {
	const t = tv({mapping: ''});
	t.connect();
	t.btn(0, true); t.step(500);
	assert.deepEqual(t.sent, []);
	assert.match(t.logs[0], /mapping=none/);
});

test('a broken saved verdict is ignored, and stop() removes the listeners', () => {
	const t = tv({stored: '{oops'});
	t.connect();
	t.stop();
	assert.equal(t.running, false);
});
