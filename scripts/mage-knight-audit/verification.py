"""Check a second review of individual findings without changing the discovery record."""
from collections import Counter
from datetime import date
import json

from checks import digest


def worksheet(note, run):
    evidence = json.dumps([note, run], sort_keys=True).encode()
    return {
        'commit': run['commit'],
        'evidence_sha256': digest(evidence),
        'tracker': dict(complete=False, checked_on='', issues_and_comments='',
                        projects_and_subissues='', pull_requests_and_closed_bugs=''),
        'findings': [
            dict(checks=[key], claim='', verdict='pending', issue=None, independent_reviewer='',
                 rule='', counterevidence='', setup='unknown', replay='',
                 controls=[], root_cause_search='')
            for key in note['checks'] if run['tests'][key]['outcome'] == 'FAILED'
        ],
    }


def has_text(value):
    return isinstance(value, str) and bool(value.strip())


def assess(form, note, run):
    """Return per-cause decisions. No software check can establish the rules or reviewer independence."""
    expected = worksheet(note, run)
    if not isinstance(form, dict) or any(form.get(k) != expected[k] for k in ('commit', 'evidence_sha256')):
        raise ValueError('Verification belongs to different evidence. Regenerate the template.')
    failures = [item['checks'][0] for item in expected['findings']]
    findings = form.get('findings')
    if not failures or not isinstance(findings, list) or not all(isinstance(f, dict) for f in findings):
        raise ValueError('Verification requires a list of findings from a failing review.')
    for item in findings:
        for field in ('checks', 'controls'):
            keys = item.get(field)
            if not isinstance(keys, list) or not all(isinstance(k, str) for k in keys):
                raise ValueError(f'Use exact check names in {field}.')
        if not item['checks']:
            raise ValueError('Each finding needs at least one failed check.')
    if Counter(k for item in findings for k in item['checks']) != Counter(failures):
        raise ValueError('Group each cited failed check exactly once, by cause.')

    tracker = form.get('tracker')
    if not isinstance(tracker, dict) or not isinstance(tracker.get('complete'), bool):
        raise ValueError('Set tracker.complete to true or false.')
    if tracker['complete']:
        if not all(has_text(tracker.get(k)) for k in expected['tracker'] if k != 'complete'):
            raise ValueError('Document each tracker source or leave tracker.complete false.')
        date.fromisoformat(tracker['checked_on'])

    results = []
    passing = {k for k in note['checks'] if run['tests'][k]['outcome'] == 'ok'}
    for item in findings:
        verdict = item.get('verdict')
        issue = item.get('issue')
        if issue is not None and (type(issue) is not int or issue < 1):
            raise ValueError('Use a positive issue number or null.')
        if verdict not in ('pending', 'confirmed', 'ambiguous', 'rejected', 'duplicate'):
            raise ValueError('Unknown verification verdict.')
        if not set(item['controls']).issubset(passing):
            raise ValueError('Controls must be passing checks cited in the original review.')
        if item.get('setup') not in ('unknown', 'injected', 'from_setup', 'legal_trace'):
            raise ValueError('Choose unknown, injected, from_setup or legal_trace.')
        if verdict != 'pending':
            if not all(
                has_text(item.get(k)) for k in ('independent_reviewer', 'claim', 'rule', 'counterevidence', 'replay')
            ):
                raise ValueError('Record the independent reviewer, claim, rule, counterevidence and replay.')
        if verdict == 'duplicate' and issue is None:
            raise ValueError('Link the existing issue for a duplicate.')
        if verdict == 'confirmed':
            if item['setup'] not in ('from_setup', 'legal_trace') or not item['controls']:
                raise ValueError('Confirmation requires a legal path and a passing control.')
            if issue is not None:
                label = 'CONFIRMED — ALREADY FILED'
            elif note['disposition'] == 'existing':
                label = 'HOLD — link the existing issue'
            elif tracker['complete'] and has_text(item.get('root_cause_search')):
                label = 'READY FOR ISSUE REVIEW'
            else:
                label = 'HOLD — novelty unverified'
        else:
            label = verdict.upper()
        title = item.get('claim') or ', '.join(item['checks'])
        results.append((label, f'#{issue} {title}' if issue else title))
    return results
