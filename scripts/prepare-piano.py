"""Prepare a local reference bank for optional piano measurements.

Pass an output directory outside shipped assets. The default velocity layers
are 3, 7, 11 and 15. For all reference layers:
  python3 scripts/prepare-piano.py --layers=1-16 --out=artifacts/piano-reference
"""
import concurrent.futures, hashlib, json, os, pathlib, subprocess, sys, tempfile, urllib.request, urllib.parse
ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = None
SOURCE = 'https://raw.githubusercontent.com/sfzinstruments/SalamanderGrandPiano/master/'
LAYERS = [3, 7, 11, 15]
TMP = pathlib.Path(os.environ.get('TMPDIR', '/tmp'))
for arg in sys.argv[1:]:
    if arg.startswith('--layers='):
        spec = arg.split('=', 1)[1]
        LAYERS = sorted({v for part in spec.split(',') for v in (range(int(part.split('-')[0]), int(part.split('-')[1]) + 1) if '-' in part else [int(part)])})
    elif arg.startswith('--out='):
        OUT = (ROOT / arg.split('=', 1)[1]).resolve()
    else:
        sys.exit('usage: prepare-piano.py [--layers=1-16] --out=folder')
if OUT is None:
    sys.exit('usage: prepare-piano.py [--layers=1-16] --out=folder')
if OUT.is_relative_to(ROOT / 'assets'):
    sys.exit('reference samples belong outside application assets/')
def prepare(item):
    midi, layer = item
    names = ['C','Db','D','Eb','E','F','Gb','G','Ab','A','Bb','B']
    name = f'{names[midi % 12]}{midi // 12 - 1}v{layer}.flac'
    target = OUT / name
    if not target.exists():
        raw = TMP / ('vizi-source-' + name)
        source_name = name.replace('Eb','D#').replace('Gb','F#')
        urllib.request.urlretrieve(SOURCE + 'Samples/' + urllib.parse.quote(source_name), raw)
        # Preserve stereo, tuning and relative levels. Bound inaudible tails;
        # a long fade avoids a discontinuity at the end of the finite sample.
        duration = 18 if midi < 48 else 12 if midi < 72 else 8
        subprocess.run(['ffmpeg','-v','error','-y','-i',str(raw),'-t',str(duration),
            '-af',f'afade=t=out:st={duration-2}:d=2', '-sample_fmt','s32',
            '-c:a','flac','-compression_level','8',str(target)],check=True)
        raw.unlink()
    return {'midi': midi, 'layer': layer, 'file': name,
        'sha256': hashlib.sha256(target.read_bytes()).hexdigest(), 'bytes': target.stat().st_size}
if __name__ == '__main__':
    OUT.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        records = list(pool.map(prepare, [(m,v) for m in range(21,109,3) for v in LAYERS]))
    urllib.request.urlretrieve(SOURCE+'LICENSE', OUT/'LICENSE.txt')
    (OUT/'manifest.json').write_text(json.dumps({'source':SOURCE,'layers':LAYERS,'samples':records},indent=2)+'\n')
    print(f'{len(records)} samples, {sum(r["bytes"] for r in records)/1e6:.1f} MB')
