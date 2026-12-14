// Song archives can carry recordings and samples. Do their validation, hashing
// and packing off the audio control thread, and release the worker's heap
// when the operation ends. Keep the caller's original bytes available.
export const MAX_SONG_FILE_BYTES = 64 * 1024 * 1024;

async function run(request) {
  if (request.archive && !(request.archive instanceof Uint8Array)) throw Error('Expected .notesong file bytes.');
  if (request.archive?.byteLength > MAX_SONG_FILE_BYTES) throw Error('This song exceeds the 64 MiB browser file limit.');
  const worker = new Worker(new URL('./song-file-worker.js', import.meta.url), {type: 'module'});
  try {
    return await new Promise((resolve, reject) => {
      worker.onmessage = ({data}) => data.error ? reject(Error(data.error)) : resolve(data.result);
      worker.onerror = event => reject(Error(event.message || 'The song file worker could not start.'));
      worker.onmessageerror = () => reject(Error('Could not read the song file worker response.'));
      worker.postMessage(request);
    });
  } finally {
    worker.terminate();
  }
}

export function readSongFile(bytes) {
  return run({operation: 'open', archive: bytes});
}

export function writeSongFile(document, title, originalBytes) {
  return run({operation: 'save', document, title, archive: originalBytes});
}
