// System actions the web app cannot do itself. They go through the Homebrew Channel's root service (lib/root.ts).

import {isWebOS} from './luna';
import * as root from './root';

// watch.sh's flags go in one root call. At launch it waits until the home screen is up, so it does not hold up the app list (three calls
// there took up to 2 s on a cold start, docs/research/startup-perf.md); watch.sh needs them only for the screensaver, minutes away. A
// change in Settings later is written at once.
const flags: root.HomehookFlags = {video: false, ambient: false};
const FLAGS_AFTER_LAUNCH_MS = 5000;
let flagsTimer = 0;

function writeFlags (): void {
	if (!isWebOS()) return;
	window.clearTimeout(flagsTimer);
	flagsTimer = window.setTimeout(() => { root.setHomehookFlags({...flags}).catch(() => undefined); }, Math.max(0, FLAGS_AFTER_LAUNCH_MS - performance.now()));
}

/** Tells the TV-side watcher that the video wallpaper is on, so LG's screensaver is ended while Lumen is in front. */
export function setVideoFlag (on: boolean): void { flags.video = on; writeFlags(); }

/** Settings > Screensaver > Lumen: watch.sh opens Lumen's ambient screen instead of LG's screensaver. */
export function setAmbientFlag (on: boolean): void { flags.ambient = on; writeFlags(); }

/** Lumen Screensaver in LG's screensaver's place, or LG's back. Lumen only ever takes it out now: Hyperion stops while the TV is in its own screensaver state, so watch.sh ends that state and opens the side app as an overlay (docs/plans/native-saver.md). */
export function setSaverMount (on: boolean): void {
	if (!isWebOS()) return;
	root.saverMount(on).catch(() => undefined);
}

/** An older Settings > Screensaver > Off may have left its flag on the TV; nothing in Settings could undo it now. Every flags write
 *  removes it (root.setHomehookFlags). */
export function clearSaverOffFlag (): void { writeFlags(); }

export function setAmbientShowing (on: boolean): void {
	if (!isWebOS()) return;
	root.setAmbientShowing(on).catch(() => undefined);
}

/** Starts the TV's screensaver now. */
export function startScreensaver (): Promise<void> {
	return root.startScreensaver();
}
