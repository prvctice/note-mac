// The standalone lighting study (index.html here): Pool on its own canvas, always shown, framed by the page.
import {create} from './scene.js';
import {createRustWaterBackend} from '../systems/rust-water.js';
import {installRustWater} from '../systems/water.js';
// This standalone realm does not execute the website's Rust bootstrap.
const waterResponse=await fetch(new URL('../../assets/wasm/note_core.wasm',import.meta.url));
if(!waterResponse.ok)throw new Error('Rust water core could not load (HTTP '+waterResponse.status+').');
const {instance:waterInstance}=await WebAssembly.instantiate(await waterResponse.arrayBuffer());
installRustWater(createRustWaterBackend(waterInstance.exports));
const canvas = document.querySelector('#scene');
const scene = create({canvas, surface: canvas, standalone: true});
scene.ready.then(() => {
  scene.setActive(true);
  let last = 0;
  requestAnimationFrame(function tick(ms) { requestAnimationFrame(tick); scene.frame(last ? (ms - last) / 1000 : 0); last = ms; });
}, () => {});
