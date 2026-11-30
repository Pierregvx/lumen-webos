#!/usr/bin/env python3
"""Tests for remote.py against a fake TV folder: python3 tools/tv/remote_test.py"""
import contextlib, io, json, os, shutil, sys, tempfile, unittest
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import remote

HERE = os.path.dirname(os.path.abspath(__file__))
# the TV's file on 2026-11-29
TV_NOW = {"773": {"action": "launch", "id": "com.samrenfrew.lumen"}, "139": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "controls"}},
	"362": {"action": "exec", "command": "luna-send -n 1 luna://com.webos.applicationManager/launch '{\"id\":\"com.samrenfrew.lumen\",\"params\":{\"view\":\"guide\"}}'"},
	"1037": {"action": "launch", "id": "youtube.leanback.v4"}, "1038": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "controls"}},
	"1039": {"action": "ignore"}, "1041": {"action": "ignore"}, "1042": {"action": "ignore"}, "1043": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "guide"}},
	"1044": {"action": "ignore"}, "1045": {"action": "ignore"}, "1046": {"action": "ignore"}, "1047": {"action": "ignore"}, "1088": {"action": "ignore"},
	"1089": {"action": "ignore"}, "1090": {"action": "ignore"}, "1091": {"action": "ignore"}, "1092": {"action": "ignore"}, "1095": {"action": "ignore"},
	"1096": {"action": "ignore"}, "1097": {"action": "ignore"}}


def run(*args):
	out, err = io.StringIO(), io.StringIO()
	with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
		try: code = remote.main(list(args))
		except remote.Fail as e: print(e, file=sys.stderr); code = 1
	return code, out.getvalue(), err.getvalue()


class FakeTV(unittest.TestCase):
	def setUp(self):
		self.root = tempfile.mkdtemp()
		d = os.path.join(self.root, 'home/root/.config/lginputhook'); os.makedirs(d)
		self.file = os.path.join(d, 'keybinds.json')
		with open(self.file, 'w') as f: json.dump(TV_NOW, f)
		os.makedirs(os.path.join(self.root, 'tmp'))
		with open(os.path.join(self.root, 'tmp/lginput-hook-lginput2.log'), 'w') as f:
			f.write('[INFO] lginput_uinput_send_button called: keyid=19, state=1 uinput_code=241\n[INFO] lginput_uinput_send_button called: keyid=19, state=0 uinput_code=241\n'
				'[INFO] lginput_uinput_send_button called: keyid=185, state=1 uinput_code=28\n[INFO] lginput_uinput_send_button called: keyid=99, state=1 uinput_code=1234\n')
		with open(os.path.join(self.root, 'mrcu-history.json'), 'w') as f:
			json.dump({'historyArray': ['[11/29(21:16:38)] (LGE MR24N) KEY_INPUT Release', '[11/29(21:16:38)] (LGE MR24N) KEY_INPUT Press']}, f)

	def tearDown(self): shutil.rmtree(self.root)

	def binds(self):
		with open(self.file) as f: return json.load(f)

	def test_repo_file_matches_the_tv_but_for_source_and_disney(self):
		code, out, _ = run('--root', self.root, 'plan')
		self.assertEqual(code, 0)
		self.assertEqual(out.strip().splitlines(), ["SOURCE       241   LG's own  ->  open Lumen (inputs)", "DISNEYPLUS   1042  nothing  ->  open Lumen (tonight)"])
		self.assertEqual(self.binds(), TV_NOW, 'plan never writes')

	def test_apply_needs_yes(self):
		code, _, err = run('--root', self.root, 'apply')
		self.assertEqual(code, 1); self.assertIn('--yes', err)
		self.assertEqual(self.binds(), TV_NOW)

	def test_apply_keeps_a_copy_and_restore_undoes_it(self):
		code, out, _ = run('--root', self.root, 'apply', '--yes', '--label', 'test')
		self.assertEqual(code, 0, out)
		now = self.binds()
		self.assertEqual(now['241'], {'action': 'launch', 'id': 'com.samrenfrew.lumen', 'params': {'view': 'inputs'}})
		self.assertEqual(now['362'], TV_NOW['362'], "watch.sh's GUIDE bind kept")
		with open(self.file + '.bak-avant-test') as f: self.assertEqual(json.load(f), TV_NOW)
		self.assertEqual(run('--root', self.root, 'apply', '--yes', '--label', 'test')[1].strip(), 'No change: the TV already has these binds.')
		code, _, _ = run('--root', self.root, 'restore', 'keybinds.json.bak-avant-test', '--yes', '--label', 'undo')
		self.assertEqual(code, 0); self.assertEqual(self.binds(), TV_NOW)

	def test_a_copy_is_never_overwritten(self):
		with open(self.file + '.bak-avant-test', 'w') as f: f.write('{}')
		code, _, err = run('--root', self.root, 'apply', '--yes', '--label', 'test')
		self.assertEqual(code, 1); self.assertIn('already exists', err)
		self.assertEqual(self.binds(), TV_NOW)

	def spec(self, obj):
		p = os.path.join(self.root, 'spec.json')
		with open(p, 'w') as f: json.dump(obj, f)
		return p

	def test_refuses_buttons_that_lock_the_remote(self):
		for name in ('OK', 'BACK', 'POWER', 'LEFT'):
			code, _, err = run('--root', self.root, 'plan', self.spec({name: 'ignore'}))
			self.assertEqual(code, 1, name); self.assertIn('cannot be rebound', err)

	def test_refuses_watch_sh_buttons_and_bad_values(self):
		self.assertIn('watch.sh', run('--root', self.root, 'plan', self.spec({'GUIDE': 'lumen'}))[2])
		self.assertIn('bad app id', run('--root', self.root, 'plan', self.spec({'RED': 'app:x;reboot'}))[2])
		self.assertIn('bad Lumen view', run('--root', self.root, 'plan', self.spec({'RED': 'lumen:../x'}))[2])
		self.assertIn('unknown button', run('--root', self.root, 'plan', self.spec({'SOURCE2': 'lumen'}))[2])
		self.assertIn('cannot read', run('--root', self.root, 'plan', self.spec({'RED': 'open lumen'}))[2])

	def test_lg_removes_a_bind_and_codes_work_unnamed(self):
		code, out, _ = run('--root', self.root, 'plan', self.spec({'DISNEYPLUS': 'lg', '1234': 'lumen:guide', 'RED': {'replace': 'PAUSE'}}))
		self.assertEqual(code, 0)
		self.assertIn("DISNEYPLUS   1042  nothing  ->  LG's own", out)
		self.assertIn('1234', out); self.assertIn('acts as PAUSE', out)

	def test_lumen_native_is_one_setting(self):
		code, out, _ = run('--root', self.root, 'plan', self.spec({'_lumen': 'com.samrenfrew.lumen.native', 'HOME': 'lumen', 'SOURCE': 'lumen:inputs'}))
		self.assertEqual(code, 0)
		self.assertIn('HOME         773   open Lumen  ->  open Lumen Native', out)
		self.assertIn('open Lumen Native (inputs)', out)

	def test_home_follows_the_tvs_home_mount_and_web_views_stay_on_the_web_lumen(self):
		os.makedirs(os.path.join(self.root, 'var/lib/homehook'))
		with open(os.path.join(self.root, 'var/lib/homehook/home-mount'), 'w') as f: f.write('com.samrenfrew.lumen.native\n')
		code, out, _ = run('--root', self.root, 'apply', '--yes', '--label', 'natif')
		self.assertEqual(code, 0, out)
		now = self.binds()
		for code_ in ('773', '139', '1038', '241'): self.assertEqual(now[code_]['id'], 'com.samrenfrew.lumen.native', code_)
		self.assertEqual(now['1043'], {'action': 'launch', 'id': 'com.samrenfrew.lumen', 'params': {'view': 'guide'}})
		self.assertEqual(now['1042'], {'action': 'launch', 'id': 'com.samrenfrew.lumen', 'params': {'view': 'tonight'}})
		self.assertEqual(now['362'], TV_NOW['362'], "watch.sh's GUIDE bind kept")
		self.assertNotIn('LGCHANNELS', out, 'LG Channels already opens the web Guide')

	def test_home_with_no_home_mount_is_the_web_lumen(self):
		self.assertEqual(remote.compile_binds({'_lumen': 'home', 'HOME': 'lumen'}, {}, '')['773']['id'], 'com.samrenfrew.lumen')
		self.assertEqual(remote.compile_binds({'_lumen': 'home', 'HOME': 'lumen'}, {}, 'evil;reboot')['773']['id'], 'com.samrenfrew.lumen')
		self.assertIn('bad Lumen view', run('--root', self.root, 'plan', self.spec({'RED': 'web:x y'}))[2])

	def test_history_names_the_codes(self):
		code, out, _ = run('--root', self.root, 'history')
		self.assertEqual(code, 0)
		self.assertIn('11/29(21:16:38)  SOURCE', out)
		self.assertIn('241   1    SOURCE', out)
		self.assertIn('1234  1    ? (not named here yet)', out)

	def test_keys_shows_what_each_does(self):
		out = run('--root', self.root, 'keys')[1]
		self.assertRegex(out, r'HOME\s+773 .* open Lumen\n')
		self.assertRegex(out, r"SOURCE\s+241 .* LG's own\n")


if __name__ == '__main__':
	unittest.main()
