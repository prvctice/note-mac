const assert=require('node:assert/strict'),{NoteExpression}=require('../src/input/note-expression.js');
function phrase(velocity,count){const e=NoteExpression.create();for(let i=0;i<count;i++)e.press(60+i,velocity);let peak=0;for(let i=0;i<120;i++)peak=Math.max(peak,e.step(1/60).energy);return {e,peak};}
const soft=phrase(.2,3),hard=phrase(.9,3);assert(hard.peak>soft.peak*3);assert(hard.e.value.sustain>soft.e.value.sustain*3);
const dense=phrase(1,32);assert(dense.peak<=1);assert(dense.e.value.sustain<=.62);
hard.e.clear();const held=hard.e.value.energy;hard.e.step(1/60);assert(hard.e.value.energy>held*.9,'release has a tail');for(let i=0;i<600;i++)hard.e.step(1/60);assert(hard.e.value.energy<.0001);
console.log('PASS musical expression: soft/strong dynamics, sustained chords, bounded dense input and release to silence');
