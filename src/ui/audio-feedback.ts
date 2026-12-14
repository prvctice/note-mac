/* Monitoring feedback: a Mac's own microphone heard through its own speakers howls. Pure (tests/audio-feedback.mjs);
   audio-track-ui.ts refuses Monitor for that pair and turns it off if the output becomes the speakers. macOS names
   them after the machine ("MacBook Pro Microphone", "MacBook Pro Speakers"); headphones in the jack are "External
   Headphones", which is safe. */
const MAC = /\b(macbook|imac|mac mini|mac studio|mac pro|built-in)\b/i;
/** The reason monitoring `input` through `output` would feed back, or null. Unknown names are not refused. */
export function feedbackRisk(input: string | null | undefined, output: string | null | undefined): string | null {
  if (!input || !output) return null;
  const mic = MAC.test(input) && /microphone|\binput\b/i.test(input);
  const speakers = MAC.test(output) && /speakers?|\boutput\b/i.test(output) && !/headphone/i.test(output);
  return mic && speakers ? 'Monitoring the built-in microphone through the built-in speakers feeds back. Use headphones to monitor.' : null;
}
