// LIVE.md pass 8: the stock Piano's definition split stage by stage, one id
// (note-piano-x, so every variant draws the same seeds). Written to
// artifacts/piano-live/p8/defs/:
//   voice   the voice alone: no attitude, no room, the bus compressor kept
//           out of action (bus gain 0.1, trim +18.06 dB more: the same net
//           gain as the bus's 0.8)
//   bus     the bus as shipped (gain 0.8, the suite compressor, trim)
//   eq, width, sat, tape, glue   the attitude's stages added one by one
//           (glue includes the final 0 dB loudness gain: the whole attitude)
//   app     the whole definition (the room added)
// usage: node chain-variants.mjs
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const out = here + '../../../../../artifacts/piano-live/p8/defs/';
const d = JSON.parse(fs.readFileSync(here + '../../../../instrument/suite/note-piano.json'));
const att = d.attitude.chain;
const make = (name, f) => { const x = JSON.parse(JSON.stringify(d)); x.id = 'note-piano-x'; f(x); fs.writeFileSync(out + name + '.json', JSON.stringify(x, null, 1)); };
make('voice', x => { x.bus = [{ type: 'gain', value: 0.1 }, { type: 'compressor', preset: 'suite' }, { type: 'trim', balance_db: d.bus[2].balance_db + 20 * Math.log10(0.8 / 0.1) }]; x.attitude.chain = []; x.environment.chain = []; });
make('bus', x => { x.attitude.chain = []; x.environment.chain = []; });
const ids = ['warmth', 'image', 'record', 'deck', 'glue'], names = ['eq', 'width', 'sat', 'tape', 'glue'];
ids.forEach((id, i) => make(names[i], x => { const upto = att.findIndex(s => s.id === id); x.attitude.chain = att.slice(0, id === 'glue' ? att.length : upto + 1); x.environment.chain = []; }));
make('app', () => {});
console.log('ok', fs.readdirSync(out).join(' '));
