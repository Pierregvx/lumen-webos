#!/usr/bin/env node
// Talks to Lumen Native's control channel (dev builds only: native/lumen/src/control.rs), on 127.0.0.1:9997 on the TV, through an
// SSH tunnel to a local port (19997; 19996 for Lumen Overlay with --overlay). If nothing listens on the local port and LUMEN_TV is set
// (user@host, never written in the repo), it opens the tunnel itself with ssh (LUMEN_TV_KEY: an identity file) and keeps it for
// the next call. Each answer is one JSON line, printed as it comes; `shot` also gets a PNG.
//
//   node tools/tv/nctl.mjs where | stats | get | set <name> <value> | reset | key <left|right|up|down|ok|back>... | quit
//   node tools/tv/nctl.mjs shot <out.png>
//   node tools/tv/nctl.mjs call <luna://uri> '<json>'
// The player (docs/plans/native-films.md, section 1; the probe opens with {"view":"player-probe"}):
//   node tools/tv/nctl.mjs play <url> [startMs|10s|5m] [seek|after|option] [hls] [title=Some_name] ['{"option":"json"}']
//   node tools/tv/nctl.mjs seek <ms> | seek +10s | seek -5m
//   node tools/tv/nctl.mjs audio <n> | text <n> | pause | resume | state | unload
//   node tools/tv/nctl.mjs media <method> ['<json>']      any com.webos.media call on the media handle, mediaId filled in
// Options: --overlay (port 19996), --port <n>, --wait <ms> (how long to wait for the answer, default 25000).
import net from 'node:net';
import fs from 'node:fs';
import {spawn} from 'node:child_process';

const args = process.argv.slice(2);
let overlay = false, port = 0, waitMs = 25000;
const words = [];
for (let i = 0; i < args.length; i++) {
	if (args[i] === '--overlay') overlay = true;
	else if (args[i] === '--port') port = Number(args[++i]);
	else if (args[i] === '--wait') waitMs = Number(args[++i]);
	else words.push(args[i]);
}
if (!words.length) {
	console.error(fs.readFileSync(new URL(import.meta.url), 'utf8').split('\n').filter((l) => l.startsWith('//')).map((l) => l.slice(3)).join('\n'));
	process.exit(2);
}
const remotePort = overlay ? 9996 : 9997;
port ||= overlay ? 19996 : 19997;
const verb = words[0];
const outPng = verb === 'shot' ? words[1] : null;
// a JSON argument may hold spaces: the line is the words joined, as the app splits it again
const line = (verb === 'shot' ? 'shot' : words.join(' ')).replace(/\n/g, ' ');

function connect () {
	return new Promise((resolve, reject) => {
		const socket = net.connect({host: '127.0.0.1', port}, () => resolve(socket));
		socket.once('error', reject);
	});
}

function sleep (ms) {
	return new Promise((r) => setTimeout(r, ms));
}

async function tunnel () {
	const tv = process.env.LUMEN_TV;
	if (!tv) throw new Error(`nothing listens on 127.0.0.1:${port}. Open the tunnel (ssh -f -N -L ${port}:127.0.0.1:${remotePort} <tv>) or set LUMEN_TV=user@host.`);
	const key = process.env.LUMEN_TV_KEY ? ['-i', process.env.LUMEN_TV_KEY, '-o', 'IdentitiesOnly=yes'] : [];
	const ssh = spawn('ssh', [...key, '-o', 'BatchMode=yes', '-o', 'ExitOnForwardFailure=yes', '-N', '-L', `${port}:127.0.0.1:${remotePort}`, tv], {detached: true, stdio: 'ignore'});
	ssh.unref();
	for (let i = 0; i < 40; i++) {
		await sleep(150);
		try {
			return await connect();
		} catch {}
	}
	throw new Error('the tunnel did not open (is a dev build of Lumen Native running?)');
}

async function main () {
	let socket;
	try {
		socket = await connect();
	} catch {
		socket = await tunnel();
	}
	const timer = setTimeout(() => {
		console.error(`no answer within ${waitMs} ms`);
		process.exit(1);
	}, waitMs);
	let got = Buffer.alloc(0);
	socket.on('data', (chunk) => {
		got = Buffer.concat([got, chunk]);
		const end = got.indexOf(10);
		if (end < 0) return;
		const head = JSON.parse(got.subarray(0, end).toString('utf8'));
		if (outPng && typeof head.png === 'number') {
			const body = got.subarray(end + 1);
			if (body.length < head.png) return;
			fs.writeFileSync(outPng, body.subarray(0, head.png));
			console.log(JSON.stringify({saved: outPng, bytes: head.png}));
		} else {
			console.log(JSON.stringify(head, null, 2));
		}
		clearTimeout(timer);
		socket.end();
		process.exitCode = head.error ? 1 : 0;
	});
	socket.on('error', (e) => {
		console.error(e.message);
		process.exit(1);
	});
	socket.write(line + '\n');
}

main().catch((e) => {
	console.error(e.message);
	process.exit(1);
});
