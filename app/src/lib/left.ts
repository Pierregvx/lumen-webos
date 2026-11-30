// What is left of a title begun, and when it would end if it played on now: « Reste 97 min · fin à 22 h 00 », the Apple TV app's line,
// as Ciné Pierro's page writes it. The digits are the font's proportional ones (only the home screen's clock is tabular).
import {langLocale, t} from './i18n';
import {clockText} from './livetv';

/** Minutes left of a title begun, at least 1: from the place Jellyfin keeps (ticks) and its length, else from its progress. Null when it
 *  is not begun, or its length is not known. */
export function minutesLeft (it: {minutes?: number; progress?: number; resumeTicks?: number; played?: boolean}): number | null {
	if (!it.minutes || it.played || !(it.progress || it.resumeTicks)) return null;
	const done = it.resumeTicks ? it.resumeTicks / 6e8 : it.minutes * (it.progress || 0);
	if (done >= it.minutes) return null;
	return Math.max(1, Math.round(it.minutes - done));
}

/** The time `ms` on the TV's clock, in French « 22 h 00 », « 4 h 47 » (no-break spaces, no leading zero) when the clock is a 24-hour one */
export function endClock (ms: number): string {
	const clock = clockText(ms);
	return langLocale().slice(0, 2) === 'fr' && /^\d{1,2}:\d{2}$/.test(clock) ? clock.replace(/^0(?=\d)/, '').replace(':', ' h ') : clock;
}

/** « fin à 22 h 00 »: when `minutes` from now is */
export const endsAt = (minutes: number, now = Date.now()): string => `${t('ends at')} ${endClock(now + minutes * 60000)}`;

/** « Reste 97 min · fin à 22 h 00 » for a title begun; empty for one that is not */
export function leftLine (it: {minutes?: number; progress?: number; resumeTicks?: number; played?: boolean}, now = Date.now()): string {
	const left = minutesLeft(it);
	return left === null ? '' : `${t('{n} min left', {n: left})} · ${endsAt(left, now)}`;
}
