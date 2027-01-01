"""Small adapters for stable Cargo output and the line-oriented walk log."""
from collections import Counter
import hashlib
import re


def digest(data):
    return hashlib.sha256(data).hexdigest()


def panic_ids(text):
    # Include both the check site and the actual/expected values. Changed panics
    # must surface even when the historical test already failed.
    out = {}
    pattern = (r"^thread '([^']+)'[^\n]*? panicked at ([^\n]+)\n(.*?)"
               r"(?=^note: run with `RUST_BACKTRACE|^---- .* stdout ----$|^failures:$|^test result: |\Z)")
    for m in re.finditer(pattern, text, re.M | re.S):
        name, site, diagnostic = m.groups()
        detail = site.rstrip(':') + '\n' + diagnostic.rstrip('\n')
        out[name] = digest(detail.encode())[:20]
    return out


def parse_tests(text, code):
    rows = re.findall(r'^test ([\w:]+) \.\.\. (ok|FAILED|ignored.*)$', text, re.M)
    match = re.search(r'^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored;', text, re.M)
    if not rows or not match or len(dict(rows)) != len(rows):
        raise ValueError('Incomplete or empty test run. Inspect the Cargo log.')
    counts = Counter(state for _, state in rows)
    if (counts['ok'], counts['FAILED'], 0) != tuple(map(int, match.groups()[1:])) or len(rows) != counts['ok'] + counts['FAILED']:
        raise ValueError('Unexpected counts or ignored check.')
    if code != (101 if counts['FAILED'] else 0):
        raise ValueError('Cargo status disagrees with the test summary.')
    ids = panic_ids(text)
    return {name: {'outcome': state, 'signature': ids.get(name) if state == 'FAILED' else None}
            for name, state in rows}


def compare(now, old):
    if now['outcome'] == 'ok':
        if old and old['source'] != now['source']:
            return 'changed probe'
        return 'went green' if old and old['outcome'] == 'FAILED' else 'passing'
    if not old:
        return 'unclassified failure'
    if old['outcome'] == 'ok':
        return 'regression candidate'
    if now['signature'] and now['signature'] == old.get('signature') and old['source'] == now['source']:
        return 'known failure'
    return 'changed failure'


def parse_walks(text, code, wanted=None):
    lines = [s.split() for s in text.splitlines() if s.strip()]
    problems = [s for s in lines if s[0] in {'DUP','REVEAL','RESULT','STUCK','SCORE','SKIP','PANIC','ERROR'}]
    done = [s for s in lines if s[0] == 'DONE']
    setups = [s for s in lines if s[0] == 'SETUP']
    expected = [s for s in lines if s[0] == 'EXPECTED']
    if code or not expected or len(expected) != 1:
        raise ValueError('Sweep failed to finish or did not report its expected size.')
    expected_count = int(expected[0][1])
    keys = {(s[1], s[2]) for s in done}
    if (not keys or len(done) != len(keys) or len(keys) != expected_count
            or len(setups) != expected_count or keys != {(s[1], s[2]) for s in setups}
            or (wanted is not None and keys != {wanted})):
        raise ValueError('Missing, skipped or duplicated walks. Inspect sweep.log.')
    return dict(walks=len(done), endings=dict(Counter(s[6] for s in done)),
                probes=sum(int(s[4]) for s in done), errors=sum(int(s[5]) for s in done),
                state_comparisons=sum(int(s[9]) for s in done),
                score_comparisons=sum(int(s[10]) for s in done),
                stale_rejections=sum(int(s[11]) for s in done),
                alerts=len(problems), first_alerts=[' '.join(s) for s in problems[:5]])
