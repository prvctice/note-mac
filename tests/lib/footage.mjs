// The film clips of the visuals made of footage (Signal, Shimmer, Blue Hour) are not in Git: npm run fetch:media brings
// them. A page test that films or plays them asks here first, skips only that part when they are missing, and says so.
import {existsSync, readFileSync} from 'node:fs';

const root = new URL('../../', import.meta.url);
/** Whether every clip under `folder` is here; if not, says which part of the test is left out. */
export function hasFootage(folder, part) {
  const {files} = JSON.parse(readFileSync(new URL('scenes/signal/media-manifest.json', root), 'utf8'));
  const clips = files.filter(f => f.path.startsWith(folder)), missing = clips.filter(f => !existsSync(new URL(f.path, root)));
  if (!missing.length) return true;
  console.log(`SKIPPED ${part}: ${missing.length} of ${clips.length} film clips are missing from ${folder} (npm run fetch:media brings them)`);
  return false;
}
