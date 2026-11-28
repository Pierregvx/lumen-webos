// Jellyfin's trickplay: small pictures of a video, one every few seconds, laid out as tiles on JPEG sheets (10 × 10 at 320 px wide, a
// picture every 10 s, so one sheet covers about 16 minutes). The player shows the tile of the moment a run of Left/Right presses aims at.
// One sheet is about 3200 × 1920 px, about 25 MB once decoded: only the sheet in use is asked for, and a jump moves through one sheet
// for minutes, so the TV holds one or two at a time. A title with no pictures (not reached by Jellyfin's task yet, or Live TV) has none,
// and the player shows the time alone, as before.

export interface Trickplay {
	/** a picture's size in pixels */
	width: number;
	height: number;
	cols: number;
	rows: number;
	count: number;
	/** milliseconds between two pictures */
	interval: number;
}

interface RawInfo { Width?: number; Height?: number; TileWidth?: number; TileHeight?: number; ThumbnailCount?: number; Interval?: number }

/** The resolution to use from an item's `Trickplay` field ({mediaSourceId: {width: info}}): the source's own, else the first; the
 *  width closest to 320 (what this TV's bar draws). Null when there is none or it is malformed. */
export function pickTrickplay (field: unknown, mediaSourceId: string): Trickplay | null {
	if (!field || typeof field !== 'object') return null;
	const bySource = field as Record<string, Record<string, RawInfo>>;
	const widths = bySource[mediaSourceId] || bySource[Object.keys(bySource)[0]];
	if (!widths || typeof widths !== 'object') return null;
	const keys = Object.keys(widths).filter((k) => /^\d+$/.test(k)).sort((a, b) => Math.abs(+a - 320) - Math.abs(+b - 320));
	const raw = keys.length ? widths[keys[0]] : null;
	if (!raw) return null;
	const t = {width: raw.Width || 0, height: raw.Height || 0, cols: raw.TileWidth || 0, rows: raw.TileHeight || 0, count: raw.ThumbnailCount || 0, interval: raw.Interval || 0};
	return t.width > 0 && t.height > 0 && t.cols > 0 && t.rows > 0 && t.count > 0 && t.interval > 0 ? t : null;
}

export interface Tile { sheet: number; x: number; y: number }

/** Which sheet and where in it (pixels, at the sheet's own size) the picture of `seconds` is. The last picture for any time past it. */
export function tileAt (t: Trickplay, seconds: number): Tile {
	const index = Math.min(t.count - 1, Math.max(0, Math.floor((seconds * 1000) / t.interval)));
	const perSheet = t.cols * t.rows;
	const inSheet = index % perSheet;
	return {sheet: Math.floor(index / perSheet), x: (inSheet % t.cols) * t.width, y: Math.floor(inSheet / t.cols) * t.height};
}

/** The address of a sheet: Jellyfin's `/Videos/{id}/Trickplay/{width}/{n}.jpg`, signed with the token as the stream is. */
export function sheetUrl (server: {url: string; token: string}, itemId: string, mediaSourceId: string, t: Trickplay, sheet: number): string {
	return `${server.url}/Videos/${itemId}/Trickplay/${t.width}/${sheet}.jpg?mediaSourceId=${encodeURIComponent(mediaSourceId)}&api_key=${encodeURIComponent(server.token)}`;
}

/** The CSS of a tile drawn `scale` times its size: the sheet as background, moved so the tile shows. Only `background-position`
 *  changes from one press to the next; the box itself moves by `transform` (this TV's chip is weak). */
export function tileStyle (t: Trickplay, tile: Tile, url: string, scale: number): Record<string, string> {
	return {
		width: `${Math.round(t.width * scale)}px`,
		height: `${Math.round(t.height * scale)}px`,
		backgroundImage: `url("${url}")`,
		backgroundSize: `${Math.round(t.cols * t.width * scale)}px auto`,
		backgroundPosition: `${-Math.round(tile.x * scale)}px ${-Math.round(tile.y * scale)}px`
	};
}
