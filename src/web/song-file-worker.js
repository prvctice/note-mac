// A single operation per worker. The WASM adapter calls the same note-file
// reader, import planner and packer as NOTE's desktop File menu.
self.onmessage = async ({data}) => {
  try {
    const response = await fetch(new URL('../../assets/wasm/note_song_file.wasm', import.meta.url));
    if (!response.ok) throw Error('Could not load the song file reader (' + response.status + ').');
    const {instance} = await WebAssembly.instantiate(await response.arrayBuffer(), {});
    const codec = instance.exports;
    const save = data.operation === 'save';
    const archive = data.archive || new Uint8Array();
    const request = save ? new TextEncoder().encode(JSON.stringify({document: data.document, title: data.title})) : new Uint8Array();
    const address = codec.note_file_input(archive.length, request.length);
    if (!address) throw Error('This song is too large for the browser file reader.');
    const input = new Uint8Array(codec.memory.buffer, address, archive.length + request.length);
    input.set(archive);
    input.set(request, archive.length);
    const failed = codec.note_file_run(save);
    const output = new Uint8Array(codec.memory.buffer, codec.note_file_output(), codec.note_file_length());
    if (failed) throw Error(new TextDecoder().decode(output));
    if (save) {
      const bytes = output.slice();
      self.postMessage({result: bytes}, [bytes.buffer]);
    } else {
      self.postMessage({result: JSON.parse(new TextDecoder().decode(output))});
    }
  } catch (error) {
    self.postMessage({error: error.message || String(error)});
  }
};
