/* Instrument drawings use a 120 × 100 frame. Cache the lamp intensities independently of the
   current ink so changing the colour only repaints the dots. */
type Lamp = [x: number, y: number, intensity: number];
const shapes = new Map<string, Lamp[]>();
const cols = 42, rows = 35, samples = 12;

function draw(name: string): Lamp[] {
  const paper = document.createElement('canvas');
  paper.width = cols * samples;
  paper.height = rows * samples;
  const context = paper.getContext('2d', {willReadFrequently: true});
  if (!context) return [];
  const c = context;
  c.scale(paper.width / 120, paper.height / 100);
  c.lineJoin = c.lineCap = 'round';
  const ink = (n: number) => 'rgb(' + [n, n, n].join(',') + ')';
  function face(path: string, n: number | null, edge = 0, size = 1.6) {
    const p = new Path2D(path);
    if (n != null) {c.fillStyle = ink(n); c.fill(p);}
    if (edge) {c.strokeStyle = ink(edge); c.lineWidth = size; c.stroke(p);}
  }
  const line = (path: string, n = 255, size = 1.8) => face(path, null, n, size);
  const rect = (x: number, y: number, w: number, h: number, n: number) => {c.fillStyle = ink(n); c.fillRect(x, y, w, h);};
  const disc = (x: number, y: number, r: number, n: number) => {c.beginPath(); c.arc(x, y, r, 0, 2 * Math.PI); c.fillStyle = ink(n); c.fill();};
  function keys(x: number, y: number, width: number, height: number, count: number) {
    const step = width / count;
    rect(x, y, width, height, 250);
    for (let i = 1; i < count; i++) {
      rect(x + step * i - 0.45, y, 0.9, height, 65);
      if (![0, 3].includes(i % 7)) rect(x + step * i - 1.25, y, 2.5, height * 0.67, 0);
    }
  }
  function grand(open: boolean) {
    // Three feet, the pedal lyre, the bent side and the key slip.
    if (!open) {c.translate(120, -12); c.scale(-1, 1);}
    for (const [x, y, b] of [[21, 61, 88], [61, 65, 98], [104, 55, 85]]) {
      c.save(); c.translate(x, y); c.scale(1, (b - y) / 32);
      face('M-4 0H4L1 31H-1Z', 80, 135, 1);
      line('M-2 2L-1 31', 255, 1.5); disc(0, 31, 1.8, 200); c.restore();
    }
    face('M36 64H48L45 88H39Z', 35, 155);
    line('M41 67V88M36 90L47 91', 205, 2.4);
    face('M10 44L57 52L99 43Q115 41 116 47V60C103 60 101 62 91 65L57 70L10 62Z', 51, 135);
    face('M57 52L85 48L85 64L57 70Z', 29); line('M59 54V68M108 45V59M113 46V58', 174);
    face('M10 44L48 39Q58 39 76 43Q81 45 96 42Q110 40 116 45L57 52Z', 108, 246);
    line('M23 44L80 48M40 42L92 45', 217, 1.6);
    if (open) {
      line('M81 24L86 47', 238);
      face('M22 43L72 3Q100 1 94 12Q90 16 101 18C137 24 101 36 62 44Z', 46, 143);
      line('M22 43L72 3L89 3', 255, 2.3);
      line('M37 41L78 6M46 41L85 8M52 42L87 15', 126, 1.2);
    } else {
      face('M25 43L38 29L69 32L61 48Z', 35, 231);
      line('M38 32L64 35M36 36L63 39', 155);
    }
    face('M9 44L57 51V60L9 54Z', 22, 179);
    face('M4 54L55 61V67L4 60Z', 166, 219);
    c.transform(1, .14, -.65, 1, 12, 51);
    keys(0, 0, 49, 7, 13);
    rect(0, 6, 49, 2, 255);
  }
  function bell() {
    face('M-6 3Q0 -7 6 3L5 11H-5Z', 0, 245, 3);
    disc(0, 67, 8, 195);
    face('M-32 62C-13 48 -31 11 0 8C31 11 13 48 32 62Q0 71 -32 62Z', 79, 208, 2);
    face('M-21 56Q-15 50 -16 36T-6 14Q-12 28 -9 39L-12 56Z', 231);
    line('M-23 53Q0 59 23 53M-12 20Q0 24 12 20', 180, 2);
    line('M-32 62Q0 71 32 62', 255, 4);
  }
  function bass(hollow: boolean) {
    c.translate(29, 72); c.rotate(.9);
    if (hollow) {
      face('M-4 -34Q-28 -36 -17 -18Q-13 -8 -23 -5C-44 19 -13 32 0 24C13 32 44 19 23 -5Q13 -8 17 -18Q28 -36 4 -34Z', 96, 241);
      line('M-14 -21Q-22 -21 -13 -13T-14 -4M14 -21Q22 -21 13 -13T14 -4', 5, 3);
    } else {
      face('M-5 -20Q-14 -14 -17 -42C-22 -51 -29 -31 -22 -17C-11 -2 -37 3 -22 20Q-7 33 16 21C36 12 19 -3 21 -16Q27 -38 17 -30Q11 -16 4 -22Z', 92, 239);
      face('M-5 -14Q12 -18 15 -13Q13 2 18 9L5 6L-3 -1Z', 195);
      disc(12, 12, 2.8, 242); disc(17, 6, 2, 6);
    }
    face('M-4 -85L-5 -12H5L4 -85Z', 25, 165);
    for (let y = -78; y < -18; y += 7) rect(-4, y, 8, 1.6, 172);
    rect(-10, -11, 20, 5, 14); rect(-9, -2, 18, 5, 14); rect(-10, 8, 20, 6, 217);
    line('M-2 -88L-2 12M2 -88L2 12', 210, 1.1);
    face('M-4 -83L-8 -94L-3 -105L5 -107L5 -83Z', 136, 220);
    for (let i = 0; i < 4; i++) disc(hollow && i % 2 ? 8 : -10, -86 - i * 6, 2.6, 223);
  }
  function cello() {
    c.translate(53, 60); c.rotate(.34);
    face('M0 35C-44 35 -28 0 -19 -3Q-11 -10 -21 -15Q-23 -31 0 -31Q23 -31 21 -15Q11 -10 19 -3C28 0 44 35 0 35Z', 84, 215, 2.6);
    line('M-22 4Q-32 26 -8 31M-12 -25L-17 -20', 224, 3);
    for (const side of [-1, 1]) {
      c.save(); c.scale(side, 1);
      line('M10 -11C18 -15 10 9 16 5', 4, 3.5);
      rect(3, -51, 6, 2, 167); rect(3, -44, 6, 2, 167); c.restore();
    }
    face('M-3 -55L-7 -4H7L3 -55Z', 4, 175, 1.4);
    face('M-6 11H6L2 34H-2Z', 10);
    rect(-8, 5, 16, 2, 252);
    line('M0 -50V24', 242, 2.4); disc(0, -55, 5, 234);
    line('M-24 28L47 -44M-20 29L49 -42', 206, 1.9);
  }
  function consoleKeys() {
    const organ = name === 'organ', reed = name === 'reed 71', clav = name === 'clav';
    const electric = ['phase 77', 'electric piano', 'clav', 'reed 71'].includes(name);
    const poly = name === 'parlor poly', saw = name === 'star saw', waves = name === 'waves';
    if (reed || saw || organ) {c.translate(120, 0); c.scale(-1, 1);}
    if (!electric && !organ) c.translate(0, 11);
    // Planes of the case, with the keybed tipped just toward the player.
    c.transform(1, .1, 0, 1, 2, -6);
    if (organ || name === 'electric piano') {
      face('M13 54L102 59V92L13 85Z', 43, 170);
      for (let x = 21; x < 100; x += 5) rect(x, 57, 2, 28, 91);
      if (organ) {face('M26 62H83V82H26Z', 0); keys(24, 77, 58, 10, 12);}
    } else if (electric) {
      line('M13 56L7 94M103 53L107 87M85 59L89 89M29 53L25 83', 183, 2.5);
      line('M63 58L76 84H69', 161);
    }
    const top = organ ? 10 : clav ? 32 : electric ? 21 : 14;
    face('M4 51H91L113 37V55L91 68H4Z', 55, 166);
    face('M91 51L113 37V55L91 68Z', 113, 202);
    face('M7 45L15 ' + top + 'H112V39L91 55H7Z', 39, 174);
    face('M8 44L98 43L112 ' + top + 'H15Z', 64, 191);
    if (organ) {
      for (let i = 0; i < 14; i++) rect(19 + 5 * i, 15, 2, i % 2 ? 7 : 11, 231);
      c.save(); c.transform(1, 0, -.58, 1, 17, 30); keys(0, 0, 78, 12, 20); c.restore();
    } else if (electric) {
      if (!clav) {
        face('M7 39Q6 24 17 21H107Q103 21 98 38Z', 98, 207);
        line('M12 29H99', 165, 3);
      }
      rect(9, 38, 88, 9, 6);
      rect(46, 41, 15, 3, 212);
      for (let i = 0; i < (clav ? 6 : 2); i++) disc(15 + i * 5, 42, 1.9, 237);
      if (name === 'phase 77') line('M31 13Q43 -4 55 13T79 13T103 13', 234, 3);
    } else {
      for (let k = 0; k < 3; k++) {
        rect(17 + 27 * k, 19, 24, 20, 16);
        for (let i = 0; i < 3; i++) {
          const x = 22 + 27 * k + 7 * i;
          if (poly || k === 2) {rect(x, 21, 1.2, 15, 121); rect(x - 2, 22 + (i + k) % 3 * 5, 5, 4, 221);}
          else {disc(x, 25, 2.8, 225); disc(x, 34, 2, 162);}
        }
      }
      if (saw) {
        face('M77 -3L81 8L92 8L83 15L86 26L77 20L68 26L71 15L62 8L73 8Z', 255, 2, 2);
      } else if (waves) {
        line('M17 9Q28 -5 39 9T61 9T83 9T105 9', 217, 2.8);
        line('M17 2Q28 -12 39 2T61 2T83 2T105 2', 141, 1.7);
      } else if (!poly) {
        line('M26 24C23 -22 73 -12 54 25M68 24C65 -10 95 -8 94 20', 227, 2.1);
      }
    }
    c.transform(1, 0, -.56, 1, 14, 48);
    keys(0, 0, 82, 13, 21);
    line('M-2 14H84', 233, 1.8);
  }
  switch (name) {
    case 'studio piano': grand(true); break;
    case 'piano': grand(false); break;
    case 'bells':
      c.save(); c.translate(37, 17); c.rotate(.17); c.scale(.75, .75); bell(); c.restore();
      c.translate(75, 12); c.rotate(-.22); c.scale(.88, .88); bell(); break;
    case 'strings': cello(); break;
    case 'bass': case 'pocket bass': bass(name === 'pocket bass'); break;
    default: consoleKeys();
  }
  // Average the light within each lamp before quantizing, preserving fine strings and glints.
  const pixels = c.getImageData(0, 0, paper.width, paper.height).data;
  const lights: Lamp[] = [];
  for (let y = 0; y < rows; y++) for (let x = 0; x < cols; x++) {
    let sum = 0;
    for (let j = 0; j < samples; j++) for (let i = 0; i < samples; i++) {
      const offset = 4 * ((y * samples + j) * paper.width + x * samples + i);
      sum += pixels[offset] * pixels[offset + 3];
    }
    const energy = sum / (255 * 255 * samples * samples);
    if (energy > .02) lights.push([(x + .5) * samples, (y + .5) * samples, Math.pow(energy, .69)]);
  }
  return lights;
}

export function drawFamilyArt(canvas: HTMLCanvasElement, name: string, color: string): void {
  const key = name.trim().toLowerCase();
  let lights = shapes.get(key);
  if (!lights) {
    lights = draw(key);
    shapes.set(key, lights);
  }
  // Four pixels per lamp keep the grid sharp at both panel sizes.
  canvas.width = cols * 4;
  canvas.height = rows * 4;
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  ctx.scale(4 / samples, 4 / samples);
  ctx.fillStyle = color;
  for (const [x, y, light] of lights) {
    ctx.globalAlpha = Math.min(1, light * 1.16);
    ctx.beginPath();
    ctx.arc(x, y, 3.8 + light * 1.45, 0, 2 * Math.PI);
    ctx.fill();
  }
  ctx.globalAlpha = 1;
}
