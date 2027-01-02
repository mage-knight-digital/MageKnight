"""Self-contained, offline investigation ledger."""
from collections import defaultdict
from html import escape as h
from urllib.parse import quote


def render(history, topics, runs, notes, selected):
    def link(path):
        if path.is_relative_to(history):
            return quote(path.relative_to(history).as_posix())
        return path.as_uri()

    reviews = defaultdict(list)
    for _, note, file in reversed(notes):
        reviews[note['topic']].append((file, note))
    report = history / 'coverage.html'
    marker = '<!doctype html><!-- Mage Knight audit history -->'
    if report.is_symlink() or (report.exists() and not report.read_text(encoding='utf-8').startswith(marker)):
        raise ValueError('Refusing to overwrite unrelated file ' + str(report))
    count = sum(bool(reviews[k]) for k in topics)
    cards, rows = [], []
    for key, spec in topics.items():
        items = reviews[key]
        tag = 'Up next' if key == selected else 'Reviewed' if items else 'Open'
        links = []
        for file, record in items:
            links.append(f'<p><a href="{link(file)}">{h(record["disposition"])}</a> · {h(record["commit"][:9])}</p>'
                         f'<p>{h(record["observed"])}</p><p><strong>Follow-up</strong> {h(record["next_question"])}</p>')
            worksheet = file.with_name('verification.json')
            if worksheet.is_file():
                links.append(f'<p><a href="{link(worksheet)}">Review individual findings</a></p>')
        letter = 'next' if key == selected else 'reviewed' if items else 'open'
        cards.append(f'<details class="{letter}"><summary><span class="tag">{tag}</span> {h(key.replace("-"," ").title())}'
                     f'<span class="num">{len(items)} recorded</span></summary><p><strong>{h(spec["question"])}</strong></p>'
                     f'<p>{h(spec["spec"])}</p><p>{h(spec["method"])}</p>{"".join(links)}</details>')
    for folder, run in runs:
        result = ['No change flagged','Review changes','Incomplete'][run['exit']]
        passing = sum(t['outcome']=='ok' for t in run['tests'].values())
        failed = len(run['tests']) - passing
        known = run['counts'].get('known failure', 0)
        extra = []
        if run.get('sweep'):
            extra.append(f'Walks {run["sweep"]["walks"]} · alerts {run["sweep"]["alerts"]}')
        if run.get('mutations'):
            extra.append(f'{sum(v=="caught" for v in run["mutations"].values())}/{len(run["mutations"])} mutants caught')
        evidence = folder / 'summary.md'
        if not evidence.is_file():
            evidence = folder / ('audit_experiment.rs' if 'experiment' in run['domains'] else 'run.json')
        rows.append(f'<tr><td><a href="{link(evidence)}">{h(run["commit"][:9])}</a><small>{h(run["started"])}</small></td>'
                    f'<td>{h(", ".join(run["domains"]))}<small>{h(" · ".join(extra))}</small></td>'
                    f'<td>{passing}</td><td>{failed}</td><td>{known}</td><td><a href="{link(folder / "run.json")}">{result}</a></td></tr>')
    css = """
*{box-sizing:border-box}body{margin:0;background:#f6f5ef;color:#18332f;font:16px/1.5 system-ui,sans-serif}
main{max-width:1060px;margin:2rem auto;padding:0 22px 3rem}
header{background:#143d36;color:#fff8df;border-radius:16px;padding:28px}
header div{font-size:12px;letter-spacing:.13em;text-transform:uppercase;color:#bce2ce;font-weight:700}
h1,h2{font-family:Georgia,serif;font-weight:500;margin:0}h1{font-size:clamp(30px,4vw,43px)}h2{margin-top:24px;font-size:26px}
p{margin:.6rem 0}small{display:block;color:#5a6b65;font-size:13px}
details{margin:8px 0;border:1px solid #c5d2cd;border-radius:9px;background:white;padding:0 16px}
details.next{border-color:#ab651b}details p{margin:8px 0 14px}
summary{cursor:pointer;padding:13px 0;font-weight:600}.num{float:right;font-size:13px;color:#476359}
.tag{display:inline-block;min-width:80px;font-size:12px;text-align:center;background:#eef0ef;border-radius:5px;margin-right:8px;padding:3px 6px}
.next .tag{background:#ffebce;color:#833e08}.reviewed .tag{background:#d8f0e2;color:#135544}
a{color:#135d50;text-underline-offset:3px}table{border-collapse:collapse;width:100%;text-align:left;background:white;font-size:14px}
td,th{padding:12px;border-bottom:1px solid #c5d2cd}th{background:#dae5de}section{overflow:auto;border-radius:8px}
@media(max-width:540px){main{margin:1rem auto;padding:0 10px 2rem}header{padding:18px}.num{display:none}details{padding:0 10px}}
"""
    page = f"""{marker}
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Mage Knight · Investigation history</title><style>{css}</style>
<main><header><div>Mage Knight · Rust engine</div><h1>Investigation history</h1>
<p>{count} of {len(topics)} topics have recorded investigations · {len(runs)} saved runs</p></header>
<h2>Next question</h2><p>{h(topics[selected]['question'])}</p>
{''.join(cards)}
<p><small>Each review records a specific experiment. Topic counts track effort and do not estimate rule coverage. Replays alone do not advance the rotation.</small></p>
<h2>Runs</h2><p>Known failures are included in the failed count. Open a commit for the available evidence or its comparison for the run data.</p>
<section><table><thead><tr><th>Commit / UTC</th><th>Scope</th><th>Passed</th><th>Failed</th><th>Known</th><th>Comparison</th></tr></thead>
<tbody>{''.join(rows)}</tbody></table></section>
</main></html>"""
    report.write_text(page, encoding='utf-8')
    print(report)
    return 0
