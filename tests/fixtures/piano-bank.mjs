// Original musical test signals for exercising keyed sample loading. The FLACs
// use fixed-size verbatim frames so this fixture needs no external encoder.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';

const rate = 48000, block = 4096, blocks = 32;
const layers = [3, 7, 11, 15];
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];

function crcTable(bits, polynomial) {
  const mask = (1 << bits) - 1;
  return Array.from({ length: 256 }, (_, byte) => {
    let c = byte << (bits - 8);
    for (let i = 0; i < 8; i++) c = ((c << 1) ^ (c & (1 << (bits - 1)) ? polynomial : 0)) & mask;
    return c;
  });
}
const crc8 = crcTable(8, 0x07), crc16 = crcTable(16, 0x8005);

function tone(midi, layer) {
  const frequency = 440 * 2 ** ((midi - 69) / 12);
  // Wideband, independently voiced stereo partials give EQ, wear and mono-bass
  // tests signal to work on throughout the keyboard. Only the fixture uses them.
  const period = 4096;
  const left = new Float64Array(period + 1);
  const right = new Float64Array(period + 1);
  const harmonics = Math.min(96, Math.floor(18000 / frequency));
  for (let k = 1; k <= harmonics; k++) {
    const gain = k ** -(1.5 - layer * 0.0375);
    const phase = ((k * 1.7) % 6.28) * k;
    for (let i = 0; i < period; i++) {
      const phi = 2 * Math.PI * k * i / period + phase;
      left[i] += gain * Math.sin(phi);
      right[i] += 0.9 * gain * Math.sin(phi + 0.57 + 0.11 * k);
    }
  }
  left[period] = left[0];
  right[period] = right[0];
  const header = Buffer.alloc(42);
  header.write('fLaC');
  header[4] = 0x80; // STREAMINFO, last metadata block
  header.writeUIntBE(34, 5, 3);
  header.writeUInt16BE(block, 8);
  header.writeUInt16BE(block, 10);
  // 20-bit rate, 3-bit channels minus one, 5-bit depth minus one, 36-bit length
  header.writeBigUInt64BE((BigInt(rate) << 44n) | (1n << 41n) | (15n << 36n) | BigInt(block * blocks), 18);
  const frames = [header];
  for (let b = 0; b < blocks; b++) {
    const frame = Buffer.alloc(10 + 4 * block);
    frame.set([0xff, 0xf8, 0xca, 0x18, b]); // 4096 samples, 48 kHz, stereo, 16-bit
    frame[5] = frame.subarray(0, 5).reduce((c, x) => crc8[c ^ x], 0);
    frame[6] = frame[7 + 2 * block] = 0x02; // verbatim, independent channel planes
    for (let i = 0; i < block; i++) {
      const t = (b * block + i) / rate;
      const position = (frequency * t % 1) * period;
      const index = Math.floor(position);
      const mix = position - index;
      const amplitude = (1150 + layer * 245) * Math.min(1, t * 350) * Math.exp(-1.3 * t);
      const l = left[index] + mix * (left[index + 1] - left[index]);
      const r = right[index] + mix * (right[index + 1] - right[index]);
      frame.writeInt16BE(Math.round(amplitude * l), 7 + 2 * i);
      frame.writeInt16BE(Math.round(amplitude * r), 8 + 2 * block + 2 * i);
    }
    let crc = 0;
    for (const byte of frame.subarray(0, -2)) crc = ((crc << 8) & 0xffff) ^ crc16[(crc >> 8) ^ byte];
    frame.writeUInt16BE(crc, frame.length - 2);
    frames.push(frame);
  }
  return Buffer.concat(frames);
}

export function writePianoBank(outputDir, roots = Array.from({length: 30}, (_, n) => 21 + 3 * n)) {
  fs.mkdirSync(outputDir, { recursive: true });
  const samples = [];
  for (const midi of roots) {
    for (const layer of layers) {
      const file = names[midi % 12] + (Math.floor(midi / 12) - 1) + 'v' + layer + '.flac';
      const bytes = tone(midi, layer);
      fs.writeFileSync(path.join(outputDir, file), bytes);
      samples.push({ midi, layer, file, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') });
    }
  }
  fs.writeFileSync(path.join(outputDir, 'manifest.json'), JSON.stringify({ layers, samples }));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.length !== 3) throw Error('usage: node piano-bank.mjs OUTPUT_DIRECTORY');
  writePianoBank(process.argv[2]);
}
