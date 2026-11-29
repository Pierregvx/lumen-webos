import {useCallback, useEffect, useRef, useState} from 'preact/hooks';
import {afterFirstFrame, readCache, writeCache} from '../lib/boot';
import {cachedServer, imageUrl, resume, type JellyfinServer, type MediaItem} from '../lib/jellyfin';
import {writeFile} from '../lib/root';
import {cachedSeerr, myPending, type SeerrServer, type SeerrTitle} from '../lib/seerr';
import {newSeasons, type NewSeason} from '../lib/seasons';
import {isWebOS} from '../lib/luna';
import {catalog, library, plugins} from '../plugins';

export interface MediaState {
	jellyfin: JellyfinServer | null;
	seerr: SeerrServer | null;
	/** in progress and next up (Jellyfin) */
	resume: MediaItem[];
	/** asked for and not in the library yet (Seerr) */
	pending: SeerrTitle[];
	/** new seasons of the series followed (lib/seasons.ts) */
	seasons: NewSeason[];
	/** a new season was requested: it leaves the row */
	dropSeason: (tmdbId: string) => void;
	/** read the servers again (after Settings changes them) */
	refresh: () => void;
}

const CACHE_KEY = 'lumen-boot-media-v1';
/** after Lumen goes to the back (a film stopped, the Home button), the row is read again this long after, so Lumen Native's copy has the
 *  place the player just reported */
const HIDDEN_REREAD_MS = 3000;
const JELLYFIN_ID = /^[0-9a-f]{32}$/;

let lastShared = '';
/** Writes the Resume row's titles in progress to /var/lib/homehook/resume.json, for Lumen Native's home screen (native/lumen/src/resume.rs):
 *  what each tile shows, and the id and place OK sends back as {"play":{"id","ticks"}}. Written only when it changed; image addresses carry no
 *  sign-in. Nothing is written off the TV. */
function shareResume (jf: JellyfinServer | null, items: MediaItem[]): void {
	const shared = jf ? items.filter((it) => JELLYFIN_ID.test(it.id)).map((it) => ({
		id: it.id,
		title: it.title,
		subtitle: it.subtitle || (it.year ? String(it.year) : ''),
		progress: it.progress || 0,
		ticks: Math.max(0, Math.round(it.resumeTicks || 0)),
		image: imageUrl(jf, it, 'Thumb', 640),
		backdrop: imageUrl(jf, it, 'Backdrop', 1280)
	})) : [];
	const text = JSON.stringify({version: 1, items: shared});
	if (text === lastShared || !isWebOS()) return;
	lastShared = text;
	writeFile('resume.json', text).catch(() => { lastShared = ''; });
}

/** The Resume row: a plugin's library when one is on (Jellyfin read by its server), else, or when it fails, Jellyfin itself. */
function readResume (jf: JellyfinServer): Promise<MediaItem[]> {
	const lib = library();
	return lib ? lib.read().then((r) => r.resume, () => resume(jf)) : resume(jf);
}

/** The Resume row's titles. The last read is drawn at once on a cold start; the servers are asked again after the first frame, and each time
 *  Lumen comes back to the front (a film may have been watched since). Nothing is asked with no server set up. */
export function useMedia (autoSeasons: boolean): MediaState {
	const [jellyfin, setJellyfin] = useState<JellyfinServer | null>(cachedServer);
	const [seerr, setSeerr] = useState<SeerrServer | null>(cachedSeerr);
	const [seasons, setSeasons] = useState<NewSeason[]>([]);
	const auto = useRef(autoSeasons);
	auto.current = autoSeasons;
	const [lists, setLists] = useState<{resume: MediaItem[]; pending: SeerrTitle[]}>(() => readCache(CACHE_KEY) || {resume: [], pending: []});

	const refresh = useCallback(() => {
		const jf = cachedServer();
		const sr = cachedSeerr();
		setJellyfin(jf);
		setSeerr(sr);
		if (!jf) { setLists({resume: [], pending: []}); setSeasons([]); writeCache(CACHE_KEY, null); shareResume(null, []); return; }
		if (sr) newSeasons(jf, sr, auto.current).then(setSeasons, () => undefined);
		else setSeasons([]);
		Promise.all([
			readResume(jf).catch(() => null),
			// a plugin's catalog, when one is on, gives the person's requests
			catalog() ? (catalog() as NonNullable<ReturnType<typeof catalog>>).requestsMine().catch(() => null) : sr ? myPending(sr, jf.userId).catch(() => null) : Promise.resolve([])
		]).then(([r, p]) => {
			// one that forgot the sign-in (401) has cleared it; a server that did not answer takes its row away (the cache only serves the
			// first paint), so there are no tiles pointing at a server that is off
			if (!cachedServer()) { setJellyfin(null); setLists({resume: [], pending: []}); writeCache(CACHE_KEY, null); shareResume(null, []); return; }
			shareResume(jf, r || []);
			setLists((now) => {
				const next = {resume: r || [], pending: p || []};
				if (r) writeCache(CACHE_KEY, next);
				return JSON.stringify(next) === JSON.stringify(now) ? now : next;
			});
		});
	}, []);

	useEffect(() => {
		const cancel = isWebOS() ? afterFirstFrame(refresh) : (refresh(), () => undefined);
		let hiddenTimer = 0;
		const onVisibility = () => {
			window.clearTimeout(hiddenTimer);
			if (!document.hidden) { plugins.tell('foreground'); refresh(); }
			else hiddenTimer = window.setTimeout(refresh, HIDDEN_REREAD_MS);
		};
		// a plugin's catalog came or went (turned on or off, its server answered): the rows are read again; nothing else does it, so
		// the start-up's plugin news does not read Jellyfin twice
		const sources = () => `${!!catalog()}${!!library()}`;
		let had = sources();
		const unsubscribe = plugins.subscribe(() => { const now = sources(); if (now !== had) { had = now; refresh(); } });
		document.addEventListener('visibilitychange', onVisibility);
		return () => { cancel(); unsubscribe(); window.clearTimeout(hiddenTimer); document.removeEventListener('visibilitychange', onVisibility); };
	}, [refresh]);

	const dropSeason = useCallback((tmdbId: string) => setSeasons((list) => list.filter((x) => x.title.tmdbId !== tmdbId)), []);
	return {jellyfin, seerr, resume: lists.resume, pending: lists.pending, seasons, dropSeason, refresh};
}
