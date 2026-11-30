// What a Lumen plugin is, and what it may use (docs/plans/plugins.md). A plugin is TypeScript compiled into the app: the build takes every
// folder of LUMEN_PLUGINS_DIR (default app/private/plugins/, gitignored) that has an index.ts, whose default export is a LumenPlugin.
// Nothing is ever loaded from the network at run time. A plugin imports from 'lumen-plugin-api' (this file) and nothing else of Lumen.
//
// A plugin gives data and actions; Lumen draws them. It has no components of its own, so a plugin cannot break a screen's layout, and every
// call into it goes through the registry's guard (registry.ts): a throw is caught and logged, a promise that hangs is cut after a while.
import type {MediaItem} from '../lib/jellyfin';
import type {Platform, SeerrPerson, SeerrTitle} from '../lib/seerr';

export type {MediaItem, Platform, SeerrPerson, SeerrTitle};
export {readCache, writeCache} from '../lib/boot';
export {loggedFetch, logError} from '../lib/log';

// ---------- the plugin ----------

export interface LumenPlugin {
	/** lower case, digits and dashes: its settings and storage are kept under it */
	id: string;
	name: string;
	/** one line, shown under its switch in Settings > Plugins */
	description: string;
	/** on before the person has touched its switch (for example: its server is already set) */
	defaultOn?: () => boolean;
	/** its rows in Settings > Plugins, under its switch, shown while it is on */
	settings?: () => PluginSetting[];
	/** called once when it is turned on (at start, or from Settings) */
	start?: (ctx: PluginContext) => void | Promise<void>;
	/** called when it is turned off */
	stop?: () => void;
	/** Lumen came back to the front (another app was used) */
	foreground?: () => void | Promise<void>;
	/** its words in other languages: {fr: {'Watch later': 'À voir plus tard'}} (Lumen's own table wins) */
	strings?: Record<string, Record<string, string>>;

	// ----- the hook points: each optional; Lumen asks the active plugins in the order they were installed -----

	/** Films & series' catalog (Discover, search, a title's record, pages, requests): the first plugin that gives one replaces Lumen's own
	 *  Seerr calls */
	catalog?: () => CatalogSource | null;
	/** Films & series' library (the Resume row, Recently added, Films, Series): the first plugin that gives one is read before Jellyfin;
	 *  when it fails Lumen reads Jellyfin itself. The genre rows, a series' episodes and the play stay Jellyfin's. */
	library?: () => LibrarySource | null;
	/** where the player keeps the subtitle choice and timing (Lumen keeps its own copy too, used when this one fails) */
	choices?: () => ChoiceStore | null;
	/** where the player gets a subtitle that may still be on its way (taken out of a big file as it plays); null: Lumen fetches it from Jellyfin */
	subtitles?: () => SubtitleSource | null;
	/** extra buttons on a title in Films & series, after Lumen's own */
	titleActions?: (t: TitleRef) => TitleAction[];
	/** a score was given to a title (Films & series' Rate) */
	rated?: (t: RatedTitle, score: number) => void;
}

export interface PluginContext {
	/** a short message at the foot of the screen */
	toast: (text: string, kind?: 'info' | 'error') => void;
	/** the plugin's data changed: the screens read their plugin parts again */
	changed: () => void;
	/** the Jellyfin server Lumen is signed in to, or null */
	jellyfin: () => {url: string; userId: string; token: string} | null;
	/** the plugin's own storage, kept under its id */
	store: {get: <T>(key: string) => T | null; set: (key: string, value: unknown) => void};
	/** Lumen's translation of a text (with the plugin's own strings) */
	t: (text: string) => string;
}

/** A row in Settings > Plugins. `set` returns an error to show, or nothing. */
export type PluginSetting =
	| {kind: 'text'; id: string; label: string; description: string; placeholder?: string; value: () => string; valueText?: () => string; set: (v: string) => string | void}
	| {kind: 'toggle'; id: string; label: string; description: string; value: () => boolean; set: (on: boolean) => void}
	| {kind: 'action'; id: string; label: string; description: string; valueText?: () => string; run: () => void};

// ---------- Films & series ----------

/** a title as a plugin sees it: what Lumen knows of the focused title */
export interface TitleRef {
	type: 'movie' | 'tv';
	title: string;
	year?: number;
	tmdbId?: string;
	/** the library's film or series (an episode: its series) */
	jellyfinId?: string;
	/** the library's film or episode playing on that button (Play) */
	fileId?: string;
	/** in the library, all of it or some seasons */
	here: boolean;
	/** the catalog's record of it, once read */
	details?: SeerrTitle;
}

/** a row of posters (titles) or of tiles (a genre, a platform: OK opens a page) */
export interface Row { id: string; label: string; titles?: SeerrTitle[]; tiles?: Tile[] }
export interface Tile { key: string; name: string; image?: string; /** the picture is a logo, drawn whole */ logo?: boolean; page: PageRef }
export type PageRef = {kind: 'platform'; id: string} | {kind: 'person'; person: SeerrPerson} | {kind: 'tile'; id: string};
/** a page over the tabs: rows, and optionally one button for some of its titles (« Request the missing ones ») */
export interface Page { name: string; logo?: string; rows: Row[]; action?: PageAction }
export interface PageAction { label: string; applies: (t: SeerrTitle) => boolean; run: () => Promise<ActionResult> }
/** a score from another site (IMDb, Rotten Tomatoes' Tomatometer, Letterboxd): its short name and its value out of `of`; Lumen writes it
 *  in the facts' line, « IMDb 8,6 · RT 95 % · Lb 4,3 », in the TV's language */
export interface Score { label: string; value: number; of: 5 | 10 | 100 }
/** a chip under a title's facts (a season's state) */
export interface Chip { text: string; tone?: 'ok' | 'busy' | 'asked' | 'none' }

export interface CatalogSource {
	/** Discover's rows, in order, as they come; `onForYou` the day's picks (null: none); `onFail` when the server did not answer (Lumen
	 *  then says so at once, with OK to try again; without it, Lumen says so after a while with no row) */
	discover: (onRows: (rows: Row[]) => void, onForYou: (titles: SeerrTitle[] | null) => void, onFail?: () => void) => void;
	/** titles not in the library matching `text` (the library's are Jellyfin's) */
	search: (text: string) => Promise<SeerrTitle[]>;
	/** the full record: cast, seasons, the person's score (`mine`), `later`, `release` */
	title: (t: TitleRef) => Promise<SeerrTitle>;
	/** chips under the title (a series' seasons), once its record is read */
	chips?: (t: TitleRef, record: SeerrTitle) => Promise<Chip[]>;
	/** the scores from other sites, once its record is read (three at most are drawn) */
	scores?: (t: TitleRef, record: SeerrTitle) => Promise<Score[]>;
	page: (ref: PageRef) => Promise<Page>;
	/** Discover's row of platforms */
	platforms: () => Promise<Tile[]>;
	/** true, or a message to show. `options`: the picture and « Right now » chosen in the request panel (a catalog without
	 *  `requestOffer` gets none) */
	request: (t: SeerrTitle, seasons?: number[], options?: RequestOptions) => Promise<true | string>;
	/** what the request panel offers before a request is sent (the pictures, « Right now »); none: the panel only confirms */
	requestOffer?: (t: SeerrTitle) => RequestOffer | null;
	/** what each picture can expect (its sources), drawn in the panel as it comes; it may take a few seconds */
	requestFacts?: (t: SeerrTitle, seasons?: number[]) => Promise<RequestFacts | null>;
	/** the person's requests not in the library yet (the home screen's row) */
	requestsMine: () => Promise<SeerrTitle[]>;
}

/** The library's rows as Lumen's own Jellyfin items (their ids are Jellyfin's, so a title opens and plays as before; images are drawn from
 *  `primaryOf` / `backdropOf` with the Jellyfin server Lumen is signed in to; `posterUrl`, when set, is drawn as the poster instead). */
export interface LibraryRows {
	resume: MediaItem[]; latest: MediaItem[]; movies: MediaItem[]; series: MediaItem[];
	/** « Not watched yet »: what is here and the person never began, the latest added first; absent, Lumen works it out from Jellyfin */
	unwatched?: MediaItem[];
}
export interface LibrarySource {
	read: () => Promise<LibraryRows>;
	/** « Ce soir ? » (the remote's Disney+ button, {"view":"tonight"}): a few titles to watch now, drawn afresh at each call */
	tonight?: () => Promise<MediaItem[]>;
	/** rows of titles under Resume in the Library tab (« Your series coming back »), as Discover's; a failure leaves them out */
	rows?: () => Promise<Row[]>;
}
/** the picture a request is made in: the best that comes, or a resolution */
export type RequestQuality = 'best' | '2160p' | '1080p' | '720p';
/** what a request carries besides its seasons; `now`: downloaded at once rather than in the off-peak hours */
export interface RequestOptions { quality?: RequestQuality; now?: boolean }
/** the request panel's choices, in order, and whether « Right now » is offered */
export interface RequestOffer { qualities: RequestQuality[]; now: boolean }
/** how a picture can be had: fast, fine, slow (few sources) or not found for now */
export type SourceLevel = 'fast' | 'ok' | 'slow' | 'none';
/** each picture's sources (a missing one: not known); `pick`, the one the panel starts on; `note`, a line on why */
export interface RequestFacts { levels: Partial<Record<RequestQuality, {level: SourceLevel; seeders?: number; size?: number}>>; pick?: RequestQuality; note?: string }

export interface TitleAction { id: string; label: string; run: () => Promise<ActionResult> }
/** what Lumen does after an action: say something, open a page, a form or a short list, or read the title again */
export interface ActionResult {
	toast?: string;
	error?: string;
	page?: Promise<Page>;
	form?: FormSpec;
	choice?: ChoiceSpec;
	/** read the title's record again (a button's label changes) */
	reload?: boolean;
}
/** a form over the screen: one of a few options, a line of text (the TV's keyboard), Send; notes under it */
export interface FormSpec {
	heading: string;
	title: string;
	options: {id: string; label: string; hint?: string}[];
	placeholder: string;
	notes?: {text: string; tone?: 'ok' | 'busy'}[];
	send: (option: string, text: string) => Promise<ActionResult>;
}
export interface ChoiceSpec { title: string; note?: string; rows: string[]; pick: (row: number) => Promise<ActionResult> }

export interface RatedTitle { id: string; type: 'Movie' | 'Series'; title: string; year?: number }

// ---------- the player ----------

/** A subtitle as far as it is ready: the cues so far (WebVTT), whole once `state` is 'ready'; `until` is the film's second the cues reach.
 *  The player asks again while it is not ready. Null: not this source's to give (Lumen fetches it from Jellyfin). */
export interface SubtitleLoad { state: 'ready' | 'partial' | 'pending'; until: number; vtt: string }
export interface SubtitleSource {
	load: (itemId: string, mediaSourceId: string, index: number) => Promise<SubtitleLoad | null>;
}

export interface SavedChoice { subtitle?: {index: number; lang?: string} | 'off'; offset?: number }
export interface ChoiceStore {
	/** the subtitle choice of the film or series (`titleId`) and the timing of the file (`fileId`); null: none kept there */
	load: (titleId: string, fileId: string) => Promise<SavedChoice | null>;
	subtitle: (titleId: string, track: {index: number; lang?: string} | null) => void;
	/** called on each press; the store decides when to send */
	offset: (fileId: string, seconds: number) => void;
	/** the player closes or the file changes */
	flush: () => void;
}
