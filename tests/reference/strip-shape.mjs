// Pure test-only extraction from the frozen mixer oracle (SHA-256
// 5e7c47f682fc7a3f067e4c59679a4eb81463d20265afb2f4a568cb35c3f37677).
// Graph order/explicit stereo: src/audio/audio-engine.ts at c499127,
// SHA-256 d7d7177f453abbfb829b6c5c1c138e51ef906ae963f70bae4a7933a6b1d484bf.
// Production policy remains note_core::mixer; production never imports this.
export const bands=Object.freeze([
 Object.freeze({type:'lowshelf',frequency:120,Q:1}),
 Object.freeze({type:'peaking',frequency:1000,Q:.8}),
 Object.freeze({type:'highshelf',frequency:6000,Q:1}),
]);
export const ramp=.007;
export const gain=db=>db<=-60?0:Math.pow(10,db/20);
