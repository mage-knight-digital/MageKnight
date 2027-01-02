"""Offline self-tests. Run with python3 -B scripts/mage-knight-audit/test_runner.py."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from urllib.parse import unquote, urlparse

import audit
from checks import compare, parse_tests, parse_walks


class RunnerTests(unittest.TestCase):
    red = """test payment ... FAILED
thread 'payment' (42) panicked at tests/audit_mana.rs:19:4:
assertion failed: payment.is_some()
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s"""
    walk = """EXPECTED 1
SETUP scenario 7 n=1 artifacts=0
DONE scenario 7 38 90 0 end n=1 round=4 3 38 2
"""

    def case(self, trace):
        return dict(parse_tests(trace, 101)['payment'], source='fixture')

    def test_panic_signature_tracks_failure_reason(self):
        original = self.case(self.red)
        self.assertEqual(compare(self.case(self.red.replace('(42)', '(332)')), original), 'known failure')
        self.assertEqual(compare(self.case(self.red.replace('is_some','is_none')), original), 'changed failure')
        self.assertEqual(compare(dict(original, source='edit'), original), 'changed failure')

    def test_transitions(self):
        red = self.case(self.red)
        green = dict(outcome='ok', source=red['source'])
        self.assertEqual(compare(red, green), 'regression candidate')
        self.assertEqual(compare(green, red), 'went green')
        self.assertEqual(compare(red, None), 'unclassified failure')

    def test_edited_experiment_cannot_establish_a_fix(self):
        old = self.case(self.red)
        self.assertEqual(compare(dict(outcome='ok', source='different'), old), 'changed probe')

    def test_multiline_diagnostic_changes_the_failure_signature(self):
        log = self.red.replace('assertion failed: payment.is_some()', 'mismatch:\nactual=1\nexpected=2')
        prior = self.case(log)
        self.assertEqual(compare(self.case(log.replace('actual=1', 'actual=3')), prior), 'changed failure')
        for marker in ('note: run with `RUST_BACKTRACE=1`', '---- other stdout ----', 'failures:'):
            other = log.replace('test result:', marker + '\nunrelated output\ntest result:')
            self.assertEqual(compare(self.case(other), prior), 'known failure')

    def test_no_false_pass(self):
        for text, code in [('error[E0063]: missing field', 101), ('running 0 tests', 0),
                           (self.red, 0), (self.red.replace('1 failed','2 failed'), 101)]:
            with self.assertRaises(ValueError):
                parse_tests(text, code)

    def test_sweep_requires_matching_seed_and_complete_run(self):
        self.assertEqual(parse_walks(self.walk, 0, ('scenario','7'))['probes'], 90)
        with self.assertRaises(ValueError):
            parse_walks(self.walk, 0, ('scenario','8'))
        with self.assertRaises(ValueError):
            parse_walks(self.walk.replace('EXPECTED 1','EXPECTED 2'), 0)
        with self.assertRaises(ValueError):
            parse_walks(self.walk + self.walk, 0)

    def test_alerts_count_even_if_process_succeeded(self):
        for kind in ('DUP', 'REVEAL', 'RESULT', 'STUCK', 'SCORE', 'ERROR'):
            self.assertEqual(parse_walks(self.walk + kind + ' scenario 7', 0)['alerts'], 1)


class HandoffTests(unittest.TestCase):
    baseline = '20270101T151005Z-2f4979cc-lwuzthjj'
    example = '20270101T045933Z-2f4979cc-05vv0l7c'

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.kit = self.root / 'kit copy'
        self.local = self.root / 'scratch'
        (self.kit / 'assets').mkdir(parents=True)
        for file in ('audit.py', 'checks.py', 'coverage_view.py', 'verification.py', 'assets/topics.json'):
            shutil.copyfile(audit.KIT / file, self.kit / file)
        # Pin the initial two runs so future handoffs can change the real rotation.
        for folder in (self.baseline, self.example):
            shutil.copytree(audit.SHARED / folder, self.kit / 'history' / folder)

    def cli(self, *args, code=0):
        result = subprocess.run([sys.executable, self.kit / 'audit.py', *args],
                                cwd=self.root, capture_output=True, text=True)
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        return result.stderr if code == 2 else result.stdout

    def experiment(self):
        folder = self.local / (self.example[:-8] + 'newprobe')
        folder.mkdir(parents=True)
        for name in ('run.json', 'audit_experiment.rs'):
            shutil.copyfile(audit.SHARED / self.example / name, folder / name)
        note = json.loads((audit.SHARED / self.example / 'review.json').read_text())
        del note['recorded'], note['commit']
        note['topic'] = 'nested-choice'
        audit.write(folder / 'case.json', note)
        (folder / 'experiment.log').write_text('Local only')
        return folder

    def test_repository_evidence(self):
        audit.verify_sources(audit.PROBES, audit.BASE, audit.BASE['tests'])
        for path in audit.SHARED.glob('*/review.json'):
            note = json.loads(path.read_text())
            run = json.loads(path.with_name('run.json').read_text())
            audit.validate(note, run)
            self.assertEqual(note['commit'], run['commit'])
            experiments = [key for key in run['tests'] if key.startswith('experiment::')]
            audit.verify_sources(path.parent, run, experiments)
            if path.with_name('verification.json').exists():
                audit.review_findings(path, None, False)

    def test_fresh_checkout_and_report_links(self):
        result = self.cli('next', '--history', self.local)
        self.assertIn('Last review: conservation', result)
        self.assertIn('Next investigation: nested-choice', result)
        self.assertFalse(self.local.exists())
        self.cli('status', '--history', self.local)
        report = (self.local / 'coverage.html').read_text()
        self.assertIn(audit.TOPICS['nested-choice']['question'], report)
        links = re.findall(r'href="([^"]+)"', report)
        self.assertGreaterEqual(len(links), 5)
        for url in links:
            self.assertTrue((self.local / unquote(urlparse(url).path)).is_file(), url)

    def test_record_then_share_once_across_checkouts(self):
        folder = self.experiment()
        self.assertIn('Next investigation: nested-choice', self.cli('next', '--history', self.local))
        self.cli('record', folder / 'case.json')
        self.cli('record', folder / 'case.json', code=2)
        self.assertIn('Next investigation: combat-order', self.cli('next', '--history', self.local))
        self.cli('share', folder / 'review.json')
        self.cli('share', folder / 'review.json', code=2)
        shared = self.kit / 'history' / folder.name
        self.assertEqual({p.name for p in shared.iterdir()}, {'review.json', 'run.json', 'audit_experiment.rs'})
        for history in (self.local, self.root / 'empty'):
            result = self.cli('next', '--history', history)
            self.assertIn("'nested-choice': 1", result)
            self.assertIn('Next investigation: combat-order', result)

    def test_reject_changed_source_or_wrong_disposition(self):
        folder = self.experiment()
        case = folder / 'case.json'
        note = json.loads(case.read_text())
        audit.write(case, dict(note, disposition='candidate'))
        self.assertIn('failing check', self.cli('record', case, code=2))
        audit.write(case, note)
        self.cli('record', case)
        (folder / 'audit_experiment.rs').write_text('changed')
        self.assertIn('source changed', self.cli('share', folder / 'review.json', code=2))
        self.assertFalse((self.kit / 'history' / folder.name).exists())

    def test_multiple_failures_start_pending_and_can_share_a_cause(self):
        folder = self.candidate()
        review = folder / 'review.json'
        form = json.loads(self.cli('verify', review, '--template'))
        self.assertEqual(len(form['findings']), 2)
        self.assertIn('PENDING', self.cli('verify', review, code=1))
        first, second = form['findings']
        first['checks'].extend(second['checks'])
        form['findings'] = [first]
        audit.write(folder / 'verification.json', form)
        self.assertIn('PENDING', self.cli('verify', review, code=1))
        self.cli('share', review)
        self.assertEqual(json.loads((self.kit / 'history' / folder.name / 'verification.json').read_text()), form)
        self.cli('status', '--history', self.local)
        self.assertIn('verification.json', (self.local / 'coverage.html').read_text())

    def test_verification_queue_groups_once_and_keeps_rotation(self):
        self.assertIn('No failing reviews', self.cli('verify', '--history', self.local))
        folder = self.candidate()
        self.cli('share', folder / 'review.json')
        before = self.cli('next', '--history', self.local)
        queue = self.cli('verify', '--history', self.local, code=1)
        self.assertIn('Review groups: 2 PENDING', queue)
        self.assertIn(str(self.kit / 'history' / folder.name / 'review.json'), queue)
        self.assertEqual(self.cli('next', '--history', self.local), before)
        self.assertFalse((folder / 'verification.json').exists())
        self.cli('verify', '--template', code=2)

    def test_verifying_existing_issue_never_suggests_a_new_one(self):
        folder = self.candidate()
        review = folder / 'review.json'
        note = dict(json.loads(review.read_text()), disposition='existing')
        audit.write(review, note)
        form = json.loads(self.cli('verify', review, '--template'))
        form['tracker'] = {key: 'checked' for key in form['tracker']}
        form['tracker'].update(complete=True, checked_on='2027-01-02')
        first, second = form['findings']
        first.update(independent_reviewer='reviewer B', claim='count mismatch', rule='printed rule',
                     counterevidence='checked exception', replay='seed 3', verdict='confirmed',
                     setup='from_setup', controls=note['checks'][:1], root_cause_search='checked history')
        second.update(issue=20)
        audit.write(folder / 'verification.json', form)
        result = self.cli('verify', review, code=1)
        self.assertIn('PENDING — #20', result)
        self.assertIn('HOLD', result)
        self.assertNotIn('READY', result)

    def test_verification_requires_evidence_for_each_claim(self):
        review = self.candidate() / 'review.json'
        original = review.read_bytes()
        form = json.loads(self.cli('verify', review, '--template'))
        first, second = form['findings']
        control = json.loads(original)['checks'][0]
        first.update(independent_reviewer='another reviewer', claim='count mismatch', rule='printed rule',
                     counterevidence='checked exception', replay='seed 3', verdict='confirmed',
                     setup='legal_trace', controls=[control])
        second.update(first, checks=second['checks'], controls=[], setup='injected',
                      verdict='rejected', claim='invalid fixture')
        path = self.root / 'separate review.json'

        def check(code, record=form):
            audit.write(path, record)
            return self.cli('verify', review, '--file', path, code=code)

        self.assertIn('HOLD', check(1))
        self.assertIn('REJECTED', check(1))
        for change in (dict(setup='injected'), dict(setup='unknown'), dict(controls=[]),
                       dict(controls=first['checks']), dict(independent_reviewer=''), dict(rule=' '),
                       dict(counterevidence=''), dict(replay=''), dict(issue=True), dict(verdict='duplicate')):
            with self.subTest(change=change):
                check(2, dict(form, findings=[dict(first, **change), second]))
        form['tracker']['complete'] = True
        self.assertIn('tracker source', check(2))
        form['tracker'].update(checked_on='2027-01-02', issues_and_comments='all pages',
                               projects_and_subissues='checked', pull_requests_and_closed_bugs='checked')
        self.assertIn('HOLD', check(1))
        first['root_cause_search'] = 'searched counting, no match'
        self.assertIn('READY FOR ISSUE REVIEW', check(0))
        first['issue'] = 7
        self.assertIn('ALREADY FILED', check(0))
        first['verdict'] = 'duplicate'
        self.assertIn('DUPLICATE — #7', check(0))
        second['verdict'] = 'ambiguous'
        self.assertIn('AMBIGUOUS', check(1))
        self.assertEqual(review.read_bytes(), original)
        self.assertFalse(review.with_name('verification.json').exists())

    def test_reject_missing_repeated_or_unrelated_verification(self):
        review = self.candidate() / 'review.json'
        form = json.loads(self.cli('verify', review, '--template'))
        first, second = form['findings']
        for change in (dict(commit='wrong'), dict(evidence_sha256='wrong'), dict(findings=[first]),
                       dict(findings=[first, first]), dict(findings=[first, dict(second, checks=None)])):
            with self.subTest(change=change):
                audit.write(review.with_name('verification.json'), dict(form, **change))
                self.cli('verify', review, code=2)
                self.cli('share', review, code=2)
        self.assertFalse((self.kit / 'history' / review.parent.name).exists())
        review.with_name('audit_experiment.rs').write_text('different experiment')
        self.assertIn('source changed', self.cli('verify', review, '--template', code=2))

    def test_malformed_review_identifies_the_bad_file(self):
        review = self.candidate() / 'review.json'
        review.write_text('[]')
        self.assertIn(str(review), self.cli('verify', review, code=2))

    def candidate(self):
        folder = self.experiment()
        note = json.loads((folder / 'case.json').read_text())
        run = json.loads((folder / 'run.json').read_text())
        control = note['checks'][0]
        for name in ('experiment::first', 'experiment::second'):
            run['tests'][name] = dict(run['tests'][control], outcome='FAILED', status='unclassified failure')
            note['checks'].append(name)
        run.update(counts={'passing': 1, 'unclassified failure': 2}, exit=1)
        audit.write(folder / 'run.json', run)
        audit.write(folder / 'case.json', dict(note, disposition='candidate'))
        self.cli('record', folder / 'case.json')
        return folder

    def test_cannot_write_local_output_inside_kit(self):
        self.cli('status', '--history', self.kit / 'history', code=2)
        self.assertFalse((self.kit / 'history' / 'coverage.html').exists())
        self.cli('record', self.kit / 'history' / self.example / 'review.json', code=2)

    def test_interrupted_record_can_be_retried(self):
        folder = self.experiment()
        case = folder / 'case.json'
        with patch('audit.json.dump', side_effect=OSError('disk full')):
            with self.assertRaisesRegex(OSError, 'disk full'):
                audit.record(case)
        self.assertFalse((folder / 'review.json').exists())
        self.cli('record', case)

    def test_truncated_local_record_does_not_hide_shared_reviews(self):
        folder = self.experiment()
        (folder / 'review.json').write_text('{')
        result = subprocess.run([sys.executable, self.kit / 'audit.py', 'next', '--history', self.local],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('review.json', result.stderr)
        self.assertIn('Last review: conservation', result.stdout)
        self.cli('status', '--history', self.local)
        self.assertIn('Invalid evidence', self.cli('verify', '--history', self.local, code=2))

    def test_share_requires_the_same_bundled_probe(self):
        folder = self.experiment()
        run = json.loads((folder / 'run.json').read_text())
        key = next(k for k in audit.BASE['tests'] if k.startswith('conservation::'))
        run['tests'][key] = audit.BASE['tests'][key]
        run['domains'].append('conservation')
        audit.write(folder / 'run.json', run)
        name = 'audit_conservation.rs'
        shutil.copyfile(audit.PROBES / name, folder / name)
        self.cli('record', folder / 'case.json')
        bundled = self.kit / 'assets' / 'probes' / name
        bundled.parent.mkdir()
        bundled.write_text('different suite')
        self.assertIn('source changed', self.cli('share', folder / 'review.json', code=2))
        shutil.copyfile(audit.PROBES / name, bundled)
        self.cli('share', folder / 'review.json')


if __name__ == '__main__':
    unittest.main()
