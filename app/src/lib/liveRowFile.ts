// /var/lib/homehook/livetv-row.json: the Live TV row's IPTV channels, for Lumen Native's home screen (native/lumen/src/iptv_row.rs, which
// holds the format): what each tile shows, and the id OK sends back as {"live":"jf:<id>"}. Times are Unix seconds. Logo addresses are
// Jellyfin's own and carry no sign-in; one that would is left out. Only types are imported, so the tests can load it in Node.

import type {Channel, Listings, Programme} from './livetv';

export const LIVE_ROW_VERSION = 1;
/** as many channels as Lumen Native reads */
const MOST = 50;
const JF_ID = /^jf:[0-9a-f]{32}$/;
const TOKEN = /[?&](api_key|apikey|x-emby-token|x-mediabrowser-token|token)=/i;

interface Shared { title: string; start: number; end: number; }

function shared (p: Programme | undefined): Shared | null {
	if (!p || !p.title) return null;
	const start = Math.floor(p.start / 1000);
	const end = Math.floor(p.end / 1000);
	return start < end ? {title: p.title, start, end} : null;
}

/** what is on at `t` and the programme after it */
function nowNext (list: Programme[] | undefined, t: number): {now?: Programme; next?: Programme} {
	const sorted = (list || []).filter((p) => p.end > t).sort((a, b) => a.start - b.start);
	const now = sorted.filter((p) => p.start <= t)[0];
	const next = sorted.filter((p) => p.start >= (now ? now.end : t) && p !== now)[0];
	return {now, next};
}

/** The file's text for the row's channels (IPTV ones only), at `t` (ms). */
export function liveRowText (row: Channel[], listings: Listings, t: number): string {
	const channels = row.filter((c) => c.iptv && JF_ID.test(c.id) && c.name).slice(0, MOST).map((c) => {
		const on = nowNext(listings[c.signal], t);
		const logo = c.logoUrl && /^https?:\/\//.test(c.logoUrl) && !TOKEN.test(c.logoUrl) ? c.logoUrl : null;
		return {id: c.id, number: c.number || '', name: c.name, logo, now: shared(on.now), next: shared(on.next)};
	});
	return JSON.stringify({version: LIVE_ROW_VERSION, channels});
}
