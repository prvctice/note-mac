// Monitoring feedback guard (src/ui/audio-feedback.ts): the built-in microphone through the built-in speakers is
// refused; headphones, interfaces and unknown names are not. Pure; no browser or audio.
import assert from 'node:assert/strict';
import {feedbackRisk} from '../src/ui/audio-feedback.js';

assert.ok(feedbackRisk('MacBook Pro Microphone', 'MacBook Pro Speakers'));
assert.ok(feedbackRisk('MacBook Air Microphone', 'MacBook Air Speakers'));
assert.ok(feedbackRisk('iMac Microphone', 'iMac Speakers'));
assert.ok(feedbackRisk('Built-in Microphone', 'Built-in Output'));
assert.equal(feedbackRisk('MacBook Pro Microphone', 'External Headphones'), null);
assert.equal(feedbackRisk('MacBook Pro Microphone', 'MacBook Pro Headphones'), null);
assert.equal(feedbackRisk('Scarlett 2i2 USB', 'MacBook Pro Speakers'), null);
assert.equal(feedbackRisk('MacBook Pro Microphone', 'Scarlett 2i2 USB'), null);
assert.equal(feedbackRisk('Test input', 'MacBook Pro Speakers'), null);
assert.equal(feedbackRisk(null, 'MacBook Pro Speakers'), null);
assert.equal(feedbackRisk('MacBook Pro Microphone', null), null);
console.log('audio feedback guard: ok');
