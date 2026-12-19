// Maakt testafbeeldingen zonder bibliotheken: een effen hoes en een barcode, als PNG en als camerabeeld.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

export const BARCODE = '5099902988528';

/** `pixel(x, y)` geeft [r, g, b]. */
export function png(breedte, hoogte, pixel) {
  const rijen = Buffer.alloc(hoogte * (1 + breedte * 3));
  for (let y = 0, i = 0; y < hoogte; y++) {
    i++; // filter 0
    for (let x = 0; x < breedte; x++) for (const v of pixel(x, y)) rijen[i++] = v;
  }
  const blok = (soort, data) => {
    const b = Buffer.alloc(12 + data.length);
    b.writeUInt32BE(data.length, 0);
    b.write(soort, 4, 'latin1');
    data.copy(b, 8);
    b.writeUInt32BE(crc32(b.subarray(4, 8 + data.length)), 8 + data.length);
    return b;
  };
  const kop = Buffer.alloc(13);
  kop.writeUInt32BE(breedte, 0);
  kop.writeUInt32BE(hoogte, 4);
  kop.set([8, 2, 0, 0, 0], 8); // 8 bits, RGB
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), blok('IHDR', kop), blok('IDAT', deflateSync(rijen)), blok('IEND', Buffer.alloc(0))]);
}

/** De strepen van een EAN-13, als reeks van 95 nullen en enen. */
function ean13(code) {
  const L = ['0001101', '0011001', '0010011', '0111101', '0100011', '0110001', '0101111', '0111011', '0110111', '0001011'];
  const R = L.map((s) => [...s].map((b) => 1 - b).join(''));
  const G = R.map((s) => [...s].reverse().join(''));
  const P = ['LLLLLL', 'LLGLGG', 'LLGGLG', 'LLGGGL', 'LGLLGG', 'LGGLLG', 'LGGGLL', 'LGLGLG', 'LGLGGL', 'LGGLGL'][code[0]];
  const links = [...code.slice(1, 7)].map((c, i) => (P[i] === 'L' ? L : G)[c]).join('');
  return '101' + links + '01010' + [...code.slice(7)].map((c) => R[c]).join('') + '101';
}

const strepen = ean13(BARCODE);
const zwart = (x, y) => y >= 120 && y < 360 && strepen[Math.floor((x - 130) / 4)] === '1';

export const barcodeFoto = () => png(640, 480, (x, y) => (zwart(x, y) ? [0, 0, 0] : [255, 255, 255]));

/** Een filmpje dat Chrome als camera gebruikt. */
export function cameraBeeld() {
  const helder = Buffer.alloc(640 * 480, 235);
  for (let y = 0; y < 480; y++) for (let x = 0; x < 640; x++) if (zwart(x, y)) helder[y * 640 + x] = 16;
  const beeld = Buffer.concat([Buffer.from('FRAME\n'), helder, Buffer.alloc(640 * 480 / 2, 128)]);
  const pad = join(mkdtempSync(join(tmpdir(), 'platenkast-camera-')), 'barcode.y4m');
  writeFileSync(pad, Buffer.concat([Buffer.from('YUV4MPEG2 W640 H480 F10:1 Ip A1:1 C420\n'), ...Array(10).fill(beeld)]));
  return pad;
}
