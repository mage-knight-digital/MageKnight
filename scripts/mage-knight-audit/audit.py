#!/usr/bin/env python3
"""Audit committed Mage Knight Rust revisions and hand off reviewed experiments."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from checks import compare, digest, parse_tests, parse_walks
from verification import assess, worksheet

KIT = Path(__file__).resolve().parent
ASSETS = KIT / 'assets'
DOMAINS = ('combat', 'conservation', 'effects', 'features', 'multiplayer', 'progression')
PROBES = ASSETS / 'probes'
SHARED = KIT / 'history'
BASE = json.loads((SHARED / '20270101T151005Z-2f4979cc-lwuzthjj/run.json').read_text(encoding='utf-8'))
TOPICS = json.loads((ASSETS / 'topics.json').read_text(encoding='utf-8'))
CHECKOUT = next((p for p in KIT.parents if (p / '.git').exists()), KIT)


def local_history():
    # Each checkout has its own scratch runs. Only reviewed handoffs travel in Git.
    return Path(tempfile.gettempdir()) / ('mk-audit-' + digest(os.fsencode(KIT))[:12])


def require_external(path):
    if path.is_relative_to(CHECKOUT):
        raise ValueError('Keep local output outside the checkout. Use share for a reviewed handoff.')


def git(repo, *args):
    return subprocess.check_output(['git', '--no-optional-locks', '-C', str(repo), *args], text=True).strip()


def write(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')


def cargo(work, out, name, *args):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / 'target'), CARGO_BUILD_BUILD_DIR=str(work / 'build'),
               CARGO_PROFILE_TEST_DEBUG='0', CARGO_PROFILE_DEV_DEBUG='0', RUSTC_WRAPPER='',
               CARGO_TERM_COLOR='never', RUST_BACKTRACE='0')
    env.pop('DETAIL', None)
    log = out / (name + '.log')
    cmd = ['cargo', args[0], '--locked', '--offline', *args[1:]]
    print(' '.join(cmd), flush=True)
    with log.open('w') as f:
        p = subprocess.run(cmd, cwd=work / 'packages/engine-rs', env=env, stdout=f, stderr=subprocess.STDOUT)
    return log.read_text(encoding='utf-8', errors='replace'), p.returncode


def install(work, package, kind, path):
    root = work / 'packages/engine-rs/crates' / package
    dest = root / kind / path.name
    if not root.is_dir() or dest.exists() or root.resolve() not in dest.resolve().parents:
        raise ValueError('Missing crate or unsafe probe destination ' + str(dest))
    dest.parent.mkdir(exist_ok=True)
    shutil.copyfile(path, dest)


def suite(work, out, domain, reference):
    source = out / ('audit_' + domain + '.rs')
    package = 'mk-features' if domain == 'features' else 'mk-engine'
    install(work, package, 'tests', source)
    log, code = cargo(work, out, domain, 'test', '-p', package, '--test', source.stem,
                      '--', '--test-threads=1', '--show-output')
    cases = parse_tests(log, code)
    found = {}
    for name, case in cases.items():
        key = domain + '::' + name
        case['source'] = digest(source.read_bytes())
        case['status'] = compare(case, reference.get(key))
        found[key] = case
    return found


def mutate(work, out, tests):
    # A mutant is only killed by an assertion in the controlled property test.
    if tests.get('combat::elemental_properties', {}).get('outcome') != 'ok':
        raise ValueError('Mutation requires a passing original elemental_properties test.')
    path = work / 'packages/engine-rs/crates/mk-engine/src/combat_resolution.rs'
    original = path.read_text(encoding='utf-8')
    changes = {'attack': 'fn effective_attack_against_group(', 'block': 'pub fn calculate_effective_pvp_block('}
    old = 'efficient + inefficient / 2'
    result = {}
    for name, start in changes.items():
        if original.count(start) != 1:
            raise ValueError('Mutation function changed. Inspect ' + start)
        pos = original.index(start)
        stop = original.index('\n}', pos)
        body = original[pos:stop]
        if body.count(old) != 1:
            raise ValueError('Mutation site changed. Inspect ' + start)
        replacement = body.replace(old, 'efficient + inefficient.div_ceil(2)')
        try:
            path.write_text(original[:pos] + replacement + original[stop:], encoding='utf-8')
            log, code = cargo(work, out, 'mutant-' + name, 'test', '-p', 'mk-engine',
                              '--test', 'audit_combat', '--', '--exact', 'elemental_properties', '--show-output')
            state = parse_tests(log, code)['elemental_properties']['outcome']
            if state == 'ok':
                result[name] = 'survived'
            elif 'audit_combat.rs:' in log and 'assertion ' in log:
                result[name] = 'caught'
            else:
                raise ValueError('Unrelated panic in mutant ' + name)
        finally:
            path.write_text(original, encoding='utf-8')
    log, code = cargo(work, out, 'restored', 'test', '-p', 'mk-engine', '--test', 'audit_combat',
                      '--', '--exact', 'elemental_properties', '--show-output')
    if parse_tests(log, code)['elemental_properties']['outcome'] != 'ok':
        raise ValueError('Restored control failed.')
    return result


def walk(work, out, arg):
    path = out / 'audit_sweep.rs'
    install(work, 'mk-engine', 'examples', path)
    wanted = None
    more = []
    if arg != 'all':
        scenario, seed = arg.rsplit(':', 1)
        if not scenario or not 0 <= int(seed) <= 4294965261:
            raise ValueError('Supply SCENARIO:SEED or all.')
        wanted = (scenario, str(int(seed)))
        more = ['--', *wanted]
    log, code = cargo(work, out, 'sweep', 'run', '-p', 'mk-engine', '--example', 'audit_sweep', *more)
    return parse_walks(log, code, wanted)


def summary(out, run):
    counts = Counter(item['status'] for item in run['tests'].values())
    run['counts'] = dict(counts)
    status = 2 if run['errors'] else int(any(k not in ('passing', 'known failure') for k in counts)
                                        or 'survived' in run['mutations'].values()
                                        or run.get('sweep', {}).get('alerts', 0) > 0
                                        or run.get('sweep', {}).get('errors', 0) > 0)
    run['exit'] = status
    write(out / 'run.json', run)
    if not (out / 'case.json').exists():
        write(out / 'case.json', {key: [] if key == 'checks' else '' for key in (
            'topic','disposition','checks','rule','expected','observed','reachability',
            'countercheck','tracker','next_question')})
    title = ['No change flagged', 'Review changes', 'Incomplete run'][status]
    lines = ['# ' + title, '', 'Commit ' + run['commit'], 'Compared with ' + run['compared_with'],
             '', 'Known failures still require attention. A changed result needs human or agent review.', '']
    for e in run['errors']:
        lines.append('- Incomplete — ' + e)
    for key, count in counts.items():
        lines.append(f'- {key.capitalize()} — {count}')
    for trial, result in run['mutations'].items():
        lines.append(f'- {trial} rounding mutation {result}')
    if 'sweep' in run:
        lines.extend(['', '## Walks', '', '    ' + json.dumps(run['sweep'])])
    lines.extend(['', '## Check details', '', '| Check | Outcome | Comparison |','|---|---|---|'])
    for key, test in sorted(run['tests'].items()):
        domain = key.split('::')[0]
        lines.append(f"| [{key}]({domain}.log) | {test['outcome']} | {test['status']} |")
    (out / 'summary.md').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    print(title, dict(counts), run['mutations'], run.get('sweep', {}))
    print('See', out / 'summary.md')
    for err in run['errors']:
        print(err, file=sys.stderr)
    return status


def execute(a):
    repo = Path(git(a.repo, 'rev-parse', '--show-toplevel')).resolve()
    rev = git(repo, 'rev-parse', '--verify', '--end-of-options', a.rev + '^{commit}')
    if a.history.is_relative_to(repo):
        raise ValueError('Keep history outside the input worktree.')
    if a.extra and not a.extra.is_file():
        raise ValueError('Missing extra Rust test source.')
    if a.domain == 'experiment' and not a.extra:
        raise ValueError('An experiment requires --extra.')
    if a.mutate and a.domain not in ('all', 'combat'):
        raise ValueError('Mutation requires combat or all.')
    before = git(repo, 'status', '--porcelain=v1')
    ref = dict(BASE['tests'])
    base_id = BASE['commit']
    if a.against:
        prior = json.loads(a.against.read_text(encoding='utf-8'))
        if prior.get('errors') or 'tests' not in prior:
            raise ValueError('Incomplete reference run.')
        ref.update(prior['tests'])
        base_id = prior['commit'] + ' (bundled reference for other tests)'
    a.history.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')
    out = Path(tempfile.mkdtemp(dir=a.history, prefix=stamp + '-' + rev[:8] + '-'))
    print('Run directory', out, flush=True)
    domains = list(DOMAINS) if a.domain == 'all' else [a.domain]
    if a.extra and 'experiment' not in domains:
        domains.append('experiment')
    run = dict(commit=rev, compared_with=base_id, started=stamp, tests={}, errors=[],
               domains=domains, mutations={}, dirty_at_start=bool(before), sweep_requested=a.sweep,
               cargo=subprocess.check_output(['cargo','--version'], text=True).strip(),
               rustc=subprocess.check_output(['rustc','--version'], text=True).strip())
    if before:
        print('Using the committed tree only. Local edits are excluded.')
    try:
        with tempfile.TemporaryDirectory(prefix='mk-audit-build-', dir=out) as td:
            work = Path(td)
            archive = work / 'engine.tar'
            subprocess.run(['git', '-C', str(repo), 'archive', '--output', str(archive),
                            rev, 'packages/engine-rs'], check=True)
            subprocess.run(['tar', '-xf', str(archive), '-C', str(work)], check=True)
            for domain in domains:
                case = 'audit_' + domain + '.rs'
                shutil.copyfile(a.extra if domain == 'experiment' else PROBES / case, out / case)
                try:
                    found = suite(work, out, domain, ref)
                    run['tests'].update(found)
                    missing = {k for k in ref if k.startswith(domain+'::')} - set(found)
                    if missing:
                        run['errors'].append('Missing checks ' + ', '.join(sorted(missing)))
                except (ValueError, KeyError) as exc:
                    run['errors'].append(f'{domain}.log — {exc}')
            if a.sweep:
                shutil.copyfile(PROBES / 'audit_sweep.rs', out / 'audit_sweep.rs')
                try:
                    run['sweep'] = walk(work, out, a.sweep)
                except (ValueError, KeyError, IndexError) as exc:
                    run['errors'].append('sweep.log — ' + str(exc))
            if a.mutate:
                run['mutations'] = mutate(work, out, run['tests'])
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as exc:
        run['errors'].append(str(exc))
    run['worktree_status_unchanged'] = before == git(repo, 'status', '--porcelain=v1')
    if not run['worktree_status_unchanged']:
        run['errors'].append('Input checkout status changed during run. Inspect external edits.')
    return summary(out, run)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    sub = cli.add_subparsers(dest='action', required=True)
    runner = sub.add_parser('run', help='Run probes in a disposable git archive')
    runner.add_argument('--repo', type=Path, default=Path.cwd())
    runner.add_argument('--rev', default='HEAD')
    runner.add_argument('--domain', choices=['all', *DOMAINS, 'experiment'], default='all')
    runner.add_argument('--extra', type=Path, help='Trusted, standalone mk-engine integration test file')
    runner.add_argument('--against', type=Path, help='Prior run.json as a comparison point')
    runner.add_argument('--sweep', metavar='SCENARIO:SEED|all')
    runner.add_argument('--mutate', action='store_true', help='Check two rounding mutants in scratch only')
    nxt = sub.add_parser('next', help='Choose a least recently investigated interaction')
    sub.add_parser('record', help='Record an experiment and its next question').add_argument('case', type=Path)
    verifier = sub.add_parser('verify', help='Check a separate assessment of each suspected defect')
    verifier.add_argument('review', nargs='?', type=Path, help='Original review.json. Omit to list all findings.')
    options = verifier.add_mutually_exclusive_group()
    options.add_argument('--template', action='store_true', help='Print a blank JSON worksheet')
    options.add_argument('--file', type=Path, help='Read this worksheet instead of the adjacent verification.json')
    sub.add_parser('share', help='Copy a reviewed handoff into repository history').add_argument('review', type=Path)
    status = sub.add_parser('status', help='Render the investigation ledger in coverage.html')
    for command in (runner, nxt, status, verifier):
        command.add_argument('--history', type=Path, help='Local runs outside the checkout (default: per-checkout temp folder)')
    a = cli.parse_args()
    if a.action == 'record':
        return record(a.case.resolve())
    if a.action == 'verify' and a.review:
        if a.history:
            cli.error('Use a specific review or --history, not both.')
        return verify([a.review.resolve()], a.file, a.template)
    if a.action == 'share':
        return share(a.review.resolve())
    a.history = (a.history or local_history()).expanduser().resolve()
    if a.action == 'run':
        require_external(a.history)
        return execute(a)
    runs, reviews, pick = ledger(a.history, strict=a.action == 'verify')
    if a.action == 'verify':
        if a.template or a.file:
            cli.error('Supply review.json with --template or --file.')
        return verify([file for _, note, file in reviews if note['disposition'] != 'no mismatch'])
    if a.action == 'status':
        from coverage_view import render
        require_external(a.history)
        a.history.mkdir(parents=True, exist_ok=True)
        return render(a.history, TOPICS, runs, reviews, pick)
    return recommend(reviews, pick)


def read_entry(path, strict=False):
    try:
        entry = json.loads(path.read_text(encoding='utf-8'))
        if not isinstance(entry, dict):
            raise ValueError('Expected a JSON object.')
        return entry
    except ValueError as exc:
        if strict or path.is_relative_to(SHARED):
            raise ValueError(f'Invalid evidence in {path} — {exc}') from exc
        print(f'Skipping unreadable local evidence in {path} — {exc}', file=sys.stderr)
        return None


def ledger(history, strict=False):
    # A local run and its shared copy have the same directory name. Prefer the
    # version in Git even if the local review was later edited or removed.
    files = {p.parent.name: p for root in (history, SHARED) for p in root.glob('*/run.json')}
    runs = []
    reviews = []
    for key in sorted(files, reverse=True):
        path = files[key]
        run = read_entry(path, strict)
        if run is None:
            continue
        runs.append((path.parent, run))
        file = path.with_name('review.json')
        if not file.is_file():
            continue
        note = read_entry(file, strict)
        if strict:
            validate(note, run)
        if note is not None and note['topic'] in TOPICS:
            reviews.append((note['recorded'], note, file))
    reviews.sort(key=lambda item: item[0])
    seen = Counter(item[1]['topic'] for item in reviews)
    last = {note['topic']: timestamp for timestamp, note, _ in reviews}
    pick = min(TOPICS, key=lambda key: (seen[key], last.get(key, '')))
    return runs, reviews, pick


def recommend(reviews, pick):
    if reviews:
        _, last, file = reviews[-1]
        print('Last review:', last['topic'], '—', last['disposition'], 'at', last['commit'][:9])
        print(last['observed'])
        print('Follow-up:', last['next_question'])
        print('Evidence:', file)
        print()
    print('Next investigation:', pick)
    for name, text in TOPICS[pick].items():
        print(name, '—', text)
    print('Recorded investigations:', dict(Counter(note['topic'] for _, note, _ in reviews)))
    if any(note['disposition'] in ('candidate', 'ambiguous') for _, note, _ in reviews):
        print('Before filing issues, review the findings independently. List them with audit.py verify.')
    for _, note, file in reviews[:-1]:
        if note['topic'] == pick or note['disposition'] in ('candidate', 'ambiguous'):
            print(file, note['disposition'], note['next_question'])
    return 0


def validate(note, run):
    if run['errors'] or note['topic'] not in TOPICS:
        raise ValueError('Choose a valid topic and a complete run.')
    if note['disposition'] not in ('candidate', 'existing', 'ambiguous', 'no mismatch'):
        raise ValueError('Choose candidate, existing, ambiguous or no mismatch.')
    fields = ('rule','expected','observed','reachability','countercheck','tracker','next_question')
    if not all(isinstance(note.get(k), str) and note[k].strip() for k in fields):
        raise ValueError('Fill the evidence fields, including tracker limitations.')
    tests = note.get('checks')
    if not isinstance(tests, list) or not tests or any(not isinstance(t, str) or t not in run['tests'] for t in tests):
        raise ValueError('Use exact check names from this run.')
    if len(tests) != len(set(tests)):
        raise ValueError('Cite each check only once.')
    outcomes = {run['tests'][t]['outcome'] for t in tests}
    if note['disposition'] == 'no mismatch' and outcomes != {'ok'}:
        raise ValueError('A no-mismatch record cannot cite a failing check.')
    if note['disposition'] in ('candidate','existing') and 'FAILED' not in outcomes:
        raise ValueError('A demonstrated mismatch requires a failing check.')


def verify_sources(out, run, checks):
    for key in checks:
        domain = key.split('::', 1)[0]
        if domain not in (*DOMAINS, 'experiment'):
            raise ValueError('Unknown test domain ' + domain)
        source = out / ('audit_' + domain + '.rs')
        if digest(source.read_bytes()) != run['tests'][key]['source']:
            raise ValueError('Test source changed after the run. Run it again.')


def record(case):
    require_external(case)
    note = json.loads(case.read_text(encoding='utf-8'))
    out = case.parent
    run = json.loads((out / 'run.json').read_text(encoding='utf-8'))
    validate(note, run)
    verify_sources(out, run, note['checks'])
    note.update(commit=run['commit'], recorded=datetime.now(timezone.utc).isoformat())
    # A failed write must leave the review retryable. Linking the finished
    # file makes publication atomic and still refuses concurrent overwrites.
    with tempfile.NamedTemporaryFile(mode='w', dir=out, encoding='utf-8') as f:
        json.dump(note, f, indent=2)
        f.write('\n')
        f.flush()
        os.link(f.name, out / 'review.json')
    print('Recorded', out / 'review.json')
    if note['disposition'] in ('candidate', 'ambiguous'):
        print('Discovery only. Check each finding independently before filing an issue.')
    return 0


def load_review(review):
    out = review.parent
    if review.name != 'review.json':
        raise ValueError('Pass the review.json produced by record.')
    note = read_entry(review, strict=True)
    run = read_entry(out / 'run.json', strict=True)
    validate(note, run)
    prefix = run['started'] + '-' + run['commit'][:8] + '-'
    if not out.name.startswith(prefix) or note['commit'] != run['commit'] or not note['recorded']:
        raise ValueError('Review does not match the original run.')
    return note, run


def review_findings(review, path, template):
    note, run = load_review(review)
    adjacent = review.with_name('verification.json')
    for key in note['checks']:
        folder = review.parent if key.startswith('experiment::') else PROBES
        verify_sources(folder, run, [key])
    blank = worksheet(note, run)
    if not blank['findings']:
        if template or path or adjacent.exists():
            raise ValueError('This review has no failed checks to verify.')
        return []
    if template:
        print(json.dumps(blank, indent=2))
        return []
    if path is None and not adjacent.exists():
        return assess(blank, note, run)
    _, results = load_worksheet(path or adjacent, note, run)
    return results


def load_worksheet(path, note, run):
    form = read_entry(path, strict=True)
    try:
        return form, assess(form, note, run)
    except ValueError as exc:
        raise ValueError(f'{path} — {exc}') from exc


def verify(reviews, path=None, template=False):
    counts = Counter()
    for review in reviews:
        findings = review_findings(review, path, template)
        if findings:
            print(review)
        for label, title in findings:
            print(' ', label, '—', title)
            counts[label] += 1
    if template:
        return 0
    if not counts:
        print('No failing reviews found in this selection.')
        return 0
    print('Review groups:', ', '.join(f'{n} {label}' for label, n in counts.items()))
    print('Evidence check only. No GitHub changes. See references/evidence.md for review requirements.')
    return int(any(label.startswith(('PENDING', 'AMBIGUOUS', 'HOLD')) for label in counts))


def share(review):
    require_external(review)
    out = review.parent
    note, run = load_review(review)
    verify_sources(out, run, run['tests'])
    verify_sources(PROBES, run, (k for k in run['tests'] if not k.startswith('experiment::')))
    verification = out / 'verification.json'
    form = None
    if verification.exists():
        form, _ = load_worksheet(verification, note, run)
    destination = SHARED / out.name
    if destination.exists():
        raise ValueError('Already shared ' + str(destination))
    # Publish the complete directory at once. Never import logs or scratch files.
    with tempfile.TemporaryDirectory(dir=KIT) as tmp:
        staged = Path(tmp)
        write(staged / 'run.json', run)
        write(staged / 'review.json', note)
        if form is not None:
            write(staged / 'verification.json', form)
        if 'experiment' in run['domains']:
            shutil.copyfile(out / 'audit_experiment.rs', staged / 'audit_experiment.rs')
        staged.rename(destination)
    print('Handoff ready for Git:', destination)
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as exc:
        print('Audit incomplete —', exc, file=sys.stderr)
        sys.exit(2)
