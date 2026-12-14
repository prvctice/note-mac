// Frozen click helper from src/audio/metronome.ts at checkpoint 087499d.
// This remains Web Audio: it is the PCM comparison oracle, never a runtime path.
export function click(ctx, destination, t, accent) {
  var o = ctx.createOscillator();
  o.type = 'sine';
  o.frequency.value = accent ? 1180 : 840;
  var g = ctx.createGain();
  g.gain.setValueAtTime(0.0001, t);
  g.gain.exponentialRampToValueAtTime(accent ? 0.5 : 0.28, t + 0.002);
  g.gain.exponentialRampToValueAtTime(0.0001, t + 0.045);
  o.connect(g); g.connect(destination);
  o.start(t); o.stop(t + 0.06);
  return {oscillator:o, gain:g};
}
