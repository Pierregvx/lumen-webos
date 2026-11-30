// lumen-config.json is shared with Lumen Native, which writes it too (native/lumen/src/settings.rs). Each app changes only the keys it
// changed, on top of the copy the file holds now, so one app's change never wipes the other's. `synced` is the config as the file last held
// it when this app read or wrote it: a key that differs from it here is this app's own change, not yet written. Keys this app does not know
// (Lumen Native's own) are kept as they are. No imports, so the tests can load it in Node.

export type RawConfig = Record<string, unknown>;

/** JSON with every object's keys sorted, so the same value written by either app compares equal. */
function stable (v: unknown): string {
	if (Array.isArray(v)) return '[' + v.map(stable).join(',') + ']';
	if (v && typeof v === 'object') {
		const o = v as Record<string, unknown>;
		return '{' + Object.keys(o).sort().filter((k) => o[k] !== undefined).map((k) => JSON.stringify(k) + ':' + stable(o[k])).join(',') + '}';
	}
	return JSON.stringify(v === undefined ? null : v);
}

/** The keys of `mine` this app changed since `synced`; every key of `mine` when nothing has been synced yet. */
export function changedKeys (synced: RawConfig | null, mine: RawConfig): string[] {
	return Object.keys(mine).filter((k) => !synced || !(k in synced) || stable(synced[k]) !== stable(mine[k]));
}

/** What to write: the file's copy now, with this app's changes on top. */
export function outgoing (synced: RawConfig | null, mine: RawConfig, theirs: RawConfig | null): RawConfig {
	const out: RawConfig = {...(theirs || {})};
	for (const k of changedKeys(synced, mine)) out[k] = mine[k];
	return out;
}

/** This app's config with the file's values taken in, except for the keys this app changed and has not written yet. Only keys the file has
 *  are taken, so a key missing there (an older app wrote it) never resets one here. Null when the file brings nothing new. */
export function incoming (synced: RawConfig | null, mine: RawConfig, theirs: RawConfig | null): RawConfig | null {
	if (!theirs) return null;
	const pending = synced ? changedKeys(synced, mine) : [];
	const out: RawConfig = {...mine};
	let changed = false;
	for (const k of Object.keys(theirs)) {
		if (!(k in mine) || pending.indexOf(k) !== -1 || stable(mine[k]) === stable(theirs[k])) continue;
		out[k] = theirs[k];
		changed = true;
	}
	return changed ? out : null;
}

/** The `config` object of the file's text, or null when the text is empty or not a settings file. */
export function configOfFile (text: string): RawConfig | null {
	if (!text) return null;
	try {
		const data = JSON.parse(text) as {config?: unknown};
		return data && data.config && typeof data.config === 'object' && !Array.isArray(data.config) ? data.config as RawConfig : null;
	} catch { return null; }
}

/** The file's text for a config, keeping whatever else the file held beside it. */
export function fileText (previous: string, config: RawConfig): string {
	let top: Record<string, unknown> = {};
	try { const p = JSON.parse(previous) as unknown; if (p && typeof p === 'object' && !Array.isArray(p)) top = p as Record<string, unknown>; } catch { /* a new file */ }
	return JSON.stringify({...top, version: typeof top.version === 'number' ? top.version : 1, config}, null, 1);
}
