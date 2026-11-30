// Launch parameters: {"view":"recent"} opens Lumen on its Recent row, {"view":"guide"} on the Guide and {"view":"controls"} with Control Center open, {"view":"inputs"} with the Inputs panel open (buttons
// rebound with LG Input Hook); {"play":{"id":"<32 hex>","ticks":<int>}} plays a Jellyfin item from that position (Ciné Pierro's "Sur la TV", through
// lumen-play.sh on the TV). watch.sh opens the screensaver with {"view":"ambient","from":"<app id>"}, the app it came up over. Lumen Native's
// Films & series tile sends {"view":"films","from":"com.samrenfrew.lumen.native"}: Back from Films & series goes back to it. Its Live TV row sends
// {"live":"jf:<32 hex>","from":…}: that IPTV channel in the live player, and Back goes back to it. Its Settings send {"view":"settings","page":"media"}:
// Settings > Films & series (page is one of SETTINGS_PAGES). webOS hands them over
// in webOSSystem.launchParams (PalmSystem on older firmware) on a cold start and in a webOSRelaunch event when Lumen is already running. Untested on webOS 25 (PLAN Phase 2).

const system = () => window.webOSSystem || window.PalmSystem;

export interface LaunchParams { view?: string; from?: string; play?: {id: string; ticks: number}; live?: string; page?: string; }

const APP_ID = /^[A-Za-z0-9._-]{1,128}$/;
/** an IPTV channel of Jellyfin's Live TV, as lib/iptv.ts names it */
const LIVE_ID = /^jf:[0-9a-f]{32}$/;
/** the Settings pages a launch may open (screens/Settings.tsx GROUPS) */
export const SETTINGS_PAGES = ['media'];

/** The parameters webOS handed over, with anything unknown or malformed left out. Exported for the tests. */
export function cleanParams (p: unknown): LaunchParams {
	const o = (p && typeof p === 'object' ? p : {}) as Record<string, unknown>;
	const out: LaunchParams = typeof o.view === 'string' ? {view: o.view} : {};
	if (typeof o.from === 'string' && APP_ID.test(o.from)) out.from = o.from;
	const play = (o.play && typeof o.play === 'object' ? o.play : {}) as Record<string, unknown>;
	if (typeof play.id === 'string' && /^[0-9a-f]{32}$/.test(play.id) && typeof play.ticks === 'number' && Number.isInteger(play.ticks) && play.ticks >= 0) out.play = {id: play.id, ticks: play.ticks};
	if (typeof o.live === 'string' && LIVE_ID.test(o.live)) out.live = o.live;
	if (out.view === 'settings' && typeof o.page === 'string' && SETTINGS_PAGES.indexOf(o.page) !== -1) out.page = o.page;
	return out;
}

/** The parameters Lumen was started with. Dev preview: ?view=recent. */
export function startParams (): LaunchParams {
	if (import.meta.env.DEV) { const m = /[?&]view=(\w+)/.exec(location.search); if (m) return {view: m[1]}; }
	try {
		const raw = system() && system()!.launchParams;
		return cleanParams(raw ? JSON.parse(raw) : {});
	} catch { return {}; }
}

/** Calls back with the parameters of each relaunch while Lumen is running. Returns the unsubscribe. */
export function onRelaunch (cb: (p: LaunchParams) => void): () => void {
	const handler = (e: Event) => {
		const detail = (e as CustomEvent).detail;
		let p: unknown = detail;
		const sys = system();
		if (!p && sys && sys.launchParams) { try { p = JSON.parse(sys.launchParams); } catch { p = {}; } }
		cb(cleanParams(p));
	};
	document.addEventListener('webOSRelaunch', handler);
	return () => document.removeEventListener('webOSRelaunch', handler);
}
