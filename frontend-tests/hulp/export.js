// Maakt een exportbestand met verzonnen albums, zodat een test met een gevulde collectie begint.
import { crc32 } from 'node:zlib';
import { png } from './beeld.js';

/** Een zip zonder compressie. */
function zip(bestanden) {
  const delen = [], inhoud = [];
  let plek = 0;
  for (const [naam, data] of bestanden) {
    const n = Buffer.from(naam), kop = Buffer.alloc(26);
    kop.writeUInt16LE(20, 0);
    kop.writeUInt16LE(0x21, 8); // 1 januari 1980
    kop.writeUInt32LE(crc32(data), 10);
    kop.writeUInt32LE(data.length, 14);
    kop.writeUInt32LE(data.length, 18);
    kop.writeUInt16LE(n.length, 22);
    const staart = Buffer.alloc(14);
    staart.writeUInt32LE(plek, 10);
    delen.push(Buffer.from('PK\x03\x04', 'latin1'), kop, n, data);
    inhoud.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), kop, staart, n);
    plek += 30 + n.length + data.length;
  }
  const lijst = Buffer.concat(inhoud), eind = Buffer.alloc(18);
  eind.writeUInt16LE(bestanden.length, 4);
  eind.writeUInt16LE(bestanden.length, 6);
  eind.writeUInt32LE(lijst.length, 8);
  eind.writeUInt32LE(plek, 12);
  return Buffer.concat([...delen, lijst, Buffer.from('PK\x05\x06', 'latin1'), eind]);
}

const VAST = [
  { artist: 'Björk', title: 'Homogenic', medium: 'CD', year: 1997 },
  { artist: 'The Beatles', title: 'Abbey Road', medium: 'LP', year: 1969 },
  { artist: 'AC/DC', title: 'Back in Black', medium: 'LP', year: 1980 },
];

/** Drie vaste albums, aangevuld met genummerde tot `aantal`. */
export function exportBestand(aantal = 3) {
  const albums = Array.from({ length: aantal }, (_, i) => VAST[i] ?? {
    artist: 'Band ' + String(i).padStart(3, '0'), title: 'Album ' + i, medium: ['CD', 'LP', 'Digital'][i % 3], year: 1990 + (i % 30),
  }).map((a, i) => ({
    ...a, discogs_id: i + 1, cover: `hoezen/${i}.png`,
    tracks: [{ position: '1', title: 'Eerste nummer van ' + a.title, duration: '3:21' }, { position: '2', title: 'Tweede nummer', duration: '4:00' }],
  }));
  const hoezen = albums.map((a, i) => [a.cover, png(8, 8, () => [(i * 67 + 40) % 256, (i * 31 + 90) % 256, (i * 113 + 20) % 256])]);
  return zip([...hoezen, ['collectie.json', Buffer.from(JSON.stringify({ formaat: 'platenkast-export', versie: 1, albums }))]]);
}
