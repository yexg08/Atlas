"""Audit every Cargo lockfile against OSV and fail on unreviewed advisories."""
import argparse
import datetime
import json
import pathlib
import sys
import tomllib
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
COMPONENTS = ('argus', 'rustyfiles', 'updater', 'atlas-runtime', 'clips')
OSV = 'https://api.osv.dev/v1/querybatch'


def inventory():
    registry, git = {}, {}
    for component in COMPONENTS:
        lock = tomllib.loads((ROOT / component / 'Cargo.lock').read_text(encoding='utf-8'))
        for package in lock['package']:
            source = package.get('source', '')
            if source.startswith('registry+'):
                if 'crates.io' not in source and 'github.com/rust-lang/crates.io-index' not in source:
                    raise ValueError(f'Unrecognized registry source: {source}')
                registry.setdefault((package['name'], package['version']), set()).add(component)
            elif source.startswith('git+'):
                git.setdefault((package['name'], package['version'], source), set()).add(component)
            elif source:
                raise ValueError(f'Unrecognized package source: {source}')
    return registry, git


def query(batch):
    pending = [{'package': {'ecosystem': 'crates.io', 'name': name}, 'version': version} for name, version in batch]
    advisories = [set() for _ in pending]
    indexes = list(range(len(pending)))
    for _ in range(20):
        request = urllib.request.Request(OSV, json.dumps({'queries': pending}).encode(),
                                         {'Content-Type': 'application/json'}, method='POST')
        with urllib.request.urlopen(request, timeout=60) as response:
            results = json.load(response)['results']
        next_queries, next_indexes = [], []
        for index, item, result in zip(indexes, pending, results, strict=True):
            advisories[index].update(v['id'] for v in result.get('vulns', []))
            if token := result.get('next_page_token'):
                next_queries.append({**item, 'page_token': token})
                next_indexes.append(index)
        if not next_queries:
            return advisories
        pending, indexes = next_queries, next_indexes
    raise RuntimeError('OSV pagination exceeded limit')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=pathlib.Path, required=True)
    args = parser.parse_args()
    registry, git = inventory()
    reviewed = json.loads((ROOT / 'auditoria' / 'osv-reviewed.json').read_text(encoding='utf-8'))
    exceptions = {(item['name'], item['version'], item['id']): item for item in reviewed}
    findings, unreviewed = [], []
    keys = sorted(registry)
    for start in range(0, len(keys), 100):
        batch = keys[start:start + 100]
        for (name, version), advisories in zip(batch, query(batch), strict=True):
            for advisory in sorted(advisories):
                item = {'name': name, 'version': version, 'id': advisory, 'components': sorted(registry[name, version])}
                exception = exceptions.get((name, version, advisory))
                if exception and set(item['components']).issubset(exception['components']):
                    item['review'] = exception['reason']
                else:
                    unreviewed.append(item)
                findings.append(item)
        print(f'OSV: {min(start + 100, len(keys))}/{len(keys)}', flush=True)
    report = {
        'source': OSV, 'checked_at': datetime.datetime.now(datetime.UTC).isoformat(),
        'packages': len(keys), 'findings': findings, 'unreviewed': unreviewed,
        'git_dependencies': [{'name': n, 'version': v, 'source': s, 'components': sorted(c)}
                             for (n, v, s), c in sorted(git.items())],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(f'{len(findings)} findings, {len(unreviewed)} unreviewed; {len(git)} Git dependencies inventoried separately.')
    return 1 if unreviewed else 0


if __name__ == '__main__':
    sys.exit(main())
