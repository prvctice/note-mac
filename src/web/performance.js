// Keep ordinary devices at their native rate. At 96 kHz the same 128 frames must be
// ready twice as often as at 48 kHz. Choose before any gestures, worklet or song clock.
export function playbackContext(query) {
  const options = {latencyHint: 'interactive'};
  // An iPhone's silent switch mutes Web Audio unless the page says it plays media, as a video does (Safari 16.4 on;
  // other browsers have no such setting).
  try { if (navigator.audioSession) navigator.audioSession.type = 'playback'; } catch { /* sound still follows the switch */ }
  const native = new AudioContext(options);
  const deviceRate = native.sampleRate;
  if (deviceRate <= 48000 || query.get('rate') === 'native') return {context: native, deviceRate};
  let capped;
  try { capped = new AudioContext({...options, sampleRate: 48000}); }
  catch { return {context: native, deviceRate}; }
  const useCap = capped.sampleRate === 48000;
  const unused = useCap ? native : capped;
  void unused.close().catch(() => {});
  return {context: useCap ? capped : native, deviceRate};
}

// A session summary. Never store note values, device names, song data or individual timestamps.
export function performanceMonitor(context, deviceRate) {
  let high = 0, warm = false, peak = 0, last = null, block = 128;
  let messages = 0, late = 0, worst = 0;
  const ms = seconds => Number.isFinite(seconds) ? Math.round(seconds * 10000) / 10 + ' ms' : 'unknown';
  const percent = fraction => Math.round(fraction * 100) + '%';
  const load = data => (data?.relief?.load || 0) * context.sampleRate / (1000 * block);
  return {
    setBlock(n) { if (n > 0) block = n; },
    // Worklet reports every 16 blocks. Give the picture an early warning after ~250 ms
    // above 70%. The worklet's 90% voice relief threshold is independent.
    update(data) {
      last = data;
      const ratio = load(data);
      peak = Math.max(peak, ratio, (data.peakLoad || 0) * context.sampleRate / (1000 * block));
      high = ratio >= .70 ? high + (data.reportEvery || 16) * block : 0;
      if (high >= context.sampleRate * .25) warm = true;
      if (ratio < .60) warm = false;
    },
    strain() {
      const actual = last?.relief?.phase || 'clear';
      return warm && actual === 'clear' ? 'strained' : actual;
    },
    midi(timeStamp) {
      if (!(timeStamp > 0)) return;
      const delay = performance.now() - timeStamp;
      if (!(delay >= 0)) return;
      messages++;
      if (delay >= 10) late++;
      worst = Math.max(worst, delay);
    },
    report() {
      const r = last?.relief;
      const memory = last?.engineBytes;
      return [
        'NOTE web • ' + context.state,
        'Audio ' + context.sampleRate + ' Hz • device default ' + deviceRate + ' Hz',
        'Browser base latency ' + ms(context.baseLatency) + ' • output ' + ms(context.outputLatency),
        'Mixer delay ' + ms(last?.latency / context.sampleRate),
        'Audio load ' + (r ? percent(load(last)) + ' • peak average ' + percent(peak) : 'waiting for audio'),
        'Voices shortened ' + (r?.shed ?? 0) + ' • pending commands ' + (last?.pending ?? 0) + ' • refused ' + (last?.refused ?? 0),
        'Audio engine memory ' + (memory ? (memory / 1048576).toFixed(1) + ' MiB' : 'unknown'),
        messages ? 'MIDI key events ' + messages + ' • delayed ≥10 ms ' + late + ' • worst ' + ms(worst / 1000) : 'No timestamped MIDI keys yet',
      ].join('\n');
    },
  };
}
