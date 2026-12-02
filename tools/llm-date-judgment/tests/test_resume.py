"""Tests of resume and recovery (compiler#17): a forced interruption at each save boundary of a run,
malformed raw responses and call arguments, malformed failures files and gold_run resume.
Only the fake claude executable and temporary folders are used."""
import contextlib
import io
import json
import os
import shutil
import sys
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / 'measure'))
import test_runner  # noqa: E402
from test_runner import ADM, ADM_SHA, Env  # noqa: E402
import judge  # noqa: E402
import ledger  # noqa: E402
import source_text  # noqa: E402
import gold_run  # noqa: E402

FAKE = '''#!/usr/bin/env python3
import json, os, sys
sys.stdin.read()
if 'FAKE_STDOUT' in os.environ:
    print(os.environ['FAKE_STDOUT']); sys.exit(int(os.environ.get('FAKE_EXIT', '0')))
''' + test_runner.FAKE.split('\n', 3)[3]

MARKER = 'RAWMARKER'


class Killed(BaseException):
    """Stands for a forced interruption (it is not an Exception, like KeyboardInterrupt)."""


def key_of(revision):
    return '|'.join(('admrules', '2111925', revision, ADM_SHA))


class ResumeEnv(Env):
    def setUp(self):
        super().setUp()
        self.fake.write_text(FAKE, encoding='utf-8')
        os.environ.pop('FAKE_STDOUT', None)
        os.environ.pop('FAKE_EXIT', None)

    def tearDown(self):
        os.environ.pop('FAKE_STDOUT', None)
        os.environ.pop('FAKE_EXIT', None)
        super().tearDown()

    def set_targets(self, revisions):
        targets = []
        for revision in revisions:
            t = self.target()
            t['key'] = dict(t['key'], revision=revision)
            targets.append(t)
        self.targets.write_text(json.dumps({'targets': targets}), encoding='utf-8')

    def judge(self, *extra, effort='default', max_calls=10):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = judge.main(['run', '--dataset', 'admrules', '--model', 'm1', '--effort', effort, '--claude', str(self.fake),
                               '--ops', str(self.ops), '--cache', str(self.cache), '--targets', str(self.targets),
                               '--protected', str(self.protected), '--max-calls', str(max_calls), *extra])
        return code, out.getvalue() + err.getvalue()

    def killed_run(self, patcher, *extra, effort='default'):
        with patcher, self.assertRaises(Killed):
            self.judge(*extra, effort=effort)

    def calls(self):
        log = self.ops / 'calls.log'
        return log.read_text().count('\n') if log.exists() else 0

    def failures(self, effort='default'):
        files = [p for p in (self.ops / 'failures').rglob('failures-admrules.json') if p.parent.name == effort]
        return json.loads(files[0].read_text()) if files else None

    def raw_dirs(self):
        return sorted((self.ops / 'raw').rglob(ADM_SHA + '-*')) if (self.ops / 'raw').exists() else []


def kill_after_write_text(name):
    """Path.write_text that writes, then raises Killed when the file has the given name."""
    original = Path.write_text

    def write_text(self, *args, **kwargs):
        result = original(self, *args, **kwargs)
        if self.name == name:
            raise Killed(name)
        return result
    return mock.patch.object(Path, 'write_text', write_text)


def kill_after_failures_save(when=lambda doc: True):
    """ledger.atomic_write that writes, then raises Killed when it wrote a failures file that matches."""
    original = ledger.atomic_write

    def atomic_write(path, text):
        original(path, text)
        if Path(path).name.startswith('failures-') and when(json.loads(text)):
            raise Killed(str(path))
    return mock.patch.object(ledger, 'atomic_write', atomic_write)


class BoundaryTests(ResumeEnv):
    def test_1_kill_during_the_call(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(mock.patch.object(judge, 'dispatch', side_effect=Killed('call')))
        [d] = self.raw_dirs()
        self.assertFalse((d / 'stdout.json').exists())
        self.assertIsNone(self.failures())
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before + 1)
        self.assertEqual(self.failures()['counts'], {key_of(ADM): 1})

    def test_2_kill_after_stdout(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_write_text('stdout.json'))
        [d] = self.raw_dirs()
        self.assertTrue((d / 'stdout.json').exists())
        self.assertFalse((d / 'call-args.json').exists())
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before + 1)
        self.assertEqual(self.failures()['counts'], {key_of(ADM): 1})

    def test_3_kill_after_call_args_of_a_success_that_ends_a_streak(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_failures_save())
        self.assertEqual(self.failures()['open_streak'], [key_of(ADM)])
        os.environ['FAKE_MODE'] = 'ok'
        old = set(self.raw_dirs())
        self.killed_run(kill_after_write_text('call-args.json'))
        self.assertEqual(self.failures()['open_streak'], [])
        [new] = set(self.raw_dirs()) - old
        self.assertEqual(json.loads((new / 'call-args.json').read_text())['exit'], 0)
        before = self.calls()
        self.assertEqual(self.judge()[0], 0)
        self.assertEqual(self.calls(), before)
        self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['judged'])
        self.assertEqual(self.failures()['open_streak'], [])

    def test_4_kill_after_call_args_of_a_failure(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_write_text('call-args.json'))
        self.assertNotEqual(json.loads((self.raw_dirs()[-1] / 'call-args.json').read_text())['exit'], 0)
        self.assertIsNone(self.failures())
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before + 1)
        self.assertEqual(self.failures()['counts'], {key_of(ADM): 1})

    def test_5_kill_after_a_failure_save_keeps_the_streak_open(self):
        judge.STOP_AFTER_FAILURES = 3
        self.set_targets(['R1', 'R2', 'R3'])
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_failures_save())
        self.assertEqual(self.failures()['open_streak'], [key_of('R1')])
        self.assertEqual(self.judge()[0], 3)
        doc = self.failures()
        # R1 failed in both runs; the stop takes back both failures.
        self.assertEqual(doc['counts'], {key_of('R1'): 0, key_of('R2'): 0, key_of('R3'): 0})
        self.assertEqual(sorted(doc['forgiven']), sorted([key_of('R1'), key_of('R1'), key_of('R2'), key_of('R3')]))
        self.assertEqual(doc['last_stop'], sorted([key_of('R1'), key_of('R2'), key_of('R3')]))
        self.assertEqual(doc['open_streak'], [])

    def test_6_kill_after_the_stop_save_pins_the_stop(self):
        """Pinning test: the stop save is one atomic write."""
        judge.STOP_AFTER_FAILURES = 1
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_failures_save(lambda doc: bool(doc['last_stop'])))
        doc = self.failures()
        self.assertEqual((doc['counts'], doc['last_stop'], doc['forgiven'], doc['open_streak']),
                         ({key_of(ADM): 0}, [key_of(ADM)], [key_of(ADM)], []))
        # The same stop again counts this failure and the one taken back before.
        self.assertEqual(self.judge()[0], 3)
        self.assertEqual(self.failures()['counts'], {key_of(ADM): 2})

    def test_7_kill_after_the_retry_reset_pins_the_reset(self):
        """Pinning test: the --retry-failed reset is saved before any call."""
        os.environ['FAKE_MODE'] = 'exit1'
        self.judge()
        self.assertEqual(self.failures()['counts'], {key_of(ADM): 1})
        before = self.calls()
        self.killed_run(kill_after_failures_save(), '--retry-failed')
        self.assertEqual(self.calls(), before)
        self.assertEqual(self.failures()['counts'], {})
        os.environ['FAKE_MODE'] = 'ok'
        self.judge()
        self.assertEqual(self.calls(), before + 1)
        self.assertEqual(self.failures()['counts'], {})

    def test_8_kill_after_the_success_save_that_ends_the_streak(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_failures_save())
        os.environ['FAKE_MODE'] = 'ok'
        old = set(self.raw_dirs())
        self.killed_run(kill_after_failures_save(lambda doc: doc['open_streak'] == []))
        self.assertEqual(self.failures()['open_streak'], [])
        [new] = set(self.raw_dirs()) - old
        self.assertTrue((new / 'stdout.json').exists())
        self.assertFalse((new / 'call-args.json').exists())
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before + 1)
        self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['judged'])

    def test_9_kill_after_the_failed_entry_pins_no_duplicate(self):
        """Pinning test: a failed entry that is already in the journal is not added again."""
        judge.TARGET_FAILURE_LIMIT = 1
        os.environ['FAKE_MODE'] = 'exit1'
        self.judge()
        original = ledger.Ledger.add

        def add(led, entry):
            original(led, entry)
            raise Killed('add')
        self.killed_run(mock.patch.object(ledger.Ledger, 'add', add))
        journal = self.ops / 'ledger' / 'admrules.journal.jsonl'
        self.assertEqual(journal.read_text().count('\n'), 1)
        self.judge()
        self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['failed'])
        self.assertEqual(journal.read_text().count('\n'), 0)


class StreakTests(ResumeEnv):
    def test_failing_targets_reach_the_limit_over_normal_runs(self):
        """Passes before and after the change: a normal end closes the streak."""
        judge.STOP_AFTER_FAILURES = 5
        judge.TARGET_FAILURE_LIMIT = 3
        self.set_targets(['R1', 'R2'])
        os.environ['FAKE_MODE'] = 'exit1'
        for _ in range(3):
            self.assertEqual(self.judge()[0], 0)
        self.assertEqual(self.failures()['counts'], {key_of('R1'): 3, key_of('R2'): 3})
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before)
        self.assertEqual(sorted(e['kind'] for e in self.canonical()['entries']), ['failed', 'failed'])

    def test_normal_end_closes_the_streak(self):
        """Runs that end at --max-calls must not carry their failures into one long streak."""
        judge.STOP_AFTER_FAILURES = 3
        judge.TARGET_FAILURE_LIMIT = 3
        self.set_targets(['R0', 'R1', 'R2', 'R3'])
        os.environ['FAKE_MODE'] = 'exit1'
        for _ in range(3):
            self.assertEqual(self.judge(max_calls=2)[0], 0)
            self.assertEqual(self.failures()['open_streak'], [])
        self.assertEqual(self.judge()[0], 0)
        self.assertEqual(self.failures()['counts'], {key_of('R0'): 3, key_of('R1'): 3, key_of('R2'): 1, key_of('R3'): 1})
        self.assertEqual(sorted(e['kind'] for e in self.canonical()['entries']), ['failed', 'failed'])

    def test_same_stop_over_a_kill_counts_the_forgiven_failures(self):
        """A kill between two stops on the same keys: the second stop is still the same stop."""
        judge.STOP_AFTER_FAILURES = 3
        self.set_targets(['R0', 'R1', 'R2'])
        os.environ['FAKE_MODE'] = 'exit1'
        self.assertEqual(self.judge()[0], 3)
        self.killed_run(kill_after_failures_save())
        self.assertEqual(self.failures()['open_streak'], [key_of('R0')])
        code, out = self.judge()
        self.assertEqual(code, 3)
        doc = self.failures()
        self.assertEqual(doc['counts'], {key_of('R0'): 3, key_of('R1'): 2, key_of('R2'): 2})
        self.assertEqual(doc['forgiven'], [])
        report = json.loads([line for line in out.splitlines() if line.startswith('{')][-1])
        self.assertEqual(report['stop_keys'], [key_of('R0'), key_of('R1'), key_of('R2')])

    def test_open_streak_belongs_to_its_policy(self):
        """Control: the failures file is per policy, so another effort does not continue the streak."""
        os.environ['FAKE_MODE'] = 'exit1'
        self.killed_run(kill_after_failures_save(), effort='default')
        self.killed_run(kill_after_failures_save(), '--replace-policy', effort='high')
        self.assertEqual(self.failures('high')['open_streak'], [key_of(ADM)])
        self.assertEqual(self.failures('default')['open_streak'], [key_of(ADM)])

    def test_malformed_failures_file_is_refused_unless_reset(self):
        os.environ['FAKE_MODE'] = 'exit1'
        self.judge()
        path = next((self.ops / 'failures').rglob('failures-admrules.json'))
        for text in ('[]', '{"counts": []}', '{"open_streak": "x"}', '{"counts": {"k": "1"}}', 'not json',
                     '{"open_streak": ["x"]}', '{"counts": {}, "forgiven": ["x"]}', 'folder'):
            if text == 'folder':
                path.unlink()
                path.mkdir()
            else:
                path.write_text(text)
            before = self.calls()
            code, out = self.judge()
            self.assertEqual(code, 2, text)
            self.assertEqual(self.calls(), before)
            self.assertIn('failures file', out)
        path.rmdir()
        path.write_text('not json')
        os.environ['FAKE_MODE'] = 'ok'
        self.assertEqual(self.judge('--retry-failed')[0], 0)
        self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['judged'])


class MalformedResponseTests(ResumeEnv):
    def test_live_responses_of_the_wrong_shape_count_as_failures(self):
        cases = ['null', f'["{MARKER}"]', '1', f'"{MARKER}"', json.dumps({'is_error': True, 'result': [MARKER]}),
                 json.dumps({'is_error': True, 'result': 5}), json.dumps({'is_error': True, 'result': {'m': MARKER}}),
                 json.dumps({'is_error': [MARKER]}), json.dumps({'is_error': MARKER})]
        judge.TARGET_FAILURE_LIMIT = len(cases) + 1
        for n, stdout in enumerate(cases, 1):
            os.environ['FAKE_STDOUT'] = stdout
            code, out = self.judge()
            self.assertEqual(code, 0, stdout)
            doc = self.failures()
            self.assertEqual(doc['counts'], {key_of(ADM): n}, stdout)
            self.assertNotIn(MARKER, json.dumps(doc, ensure_ascii=False))
            self.assertNotIn(MARKER, out)

    def test_success_with_wrong_usage_types_is_judged(self):
        ok = json.loads(self.fake_ok_stdout())
        ok.update(usage=[1], total_cost_usd='x')
        os.environ['FAKE_STDOUT'] = json.dumps(ok, ensure_ascii=False)
        self.assertEqual(self.judge()[0], 0)
        e = self.canonical()['entries'][0]
        self.assertEqual(e['kind'], 'judged')
        self.assertIsNone(e['usage']['total_cost_usd'])

    def fake_ok_stdout(self):
        os.environ.pop('FAKE_STDOUT', None)
        self.judge()
        out = (self.raw_dirs()[-1] / 'stdout.json').read_text()
        shutil.rmtree(self.ops)
        return out

    def test_raw_folders_of_the_wrong_shape_are_not_restored(self):
        bad_stdout = ['null', '[]']
        bad_args = ['null', '[]', 'drop judged_at', 'parser 5', 'seconds true']
        for case in bad_stdout + bad_args:
            if self.ops.exists():
                shutil.rmtree(self.ops)
            self.judge()
            [d] = self.raw_dirs()
            shutil.rmtree(self.ops / 'ledger')
            if case in bad_stdout:
                (d / 'stdout.json').write_text(case)
            else:
                args = json.loads((d / 'call-args.json').read_text())
                if case == 'drop judged_at':
                    del args['judged_at']
                elif case == 'parser 5':
                    args['parser'] = 5
                elif case == 'seconds true':
                    args['seconds'] = True
                else:
                    args = json.loads(case)
                (d / 'call-args.json').write_text(json.dumps(args))
            before = self.calls()
            self.assertEqual(self.judge()[0], 0, case)
            self.assertEqual(self.calls(), before + 1, case)
            self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['judged'], case)

    def test_control_good_raw_folder_is_restored(self):
        self.judge()
        shutil.rmtree(self.ops / 'ledger')
        before = self.calls()
        self.judge()
        self.assertEqual(self.calls(), before)
        self.assertEqual([e['kind'] for e in self.canonical()['entries']], ['judged'])


class GoldRunResumeTests(ResumeEnv):
    def setUp(self):
        super().setUp()
        self.out = self.tmp / 'gold'
        self.spec = self.tmp / 'spec.json'
        self.spec.write_text(json.dumps({'cases': [{'dataset': 'admrules', 'revision': ADM}]}), encoding='utf-8')
        self.index = self.tmp / 'index.tsv'
        self.index.write_text('dataset\tidentity\tserial\tprom\tcls\tp\n', encoding='utf-8')
        self.judged = []
        patches = [mock.patch.object(gold_run, 'CACHE', self.cache),
                   mock.patch.object(gold_run, 'CALL_LOG', self.tmp / 'gold-calls.log'),
                   mock.patch.object(gold_run.judge, 'judge_file', self.fake_judge_file),
                   mock.patch.object(gold_run.judge, 'refuse_paid_key', lambda: None)]
        for p in patches:
            p.start()
            self.addCleanup(p.stop)

    def fake_judge_file(self, dataset, source, model, effort, next_promulgation, out):
        meta, _ = source_text.read_source(source, dataset)
        out = Path(out)
        out.mkdir(parents=True, exist_ok=False)
        entry = {'key': {'dataset': dataset, 'source_sha256': meta['source_sha256']}, 'judgment': {'outcome': 'x'},
                 'call': {'exit': 0, 'is_error': False}, 'prompt_version': judge.current_prompt()[2]}
        (out / 'entry.json').write_text(json.dumps(entry), encoding='utf-8')
        self.judged.append(meta['source_sha256'])
        return entry

    def run_gold(self):
        with contextlib.redirect_stdout(io.StringIO()):
            return gold_run.run(['m1'], str(self.index), str(self.out), 100, str(self.spec))

    def case_dir(self):
        return self.out / 'm1' / f'admrules-{ADM}'

    def test_control_same_source_is_reused(self):
        self.run_gold()
        self.run_gold()
        self.assertEqual(len(self.judged), 1)

    def test_changed_source_is_judged_again_and_the_old_result_is_kept(self):
        self.run_gold()
        source = self.cache / 'admrule' / f'{ADM}.xml'
        source.write_bytes(source.read_bytes() + b'\n')
        self.run_gold()
        self.assertEqual(len(self.judged), 2)
        self.assertNotEqual(self.judged[0], self.judged[1])
        kept = json.loads((self.case_dir().parent / f'admrules-{ADM}.abandoned' / '0' / 'entry.json').read_text())
        self.assertEqual(kept['key']['source_sha256'], self.judged[0])

    def test_score_requires_the_same_source_bytes_and_preserves_old_reports(self):
        self.run_gold()
        with contextlib.redirect_stdout(io.StringIO()):
            gold_run.score(self.out)
        reports = {name: (self.out / name).read_bytes() for name in ('score.json', 'score.md')}
        source = self.cache / 'admrule' / f'{ADM}.xml'
        source.write_bytes(source.read_bytes() + b'\n')
        with self.assertRaisesRegex(ValueError, 'source digest differs'), contextlib.redirect_stdout(io.StringIO()):
            gold_run.score(self.out)
        self.assertEqual({name: (self.out / name).read_bytes() for name in reports}, reports)

    def test_unreadable_entries_are_judged_again_and_kept(self):
        self.run_gold()
        for n, text in enumerate(('{"key":', 'null', '[]', '{"call": [1], "judgment": {"a": 1}}')):
            (self.case_dir() / 'entry.json').write_text(text)
            self.run_gold()
            self.assertEqual(len(self.judged), n + 2, text)
            kept = self.case_dir().parent / f'admrules-{ADM}.abandoned' / str(n) / 'entry.json'
            self.assertEqual(kept.read_text(), text)


if __name__ == '__main__':
    unittest.main()
