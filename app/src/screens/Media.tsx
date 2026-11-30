// Films & series (docs/plans/films-series.md): three tabs over rows of posters, with the focused title large behind them.
//  - Library: what is in progress (the home screen's Resume, Jellyfin titles only), then Jellyfin's Recently added, Films, Series and genre rows.
//  - Discover (with Seerr set up): trending, popular and upcoming films, each with its status (available, requested, downloading). Request
//    on one that is not in the library asks Seerr for it (a series asks which seasons).
//  - Search: one field for both. The library's copy wins when Seerr has the same title.
//  - Platforms (Discover's row of logos) and a title's Cast (its button) open a page of their own over the tabs: a platform's series and
//    films, a title's actors, an actor's films and series. Back closes it.
// OK on a poster in any row, or Up from the first row, reaches the title's buttons (Play first, so OK twice plays); Back from them returns to
// the row. Up from the buttons reaches the tabs (Left/Right switch). Back from the rows returns home. Only the rows near the view
// load their pictures, and the large picture changes a moment after the focus stops moving.
// Rate, among a title's buttons (as on Ciné Pierro's title sheet): the score out of 10 for the picks, given or changed at any time, for a
// library title (an episode rates its series) or a Seerr title seen elsewhere. It shows the score once there is one (★ 8/10).
// Plugins (plugins/api.ts, docs/plans/plugins.md): a plugin's catalog, when one is on, replaces the Seerr calls (Discover, search, a title's
// record, pages, requests); its titles may carry the person's score (« ★ 8 » on a poster), a release date, chips under the facts, and its
// rows may hold tiles (a genre) that open a page. Plugins add buttons to a title; what a button does comes back as a toast, a page, a form
// or a short list, which this screen draws.
import {useCallback, useEffect, useMemo, useRef, useState} from 'preact/hooks';
import {langLocale, t as tr} from '../lib/i18n';
import {useKeys, clamp, type NavKey} from '../hooks/useKeys';
import {useRealPointer} from '../hooks/useRealPointer';
import {useOkPress} from '../hooks/useOkPress';
import {prepLabel, prepOf, readyIn, usePrepared} from '../lib/prepared';
import {Poster} from '../components/Poster';
import {RequestPanel} from '../components/RequestPanel';
import {QualityPanel} from '../components/QualityPanel';
import {RatePanel} from '../components/RatePanel';
import {rate, ratings} from '../lib/ratings';
import {byGenre, byType, findByTmdb, genres, imageUrl, latest, posterQuality, qualityLine, search as searchJellyfin, unwatched, type JellyfinServer, type MediaItem, type MediaQuality} from '../lib/jellyfin';
import {categories, details, discover, personTitles, platformTitles, PLATFORMS, request, searchSeerr, type Availability, type Platform, type SeerrPerson, type SeerrServer, type SeerrTitle} from '../lib/seerr';
import {openTrailer} from '../lib/play';
import {launchApp} from '../lib/launch';
import {SYSTEM_APP} from '../config/constants';
import type {MediaState} from '../hooks/useMedia';
import {cachedPicks, markPickRequested, picks as aiPicks, recoServer, sendRatings} from '../lib/recos';
import {catalog as pluginCatalog, catalogName, library as pluginLibrary, plugins, usePlugins} from '../plugins';
import type {ActionResult, Chip, ChoiceSpec, Score, FormSpec, Page, PageAction, PageRef, RequestFacts, RequestOffer, RequestOptions, Row, Tile, TitleRef} from '../plugins/api';
import {ChoicePanel} from '../components/ChoicePanel';
import {leftLine} from '../lib/left';
import {onMinute} from '../lib/minute';
import {FormPanel} from '../components/FormPanel';

export type MediaTab = 'library' | 'discover' | 'search';

/** a title on a row: from the library (jf) or from Seerr (sr) */
interface Entry {
	key: string; title: string; reason?: string; posterUrl?: string; backdropUrl?: string; year?: number; minutes?: number; genres: string[]; rating?: number; overview?: string;
	/** the title's lettering, drawn in place of its name in the large picture */
	logoUrl?: string;
	/** what is here: its picture and sound */
	quality?: MediaQuality;
	jf?: MediaItem; sr?: SeerrTitle;
	/** a platform's logo, or an actor: OK opens their page */
	brand?: Platform; person?: SeerrPerson;
	/** a plugin's tile (a genre, a platform): OK opens its page */
	tile?: Tile;
	/** a title not out yet: its release date (YYYY-MM-DD), on its poster */
	date?: string;
}
interface Shelf { id: string; label: string; items: Entry[] }
/** a page opened over the tabs (a platform's, a title's cast, an actor's); its shelves are null while they load */
interface Place {
	key: string; name: string; shelves: Shelf[] | null;
	/** a platform's categories, under its shelves */
	more?: Shelf[];
	/** a platform's logo, drawn above the title in focus */
	logo?: string;
	/** a plugin's button for some of the page's titles */
	action?: PageAction;
}
/** All, Films or Series: what a platform's or an actor's page keeps in its rows */
type Kind = 'all' | 'movie' | 'tv';
const KINDS: {id: Kind; label: string}[] = [{id: 'all', label: 'All'}, {id: 'movie', label: 'Films'}, {id: 'tv', label: 'Series'}];
/** Lumen's own buttons, the page's button, and a plugin's (its index in the plugins' list) */
type Button = 'play' | 'trailer' | 'request' | 'more' | 'status' | 'cast' | 'rate' | 'page' | number;
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
/** « 18 Nov », with the year when it is not this one's */
function shortDate (iso: string): string {
	const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso);
	if (!m) return '';
	const day = `${Number(m[3])} ${tr(MONTHS[Number(m[2]) - 1] || '')}`;
	return Number(m[1]) === new Date().getFullYear() ? day : `${day} ${m[1]}`;
}
/** « 18 November 2026 » in the TV's language */
function longDate (iso: string): string {
	const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso);
	if (!m) return iso;
	try { return new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).toLocaleDateString(undefined, {day: 'numeric', month: 'long', year: 'numeric'}); } catch { return iso.slice(0, 10); }
}

interface Props {
	state: MediaState;
	/** a title to open at once (the home row's request, OK on it): a page with the person's requests, its buttons in focus */
	openRequest?: {title: SeerrTitle; seq: number} | null;
	/** show Claude's picks (Settings > Films & series > For you row) */
	forYou: boolean;
	/** play a library title in Lumen's player */
	onPlay: (item: MediaItem) => void;
	active: boolean;
	onClose: () => void;
	onToast: (text: string, kind?: 'info' | 'error') => void;
}

/** poster width + gap, and a row's height with its label (keep in step with theme/media.css) */
const POSTER_STEP = 228;
const ROW_STEP = 420;
/** posters the focused one may sit from the left before the row scrolls */
const FOCUS_COL = 2;
const GENRE_ROWS = 6;
/** « Not watched yet » keeps this many */
const UNWATCHED_MAX = 40;
const HERO_AFTER_MS = 250;
/** the lettering's width asked of Jellyfin: twice the widest it is drawn (theme/media.css, .media__wordmark) */
const LOGO_WIDTH = 1280;
const SEARCH_AFTER_MS = 400;

const fromJellyfin = (s: JellyfinServer, it: MediaItem): Entry => ({
	key: 'jf:' + it.id, title: it.title, posterUrl: imageUrl(s, it, 'Primary', 300) || undefined, backdropUrl: imageUrl(s, it, 'Backdrop', 1280) || (it.stillOf ? imageUrl(s, it, 'Still', 1280) : '') || undefined,
	year: it.year, minutes: it.minutes, genres: it.genres, rating: it.rating, overview: it.overview, jf: it,
	logoUrl: imageUrl(s, it, 'Logo', LOGO_WIDTH) || undefined, quality: it.quality
});
/** A library title's banner and bar: a film or an episode prepared (or being copied), a series with episodes ready, and how far through. */
function quietOf (e: Entry): {quiet?: string; quietBusy?: boolean; progress?: number} {
	const it = e.jf;
	if (!it) return {};
	const progress = it.progress && !it.played ? it.progress : undefined;
	if (it.type === 'Series') {
		const n = readyIn(it.path);
		return {progress, quiet: n ? tr('Ready, quiet') + (n > 1 ? ` · ${n}` : '') : undefined};
	}
	const p = prepOf(it.path);
	return {progress, quiet: prepLabel(p, tr) || undefined, quietBusy: !!p && p.state !== 'ready'};
}

const fromSeerr = (t: SeerrTitle): Entry => ({
	key: 'sr:' + t.type + t.tmdbId, title: t.title, posterUrl: t.posterUrl, backdropUrl: t.backdropUrl, year: t.year, genres: [], rating: t.rating, overview: t.overview, sr: t,
	reason: t.reason, date: t.release, minutes: t.minutes, logoUrl: t.logoUrl, quality: t.quality
});
const fromTile = (x: Tile): Entry => ({key: 'tl:' + x.key, title: x.name, posterUrl: x.image, backdropUrl: x.logo ? undefined : x.image, genres: [], tile: x});
/** a plugin's rows as the screen's shelves */
const shelvesOf = (rows: Row[]): Shelf[] => rows.map((r) => ({id: r.id, label: r.label, items: r.tiles ? r.tiles.map(fromTile) : (r.titles || []).map(fromSeerr)}))
	.filter((sh) => sh.items.length > 0);
/** what a plugin is told of a title: the library's ids when it is there, its TMDB id, and the catalog's record once read */
function refOf (e: Entry | null | undefined, more: SeerrTitle | null): TitleRef | null {
	if (!e || e.brand || e.person || e.tile) return null;
	if (e.jf) {
		const it = e.jf;
		const episode = it.type === 'Episode';
		return {type: it.type === 'Movie' ? 'movie' : 'tv', title: it.title, year: it.year, tmdbId: episode ? more ? more.tmdbId : undefined : it.tmdbId,
			jellyfinId: episode ? it.seriesId : it.id, fileId: it.type === 'Series' ? undefined : it.id, here: true, details: more || undefined};
	}
	if (!e.sr) return null;
	return {type: e.sr.type, title: e.sr.title, year: e.sr.year, tmdbId: e.sr.tmdbId, jellyfinId: e.sr.jellyfinId, here: e.sr.availability === 'available', details: more || undefined};
}
const fromPerson = (p: SeerrPerson): Entry => ({key: 'pp:' + p.id + (p.job ? ':' + p.job : ''), title: p.name, posterUrl: p.photoUrl, genres: [], overview: p.job === 'director' ? tr('Director') : p.job === 'creator' ? tr('Creator') : p.character, person: p});
/** Discover's row of platforms (the same on every TV: nothing to load) */
const BRANDS: Shelf = {id: 'platforms', label: 'Platforms', items: PLATFORMS.map((p): Entry => ({key: 'pf:' + p.id, title: p.name, posterUrl: p.logoUrl, genres: [], brand: p}))};

/** a title's TMDB id and kind, from Seerr's record or the library's (an episode has none of its own) */
function tmdbOf (e: Entry | null | undefined): Pick<SeerrTitle, 'tmdbId' | 'type'> | null {
	if (!e) return null;
	if (e.sr) return e.sr;
	return e.jf && e.jf.tmdbId && e.jf.type !== 'Episode' ? {tmdbId: e.jf.tmdbId, type: e.jf.type === 'Movie' ? 'movie' : 'tv'} : null;
}

/** What a title's rating is kept as (lib/ratings.ts): a film or a series of the library by its Jellyfin id (an episode rates its series), a
 *  Seerr title seen elsewhere by its TMDB id, as Ciné Pierro keeps it (tmdb:<movie|tv>:<id>). */
function rateTarget (e: Entry | null | undefined): MediaItem | null {
	if (!e || e.brand || e.person || e.tile) return null;
	if (e.jf) {
		const it = e.jf;
		if (it.type !== 'Episode') return it;
		return it.seriesId ? {id: it.seriesId, type: 'Series', title: it.title, genres: []} : null;
	}
	return e.sr ? {id: `tmdb:${e.sr.type}:${e.sr.tmdbId}`, type: e.sr.type === 'tv' ? 'Series' : 'Movie', title: e.sr.title, year: e.sr.year, genres: []} : null;
}

/** what each tab read last, kept while Lumen runs so the screen opens at once the second time; for one sign-in only */
const cache: Record<string, Shelf[]> = {};
let cacheOwner = '';
/** the titles' full records already read (by entry key: the record and the plugin's chips), so a poster the focus comes back to asks the
 *  server nothing for a while; emptied when a title's state changes (a request, a plugin's button) */
const RECORD_MS = 5 * 60000;
const RECORD_MAX = 50;
const records = new Map<string, {at: number; more: SeerrTitle; chips?: Chip[]; scores?: Score[]}>();
function keepRecord (key: string, more: SeerrTitle): void {
	records.delete(key);
	records.set(key, {at: Date.now(), more});
	// the oldest go first (a Map keeps the order things were set in)
	while (records.size > RECORD_MAX) { const first = records.keys().next(); if (first.done) break; records.delete(first.value); }
}

/** « IMDb 8,6 · RT 95 % · Lb 4,3 »: the scores in the TV's language, proportional digits as all text but the clock */
function scoresText (list: Score[]): string {
	const one = (x: Score) => {
		if (x.of === 100) return `${x.label} ${Math.round(x.value)} %`;
		let v = x.value.toFixed(1);
		try { v = x.value.toLocaleString(langLocale(), {minimumFractionDigits: 1, maximumFractionDigits: 1}); } catch { /* the dot then */ }
		return `${x.label} ${v}`;
	};
	return list.filter((x) => x && x.label && typeof x.value === 'number' && isFinite(x.value)).slice(0, 3).map(one).join(' · ');
}

/** the TV says it has no network (navigator.onLine is only trusted when false) */
const offline = () => typeof navigator !== 'undefined' && navigator.onLine === false;

/** The Library tab's rows under Resume, each in its place whatever order they come in: a plugin's own rows (« Your series coming back »),
 *  « Not watched yet », Recently added, Films, Series, the genres. `onFail`: Recently added, Films and Series all failed (the server is off,
 *  or the network). */
function loadLibrary (s: JellyfinServer, onPart: (list: Shelf[]) => void, onFail: () => void): void {
	const slots: Shelf[][] = [];
	let fails = 0;
	const fail = () => { if (++fails === 3) onFail(); };
	const put = (at: number, shelves: Shelf[]) => {
		slots[at] = shelves.filter((sh) => sh.items.length > 0);
		onPart(slots.reduce((all, x) => all.concat(x || []), [] as Shelf[]));
	};
	const entries = (items: MediaItem[]) => items.map((it) => fromJellyfin(s, it));
	const UNSEEN = 1, LATEST = 2, MOVIES = 3, SERIES = 4, GENRES = 5;
	const unseen = (items: MediaItem[]) => put(UNSEEN, [{id: 'unwatched', label: 'Not watched yet', items: entries(items)}]);
	const own = () => {
		latest(s).then((items) => put(LATEST, [{id: 'latest', label: 'Recently added', items: entries(items)}]), fail);
		byType(s, 'Movie').then((items) => put(MOVIES, [{id: 'movies', label: 'Films', items: entries(items)}]), fail);
		byType(s, 'Series').then((items) => put(SERIES, [{id: 'series', label: 'Series', items: entries(items)}]), fail);
	};
	// « Not watched yet » can be left out: the Library shows without it
	const ownUnseen = () => { unwatched(s).then(unseen, () => undefined); };
	// a plugin's library (its server reads Jellyfin) gives the first rows; when it fails, Jellyfin is read here
	const lib = pluginLibrary();
	if (lib) {
		lib.read().then((r) => {
			if (r.unwatched) unseen(r.unwatched); else ownUnseen();
			put(LATEST, [{id: 'latest', label: 'Recently added', items: entries(r.latest)}]);
			put(MOVIES, [{id: 'movies', label: 'Films', items: entries(r.movies)}]);
			put(SERIES, [{id: 'series', label: 'Series', items: entries(r.series)}]);
		}, () => { own(); ownUnseen(); });
		// its own rows (titles as Discover's), kept apart from Lumen's by their id
		if (lib.rows) lib.rows().then((rows) => put(0, shelvesOf(rows).map((sh) => ({...sh, id: 'lib:' + sh.id}))), () => undefined);
	} else { own(); ownUnseen(); }
	const rows: Shelf[] = [];
	genres(s).then((names) => names.slice(0, GENRE_ROWS).forEach((g, i) => {
		byGenre(s, g).then((items) => { rows[i] = {id: 'genre:' + g, label: g, items: entries(items)}; put(GENRES, rows.filter(Boolean)); }, () => undefined);
	}), () => undefined);
}

/** `onFail`: Seerr's three lists all failed */
function loadDiscover (sr: SeerrServer, onPart: (list: Shelf[]) => void, onFail: () => void): void {
	const list: Shelf[] = [];
	let fails = 0;
	const lists: {id: 'trending' | 'popular' | 'upcoming'; label: string}[] = [{id: 'trending', label: 'Trending'}, {id: 'popular', label: 'Popular films'}, {id: 'upcoming', label: 'Coming soon'}];
	lists.forEach((l, i) => discover(sr, l.id).then((titles) => {
		if (!titles.length) return;
		list[i] = {id: l.id, label: l.label, items: titles.map(fromSeerr)};
		onPart(list.filter(Boolean));
	}, () => { if (++fails === lists.length) onFail(); }));
	// the categories after Seerr's lists, each in its place whatever order they answer in
	categories(sr, null, (row, at) => {
		list[lists.length + at] = {id: 'cat:' + row.id, label: row.label, items: row.titles.map(fromSeerr)};
		onPart(list.filter(Boolean));
	});
}

/** a Seerr status as the hero's button shows it: a request waiting for the administrator says so */
const statusText = (a: Availability, percent?: number, waiting?: boolean) => a === 'downloading' ? `${tr('Downloading')} · ${percent || 0} %` : tr(waiting ? 'To approve' : 'Requested');
/** a series' seasons not in the library, not asked and already out: what « + Missing seasons » offers */
const missingSeasons = (t: SeerrTitle | null): number[] => (t && t.type === 'tv' && t.tmdbId ? (t.seasons || []).filter((x) => x.availability === 'none' && x.aired !== false).map((x) => x.number) : []);

export function Media ({state, openRequest, forYou: showForYou, onPlay, active, onClose, onToast}: Props) {
	const s = state.jellyfin;
	// the banners follow what is prepared on the NAS's fast disk
	usePrepared(active);
	const sr = state.seerr;
	// a plugin's catalog, when one is on, in place of Seerr
	const pluginsNow = usePlugins();
	const cat = pluginCatalog();
	const seerrOn = !!sr || !!cat;
	const tabs = useMemo((): MediaTab[] => (seerrOn ? ['library', 'discover', 'search'] : ['library', 'search']), [seerrOn]);
	const [tab, setTab] = useState<MediaTab>('library');
	const owner = (s ? s.url + s.token : '') + '|' + (cat ? 'plugin' + pluginsNow : sr ? sr.url + sr.key : '');
	if (owner !== cacheOwner) { Object.keys(cache).forEach((k) => { delete cache[k]; }); records.clear(); cacheOwner = owner; }
	const [shelves, setShelves] = useState<Record<string, Shelf[]>>(() => ({...cache}));
	const [zone, setZone] = useState<'tabs' | 'field' | 'buttons' | 'rows'>('rows');
	const [rows, setRows] = useState<Record<string, number>>({});
	// a poster drawn under a resting pointer (Discover opening, a row scrolling in) is not a hover
	const realPointer = useRealPointer();
	const [cols, setCols] = useState<Record<string, number>>({});
	/** the focused button, kept by what it is (a button arriving late, Trailer with the full record, does not move the focus onto it); its
	 *  place stands in when it is gone, and an empty id keeps the place (the first button) */
	const [focusBtn, setFocusBtn] = useState<{id: string; at: number}>({id: '', at: 0});
	const [hero, setHero] = useState<Entry | null>(null);
	/** Seerr's full record of the hero (seasons, trailer, fresh status) */
	const [more, setMore] = useState<SeerrTitle | null>(null);
	/** the entry `more` was read for, and the plugin's chips under it */
	const [moreKey, setMoreKey] = useState('');
	const [chips, setChips] = useState<{key: string; list: Chip[]} | null>(null);
	/** the scores from other sites of the record read (`key`) */
	const [scores, setScores] = useState<{key: string; list: Score[]} | null>(null);
	/** a plugin's form or short list over the screen */
	const [form, setForm] = useState<FormSpec | null>(null);
	const [choice, setChoice] = useState<ChoiceSpec | null>(null);
	/** bumped to read the hero's record again (a plugin's button changed it) */
	const [reread, setReread] = useState(0);
	/** Discover's platforms from the plugin's catalog */
	const [brands, setBrands] = useState<Shelf | null>(null);
	useEffect(() => {
		if (!cat) { setBrands(null); return; }
		cat.platforms().then((tiles) => setBrands(tiles.length ? {id: 'platforms', label: 'Platforms', items: tiles.map(fromTile)} : null), () => setBrands(null));
	}, [cat]);
	const [query, setQuery] = useState('');
	const [typing, setTyping] = useState(false);
	const [asking, setAsking] = useState<SeerrTitle | null>(null);
	/** the request panel's last step (QualityPanel): the title, a series' seasons, what the catalog offers, and its sources as they come */
	const [choosing, setChoosing] = useState<{title: SeerrTitle; seasons?: number[]; offer: RequestOffer | null; facts?: Promise<RequestFacts | null>} | null>(null);
	/** the Rate button's panel is up, for this title */
	const [rating, setRating] = useState<MediaItem | null>(null);
	/** bumped when a rating is kept, so the Rate button shows the new score */
	const [rated, setRated] = useState(0);
	const [failed, setFailed] = useState(false);
	const field = useRef<HTMLInputElement>(null);
	/** the latest search sent: an older one that answers later is dropped */
	const searchSeq = useRef(0);
	const [seerrDown, setSeerrDown] = useState(false);
	/** bumped by OK on « … is not answering »: the tab is read again */
	const [retry, setRetry] = useState(0);
	/** the search: waiting for its answer, or failed (the name of the server that did not answer) */
	const [searching, setSearching] = useState(false);
	const [searchDown, setSearchDown] = useState('');
	/** who Discover, search and requests come from: the plugin's name (Ciné Pierro), or Seerr */
	const source = (cat && catalogName()) || 'Seerr';
	const didNotAnswer = () => tr('{name} did not answer').replace('{name}', source);
	/** the pages opened over the tabs, the last one showing */
	const [places, setPlaces] = useState<Place[]>([]);
	const place = places.length ? places[places.length - 1] : null;
	/** each page's All, Films or Series */
	const [kinds, setKinds] = useState<Record<string, Kind>>({});
	const kind: Kind = place ? kinds[place.key] || 'all' : 'all';
	/** what the rows' positions are kept under: the tab, or the page over it with its kind */
	const view = place ? place.key + ':' + kind : tab;
	const inSearch = tab === 'search' && !place;
	/** the tab's server did not answer: OK reads it again */
	const canRetry = !place && ((tab === 'library' && !!s && failed) || (tab === 'discover' && seerrDown));

	const show = useCallback((id: string, list: Shelf[]) => { cache[id] = list; setShelves((all) => ({...all, [id]: list})); }, []);

	useEffect(() => {
		if (!s) return undefined;
		// no network: said at once; else after 9 s with no row, or as soon as the first rows all fail
		if (!cache.library && offline()) setFailed(true);
		const timer = window.setTimeout(() => { if (!cache.library) setFailed(true); }, 9000);
		loadLibrary(s, (list) => { show('library', list); setFailed(false); }, () => { if (!cache.library) setFailed(true); });
		return () => window.clearTimeout(timer);
	}, [s && s.token, retry]);
	// Discover's first row: the AI picks from the picks server (lib/recos.ts). The last ones kept draw at once; when they are not today's, the
	// server is asked again (it makes them each morning, so they are usually ready)
	const [forYou, setForYou] = useState<Shelf | null>(() => {
		const kept = cachedPicks();
		return kept ? {id: 'foryou', label: 'For you', items: kept.picks.map((x) => ({...fromSeerr(x.title), reason: x.reason}))} : null;
	});
	const forYouShown = useRef(!!forYou);
	const [forYouNote, setForYouNote] = useState('');
	useEffect(() => {
		// a plugin's catalog brings its own For you with Discover
		if (cat || !showForYou || !sr || tab !== 'discover' || !recoServer()) return;
		const kept = cachedPicks();
		if (kept && kept.fresh) return;
		if (!kept) setForYouNote('Picking titles for you…');
		aiPicks().then((p) => {
			// the row arrives above the shelves: the focus moves down one with them, so it stays on the same shelf
			if (!forYouShown.current) setRows((all) => ({...all, discover: (all.discover || 0) + 1}));
			forYouShown.current = true;
			setForYou({id: 'foryou', label: 'For you', items: p.map((x) => ({...fromSeerr(x.title), reason: x.reason}))}); setForYouNote(''); },
			(e: Error) => { if (!kept) setForYouNote(e.message); });
	}, [tab, sr && sr.key]);

	useEffect(() => {
		if (!seerrOn || tab !== 'discover' || cache.discover) return undefined;
		if (offline()) setSeerrDown(true);
		const timer = window.setTimeout(() => { if (!cache.discover) setSeerrDown(true); }, 9000);
		const down = () => { if (!cache.discover) setSeerrDown(true); };
		if (cat) cat.discover((rows) => { show('discover', shelvesOf(rows)); setSeerrDown(false); }, (titles) => {
			if (!titles || !titles.length || !showForYou) return;
			if (!forYouShown.current) setRows((all) => ({...all, discover: (all.discover || 0) + 1}));
			forYouShown.current = true;
			setForYou({id: 'foryou', label: 'For you', items: titles.map(fromSeerr)});
		}, down);
		else if (sr) loadDiscover(sr, (list) => { show('discover', list); setSeerrDown(false); }, down);
		return () => window.clearTimeout(timer);
	}, [sr && sr.key, cat, tab, retry]);

	// search: both servers, a moment after the last key; the library's copy of a title wins
	useEffect(() => {
		const text = query.trim();
		// « Searching… » from the first key to the answer, not « Nothing found »
		setSearchDown('');
		if (text.length < 2) { searchSeq.current++; setSearching(false); show('search', []); return undefined; }
		setSearching(true);
		const timer = window.setTimeout(() => {
			const seq = ++searchSeq.current;
			let downName = '';
			Promise.all([
				s ? searchJellyfin(s, text).catch(() => { downName = downName || 'Jellyfin'; return [] as MediaItem[]; }) : Promise.resolve([] as MediaItem[]),
				cat ? cat.search(text).catch(() => { downName = source; return [] as SeerrTitle[]; })
					: sr ? searchSeerr(sr, text).catch(() => { downName = source; return [] as SeerrTitle[]; }) : Promise.resolve([] as SeerrTitle[])
			]).then(([mine, theirs]) => {
				if (seq !== searchSeq.current) return;
				setSearching(false);
				// nothing came and a server failed: say which, not « Nothing found » as if the title did not exist
				setSearchDown(!mine.length && !theirs.length ? downName : '');
				const have: Record<string, true> = {};
				// TMDB numbers films and series apart: match on both
				mine.forEach((it) => { if (it.tmdbId) have[(it.type === 'Movie' ? 'movie' : 'tv') + it.tmdbId] = true; });
				const items = mine.map((it) => fromJellyfin(s as JellyfinServer, it)).concat(theirs.filter((t) => !have[t.type + t.tmdbId]).map(fromSeerr));
				show('search', items.length ? [{id: 'results', label: 'Results', items}] : []);
			});
		}, SEARCH_AFTER_MS);
		return () => window.clearTimeout(timer);
	}, [query]);

	const resumeShelf = useMemo((): Shelf | null => (s && state.resume.length ? {id: 'resume', label: 'Resume', items: state.resume.map((it) => fromJellyfin(s, it))} : null), [s && s.token, state.resume]);
	/** the Library's rows under Resume, each title once: « Not watched yet » without what Resume has or this TV rated, a plugin's rows
	 *  without a series whose new season leads the home screen's Resume row (its New season badge) */
	const libraryShelves = useMemo((): Shelf[] => {
		const begun: Record<string, true> = {};
		state.resume.forEach((it) => { begun[it.id] = true; if (it.seriesId) begun[it.seriesId] = true; if (it.tmdbId && it.type !== 'Episode') begun[it.tmdbId] = true; });
		ratings().forEach((x) => { begun[x.id] = true; });
		const fresh: Record<string, true> = {};
		state.seasons.forEach((x) => { fresh[x.title.tmdbId] = true; });
		const once: Record<string, true> = {};
		const keep = (e: Entry): boolean => {
			const it = e.jf;
			if (!it || begun[it.id] || (it.tmdbId && begun[it.tmdbId])) return false;
			const k = it.tmdbId ? it.type + it.tmdbId : it.id;
			if (once[k]) return false;
			once[k] = true;
			return true;
		};
		return (shelves.library || []).map((sh) => (sh.id === 'unwatched' ? {...sh, items: sh.items.filter(keep).slice(0, UNWATCHED_MAX)}
			: sh.id.indexOf('lib:') === 0 ? {...sh, items: sh.items.filter((e) => !(e.sr && e.sr.type === 'tv' && fresh[e.sr.tmdbId]))} : sh))
			.filter((sh) => sh.items.length > 0);
	}, [shelves.library, state.resume, state.seasons, rated]);

	// Discover: For you, Seerr's first list, the platforms, then its other lists. The platforms are not first: only the first row reaches the
	// title's buttons. For you arriving moves every row down one, as the focus does.
	const list = useMemo(() => {
		if (place) {
			const all = place.shelves ? place.shelves.concat(place.more || []) : [];
			return kind === 'all' ? all : all.map((sh) => ({...sh, items: sh.items.filter((e) => e.sr && e.sr.type === kind)})).filter((sh) => sh.items.length > 0);
		}
		// Library: what is in progress first, as the home screen's Resume row has it (Jellyfin's titles only: the requests stay on home)
		if (tab === 'library') return resumeShelf ? [resumeShelf].concat(libraryShelves) : libraryShelves;
		if (tab !== 'discover') return shelves[tab] || [];
		const lists = shelves.discover || [];
		// a plugin's first row may be the person's own list (« later »): it stays under For you, the platforms after the next one
		const lead = cat ? lists.filter((x) => x.id === 'later') : [];
		const rest = cat ? lists.filter((x) => x.id !== 'later') : lists;
		return (forYou && showForYou ? [forYou] : []).concat(lead, rest.slice(0, 1), (cat ? [brands] : [BRANDS]).filter((x): x is Shelf => !!x), rest.slice(1));
	}, [place, kind, tab, shelves, forYou, showForYou, resumeShelf, libraryShelves, brands, cat]);
	/** the page has films and series both: All, Films and Series are offered */
	const both = useMemo(() => {
		const all = place && place.shelves ? place.shelves.concat(place.more || []) : [];
		const has = (type: 'movie' | 'tv') => all.some((sh) => sh.items.some((e) => !!e.sr && e.sr.type === type));
		return has('movie') && has('tv');
	}, [place]);
	const r = clamp(rows[view] || 0, 0, Math.max(0, list.length - 1));
	const shelf = list[r];
	// shelves come in whatever order the servers answer, each in its own place: one landing above the focused shelf would move the
	// focus onto another. Once the focus has left the top row, it stays on its shelf as the list grows (a key moving it is left alone).
	const anchor = useRef<{view: string; list: Shelf[]; r: number; id: string}>({view: '', list: [], r: 0, id: ''});
	useEffect(() => {
		const was = anchor.current;
		if (was.view === view && was.list !== list && was.r === r && r > 0 && was.id && (!shelf || shelf.id !== was.id)) {
			const j = list.findIndex((x) => x.id === was.id);
			if (j >= 0) { anchor.current = {...was, list, r: j}; setRows((all) => ({...all, [view]: j})); return; }
		}
		anchor.current = {view, list, r, id: shelf ? shelf.id : ''};
	}, [list, r, view]);
	const colKey = (sh: Shelf) => view + ':' + sh.id;
	const c = shelf ? clamp(cols[colKey(shelf)] || 0, 0, shelf.items.length - 1) : 0;
	const item = shelf ? shelf.items[c] : undefined;

	// the large picture and its text follow the focus once it stops moving; a Seerr title then reads its full record
	// A record read in the last few minutes is used as it is, with no request; a plugin's button asking to read the title again (reread)
	// keeps what shows until the new record comes, so its buttons do not go and come back under the focus.
	const readFor = useRef({key: '', reread: 0});
	useEffect(() => {
		const timer = window.setTimeout(() => {
			const key = item ? item.key : '';
			const again = readFor.current.key === key && readFor.current.reread !== reread;
			readFor.current = {key, reread};
			setHero(item || null);
			if (again) records.delete(key);
			else { setMore(null); setChips(null); setScores(null); }
			const kept = key ? records.get(key) : undefined;
			if (kept && Date.now() - kept.at < RECORD_MS) {
				setMore(kept.more); setMoreKey(key);
				if (kept.chips) setChips({key, list: kept.chips});
				if (kept.scores) setScores({key, list: kept.scores});
				return;
			}
			// a library title is read too, for its cast
			const asked = tmdbOf(item);
			const ref = refOf(item, null);
			if (cat && ref) cat.title(ref).then((d) => {
				keepRecord(key, d);
				setMore(d); setMoreKey(key);
				if (cat.chips) cat.chips({...ref, tmdbId: ref.tmdbId || d.tmdbId, details: d}, d).then((list) => {
					const k = records.get(key);
					if (k && k.more === d) k.chips = list;
					setChips({key, list});
				}, () => undefined);
				if (cat.scores) cat.scores({...ref, tmdbId: ref.tmdbId || d.tmdbId, details: d}, d).then((list) => {
					const k = records.get(key);
					if (k && k.more === d) k.scores = list;
					setScores({key, list});
				}, () => undefined);
			}, () => undefined);
			else if (asked && sr) details(sr, asked).then((d) => { if (d.tmdbId === asked.tmdbId && d.type === asked.type) { keepRecord(key, d); setMore(d); setMoreKey(key); } }, () => undefined);
		}, hero ? HERO_AFTER_MS : 0);
		return () => window.clearTimeout(timer);
	}, [item && item.key, reread]);
	// a plugin said its data changed: the records it gave may be old
	useEffect(() => { records.clear(); }, [pluginsNow]);

	const t = hero && hero.sr ? (more && more.tmdbId === hero.sr.tmdbId ? more : hero.sr) : null;
	const trailer = hero ? (hero.jf ? hero.jf.trailerYoutubeId : t && t.trailerYoutubeId) : undefined;
	const heroRef = tmdbOf(hero);
	const cast = more && heroRef && more.tmdbId === heroRef.tmdbId && more.type === heroRef.type ? more.cast : undefined;
	/** the catalog's record of the hero, once read */
	const heroMore = more && hero && moreKey === hero.key ? more : null;
	/** the plugins' buttons on the hero */
	const actions = useMemo(() => {
		const ref = refOf(hero, heroMore);
		return ref ? plugins.titleActions(ref) : [];
	}, [hero, heroMore, pluginsNow]);
	const pageAction = useMemo(() => {
		if (!place || !place.action || !hero || !hero.sr) return null;
		try { return place.action.applies(hero.sr) ? place.action : null; } catch { return null; }
	}, [place, hero]);
	const buttons = useMemo((): Button[] => {
		if (!hero || hero.brand || hero.person || hero.tile) return [];
		const first: Button = hero.jf || (t && t.availability === 'available') ? 'play' : t && t.availability === 'none' ? 'request' : 'status';
		const list: Button[] = trailer ? [first, 'trailer'] : [first];
		// a series partly here (Severance's season 1, not its season 2): its missing seasons can be asked from its sheet, as on the page
		if (first === 'play' && seerrOn && missingSeasons(heroMore).length) list.push('more');
		if (pageAction) list.push('page');
		// Cast sits with the other buttons on every title Seerr knows; a title with no actors says so on press
		const withCast = tmdbOf(hero) ? list.concat('cast') : list;
		return (rateTarget(hero) ? withCast.concat('rate') : withCast).concat(actions.map((_, i) => i));
	}, [hero, t, trailer, actions, pageAction, heroMore, seerrOn]);
	/** what each button is, apart from its place: a plugin's by its plugin and id */
	const buttonIds = buttons.map((b) => (typeof b === 'number' ? 'a:' + (actions[b] ? actions[b].plugin + '/' + actions[b].id : b) : b));
	const foundBtn = focusBtn.id ? buttonIds.indexOf(focusBtn.id) : -1;
	const button = foundBtn >= 0 ? foundBtn : clamp(focusBtn.at, 0, Math.max(0, buttons.length - 1));
	/** the focus on the button at this place (0: the first, whatever it becomes) */
	const setButton = (i: number) => setFocusBtn({id: i > 0 ? buttonIds[i] || '' : '', at: i});
	/** the score already given to the hero (null: skipped, undefined: none) */
	const heroTarget = rateTarget(hero);
	const heroScore = useMemo(() => {
		const r = heroTarget ? ratings().filter((x) => x.id === heroTarget.id)[0] : undefined;
		return r ? r.score : undefined;
	}, [heroTarget && heroTarget.id, rated]);
	/** the scores given on this TV, by what they are kept as */
	const localScores = useMemo(() => {
		const all: Record<string, number> = {};
		ratings().forEach((x) => { if (typeof x.score === 'number') all[x.id] = x.score; });
		return all;
	}, [rated]);
	/** a poster's score: the catalog's (`mine`), else the one given on this TV */
	const scoreOf = (e: Entry): number | undefined => {
		if (e.sr && typeof e.sr.mine === 'number') return e.sr.mine;
		const target = rateTarget(e);
		return target ? localScores[target.id] : undefined;
	};
	const heroMine = typeof heroScore === 'number' ? heroScore : heroMore && typeof heroMore.mine === 'number' ? heroMore.mine : undefined;

	const play = useCallback((e: Entry) => {
		if (!s) return;
		const opened = () => { onToast(tr('Opening Jellyfin: pick it there')); return new Promise<void>((done) => window.setTimeout(done, 1500)); };
		if (e.jf) { onPlay(e.jf); return; }
		if (!e.sr) return;
		const found = findByTmdb(s, e.sr.tmdbId, e.sr.type === 'tv' ? 'Series' : 'Movie', e.sr.title).catch(() => null);
		// Seerr says it is in the library but Jellyfin has no copy with that TMDB id: open Jellyfin and say so
		found.then((it) => (it ? onPlay(it) : opened().then(() => launchApp(SYSTEM_APP.jellyfin))));
	}, [s, onToast]);

	/** a title is now requested: every row showing it says so */
	const markRequested = useCallback((type: 'movie' | 'tv', tmdbId: string) => {
		setShelves((all) => {
			const next: Record<string, Shelf[]> = {};
			Object.keys(all).forEach((k) => {
				next[k] = all[k].map((sh) => ({...sh, items: sh.items.map((e) => (e.sr && e.sr.type === type && e.sr.tmdbId === tmdbId && e.sr.availability === 'none' ? {...e, sr: {...e.sr, availability: 'requested' as Availability}} : e))}));
				cache[k] = next[k];
			});
			return next;
		});
		const asked = (sh: Shelf): Shelf => ({...sh, items: sh.items.map((e) => (e.sr && e.sr.type === type && e.sr.tmdbId === tmdbId && e.sr.availability === 'none' ? {...e, sr: {...e.sr, availability: 'requested' as Availability}} : e))});
		setPlaces((all) => all.map((p) => ({...p, shelves: p.shelves ? p.shelves.map(asked) : null, more: p.more ? p.more.map(asked) : undefined})));
		markPickRequested(type, tmdbId);
		records.clear();
		setForYou((f) => (f ? {...f, items: f.items.map((e) => (e.sr && e.sr.type === type && e.sr.tmdbId === tmdbId && e.sr.availability === 'none' ? {...e, sr: {...e.sr, availability: 'requested' as Availability}} : e))} : f));
		setMore((m) => (m && m.type === type && m.tmdbId === tmdbId ? {...m, availability: 'requested'} : m));
		setHero((h) => (h && h.sr && h.sr.type === type && h.sr.tmdbId === tmdbId ? {...h, sr: {...h.sr, availability: 'requested'}} : h));
		state.refresh();
	}, [state]);

	const sending = useRef('');
	const ask = useCallback((title: SeerrTitle, seasons?: number[], options?: RequestOptions) => {
		if (!seerrOn || sending.current === title.type + title.tmdbId) return;
		sending.current = title.type + title.tmdbId;
		(cat ? cat.request(title, seasons, options).catch(() => 'Seerr did not take the request') : sr ? request(sr, title, seasons) : Promise.resolve('Seerr did not take the request')).then((r) => {
			sending.current = '';
			if (r !== true) { onToast(tr(r), 'error'); return; }
			markRequested(title.type, title.tmdbId);
			// a series' seasons asked: their chips and « + Missing seasons » follow (the record is read again)
			if (seasons && seasons.length) {
				setMore((m) => (m && m.type === title.type && m.tmdbId === title.tmdbId && m.seasons ? {...m, seasons: m.seasons.map((x) => (seasons.indexOf(x.number) >= 0 ? {...x, availability: 'requested' as Availability} : x))} : m));
				setReread((n) => n + 1);
			}
			onToast(tr('Requested') + ' · ' + title.title + (seasons && seasons.length === 1 ? ` · ${tr('Season')} ${seasons[0]}` : ''));
		});
	}, [sr, cat, markRequested, onToast]);

	/** the request's last step: the pictures and « Right now » a catalog offers (Ciné Pierro), or a plain confirmation; a series' seasons
	 *  without an offer were confirmed by their own panel, so they go at once */
	const choose = (title: SeerrTitle, seasons?: number[]) => {
		const offer = cat && cat.requestOffer ? cat.requestOffer(title) || null : null;
		if (!offer && seasons && seasons.length) { ask(title, seasons); return; }
		const facts = offer && cat && cat.requestFacts ? cat.requestFacts(title, seasons) : undefined;
		setChoosing({title, seasons, offer, facts});
	};

	/** a series: the panel needs its seasons, which only the full record has */
	const askSeasons = (title: SeerrTitle) => {
		// a series Seerr gives no seasons for: all of it, after the last step
		const open = (d: SeerrTitle) => ((d.seasons || []).some((x) => x.availability === 'none') ? setAsking(d) : choose(d));
		if (title.seasons) { open(title); return; }
		const read = cat ? cat.title({type: title.type, title: title.title, tmdbId: title.tmdbId, here: false}) : sr ? details(sr, title) : null;
		if (read) read.then(open, () => onToast(didNotAnswer(), 'error'));
	};

	/** a page over the tabs: shown at once (its shelves, or Loading…), filled when they come */
	/** a plugin's page: its rows, its logo, its button */
	const openPage = (key: string, name: string, page: Promise<Page>) => {
		openPlace(key, name, null, page.then((p) => {
			setPlaces((all) => all.map((x) => (x.key === key ? {...x, name: p.name || x.name, logo: p.logo || x.logo, action: p.action} : x)));
			return shelvesOf(p.rows);
		}));
	};
	/** what a plugin's button asked for */
	const follow = (r: ActionResult | void, e: Entry | null) => {
		if (!r) return;
		if (r.error) onToast(tr(r.error), 'error');
		else if (r.toast) onToast(tr(r.toast));
		if (r.page && e) openPage('pg:' + e.key + ':' + Date.now(), e.title, r.page);
		if (r.form) setForm(r.form);
		if (r.choice) setChoice(r.choice);
		if (r.reload) setReread((n) => n + 1);
	};
	const failedAction = () => onToast(tr('The plugin did not answer'), 'error');

	const openPlace = (key: string, name: string, now: Shelf[] | null, later?: Promise<Shelf[]>, logo?: string) => {
		setPlaces((all) => all.filter((p) => p.key !== key).concat({key, name, shelves: now, logo}));
		setRows((all) => ({...all, [key]: 0}));
		setZone('rows');
		setHero(null);
		setButton(0);
		if (later) later.then((list) => setPlaces((all) => all.map((p) => (p.key === key ? {...p, shelves: list} : p))), () => {
			onToast(didNotAnswer(), 'error');
			setPlaces((all) => all.filter((p) => p.key !== key));
		});
	};
	const closePlace = () => { setPlaces((all) => all.slice(0, -1)); setHero(null); setZone('rows'); };
	// OK on a request of the home row: a page of the person's requests over the tabs, that title's buttons in focus (its trailer, its
	// cast, where it is: Requested, To approve, Downloading · 37 %); Back returns to its row, then to the tabs, then home
	useEffect(() => {
		if (!openRequest) return;
		const asked = openRequest.title;
		const same = (x: SeerrTitle) => x.type === asked.type && x.tmdbId === asked.tmdbId;
		const items = (state.pending.some(same) ? state.pending : [asked]).map(fromSeerr);
		const at = Math.max(0, items.findIndex((e) => !!e.sr && same(e.sr)));
		const key = 'requests:' + openRequest.seq;
		openPlace(key, tr('Your requests'), [{id: 'requests', label: 'Your requests', items}]);
		setCols((all) => ({...all, [key + ':all:requests']: at}));
		setHero(items[at]);
		setZone('buttons');
	}, [openRequest && openRequest.seq]);
	const rowsOf = (first: {id: string; label: string; titles: SeerrTitle[]}, second: {id: string; label: string; titles: SeerrTitle[]}): Shelf[] =>
		[first, second].filter((x) => x.titles.length).map((x) => ({id: x.id, label: x.label, items: x.titles.map(fromSeerr)}));
	/** OK on a platform's logo or an actor: their page */
	const openEntry = (e: Entry) => {
		if (cat) {
			const ref: PageRef | null = e.tile ? e.tile.page : e.brand ? {kind: 'platform', id: e.brand.id} : e.person ? {kind: 'person', person: e.person} : null;
			if (ref) openPage(e.key, e.title, cat.page(ref));
			return;
		}
		if (!sr) return;
		if (e.brand) {
			const key = e.key;
			openPlace(key, e.brand.name, null, platformTitles(sr, e.brand).then((x) => rowsOf({id: 'series', label: 'Series', titles: x.series}, {id: 'films', label: 'Films', titles: x.films})), e.brand.logoUrl);
			// its categories under its series and films, as they come (the page stays open while they do)
			const rows: Shelf[] = [];
			categories(sr, e.brand, (row, at) => {
				rows[at] = {id: 'cat:' + row.id, label: row.label, items: row.titles.map(fromSeerr)};
				setPlaces((all) => all.map((p) => (p.key === key ? {...p, more: rows.filter(Boolean)} : p)));
			});
		}
		else if (e.person) openPlace(e.key, e.person.name, null, personTitles(sr, e.person.id).then((x) => rowsOf({id: 'films', label: 'Films', titles: x.films}, {id: 'series', label: 'Series', titles: x.series})));
	};

	const press = (b: Button | undefined, e: Entry | null) => {
		if (!e) return;
		if (e.brand || e.person || e.tile) openEntry(e);
		else if (typeof b === 'number') { const a = actions[b]; if (a) a.run().then((r) => follow(r, e), failedAction); }
		else if (b === 'page' && pageAction) pageAction.run().then((r) => follow(r, e), failedAction);
		else if (b === 'cast') {
			if (cast && cast.length) openPlace('cast:' + e.key, e.title, [{id: 'cast', label: 'Cast', items: cast.map(fromPerson)}]);
			else onToast(tr('No cast listed for this title'));
		}
		else if (b === 'trailer' && trailer) openTrailer(trailer).catch(() => onToast(tr('Couldn\'t open YouTube'), 'error'));
		else if (b === 'play') play(e);
		else if (b === 'request' && t) { if (t.type === 'tv') askSeasons(t); else choose(t); }
		// only the seasons missing: the panel lists the record's seasons that are not here
		else if (b === 'more' && heroMore) setAsking({...heroMore, seasons: (heroMore.seasons || []).filter((x) => x.aired !== false)});
		else if (b === 'status' && t) onToast(statusText(t.availability, t.percent, t.pendingApproval));
		else if (b === 'rate') setRating(rateTarget(e));
	};

	/** the Rate panel's answer: a score is kept and sent to the picks server; Back only closes it */
	const doneRating = (score: number | null) => {
		const it = rating;
		setRating(null);
		if (!it || score === null) return;
		if (!rate(it, score)) { onToast(tr('The TV could not keep the rating (storage full?)'), 'error'); return; }
		setRated((n) => n + 1);
		sendRatings();
		plugins.tell('rated', {id: it.id, type: it.type === 'Series' ? 'Series' : 'Movie', title: it.title, year: it.year}, score);
		onToast(`${it.title} · ${score}/10`);
	};

	const startTyping = () => { setZone('field'); setTyping(true); if (field.current) field.current.focus(); };
	const stopTyping = () => { setTyping(false); if (field.current) field.current.blur(); };

	const handleKey = useCallback((key: NavKey): boolean => {
		if (asking || choosing || rating || form || choice) return true;    // a panel has the keys
		if (typing) {
			if (key === 'back') { stopTyping(); return true; }
			if (key === 'down') { stopTyping(); setZone(list.length ? 'rows' : 'field'); return true; }
			return false;           // the arrows move the caret, OK is the keyboard's
		}
		if (key === 'back') {
			if (zone === 'buttons' && list.length) setZone('rows');
			else if (place) closePlace();
			else onClose();
			return true;
		}
		const below = inSearch ? 'field' : buttons.length ? 'buttons' : 'rows';
		if (zone === 'tabs') {
			// a page's All, Films and Series switch as the tabs do (a page with one kind, or a cast, has only its name: nothing to switch)
			if ((key === 'left' || key === 'right') && place) {
				if (both) {
					const next = KINDS[clamp(KINDS.map((k) => k.id).indexOf(kind) + (key === 'right' ? 1 : -1), 0, KINDS.length - 1)].id;
					// the hero follows the new first title by itself (it stays when that is the same title)
					if (next !== kind) setKinds((all) => ({...all, [place.key]: next}));
				}
			}
			else if (key === 'left' || key === 'right') {
				const next = tabs[clamp(tabs.indexOf(tab) + (key === 'right' ? 1 : -1), 0, tabs.length - 1)];
				if (next !== tab) { setTab(next); setHero(null); }
			}
			else if (key === 'down') setZone(below);
			return true;
		}
		if (zone === 'field') {
			if (key === 'up') setZone('tabs');
			else if (key === 'down') setZone(buttons.length ? 'buttons' : list.length ? 'rows' : 'field');
			return true;
		}
		if (zone === 'buttons') {
			if (key === 'up') setZone(inSearch ? 'field' : 'tabs');
			else if (key === 'down') setZone(list.length ? 'rows' : 'buttons');
			else if (key === 'left' || key === 'right') setButton(clamp(button + (key === 'right' ? 1 : -1), 0, buttons.length - 1));
			return true;
		}
		if (!shelf) { if (key === 'up') setZone(inSearch ? 'field' : 'tabs'); return true; }
		if (key === 'up') { if (r === 0) { setButton(0); setZone(buttons.length ? 'buttons' : inSearch ? 'field' : 'tabs'); } else setRows((all) => ({...all, [view]: r - 1})); }
		else if (key === 'down') setRows((all) => ({...all, [view]: clamp(r + 1, 0, list.length - 1)}));
		else if (key === 'left' || key === 'right') setCols((all) => ({...all, [colKey(shelf)]: clamp(c + (key === 'right' ? 1 : -1), 0, shelf.items.length - 1)}));
		return true;
	}, [asking, choosing, rating, form, choice, typing, zone, tab, tabs, hero, buttons, button, buttonIds.join(), list.length, shelf, r, c, onClose, place, view, inSearch, both, kind]);
	useKeys(handleKey, active);

	useOkPress({onPress: () => {
		if (asking || choosing || rating || form || choice || typing) return;
		if (zone === 'field') startTyping();
		else if (zone === 'buttons') press(buttons[button], hero);
		else if (zone === 'rows' && !list.length && canRetry) { setFailed(false); setSeerrDown(false); setRetry((n) => n + 1); }
		else if (zone === 'rows' && item && (item.brand || item.person || item.tile)) openEntry(item);
		else if (zone === 'rows' && item) {
			// OK on a poster, in any row: its buttons in the hero (Play first, so OK twice plays); Back returns to the row
			if (!hero || hero.key !== item.key) setHero(item);
			setButton(0);
			setZone('buttons');
		}
	}, onLongPress: () => undefined}, active && !asking && !choosing && !rating && !form && !choice && !typing);

	// the buttons are a row that scrolls: the one in focus is kept in view (many plugin actions do not fit the screen)
	useEffect(() => {
		const row = document.querySelector('.media__buttons') as HTMLElement | null;
		const on = row && row.querySelector('.media-btn--focused') as HTMLElement | null;
		if (!row || !on) return;
		if (on.offsetLeft < row.scrollLeft + 20) row.scrollLeft = Math.max(0, on.offsetLeft - 20);
		else if (on.offsetLeft + on.offsetWidth > row.scrollLeft + row.clientWidth - 20) row.scrollLeft = on.offsetLeft + on.offsetWidth - row.clientWidth + 20;
	}, [zone, button, buttons]);
	// « fin à 22 h 00 » follows the clock while the screen shows
	const [, setMinute] = useState(0);
	useEffect(() => (active ? onMinute(() => setMinute((n) => n + 1)) : undefined), [active]);
	// the hero picture: the new one fades in over the last one; a title with no picture clears it, so it never shows the one before's
	const heroUrl = hero && hero.backdropUrl || '';
	const [pictures, setPictures] = useState({now: '', under: ''});
	if (pictures.now !== heroUrl) setPictures({now: heroUrl, under: heroUrl ? pictures.now : ''});
	const under = pictures.under;
	// the title's lettering in place of its name (the catalog's record may bring one the row did not have); its name when there is none,
	// or it does not load. It fades in once loaded (opacity only), in a box of one height, so nothing under it moves.
	const wordmark = hero ? hero.logoUrl || (heroMore && heroMore.logoUrl) || '' : '';
	const [logoState, setLogoState] = useState<{url: string; ok: boolean}>({url: '', ok: false});
	const logoBroken = !!wordmark && logoState.url === wordmark && !logoState.ok;
	const logoIn = !!wordmark && logoState.url === wordmark && logoState.ok;
	const lettering = !!wordmark && !logoBroken;

	// the other sites' scores (IMDb, Tomatometer, Letterboxd), as text in the facts' line, in place of the one « ★ 7.3 » when they come
	const heroScores = scores && hero && scores.key === hero.key ? scoresText(scores.list) : '';
	const release = hero ? hero.date || (heroMore ? heroMore.release : undefined) : undefined;
	// a title begun says what is left and when it would end, in place of its length (redrawn each minute, onMinute above)
	const left = hero && hero.jf ? leftLine(hero.jf) : '';
	const meta = hero ? [hero.jf && hero.jf.type === 'Episode' ? hero.jf.subtitle : '', hero.year,
		left || (hero.minutes ? `${Math.floor(hero.minutes / 60) ? Math.floor(hero.minutes / 60) + ' h ' : ''}${hero.minutes % 60} min` : ''),
		hero.genres.slice(0, 2).join(', '), heroScores || (hero.rating ? `★ ${hero.rating.toFixed(1)}` : ''), hero.sr ? tr(hero.sr.type === 'tv' ? 'Series' : 'Film') : '',
		release ? `${tr('Out on')} ${longDate(release)}` : ''].filter(Boolean).join(' · ') : '';
	/** « 4K · Dolby Vision · Atmos · VF », the row's or the record's */
	const tech = hero ? qualityLine(hero.quality || (heroMore ? heroMore.quality : undefined), tr('French audio')) : '';
	/** « ★ Already rated : 8 / 10 » under the facts */
	const mineLine = hero && typeof heroMine === 'number' ? `★ ${tr('Already rated')} : ${heroMine} / 10` : '';
	const heroChips = chips && hero && chips.key === hero.key ? chips.list.slice(0, 12) : [];
	const label = (b: Button) => typeof b === 'number' ? (actions[b] ? tr(actions[b].label) : '') : b === 'page' ? (pageAction ? tr(pageAction.label) : '')
		: b === 'play' ? '▶ ' + tr(hero && hero.jf && hero.jf.progress ? 'Resume' : 'Play')
		: b === 'trailer' ? tr('Trailer') : b === 'cast' ? tr('Cast') : b === 'rate' ? (typeof heroMine === 'number' ? `★ ${heroMine}/10` : '☆ ' + tr('Rate'))
		: b === 'request' ? '+ ' + tr('Request') : b === 'more' ? '+ ' + tr('Missing seasons') : t ? statusText(t.availability, t.percent, t.pendingApproval) : '';
	/** « Ciné Pierro is not answering », or that the TV has no network */
	const notAnswering = (name: string) => (offline() ? tr('No network: check the TV\'s connection') : tr('{name} is not answering').replace('{name}', name));
	const emptyText = place ? tr(place.shelves ? 'Nothing found' : 'Loading…') : tab === 'library' ? (!s ? tr('Sign in to Jellyfin in Settings > Films & series') : failed ? notAnswering('Jellyfin') : tr('Loading…'))
		: tab === 'discover' ? (seerrDown ? notAnswering(source) : tr('Loading…'))
		: query.trim().length < 2 ? tr('Type a title') : searching ? tr('Searching…') : searchDown ? notAnswering(searchDown) : tr('Nothing found');

	return (
		<div class={`screen screen--media screen--media-${tab}`}>
			{under && <img class="media__hero" src={under} alt="" />}
			{heroUrl && <img key={heroUrl} class="media__hero media__hero--in" src={heroUrl} alt="" decoding="async" />}
			<div class="media__shade" />
			<div class="media__tabs">
				{place && !both && <span class={`media-tab media-tab--on${zone === 'tabs' ? ' media-tab--focused' : ''}`} onClick={closePlace}>{place.name}</span>}
				{/* an actor's name stays beside All, Films and Series; a platform has its logo on the title instead */}
				{place && both && !place.logo && <span class="media-tab media-tab--name">{place.name}</span>}
				{place && both && KINDS.map((k) => (
					<span key={k.id} class={`media-tab${k.id === kind ? ' media-tab--on' : ''}${zone === 'tabs' && k.id === kind ? ' media-tab--focused' : ''}`}
						onClick={() => setKinds((all) => ({...all, [place.key]: k.id}))}>{tr(k.label)}</span>
				))}
				{!place && tabs.map((x) => (
						<span key={x} class={`media-tab${x === tab ? ' media-tab--on' : ''}${zone === 'tabs' && x === tab ? ' media-tab--focused' : ''}`}
							onClick={() => { setTab(x); setHero(null); }}>{tr(x === 'library' ? 'Library' : x === 'discover' ? 'Discover' : 'Search')}</span>
					))}
			</div>
			{inSearch && (
				<div class={`media-field${zone === 'field' ? ' media-field--focused' : ''}`} onClick={startTyping}>
					<input ref={field} class="media-field__input" type="text" value={query} placeholder={tr('Films and series, yours or to request')}
						autocomplete="off" autocapitalize="off" spellcheck={false}
						onInput={(e) => setQuery((e.target as HTMLInputElement).value)} onFocus={() => { setTyping(true); setZone('field'); }} onBlur={() => setTyping(false)} />
				</div>
			)}
			{hero && (
				<div class="media__info">
					{place && place.logo && <img class="media__logo" src={place.logo} alt="" decoding="async" />}
					<h1 class={`media__title${lettering ? ' media__title--logo' : ''}`}>
						{lettering
							? <img key={wordmark} class={`media__wordmark${logoIn ? ' media__wordmark--in' : ''}`} src={wordmark} alt={hero.title} decoding="async"
								onLoad={() => setLogoState({url: wordmark, ok: true})} onError={() => setLogoState({url: wordmark, ok: false})} />
							: hero.title}
					</h1>
					{meta && <div class="media__meta">{meta}</div>}
					{tech && <div class="media__tech">{tech}</div>}
					{mineLine && <div class="media__mine">{mineLine}</div>}
					{hero.reason && <div class="media__why">✦ {hero.reason}</div>}
					{heroChips.length > 0 && <div class="media__chips">{heroChips.map((x) => <span key={x.text} class={`media-chip media-chip--${x.tone || 'none'}`}>{tr(x.text)}</span>)}</div>}
					{hero.overview && <p class={`media__overview${heroChips.length || mineLine || lettering ? ' media__overview--short' : ''}`}>{hero.overview}</p>}
					<div class="media__buttons">
						{buttons.map((b, i) => (
							<span key={String(b)} class={`media-btn${i === 0 && b !== 'status' ? ' media-btn--primary' : ''}${zone === 'buttons' && i === button ? ' media-btn--focused' : ''}`}
								onClick={() => { setButton(i); setZone('buttons'); press(b, hero); }}>{label(b)}</span>
						))}
					</div>
				</div>
			)}
			{!list.length && <div class="media__empty">{emptyText}{canRetry && <div class="media__retry">{tr('OK to try again')}</div>}</div>}
			{tab === 'discover' && !place && showForYou && forYouNote && <div class="media__note">{tr(forYouNote)}</div>}
			<div class="media__rows">
				<div class="media__track" style={{transform: `translateY(${-r * ROW_STEP}px)`}}>
					{list.map((sh, i) => {
						const at = i === r ? c : clamp(cols[colKey(sh)] || 0, 0, sh.items.length - 1);
						const offset = Math.max(0, at - FOCUS_COL) * POSTER_STEP;
						const near = i >= r - 1 && i <= r + 1;
						return (
							<section key={sh.id} class="media__row" style={{top: `${i * ROW_STEP}px`}}>
								<h2 class="media__label">{tr(sh.label)}</h2>
								<div class="media__strip" style={{transform: `translateX(${-offset}px)`}}>
									{sh.items.map((e, k) => (
										<Poster key={e.key} model={{key: e.key, title: e.title, imageUrl: e.posterUrl, availability: e.sr ? e.sr.availability : undefined, percent: e.sr && e.sr.percent,
													declined: !!e.sr && !!e.sr.declined, waiting: !!e.sr && !!e.sr.pendingApproval, logo: !!e.brand || !!(e.tile && e.tile.logo),
												tile: !!e.tile && !e.tile.logo, mine: scoreOf(e), date: e.date ? shortDate(e.date) : undefined, quality: posterQuality(e.quality) || undefined, ...quietOf(e)}}
											focused={zone === 'rows' && i === r && k === at} load={near && k >= at - FOCUS_COL - 1 && k <= at + 8}
											onHover={() => { if (!realPointer.current) return; setZone('rows'); setRows((all) => ({...all, [view]: i})); setCols((all) => ({...all, [colKey(sh)]: k})); }}
											onActivate={() => press(e.jf ? 'play' : undefined, e)} />
									))}
								</div>
							</section>
						);
					})}
				</div>
			</div>
			{rating && <RatePanel title={rating.title} active={active} change start={heroMine} onDone={doneRating} />}
			{asking && <RequestPanel title={asking} active={active} onRequest={(seasons) => { const x = asking; setAsking(null); choose(x, seasons); }} onClose={() => setAsking(null)} />}
			{choosing && <QualityPanel title={choosing.title} seasons={choosing.seasons} offer={choosing.offer} facts={choosing.facts} active={active}
				onRequest={(options) => { const x = choosing; setChoosing(null); ask(x.title, x.seasons, options); }} onClose={() => setChoosing(null)} />}
			{form && <FormPanel form={form} active={active} onClose={() => setForm(null)}
				onSend={(option, text) => form.send(option, text).then((r) => { setForm(null); follow(r, hero); }, failedAction)} />}
			{choice && <ChoicePanel title={choice.title} note={choice.note ? tr(choice.note) : undefined} rows={choice.rows.map((x) => tr(x))} active={active} onClose={() => setChoice(null)}
				onPick={(i) => { const c = choice; setChoice(null); c.pick(i).then((r) => follow(r, hero), failedAction); }} />}
		</div>
	);
}
