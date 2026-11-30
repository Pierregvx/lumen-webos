// The trickplay tiles (src/lib/trickplay.ts) against the shape Jellyfin 10.10 gives (read from this library on 2026-11-28: 320 × 192,
// 10 × 10 a sheet, a picture every 10 s). Run: npm --prefix app test (Node 22.6 or later).
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {pickTrickplay, picturesOf, tileAt, sheetUrl, tileStyle} from '../src/lib/trickplay.ts';

const field = {src1: {320: {Width: 320, Height: 192, TileWidth: 10, TileHeight: 10, ThumbnailCount: 578, Interval: 10000, Bandwidth: 10092}}};
const t = pickTrickplay(field, 'src1');

test('reads Jellyfin\'s field', () => {
	assert.deepEqual(t, {width: 320, height: 192, cols: 10, rows: 10, count: 578, interval: 10000, source: 'src1'});
	assert.deepEqual(pickTrickplay(field, 'other'), t, 'another source id falls back to the first');
	assert.deepEqual(pickTrickplay(field, ''), t, 'no source id (the original of a copy): the first');
	assert.equal(pickTrickplay(undefined, 'src1'), null);
	assert.equal(pickTrickplay({}, 'src1'), null);
	assert.equal(pickTrickplay({src1: {320: {Width: 320}}}, 'src1'), null, 'malformed');
	const two = pickTrickplay({s: {160: {Width: 160, Height: 96, TileWidth: 10, TileHeight: 10, ThumbnailCount: 5, Interval: 10000}, 320: field.src1[320]}}, 's');
	assert.equal(two.width, 320, 'the width nearest 320');
});

test('the tile of a moment', () => {
	assert.deepEqual(tileAt(t, 0), {sheet: 0, x: 0, y: 0});
	assert.deepEqual(tileAt(t, 9.9), {sheet: 0, x: 0, y: 0});
	assert.deepEqual(tileAt(t, 10), {sheet: 0, x: 320, y: 0});
	assert.deepEqual(tileAt(t, 125), {sheet: 0, x: 640, y: 192}, 'picture 12: row 1, column 2');
	assert.deepEqual(tileAt(t, 1000), {sheet: 1, x: 0, y: 0}, 'picture 100 opens the second sheet');
	assert.deepEqual(tileAt(t, 99999), tileAt(t, 5770), 'past the end: the last picture');
	assert.deepEqual(tileAt(t, -5), {sheet: 0, x: 0, y: 0});
});

test('the sheet\'s address and the tile\'s style', () => {
	const u = sheetUrl({url: 'http://jf', token: 'a b'}, 'item', 'src1', t, 3);
	assert.equal(u, 'http://jf/Videos/item/Trickplay/320/3.jpg?mediaSourceId=src1&api_key=a%20b');
	const st = tileStyle(t, tileAt(t, 125), u, 1.25);
	assert.equal(st.width, '400px');
	assert.equal(st.height, '240px');
	assert.equal(st.backgroundSize, '4000px auto');
	assert.equal(st.backgroundPosition, '-800px -240px');
});

test('a copy on the quiet disk with no pictures yet shows its original\'s', async () => {
	// as on 2026-11-29: the copy of BoJack S01E10 made at 18:00 had none, the original (the same file) had its 154
	const jf = {copy: {}, orig: {orig: field.src1}, both: {both: field.src1}};
	const asked = [];
	const fieldOf = (id) => { asked.push(id); return id === 'down' ? Promise.reject(new Error('Jellyfin 500')) : Promise.resolve(jf[id]); };
	assert.deepEqual(await picturesOf(fieldOf, 'copy', 'copy', 'orig'), {...t, source: 'orig', itemId: 'orig'});
	assert.deepEqual(asked, ['copy', 'orig']);
	assert.equal((await picturesOf(fieldOf, 'both', 'both', 'orig')).itemId, 'both', 'the copy\'s own once Jellyfin made them');
	assert.equal(await picturesOf(fieldOf, 'copy', 'copy'), null, 'not a copy: none');
	assert.equal((await picturesOf(fieldOf, 'down', 'down', 'orig')).itemId, 'orig', 'the copy unanswered: the original');
	assert.equal(await picturesOf(fieldOf, 'copy', 'copy', 'down'), null, 'neither');
});
