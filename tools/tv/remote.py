#!/usr/bin/env python3
"""The remote's buttons by name, for LG Input Hook on the TV.

Input Hook (org.webosbrew.inputhook) reads /home/root/.config/lginputhook/keybinds.json: a map from LG's key code (the "im_keycodes"
of /etc/webos-profile/common/profile_keymap.json on the TV) to an action, and reloads it by itself when the file changes. This script
keeps the wanted binds in tools/tv/remote-binds.json, by button name, and turns them into that file.

  python3 tools/tv/remote.py keys              the buttons this script knows, with their codes and what each does on the TV now
  python3 tools/tv/remote.py history           the last buttons pressed (the remote's own list, and the codes Input Hook saw)
  python3 tools/tv/remote.py plan [binds.json] what would change on the TV, without changing it
  python3 tools/tv/remote.py apply [binds.json] --yes [--label why]
                                               writes the file (a copy of the old one first: keybinds.json.bak-avant-<label>)
  python3 tools/tv/remote.py backups           the copies on the TV
  python3 tools/tv/remote.py restore <copy> --yes

The TV is LUMEN_TV_HOST (root@<address>, as in the gitignored .env) with the ssh key in LUMEN_TV_KEY, if set. --root <dir> uses a folder laid out like
the TV instead (tests, or a dry run): <dir>/home/root/.config/lginputhook/keybinds.json, <dir>/tmp/lginput-hook-lginput2.log and
<dir>/mrcu-history.json (the answer of com.webos.service.mrcu/getButtonHistory).

apply changes what the remote does as soon as the file is written: only with the owner's agreement. The GUIDE and LIST binds belong to
watch.sh (they change with the app in front), so this script never writes them and keeps what the TV has.
"""
import json
import os
import re
import shlex
import subprocess
import sys
import time

KEYBINDS = '/home/root/.config/lginputhook/keybinds.json'
LGINPUT_LOG = '/tmp/lginput-hook-lginput2.log'
LUMEN = 'com.samrenfrew.lumen'                 # the web Lumen: Films & series, the player, the IPTV Guide, « Ce soir ? »
NATIVE = 'com.samrenfrew.lumen.native'
HOME_MOUNT = '/var/lib/homehook/home-mount'    # the Lumen Home opens (home-setup.sh native-home on <id>, home-switch.sh)

# name -> (code, what it is). From the TV's profile_keymap.json ("WebOS24 Key code map table V5.14"); the Magic Remote MR24 (paired
# with this TV) has a few of them, the rest come from other LG remotes and are kept so a bind can name them.
KEYS = {
	'HOME': (773, 'Home'),
	'SETTINGS': (139, 'Settings (gear)'),
	'SOURCE': (241, 'Input / Source (KEY_INPUT on the MR24)'),
	'SOURCE_LONG': (1023, 'Input held down (LG: Input Hub)'),
	'GUIDE': (362, 'Guide'),
	'LIST': (787, 'Channel list'),
	'BACK': (412, 'Back'),
	'EXIT': (174, 'Exit'),
	'OK': (28, 'OK'),
	'UP': (103, 'Up'), 'DOWN': (108, 'Down'), 'LEFT': (105, 'Left'), 'RIGHT': (106, 'Right'),
	'POWER': (116, 'Power'),
	'MUTE': (113, 'Mute'), 'VOLUME_UP': (115, 'Volume +'), 'VOLUME_DOWN': (114, 'Volume -'),
	'CHANNEL_UP': (402, 'Channel +'), 'CHANNEL_DOWN': (403, 'Channel -'),
	'RED': (398, 'Red'), 'GREEN': (399, 'Green'), 'YELLOW': (400, 'Yellow'), 'BLUE': (401, 'Blue'),
	'PLAY': (207, 'Play'), 'PAUSE': (119, 'Pause'), 'STOP': (128, 'Stop'), 'FAST_FORWARD': (208, 'Fast forward'), 'REWIND': (168, 'Rewind'),
	'INFO': (358, 'Info'), 'SEARCH': (217, 'Search'), 'VOICE': (428, 'Microphone'), 'TV': (377, 'TV'), 'QUICK_MENU': (793, 'Q Menu'),
	'SLEEP': (795, 'Sleep timer'), 'SUBTITLES': (799, 'Subtitles'), 'ALEXA': (1086, 'Alexa'), 'APPS': (1098, 'Apps'),
	'NETFLIX': (1037, 'Netflix'), 'AMAZON': (1038, 'Prime Video'), 'IVI': (1039, 'ivi'), 'HOTSTAR': (1041, 'Hotstar'),
	'DISNEYPLUS': (1042, 'Disney+'), 'LGCHANNELS': (1043, 'LG Channels'), 'RAKUTENTV': (1044, 'Rakuten TV'),
	'GLOBOPLAY': (1045, 'Globoplay'), 'ZEE5': (1046, 'ZEE5'), 'OKKO': (1047, 'Okko'), 'KINOPOISK': (1088, 'Kinopoisk'),
	'WATCHAPLAY': (1089, 'Watcha'), 'UNEXT': (1090, 'U-Next'), 'FPTPLAY': (1091, 'FPT Play'), 'SHAHID': (1092, 'Shahid'),
	'HULU': (1095, 'Hulu'), 'NHKPLUS': (1096, 'NHK+'), 'TOD': (1097, 'TOD'),
}
for _d in range(10): KEYS['NUM_%d' % _d] = (11 if _d == 0 else _d + 1, 'Number %d' % _d)
NAME_OF = {code: name for name, (code, _) in KEYS.items()}
# the remote's own names (getButtonHistory) for the codes they send
MRCU_NAMES = {'KEY_INPUT': 'SOURCE', 'KEY_OK': 'OK', 'KEY_UP': 'UP', 'KEY_DOWN': 'DOWN', 'KEY_LEFT': 'LEFT', 'KEY_RIGHT': 'RIGHT',
	'KEY_VOLUMEUP': 'VOLUME_UP', 'KEY_VOLUMEDOWN': 'VOLUME_DOWN', 'KEY_MUTE': 'MUTE', 'KEY_HOME': 'HOME', 'KEY_BACK': 'BACK'}

# binding these would leave no way to move, pick, go back or switch off: refused
NEVER = {'OK', 'UP', 'DOWN', 'LEFT', 'RIGHT', 'BACK', 'POWER'}
# written by watch.sh as the app in front changes: kept as the TV has them
WATCH_OWNED = {'GUIDE', 'LIST'}
APP_ID = re.compile(r'^[A-Za-z0-9._-]{1,128}$')
VIEW = re.compile(r'^[a-z]{1,24}$')
LABEL = re.compile(r'^[a-z0-9-]{1,40}$')


class Fail(Exception):
	pass


def code_of(name):
	if name in KEYS: return KEYS[name][0]
	if re.fullmatch(r'\d{1,4}', name): return int(name)   # a code with no name yet (found with `history`)
	raise Fail('unknown button %r (see `keys`, or give its code from `history`)' % name)


def action_of(name, value, lumen=LUMEN):
	"""One entry of remote-binds.json -> Input Hook's action, or None for "lg" (no bind: LG's own behaviour).
	lumen:<view> opens the Lumen _lumen names; web:<view> always the web Lumen, for a view only it has."""
	if value == 'lg': return None
	if value == 'ignore': return {'action': 'ignore'}
	if value == 'lumen': return {'action': 'launch', 'id': lumen}
	for prefix, target in (('lumen:', lumen), ('web:', LUMEN)):
		if isinstance(value, str) and value.startswith(prefix):
			view = value[len(prefix):]
			if not VIEW.match(view): raise Fail('%s: bad Lumen view %r' % (name, view))
			return {'action': 'launch', 'id': target, 'params': {'view': view}}
	if isinstance(value, str) and value.startswith('app:'):
		app = value[4:]
		if not APP_ID.match(app): raise Fail('%s: bad app id %r' % (name, app))
		return {'action': 'launch', 'id': app}
	if isinstance(value, dict) and set(value) == {'exec'} and isinstance(value['exec'], str) and value['exec'].strip():
		return {'action': 'exec', 'command': value['exec']}
	if isinstance(value, dict) and set(value) == {'replace'} and isinstance(value['replace'], str):
		return {'action': 'replace', 'keycode': code_of(value['replace'])}
	raise Fail('%s: cannot read %r (lg, ignore, lumen, lumen:<view>, web:<view>, app:<id>, {"exec": ...} or {"replace": <button>})' % (name, value))


def compile_binds(spec, current, home=None):
	"""remote-binds.json -> the new keybinds.json. Buttons the spec leaves out keep what the TV has; GUIDE and LIST always do.
	_lumen is an app id, or "home": the Lumen the TV's home-mount names (`home`), the web Lumen if it names none."""
	out = dict(current)
	lumen = spec.get('_lumen', LUMEN)
	if lumen == 'home': lumen = home if home in (LUMEN, NATIVE) else LUMEN
	if not isinstance(lumen, str) or not APP_ID.match(lumen): raise Fail('_lumen: bad app id %r' % lumen)
	for name, value in spec.items():
		if name.startswith('_'): continue
		if name in NEVER: raise Fail('%s cannot be rebound: it would leave the remote unusable' % name)
		if name in WATCH_OWNED: raise Fail('%s belongs to watch.sh, which rewrites it as the app in front changes' % name)
		code = str(code_of(name))
		action = action_of(name, value, lumen)
		if action is None: out.pop(code, None)
		else: out[code] = action
	return out


def describe(action):
	if action is None: return "LG's own"
	a = action.get('action')
	if a == 'ignore': return 'nothing'
	if a == 'launch':
		target = {LUMEN: 'Lumen', NATIVE: 'Lumen Native'}.get(action.get('id'), action.get('id'))
		view = (action.get('params') or {}).get('view')
		return 'open %s%s' % (target, ' (%s)' % view if view else '')
	if a == 'exec': return 'run: ' + action.get('command', '')[:90]
	if a == 'replace': return 'acts as %s' % NAME_OF.get(action.get('keycode'), action.get('keycode'))
	return json.dumps(action)


def changes(old, new):
	lines = []
	for code in sorted(set(old) | set(new), key=int):
		if old.get(code) == new.get(code): continue
		name = NAME_OF.get(int(code), code)
		lines.append('%-12s %-5s %s  ->  %s' % (name, code, describe(old.get(code)), describe(new.get(code))))
	return lines


class TV:
	"""The real TV over ssh, or a folder laid out like it (--root)."""

	def __init__(self, root=None):
		self.root = root
		host = os.environ.get('LUMEN_TV_HOST', '')
		if not root and not host: raise Fail('set LUMEN_TV_HOST (root@<the TV>), or use --root <folder>')
		key = os.environ.get('LUMEN_TV_KEY')
		self.ssh = ['ssh', '-o', 'BatchMode=yes', '-o', 'LogLevel=ERROR', '-o', 'ConnectTimeout=8']
		if key: self.ssh += ['-i', key, '-o', 'IdentitiesOnly=yes']
		self.ssh.append(host)

	def _path(self, p):
		return os.path.join(self.root, p.lstrip('/'))

	def run(self, cmd, data=None, tty=False):
		# luna-send prints nothing without a terminal on this TV, hence -tt for it (and no input then)
		ssh = self.ssh[:-1] + ['-tt', self.ssh[-1]] if tty else self.ssh
		r = subprocess.run(ssh + [cmd], input=data, stdin=subprocess.DEVNULL if tty else None, capture_output=True, text=True, timeout=30)
		if r.returncode != 0: raise Fail('TV: %s' % (r.stderr.strip() or 'ssh failed'))
		return r.stdout

	def read(self, path):
		if self.root:
			try:
				with open(self._path(path)) as f: return f.read()
			except FileNotFoundError: return ''
		return self.run('cat %s 2>/dev/null || true' % shlex.quote(path))

	def home_lumen(self):
		return self.read(HOME_MOUNT).strip()

	def binds(self):
		text = self.read(KEYBINDS).strip()
		return json.loads(text) if text else {}

	def history(self):
		if self.root: text = self.read('/mrcu-history.json')
		else: text = self.run("luna-send -n 1 luna://com.webos.service.mrcu/getButtonHistory '{}'", tty=True)
		try: return json.loads(text).get('historyArray') or []
		except ValueError: return []

	def backups(self):
		d = os.path.dirname(KEYBINDS)
		if self.root:
			try: names = os.listdir(self._path(d))
			except FileNotFoundError: names = []
		else: names = self.run('ls %s' % shlex.quote(d)).split()
		return sorted(n for n in names if n.startswith('keybinds.json.bak'))

	def write_binds(self, binds, backup):
		"""Copy the old file to <backup> (never over an existing copy), then replace it in one rename, so Input Hook never reads half a file."""
		text = json.dumps(binds)
		d = os.path.dirname(KEYBINDS)
		if self.root:
			src, dst = self._path(KEYBINDS), self._path(os.path.join(d, backup))
			if os.path.exists(dst): raise Fail('%s already exists' % backup)
			if os.path.exists(src):
				with open(src) as f, open(dst, 'w') as g: g.write(f.read())
			with open(src + '.tmp', 'w') as f: f.write(text)
			os.rename(src + '.tmp', src)
			return
		q, b = shlex.quote(KEYBINDS), shlex.quote(os.path.join(d, backup))
		self.run('set -e; [ ! -e %s ]; [ ! -e %s ] || cp -p %s %s; cat > %s.tmp; mv %s.tmp %s' % (b, q, q, b, q, q, q), data=text)


def load_spec(path):
	try:
		with open(path) as f: spec = json.load(f)
	except (OSError, ValueError) as e: raise Fail('%s: %s' % (path, e))
	if not isinstance(spec, dict): raise Fail('%s: not a JSON object' % path)
	return spec


def main(argv):
	args = list(argv)
	root = None
	if '--root' in args:
		i = args.index('--root'); root = args[i + 1]; del args[i:i + 2]
	yes = '--yes' in args
	if yes: args.remove('--yes')
	label = 'remote-' + time.strftime('%Y%m%d-%H%M%S')
	if '--label' in args:
		i = args.index('--label'); label = args[i + 1]; del args[i:i + 2]
		if not LABEL.match(label): raise Fail('--label: lowercase letters, digits and dashes only')
	if not args: print(__doc__); return 0
	cmd, rest = args[0], args[1:]
	tv = TV(root)
	default_spec = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'remote-binds.json')

	if cmd == 'keys':
		now = tv.binds()
		for name, (code, what) in sorted(KEYS.items(), key=lambda kv: kv[1][0]):
			print('%-12s %-5d %-40s %s' % (name, code, what, describe(now.get(str(code)))))
		for code in sorted((c for c in now if not c.isdigit() or int(c) not in NAME_OF), key=lambda c: int(c) if c.isdigit() else 0):
			print('%-12s %-5s %-40s %s' % ('?', code, '(no name here)', describe(now[code])))
		return 0
	if cmd == 'history':
		print('The remote (newest first):')
		for line in tv.history()[:30]:
			m = re.search(r'\) (KEY_\w+) Press', line)
			if m: print('  %s  %s' % (line.split(']')[0].lstrip('['), MRCU_NAMES.get(m.group(1), m.group(1))))
		counts = {}
		for m in re.finditer(r'keyid=(\d+), state=1 uinput_code=(\d+)', tv.read(LGINPUT_LOG)):
			counts[int(m.group(2))] = counts.get(int(m.group(2)), 0) + 1
		print('Codes Input Hook saw since the TV started (code, presses, name):')
		for code in sorted(counts): print('  %-5d %-4d %s' % (code, counts[code], NAME_OF.get(code, '? (not named here yet)')))
		return 0
	if cmd in ('plan', 'apply'):
		spec = load_spec(rest[0] if rest else default_spec)
		old = tv.binds()
		new = compile_binds(spec, old, tv.home_lumen() if spec.get('_lumen') == 'home' else None)
		lines = changes(old, new)
		print('\n'.join(lines) if lines else 'No change: the TV already has these binds.')
		if cmd == 'plan' or not lines: return 0
		if not yes: raise Fail('not written: add --yes (this changes what the remote does at once)')
		backup = 'keybinds.json.bak-avant-' + label
		tv.write_binds(new, backup)
		print('Written. The old file is %s (undo: restore %s --yes).' % (backup, backup))
		return 0
	if cmd == 'backups':
		print('\n'.join(tv.backups()) or 'No copies.')
		return 0
	if cmd == 'restore':
		if not rest or rest[0] not in tv.backups(): raise Fail('restore: name one of `backups`')
		text = tv.read(os.path.join(os.path.dirname(KEYBINDS), rest[0])).strip()
		try: old_copy = json.loads(text)
		except ValueError: raise Fail('%s is not valid JSON' % rest[0])
		lines = changes(tv.binds(), old_copy)
		print('\n'.join(lines) if lines else 'No change.')
		if not lines: return 0
		if not yes: raise Fail('not written: add --yes')
		tv.write_binds(old_copy, 'keybinds.json.bak-avant-' + label)
		print('Restored %s.' % rest[0])
		return 0
	raise Fail('unknown command %r' % cmd)


if __name__ == '__main__':
	try: sys.exit(main(sys.argv[1:]))
	except Fail as e:
		print('remote.py: %s' % e, file=sys.stderr)
		sys.exit(1)
