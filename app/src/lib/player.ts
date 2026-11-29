// The player inside Lumen (docs/plans/player.md): what to play and how Jellyfin hears about it. The TV plays every file in the library
// straight from Jellyfin's static stream, with no transcoding (docs/research/films-series-spikes.md); the picture is on the TV's video
// plane behind the page, so the page goes transparent while it plays (html.playing, theme/player.css).
import {loggedFetch} from './log';
import {type JellyfinServer, type MediaItem} from './jellyfin';
import {copyOf} from './prepared';
import {picturesOf, type Pictures} from './trickplay';

export interface AudioTrack { index: number; lang?: string; title?: string }
export interface SubTrack { index: number; lang?: string; title?: string; isDefault: boolean; vttUrl: string }
export interface Stream {
	url: string;
	itemId: string;
	mediaSourceId: string;
	playSessionId: string;
	startTicks: number;
	subtitles: SubTrack[];
	/** the default audio track's language (ISO 639-2, as Jellyfin gives it) */
	audioLang?: string;
	/** the file's audio tracks, in the file's order (the order of the video's audioTracks) */
	audios: AudioTrack[];
	/** where the end credits start, when Jellyfin knows (an Outro media segment) */
	outroStartTicks?: number;
	/** the intro, in seconds, when Jellyfin knows (an Intro media segment, from the Intro Skipper plugin): Skip intro */
	intro?: {start: number; end: number};
	/** a copy on the NAS's quiet disk plays (lib/prepared.ts): the original's id, which gets the resume point and the played mark */
	origId?: string;
	runtimeTicks?: number;
}

const TIMEOUT_MS = 8000;


function auth (s: JellyfinServer): string {
	return `MediaBrowser Client="Lumen", Device="LG TV", DeviceId="${s.deviceId}", Version="2.0", Token="${s.token}"`;
}

function call<T> (s: JellyfinServer, path: string, body?: object): Promise<T> {
	const abort = new AbortController();
	const timer = window.setTimeout(() => abort.abort(), TIMEOUT_MS);
	const headers: Record<string, string> = {Authorization: auth(s)};
	if (body) headers['Content-Type'] = 'application/json';
	return loggedFetch(s.url + path, {method: body ? 'POST' : 'GET', headers, body: body ? JSON.stringify(body) : undefined, signal: abort.signal})
		.then((r) => {
			window.clearTimeout(timer);
			if (!r.ok) throw new Error(`Jellyfin ${r.status}`);
			return r.status === 204 ? (undefined as unknown as T) : r.json() as Promise<T>;
		}, (e: Error) => { window.clearTimeout(timer); throw e; });
}

interface RawStream { Type?: string; Index: number; Language?: string; Title?: string; DisplayTitle?: string; IsDefault?: boolean; IsTextSubtitleStream?: boolean }
interface RawSource { Id: string; MediaStreams?: RawStream[]; DefaultAudioStreamIndex?: number; RunTimeTicks?: number }

/** What to play for an item: its stream, subtitle tracks, audio language and where the end credits start. A film or an episode copied to
 *  the NAS's quiet disk plays from the copy, from where the original was left (the original, if the copy cannot be opened). */
export function openStream (s: JellyfinServer, item: MediaItem): Promise<Stream> {
	const copy = copyOf(item.path);
	if (!copy) return openFrom(s, item, item.id);
	return openFrom(s, item, copy).catch(() => openFrom(s, item, item.id));
}

function openFrom (s: JellyfinServer, item: MediaItem, id: string): Promise<Stream> {
	return Promise.all([
		call<{MediaSources?: RawSource[]; PlaySessionId?: string}>(s, `/Items/${id}/PlaybackInfo?userId=${s.userId}`),
		call<{Items?: {Type?: string; StartTicks?: number; EndTicks?: number}[]}>(s, `/MediaSegments/${item.id}`).catch(() => ({Items: []})),
		// where it was left, as the server has it now: the Resume row Lumen drew may be older than the last time it was stopped
		call<{PlaybackPositionTicks?: number}>(s, `/UserItems/${item.id}/UserData?userId=${s.userId}`).catch(() => null)
	]).then(([info, segments, userData]) => {
		const src = (info.MediaSources || [])[0];
		if (!src) throw new Error('No media source');
		const streams = src.MediaStreams || [];
		const audios = streams.filter((x) => x.Type === 'Audio');
		const audio = audios.filter((x) => x.Index === src.DefaultAudioStreamIndex)[0] || audios.filter((x) => x.IsDefault)[0] || audios[0];
		const outro = (segments.Items || []).filter((x) => x.Type === 'Outro' && x.StartTicks)[0];
		const intro = (segments.Items || []).filter((x) => x.Type === 'Intro' && x.EndTicks && x.EndTicks > (x.StartTicks || 0))[0];
		return {
			url: `${s.url}/Videos/${id}/stream?static=true&mediaSourceId=${src.Id}&api_key=${s.token}`,
			itemId: id,
			origId: id !== item.id ? item.id : undefined,
			runtimeTicks: src.RunTimeTicks,
			mediaSourceId: src.Id,
			playSessionId: info.PlaySessionId || '',
			startTicks: item.startAt !== undefined ? item.startAt : userData ? userData.PlaybackPositionTicks || 0 : item.resumeTicks || 0,
			audioLang: audio && audio.Language,
			audios: audios.map((x) => ({index: x.Index, lang: x.Language, title: x.DisplayTitle || x.Title})),
			outroStartTicks: outro && outro.StartTicks,
			intro: intro ? {start: (intro.StartTicks || 0) / 1e7, end: (intro.EndTicks as number) / 1e7} : undefined,
			subtitles: streams.filter((x) => x.Type === 'Subtitle' && x.IsTextSubtitleStream !== false).map((x) => ({
				index: x.Index,
				lang: x.Language,
				title: x.DisplayTitle || x.Title,
				isDefault: !!x.IsDefault,
				vttUrl: `${s.url}/Videos/${id}/${src.Id}/Subtitles/${x.Index}/0/Stream.vtt?api_key=${s.token}`
			}))
		};
	});
}

/** The episode after this one in its series' list (lib/jellyfin.ts episodesOf, into the next season), or null after the last. */
export function episodeAfter (list: MediaItem[], ep: MediaItem): MediaItem | null {
	const at = list.findIndex((x) => x.id === ep.id);
	return at >= 0 && at + 1 < list.length ? list[at + 1] : null;
}

function report (s: JellyfinServer, path: string, st: Stream, positionTicks: number, paused: boolean): Promise<void> {
	return call<void>(s, path, {
		ItemId: st.itemId, MediaSourceId: st.mediaSourceId, PlaySessionId: st.playSessionId, PositionTicks: Math.round(positionTicks),
		IsPaused: paused, CanSeek: true, PlayMethod: 'DirectPlay'
	}).catch(() => undefined);
}

/** a copy is played past this much of it at the stop: the original is marked watched */
const PLAYED_AT = 0.9;

/** A copy plays: the original gets its resume point, and its played mark once past 90 % at the stop, so Resume and the episodes' marks
 *  follow the original as if it had played (as Ciné Pierro's player does). */
function mirror (s: JellyfinServer, st: Stream, positionTicks: number, ending: boolean): Promise<void> {
	if (!st.origId) return Promise.resolve();
	const done = ending && !!st.runtimeTicks && positionTicks >= st.runtimeTicks * PLAYED_AT;
	return (done
		? call<void>(s, `/UserPlayedItems/${st.origId}?userId=${s.userId}`, {})
		: call<void>(s, `/UserItems/${st.origId}/UserData?userId=${s.userId}`, {PlaybackPositionTicks: Math.round(positionTicks), LastPlayedDate: new Date().toISOString()})
	).catch(() => undefined);
}

export function reportStart (s: JellyfinServer, st: Stream, positionTicks: number): Promise<void> { return report(s, '/Sessions/Playing', st, positionTicks, false); }
export function reportProgress (s: JellyfinServer, st: Stream, positionTicks: number, paused: boolean): Promise<void> { return Promise.all([report(s, '/Sessions/Playing/Progress', st, positionTicks, paused), mirror(s, st, positionTicks, false)]).then(() => undefined); }
export function reportStopped (s: JellyfinServer, st: Stream, positionTicks: number): Promise<void> { return Promise.all([report(s, '/Sessions/Playing/Stopped', st, positionTicks, false), mirror(s, st, positionTicks, true)]).then(() => undefined); }

export type {Pictures};

/** The playing item's trickplay pictures (lib/trickplay.ts), else its original's when a copy plays, or null: none made yet, or Jellyfin
 *  not answering. Never in the way of a play. */
export function trickplayOf (s: JellyfinServer, st: Stream): Promise<Pictures | null> {
	const fieldOf = (id: string) => call<{Trickplay?: unknown}>(s, `/Items/${id}?userId=${s.userId}&Fields=Trickplay`).then((it) => it && it.Trickplay);
	return picturesOf(fieldOf, st.itemId, st.mediaSourceId, st.origId).catch(() => null);
}
