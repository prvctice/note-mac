/* Galaxy's weather and time of day. Moved from main.js unchanged.
   The water has moods tied to real time — sub-perceptual life so the water is
   never screensaver-still, never loud enough to compete with playing.
   Auto mode drifts between states every 3-8 minutes, with odds weighted by
   the actual hour: nights lean still with rare rain, mornings mist, days
   breeze. Drops are faint desaturated glimmers + tiny ripples; wind is a
   slowly wandering current that stretches trails. Weather only splats into the water (ripples and currents); the
   splats themselves are skipped while another scene shows, so the schedule (and its random draws) runs as before. */

export interface WeatherState { wind: number; rainPerSec: number; soft?: boolean; label: string }
export const WEATHER_STATES: Record<string, WeatherState> = {
  still:   { wind: 0.03, rainPerSec: 0,    label: 'still water' },
  breeze:  { wind: 0.55, rainPerSec: 0,    label: 'a light wind' },
  mist:    { wind: 0.12, rainPerSec: 0.18, soft: true, label: 'mist' },
  drizzle: { wind: 0.20, rainPerSec: 0.5,  label: 'drizzle' },
  rain:    { wind: 0.32, rainPerSec: 1.5,  label: 'light rain' },
};
export const WEATHER_ORDER = ['auto', 'still', 'breeze', 'mist', 'drizzle', 'rain'];
export const WEATHER_LABELS: Record<string, string> = { auto: 'Auto', still: 'Still', breeze: 'Breeze', mist: 'Mist', drizzle: 'Drizzle', rain: 'Rain' };
export const WEATHER_BY_PHASE: Record<Phase, string[]> = {
  dawn:  ['mist', 'still', 'mist', 'drizzle', 'breeze'],
  day:   ['breeze', 'still', 'breeze', 'drizzle', 'still'],
  dusk:  ['still', 'mist', 'breeze', 'drizzle', 'still'],
  night: ['still', 'still', 'drizzle', 'still', 'rain'],
};
export type Phase = 'dawn' | 'day' | 'dusk' | 'night';
// Hour -> subtle ground tint so the instrument feels situated in the day.
export function timePhase(date: Date = new Date()): Phase {
  const h = date.getHours();
  if (h >= 5 && h < 8) return 'dawn';
  if (h >= 8 && h < 17) return 'day';
  if (h >= 17 && h < 21) return 'dusk';
  return 'night';
}
export const PHASE_TINT: Record<Phase, [number, number, number]> = {
  dawn:  [1.04, 1.0, 1.05],
  day:   [1.0, 1.0, 1.0],
  dusk:  [1.09, 1.0, 0.93],
  night: [0.92, 0.96, 1.12],
};

export interface WeatherSettings { weather: string; weatherIntensity: number; ground: string }
export interface WeatherOptions {
  settings(): WeatherSettings;
  /** The playing surface's width / height. */
  aspect(): number;
  splatRipple(x: number, y: number, amp: number, radius: number): void;
  splatVelocity(x: number, y: number, dx: number, dy: number, radius: number, radial: number): void;
  /** Default Math.random, looked up on each call (the smoke harness seeds it). */
  random?(): number;
  phase?(): Phase;
}
export interface Weather {
  /** One step on the animation clock: nowMs (the frame's time), dt in seconds. */
  tick(nowMs: number, dt: number): void;
  /** Auto re-picks its weather on the next tick (the Sky control was just chosen). */
  repick(): void;
  readonly state: string;
  readonly wind: number;
  readonly rain: number;
  /** Rain rebounds waiting to land (at most 24). */
  readonly rebounds: number;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const lerp = (a: number, b: number, t: number): number => a + (b - a) * t;

export function createWeather(o: WeatherOptions): Weather {
  const random = o.random || (() => Math.random());
  const phase = o.phase || (() => timePhase());
  const splatRipple = o.splatRipple, splatVelocity = o.splatVelocity;
  let weatherState = 'still';
  let weatherNextChange = 0, weatherNextDrop = 0, weatherNextGust = 0;
  let windAngle = Math.PI * 0.13;
  let weatherWind = 0.03, weatherRain = 0;
  const weatherRebounds: Array<{at: number; x: number; y: number; strength: number; size: number}> = [];

  function rainImpact(x: number, y: number, strength: number, size: number, angle: number, nowMs: number): void {
    const aspect = o.aspect();
    const reach = Math.sqrt(size) * 0.55;
    let dx = Math.cos(angle) * reach / aspect, dy = Math.sin(angle) * reach;
    if (o.settings().ground === 'pool') {
      const recession = 1 - y * 0.38;
      dx *= recession;
      dy *= recession * recession;
    }
    // A shallow depression and offset shoulders, rather than one round stamp.
    splatRipple(x, y, -strength * 0.65, size);
    splatRipple(clamp(x + dx, 0.01, 0.99), clamp(y + dy, 0.01, 0.99), strength * 0.52, size * 0.48);
    splatRipple(clamp(x - dx * 0.7, 0.01, 0.99), clamp(y - dy * 0.7, 0.01, 0.99), strength * 0.28, size * 0.7);
    // Delayed, weaker rebound: finite queue, processed on the animation clock.
    if (weatherRebounds.length < 24) weatherRebounds.push({
      at: nowMs + 65 + random() * 100, x: clamp(x + dx * 0.3, 0.01, 0.99),
      y: clamp(y + dy * 0.3, 0.01, 0.99), strength: strength * 0.22, size: size * 0.36,
    });
    splatVelocity(x, y, Math.cos(angle) * strength * 12, Math.sin(angle) * strength * 12, size * 4, strength * 20);
  }

  function tick(nowMs: number, dt: number): void {
    const settings = o.settings();
    if (settings.weather === 'auto') {
      if (nowMs > weatherNextChange) {
        const wasFirst = weatherNextChange === 0;
        weatherNextChange = nowMs + (180 + random() * 300) * 1000;
        const list = WEATHER_BY_PHASE[phase()];
        const next = list[Math.floor(random() * list.length)];
        if (next !== weatherState || wasFirst) {
          weatherState = next;
        }
      }
    } else if (weatherState !== settings.weather) {
      weatherState = settings.weather;
    }
    const st = WEATHER_STATES[weatherState] || WEATHER_STATES.still;
    const amt = settings.weatherIntensity;
    if (amt <= 0.001) {
      weatherRebounds.length = 0;
      weatherRain = 0;
      weatherNextDrop = 0;
      return;
    }
    // Let fronts arrive gradually, rather than changing all forces at once.
    const transition = 1 - Math.exp(-dt / 3.5);
    weatherWind = lerp(weatherWind, st.wind, transition);
    weatherRain = lerp(weatherRain, st.rainPerSec, transition);
    for (let ri = weatherRebounds.length - 1; ri >= 0; ri--) {
      const rebound = weatherRebounds[ri];
      if (nowMs >= rebound.at) {
        splatRipple(rebound.x, rebound.y, rebound.strength, rebound.size);
        weatherRebounds.splice(ri, 1);
      }
    }

    // wind: direction wanders; broad soft pushes enter from upwind
    windAngle += Math.sin(nowMs * 0.00017) * dt * 0.06;
    if (weatherWind > 0.05 && nowMs > weatherNextGust) {
      weatherNextGust = nowMs + 380 + random() * 520;
      const wx = Math.cos(windAngle), wy = Math.sin(windAngle) * 0.45;
      const px = clamp(0.5 - wx * 0.42 + (random() - 0.5) * 0.55, 0.02, 0.98);
      const py = clamp(0.5 - wy * 0.42 + (random() - 0.5) * 0.55, 0.05, 0.95);
      splatVelocity(px, py, wx * 60 * weatherWind * amt, wy * 60 * weatherWind * amt, 0.018 + random() * 0.014, 0);
    }

    // Irregular showers: slow density swells, exponentially distributed gaps,
    // many small impacts and a few larger ones. No added colored rain particles.
    const shower = 0.8 + 0.22 * Math.sin(nowMs * 0.00031) + 0.12 * Math.sin(nowMs * 0.00079 + 1.7);
    const rate = weatherRain * amt * shower;
    if (st.rainPerSec === 0 && weatherRain < 0.01) {
      weatherNextDrop = 0;
    } else if (rate > 0.01 && nowMs > weatherNextDrop) {
      const gap = -Math.log(Math.max(0.0001, 1 - random())) / rate;
      weatherNextDrop = nowMs + clamp(gap * 1000, 90, 20000);
      const rx = 0.02 + random() * 0.96;
      const ry = 0.12 + random() * 0.82;
      const mass = Math.pow(random(), 2.2);
      const strength = (st.soft ? 0.035 : 0.075) * (0.45 + mass * 1.4) * (0.4 + amt * 0.6);
      const radius = (0.00008 + mass * 0.00022) * (st.soft ? 1.8 : 1.0);
      rainImpact(rx, ry, strength, radius, windAngle + (random() - 0.5) * 1.8, nowMs);
    }
  }

  return {
    tick,
    repick() { weatherNextChange = 0; },
    get state() { return weatherState; },
    get wind() { return weatherWind; },
    get rain() { return weatherRain; },
    get rebounds() { return weatherRebounds.length; },
  };
}
