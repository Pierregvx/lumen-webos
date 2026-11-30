// The settings backup on the TV, /var/lib/homehook/lumen-config.json. Settings live in localStorage, which is per app id, so the dev build,
// the stable build and every reinstall start empty. The backup is written after each change and read on a fresh install, so they all share it.
// Lumen Native reads and writes the same file: each write changes only the keys Lumen changed, on top of the file's copy at that moment, and
// the file is read again each time Lumen comes back in front (lib/configMerge.ts).

import {isWebOS} from './luna';
import {readFile, writeFile} from './root';
import {parseConfig, type UserConfig} from './storage';
import {configOfFile, fileText, incoming, outgoing, type RawConfig} from './configMerge';
import {logError} from './log';

const FILE = 'lumen-config.json';
const DELAY_MS = 3000;
let timer = 0;
/** the config as the file last held it, when Lumen read or wrote it; null before the first read */
let synced: RawConfig | null = null;
/** reads and writes one at a time, so a write never lands between another's read and write */
let queue: Promise<unknown> = Promise.resolve();
let hooks: {current: () => UserConfig; adopt: (c: UserConfig) => void} | null = null;

const raw = (c: UserConfig): RawConfig => JSON.parse(JSON.stringify(c)) as RawConfig;
const serial = <T>(job: () => Promise<T>): Promise<T> => { const p = queue.then(job, job); queue = p.catch(() => undefined); return p; };

/** How Lumen's config is read now, and how a change from the file is taken in (shown and saved, not written back). */
export function setBackupHooks (current: () => UserConfig, adopt: (c: UserConfig) => void): void { hooks = {current, adopt}; }

/** Takes in the file's values that differ from Lumen's now, except the keys that changed here since `base` (Lumen's own, not yet written). */
function takeIn (base: RawConfig | null, theirs: RawConfig): void {
	if (!hooks) return;
	const merged = incoming(base, raw(hooks.current()), theirs);
	if (merged) hooks.adopt(parseConfig(JSON.stringify(merged)));
}

const failed = (e: unknown) => logError('settings backup', e instanceof Error ? e.message : String(e));

/** Write the backup a few seconds after the last change (changes come in bursts while re-ordering). What is written is the config at that
 *  moment, so a change from the file taken in meanwhile is not written back over. */
export function scheduleBackup (config: UserConfig): void {
	if (!isWebOS()) return;
	window.clearTimeout(timer);
	timer = window.setTimeout(() => { void write(hooks ? hooks.current() : config); }, DELAY_MS);
}

/** Reads the file, puts Lumen's changes since the last read on top of it, and writes it back. Not written when the read fails, so a
 *  failed read never wipes Lumen Native's keys. */
function write (config: UserConfig): Promise<void> {
	return serial(() => readFile(FILE).then((text) => {
		const mine = raw(config);
		const merged = outgoing(synced, mine, configOfFile(text));
		return writeFile(FILE, fileText(text, merged)).then(() => {
			synced = merged;
			// Lumen Native's changes that were in the file; a key changed here during the write stays as it is now
			takeIn(mine, merged);
		});
	})).catch(failed);
}

/** Reads the file again (Lumen back in front, or just started) and takes in Lumen Native's changes. */
export function refreshFromBackup (): Promise<void> {
	if (!isWebOS() || !hooks) return Promise.resolve();
	return serial(() => readFile(FILE).then((text) => {
		const theirs = configOfFile(text);
		if (!theirs) return;
		const base = synced;
		synced = theirs;
		takeIn(base, theirs);
	})).catch(failed);
}

/** The backed-up settings, or null when there is no backup (or it cannot be read). */
export function readBackup (): Promise<UserConfig | null> {
	if (!isWebOS()) return Promise.resolve(null);
	return readFile(FILE).then((text) => {
		const config = configOfFile(text);
		return config ? parseConfig(JSON.stringify(config)) : null;
	}).catch(() => null);
}
