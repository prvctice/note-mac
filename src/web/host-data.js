// What the web host (src/web/host.js) lists, read from the repository's Rust sources: the stock instruments in the
// suite's order (rust/instrument/src/suite.rs SUITE: the ids its include_str! lines name) and their definitions, the
// shipped characters (rust/instrument/src/chain.rs CHARACTERS) and the Sound square's axis words (chain.rs AXIS_NAMES).
// The engine has all of them compiled in; the interface needs them as data. The dev page reads them from the repository
// as it runs (`read` fetches); the play build (scripts/build-release.mjs --play) reads them with this same code at build
// time and ships the result as src/web/host-data.json, so the site carries no Rust sources.
//   read(path, kind): resolves the file at the repository path: parsed JSON (kind 'json'), else its text.
export async function readHostData(read) {
  const suite = await read('rust/instrument/src/suite.rs', 'text');
  const order = [...suite.matchAll(/\(\s*"(note-[a-z0-9-]+)",\s*include_str!/g)].map(m => m[1]);
  const chain = await read('rust/instrument/src/chain.rs', 'text');
  const ids = [...new Set([...chain.matchAll(/include_str!\("\.\.\/characters\/([a-z0-9-]+)\.json"\)/g)].map(m => m[1]))];
  const poles = {};
  for (const [, field, x, y] of chain.matchAll(/\(Field::(\w+),\s*\["([^"]+)",\s*"([^"]+)"\]\)/g)) poles[field.toLowerCase()] = [x, y];
  return {
    migrations: Object.fromEntries([...suite.matchAll(/from:\s*"([^"]+)",\s*to:\s*"([^"]+)"/g)].map(([, from, to]) => [from, to])),
    suite: await Promise.all(order.map(async id => ({id, document: await read(`rust/instrument/suite/${id}.json`, 'json')}))),
    characters: await Promise.all(ids.map(id => read(`rust/instrument/characters/${id}.json`, 'json'))),
    // Each field's axes as chain.rs words them ("clean ↔ worn"), x then y.
    poles,
  };
}
