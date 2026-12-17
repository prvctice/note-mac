// Labels describe the sound of the same strike. Normal is the former Heavy curve.
export const normalResponse = 75;
export const responses = [
  {label: 'Soft', value: 100},
  {label: 'Normal', value: normalResponse},
  {label: 'Hard', value: 50}
];

// Earlier previews saved a continuous adjustment. Recall its nearest preset.
export function savedResponse(amount: unknown): number {
  if (typeof amount !== 'number' || !Number.isInteger(amount) || Math.abs(amount) > 100) return normalResponse;
  return responses.reduce((a, b) => Math.abs(a.value - amount) <= Math.abs(b.value - amount) ? a : b).value;
}

// Plot the same continuous function the native lookup table samples.
export function responseAt(raw: number, amount: number): number {
  const x = raw / 127;
  return raw - 127 * x * (1 - x) * (.25 + x) * amount / normalResponse;
}

// MIDI zero is note-off. Keep the full range for each preset.
export function velocityTable(amount: number): number[] {
  return Array.from({length: 127}, (_, i) => {
    const raw = i + 1;
    if (raw === 1 || raw === 127) return raw;
    return Math.min(126, Math.max(1, Math.round(responseAt(raw, amount))));
  });
}
