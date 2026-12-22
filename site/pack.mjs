// Packs recorded DMX: each frame as the difference to the one before, then gzip.
import { readFileSync, writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
const [from, to] = process.argv.slice(2);
for (const name of ['room', 'club', 'hall']) {
  const info = readFileSync(`${from}/${name}.json`, 'utf8');
  const size = JSON.parse(info).universes * 512;
  const all = readFileSync(`${from}/${name}.dmx`);
  const diff = Buffer.from(all);
  for (let i = all.length - 1; i >= size; i--) diff[i] = all[i] - all[i - size];
  const packed = gzipSync(diff, { level: 9 });
  writeFileSync(`${to}/${name}.json`, info);
  writeFileSync(`${to}/${name}.bin`, packed);
  console.log(name, all.length, '->', packed.length);
}
