// The bridge with Lumen Native: the launch parameters it sends (lib/launchParams.ts) and the shared settings file both apps write
// (lib/configMerge.ts). Run: npm --prefix app test (Node 22.6 or later).
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {cleanParams} from '../src/lib/launchParams.ts';
import {changedKeys, configOfFile, fileText, incoming, outgoing} from '../src/lib/configMerge.ts';

const JF = '0123456789abcdef0123456789abcdef';

test('a Live TV channel from Lumen Native, with the app to go back to', () => {
	assert.deepEqual(cleanParams({live: 'jf:' + JF, from: 'com.samrenfrew.lumen.native'}), {live: 'jf:' + JF, from: 'com.samrenfrew.lumen.native'});
});

test('a live id that is not a Jellyfin channel is left out', () => {
	for (const live of ['jf:' + JF.toUpperCase(), 'jf:123', JF, '1_41_2_102_16522_17472_9018', "jf:'; reboot", 42, null]) assert.deepEqual(cleanParams({live}), {});
	assert.deepEqual(cleanParams({live: 'jf:' + JF, from: 'bad id; reboot'}), {live: 'jf:' + JF});
});

test('Settings on one page, only a known page and only with view settings', () => {
	assert.deepEqual(cleanParams({view: 'settings', page: 'media', from: 'com.samrenfrew.lumen.native'}), {view: 'settings', page: 'media', from: 'com.samrenfrew.lumen.native'});
	assert.deepEqual(cleanParams({view: 'settings', page: 'privacy'}), {view: 'settings'});
	assert.deepEqual(cleanParams({view: 'settings'}), {view: 'settings'});
	assert.deepEqual(cleanParams({view: 'films', page: 'media'}), {view: 'films'});
});

test('the older launches are read as before', () => {
	assert.deepEqual(cleanParams({view: 'films', from: 'com.samrenfrew.lumen.native'}), {view: 'films', from: 'com.samrenfrew.lumen.native'});
	assert.deepEqual(cleanParams({play: {id: JF, ticks: 120}}), {play: {id: JF, ticks: 120}});
	assert.deepEqual(cleanParams({play: {id: JF, ticks: -1}}), {});
	assert.deepEqual(cleanParams(null), {});
	assert.deepEqual(cleanParams('view'), {});
});

const base = {appIds: ['a', 'b', 'c'], liveTvRow: true, clockFormat: '24h', wallpaperPicks: ['x']};

test('a change here is written over the file, keeping the other app\'s change and its own keys', () => {
	const mine = {...base, clockFormat: '12h'};
	// Lumen Native moved a tile and has a key of its own
	const theirs = {...base, appIds: ['c', 'a', 'b'], firstRow: 6};
	assert.deepEqual(changedKeys(base, mine), ['clockFormat']);
	assert.deepEqual(outgoing(base, mine, theirs), {appIds: ['c', 'a', 'b'], liveTvRow: true, clockFormat: '12h', wallpaperPicks: ['x'], firstRow: 6});
});

test('before any read, everything here is written, and the other app\'s own keys stay', () => {
	assert.deepEqual(outgoing(null, base, {firstRow: 6, appIds: ['z']}), {firstRow: 6, ...base});
	assert.deepEqual(outgoing(null, base, null), base);
});

test('the same value with its keys in another order is not a change', () => {
	const synced = {weather: {city: 'Paris', country: 'FR'}};
	assert.deepEqual(changedKeys(synced, {weather: {country: 'FR', city: 'Paris'}}), []);
});

test('back in front: the file\'s changes are taken in, the ones not written yet here stay', () => {
	const mine = {...base, liveTvRow: false};   // changed here, still waiting to be written
	const theirs = {...base, appIds: ['c', 'a', 'b'], firstRow: 6};
	assert.deepEqual(incoming(base, mine, theirs), {...base, liveTvRow: false, appIds: ['c', 'a', 'b']});
	// a key the other app changed while this one has its own change waiting: this one's stays
	assert.equal(incoming(base, mine, {...base, liveTvRow: true}), null);
});

test('a key the file lacks never resets one here, and nothing new gives null', () => {
	assert.equal(incoming(base, base, {appIds: base.appIds}), null);
	assert.equal(incoming(base, base, base), null);
	assert.equal(incoming(base, base, null), null);
	assert.deepEqual(incoming(null, base, {clockFormat: '12h'}), {...base, clockFormat: '12h'});
});

test('the file: its config read, and written back with what else it held', () => {
	assert.deepEqual(configOfFile('{"version":1,"config":{"a":1}}'), {a: 1});
	assert.equal(configOfFile(''), null);
	assert.equal(configOfFile('not json'), null);
	assert.equal(configOfFile('{"config":[1]}'), null);
	assert.deepEqual(JSON.parse(fileText('{"version":1,"config":{"a":1},"by":"native"}', {a: 2})), {version: 1, config: {a: 2}, by: 'native'});
	assert.deepEqual(JSON.parse(fileText('', {a: 2})), {version: 1, config: {a: 2}});
});

test('the Live TV row for Lumen Native: IPTV channels only, now and next in seconds, no logo with a sign-in', async () => {
	const {liveRowText} = await import('../src/lib/liveRowFile.ts');
	const id = 'jf:' + JF;
	const t = 1795553400000;
	const row = [
		{id, signal: id, number: '1', name: 'Canal Un', iptv: true, logoUrl: 'http://jellyfin.invalid/Items/x/Images/Primary?fillHeight=200&tag=1'},
		{id: 'jf:' + JF.replace(/0/g, '9'), signal: 'jf:s', number: '2', name: 'Deux', iptv: true, logoUrl: 'http://jellyfin.invalid/x?api_key=secret'},
		{id: '1_41_2_102_16522_17472_9018', signal: '16522_17472_9018', number: '3', name: 'Aerial'}
	];
	const listings = {[id]: [
		{title: 'Later', start: t + 3600000, end: t + 7200000},
		{title: 'Le journal', start: t - 600000, end: t + 1200000},
		{title: 'Le film', start: t + 1200000, end: t + 3600000},
		{title: 'Over', start: t - 3600000, end: t - 600000}
	]};
	const file = JSON.parse(liveRowText(row, listings, t));
	assert.equal(file.version, 1);
	assert.deepEqual(file.channels.map((c) => c.name), ['Canal Un', 'Deux']);
	assert.deepEqual(file.channels[0].now, {title: 'Le journal', start: (t - 600000) / 1000, end: (t + 1200000) / 1000});
	assert.equal(file.channels[0].next.title, 'Le film');
	assert.equal(file.channels[1].logo, null);
	assert.equal(file.channels[1].now, null);
	assert.equal(JSON.stringify(file).indexOf('secret'), -1);
});
