"""Fetch the reference piano's key-up recordings (judging and fitting only).

Alexander Holm's Salamander Grand V3 (CC BY 3.0, the same source as
prepare-piano.py) recorded, besides the sustained notes:
- harmL / harmS / harmV3 <key>: "release string resonances", the strings'
  sound from the key coming up, in minor thirds (loud, soft, and a third set);
- rel<1-88>: the key-up noise of every key, one layer;
- pedalD / pedalU: the sustain pedal going down and up.

They are an answer key for the dampers (docs/piano/LIVE.md, problem 11),
never bundled: the folder is git-ignored and outside assets/, so neither the
web nor the desktop release can ship them. The files are kept as the source
has them (FLAC, 48 kHz 24 bit, untrimmed).

  python3 scripts/prepare-piano-release.py [--out=artifacts/piano-reference-release]
"""
import concurrent.futures, hashlib, json, os, pathlib, sys, urllib.parse, urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts/piano-reference-release'
SOURCE = 'https://raw.githubusercontent.com/sfzinstruments/SalamanderGrandPiano/master/'
TREE = 'https://api.github.com/repos/sfzinstruments/SalamanderGrandPiano/git/trees/master?recursive=1'
for arg in sys.argv[1:]:
    if arg.startswith('--out='):
        OUT = (ROOT / arg.split('=', 1)[1]).resolve()
    else:
        sys.exit('usage: prepare-piano-release.py [--out=folder]')
if OUT.is_relative_to(ROOT / 'assets'):
    sys.exit('the reference recordings must stay out of assets/ (releases ship every file there)')


def wanted(path):
    name = path.rsplit('/', 1)[-1]
    return path.startswith('Samples/') and name.startswith(('harm', 'rel', 'pedal'))


def fetch(path):
    name = path.rsplit('/', 1)[-1].replace('#', 's')
    target = OUT / name
    if not target.exists():
        part = target.with_suffix('.part')
        urllib.request.urlretrieve(SOURCE + urllib.parse.quote(path), part)
        os.replace(part, target)
    return {'source': path, 'file': name,
            'sha256': hashlib.sha256(target.read_bytes()).hexdigest(), 'bytes': target.stat().st_size}


if __name__ == '__main__':
    OUT.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(TREE) as r:
        tree = json.load(r)['tree']
    paths = sorted(t['path'] for t in tree if wanted(t['path']))
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        records = list(pool.map(fetch, paths))
    for data in ('Data/str_res.txt', 'Data/hammer.txt', 'Data/pedal.txt', 'LICENSE'):
        urllib.request.urlretrieve(SOURCE + data, OUT / data.replace('/', '-'))
    (OUT / 'manifest.json').write_text(json.dumps({'source': SOURCE, 'files': records}, indent=2) + '\n')
    print(f'{len(records)} files, {sum(r["bytes"] for r in records) / 1e6:.1f} MB')
