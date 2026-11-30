import {useCallback, useEffect, useRef, useState} from 'preact/hooks';
import {afterFirstFrame, readCache, writeCache} from '../lib/boot';
import {cachedServer, imageUrl, resume, type JellyfinServer, type MediaItem} from '../lib/jellyfin';
import {readFile, writeFile} from '../lib/root';
import {cachedSeerr, myPending, type SeerrServer, type SeerrTitle} from '../lib/seerr';
import {newSeasons, seerrSource, type NewSeason, type SeasonSource} from '../lib/seasons';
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

/** what jellyfin.json holds now: null until it is first read (so a start with the same sign-in writes nothing) */
let sharedSignIn: string | null = null;
/** Writes the Jellyfin sign-in to /var/lib/homehook/jellyfin.json for Lumen Native (native/lumen/src/jellyfin.rs: its own Films & series,
 *  player and library read), at most once per change, and empties it once signed out (Lumen Native then removes its copy). The token is
 *  in it: the file stays on the TV, as Lumen's own cache does. Nothing is written off the TV. */
function shareSignIn (jf: JellyfinServer | null): void {
	if (!isWebOS()) return;
	const text = jf ? JSON.stringify({url: jf.url, userId: jf.userId, token: jf.token, deviceId: jf.deviceId}) : '';
	const write = () => {
		if (text === sharedSignIn) return;
		sharedSignIn = text;
		writeFile('jellyfin.json', text).catch(() => { sharedSignIn = null; });
	};
	if (sharedSignIn !== null) return write();
	readFile('jellyfin.json').then((now) => { if (sharedSignIn === null) sharedSignIn = now.trim(); write(); }, write);
}

/** The Resume row: a plugin's library when one is on (Jellyfin read by its server), else, or when it fails, Jellyfin itself. */
function readResume (jf: JellyfinServer): Promise<MediaItem[]> {
	const lib = library();
	return lib ? lib.read().then((r) => r.resume, () => resume(jf)) : resume(jf);
}

/** Where the new seasons are read and asked: a plugin's catalog when one is on (as the person, in their own account), else Seerr with
 *  Lumen's key; null with neither. */
export function seasonSource (sr: SeerrServer | null): SeasonSource | null {
	const cat = catalog();
	if (cat) return {
		details: (x) => cat.title({type: 'tv', title: x.title, tmdbId: x.tmdbId, jellyfinId: x.jellyfinId, here: true}),
		request: (t, season) => cat.request(t, [season])
	};
	return sr ? seerrSource(sr) : null;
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

	/** the latest read: an older one that answers after it (a slow server, two reads close together) is dropped, so it cannot empty the rows */
	const seq = useRef(0);
	const refresh = useCallback(() => {
		const ask = ++seq.current;
		const jf = cachedServer();
		const sr = cachedSeerr();
		setJellyfin(jf);
		setSeerr(sr);
		shareSignIn(jf);
		if (!jf) { setLists({resume: [], pending: []}); setSeasons([]); writeCache(CACHE_KEY, null); shareResume(null, []); return; }
		const source = seasonSource(sr);
		if (source) newSeasons(jf, source, auto.current).then((list) => { if (ask === seq.current) setSeasons(list); }, () => undefined);
		else setSeasons([]);
		Promise.all([
			readResume(jf).catch(() => null),
			// a plugin's catalog, when one is on, gives the person's requests
			catalog() ? (catalog() as NonNullable<ReturnType<typeof catalog>>).requestsMine().catch(() => null) : sr ? myPending(sr, jf.userId).catch(() => null) : Promise.resolve([])
		]).then(([r, p]) => {
			if (ask !== seq.current) return;
			// one that forgot the sign-in (401) has cleared it; a server that did not answer takes its row away (the cache only serves the
			// first paint), so there are no tiles pointing at a server that is off
			if (!cachedServer()) { setJellyfin(null); setLists({resume: [], pending: []}); writeCache(CACHE_KEY, null); shareResume(null, []); shareSignIn(null); return; }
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
