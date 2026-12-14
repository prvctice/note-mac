// Galaxy's weather (scenes/galaxy/weather.ts, emitted beside it): a deterministic scheduler; its splats are recorded,
// not rendered. Run from the project root: node tests/weather.cjs
const assert = require('assert');
const {createWeather, timePhase, WEATHER_ORDER, WEATHER_LABELS, WEATHER_STATES} = require('../scenes/galaxy/weather.js');
let seed = 45;
const random = () => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed / 4294967296; };
const settings = {weather: 'rain', weatherIntensity: 1, ground: 'dark'}, impulses = [], wind = [];
const w = createWeather({settings: () => settings, aspect: () => 1280 / 720, random,
  splatRipple: (...x) => impulses.push(x), splatVelocity: (...x) => wind.push(x)});
let maxQueue = 0;
for (let i = 0; i < 3600; i++) { w.tick(i * 1000 / 60, 1 / 60); maxQueue = Math.max(maxQueue, w.rebounds); }
assert(impulses.length > 30); assert(impulses.some(x => x[2] < 0) && impulses.some(x => x[2] > 0)); assert(impulses.every(x => x.every(Number.isFinite))); assert(maxQueue <= 24);
assert(new Set(impulses.map(x => x[3].toFixed(7))).size > 10);
settings.weatherIntensity = 0; const before = impulses.length;
for (let i = 3600; i < 3660; i++) w.tick(i * 1000 / 60, 1 / 60);
assert.equal(impulses.length, before); assert.equal(w.rebounds, 0);
assert.equal(before, 192, 'the schedule main.js ran before Galaxy moved out (seed 45: 192 impulses in the first minute)');
settings.weatherIntensity = 1; for (let i = 3660; i < 5460; i++) w.tick(i * 1000 / 60, 1 / 60); assert(w.rain > 1);
settings.weather = 'still'; for (let i = 5460; i < 7860; i++) w.tick(i * 1000 / 60, 1 / 60);
const calm = impulses.length; for (let i = 7860; i < 7920; i++) w.tick(i * 1000 / 60, 1 / 60); assert.equal(impulses.length, calm);
// Auto picks from the hour's list, and picks again at once after repick() (the Sky control was chosen).
const auto = {weather: 'auto', weatherIntensity: .5, ground: 'dark'}, draws = [];
const a = createWeather({settings: () => auto, aspect: () => 1, random: () => { draws.push(1); return .5; }, phase: () => 'night', splatRipple() {}, splatVelocity() {}});
a.tick(1000, 1 / 60); assert.equal(a.state, 'drizzle', 'night list, middle pick');
const n = draws.length; a.tick(2000, 1 / 60); assert.equal(draws.length - n, 0, 'no new pick before its time');
a.repick(); a.tick(3000, 1 / 60); assert.ok(draws.length - n >= 2, 'repick() draws a new weather on the next tick');
// Time of day.
assert.deepEqual([timePhase(new Date(2026, 0, 1, 6)), timePhase(new Date(2026, 0, 1, 12)), timePhase(new Date(2026, 0, 1, 19)), timePhase(new Date(2026, 0, 1, 2))], ['dawn', 'day', 'dusk', 'night']);
assert.deepEqual(WEATHER_ORDER, ['auto', 'still', 'breeze', 'mist', 'drizzle', 'rain']);
assert.ok(WEATHER_ORDER.every(k => WEATHER_LABELS[k]) && WEATHER_ORDER.slice(1).every(k => WEATHER_STATES[k]));
console.log(JSON.stringify({passed: true, impulsesInRain: before, maxQueue, amountZeroStopsRain: true, stillSettles: true, autoRepicks: true}));
