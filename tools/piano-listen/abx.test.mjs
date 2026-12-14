// Headless checks of the A/B/X plan and scoring (node --test).
// Loads abx.js the way the page does: as a classic script, into a sandbox.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("./abx.js", import.meta.url), "utf8");
const sandbox = {};
sandbox.globalThis = sandbox;
vm.runInNewContext(source, sandbox);
const A = sandbox.PianoAbx;

const items = [];
for (const [key, register] of [["Eb1", "bass"], ["Eb2", "bass"], ["Eb3", "middle"], ["Eb4", "middle"], ["Eb5", "middle"], ["Eb6", "treble"], ["Eb7", "treble"]]) {
  for (const [layer, dynamic] of [[3, "soft"], [7, "medium"], [11, "medium"], [15, "loud"]]) {
    const id = `${key}v${layer}`;
    items.push({ id, key, register, dynamic, recording: `audio/${id}-recording.wav`, engine: `audio/${id}-engine.wav` });
  }
}

test("the same seed plans the same session, another seed another", () => {
  const a = A.makeTrials(items, { seed: 42 });
  const b = A.makeTrials(items, { seed: 42 });
  const c = A.makeTrials(items, { seed: 43 });
  assert.deepEqual(a, b);
  assert.notDeepEqual(a.map((t) => t.id + t.aIs), c.map((t) => t.id + t.aIs));
});

test("every chosen pair comes up its number of times, with one recording and one render", () => {
  const trials = A.makeTrials(items, { seed: 7, repeats: 2 });
  assert.equal(trials.length, items.length * 2);
  const count = {};
  for (const t of trials) {
    count[t.id] = (count[t.id] || 0) + 1;
    const files = [t.a, t.b].sort();
    assert.deepEqual(files, [`audio/${t.id}-engine.wav`, `audio/${t.id}-recording.wav`]);
    assert.equal(t.aIs === "recording", t.a.endsWith("-recording.wav"));
    assert.equal(t.real, t.aIs === "recording" ? "A" : "B");
  }
  for (const it of items) assert.equal(count[it.id], 2);
  assert.deepEqual(trials.map((t) => t.index), trials.map((_, i) => i));
});

test("the filters keep only the chosen registers and dynamics", () => {
  const trials = A.makeTrials(items, { seed: 3, registers: ["treble"], dynamics: ["soft", "loud"] });
  assert.equal(trials.length, 4);
  assert.ok(trials.every((t) => t.register === "treble" && t.dynamic !== "medium"));
});

test("which clip is real and the order are random and balanced", () => {
  const many = [];
  for (let i = 0; i < 2000; i++) many.push({ ...items[i % items.length], id: `t${i}` });
  const trials = A.makeTrials(many, { seed: 99 });
  const n = trials.length;
  const aRec = trials.filter((t) => t.aIs === "recording").length;
  // Within 4 standard deviations of a half (sd = sqrt(n) / 2).
  const tol = 4 * Math.sqrt(n) / 2;
  for (const k of [aRec]) assert.ok(Math.abs(k - n / 2) < tol, `${k} of ${n}`);
  // The order is shuffled: few trials stay where they were.
  const stayed = trials.filter((t, i) => t.id === `t${i}`).length;
  assert.ok(stayed < 20, `${stayed} stayed in place`);
});

test("scoring counts right answers per register, dynamic and cell", () => {
  const trials = A.makeTrials(items, { seed: 5 });
  const answers = {};
  trials.forEach((t, i) => {
    // Right on bass and middle, wrong on treble, the last one unanswered.
    if (i === trials.length - 1) return;
    answers[t.index] = t.register === "treble" ? (t.real === "A" ? "B" : "A") : t.real;
  });
  const s = A.summarize(trials, answers);
  assert.equal(s.overall.total, items.length - 1);
  const trebleAnswered = trials.filter((t, i) => t.register === "treble" && i !== trials.length - 1).length;
  assert.equal(s.overall.correct, items.length - 1 - trebleAnswered);
  assert.equal(s.register.bass.correct, s.register.bass.total);
  assert.equal(s.register.treble.correct, 0);
  const sum = (g) => Object.values(s[g]).reduce((a, x) => a + x.total, 0);
  assert.equal(sum("register"), s.overall.total);
  assert.equal(sum("dynamic"), s.overall.total);
  assert.equal(sum("cell"), s.overall.total);
  assert.equal(s.register.treble.chance, 1);
});

test("chance is the one-sided binomial tail at one half", () => {
  assert.equal(A.chance(8, 8), 1 / 256);
  assert.equal(A.chance(0, 8), 1);
  assert.ok(Math.abs(A.chance(7, 10) - 176 / 1024) < 1e-12);
  assert.equal(A.chance(0, 0), 1);
  assert.equal(A.summarize([], {}).overall.total, 0);
});

test("the guess is right only when it picks the real piano", () => {
  const t = A.makeTrials(items, { seed: 11 })[0];
  assert.equal(A.isCorrect(t, t.real), true);
  assert.equal(A.isCorrect(t, t.real === "A" ? "B" : "A"), false);
  assert.equal(A.isCorrect(t, undefined), false);
});

test("going back one question and answering again changes that answer, and only that one", () => {
  const trials = A.makeTrials(items, { seed: 13 });
  const answers = {};
  const wrong = (t) => (t.real === "A" ? "B" : "A");
  let at = 0;
  at = A.answer(trials, answers, at, trials[0].real);
  at = A.answer(trials, answers, at, wrong(trials[1])); // a misclick
  at = A.answer(trials, answers, at, trials[2].real);
  assert.equal(at, 3);
  // Back twice: to the misclicked trial; the answers stay saved meanwhile.
  at = A.back(at);
  at = A.back(at);
  assert.equal(at, 1);
  assert.equal(Object.keys(answers).length, 3);
  assert.equal(A.summarize(trials, answers).overall.correct, 2);
  at = A.answer(trials, answers, at, trials[1].real);
  assert.equal(at, 2);
  const s = A.summarize(trials, answers);
  assert.equal(s.overall.total, 3);
  assert.equal(s.overall.correct, 3);
  // Back never goes before the first trial, and a bad guess changes nothing.
  assert.equal(A.back(0), 0);
  assert.equal(A.answer(trials, answers, 0, "C"), 0);
  assert.equal(answers[trials[0].index], trials[0].real);
});

// A generated set, when one is named: PIANO_LISTEN_SET=<folder> node --test ...
const setDir = process.env.PIANO_LISTEN_SET;
test("a generated set's manifest names files that exist, one recording and one render per pair", { skip: !setDir }, async () => {
  const { existsSync, statSync } = await import("node:fs");
  const { join } = await import("node:path");
  const box = {};
  box.window = box;
  vm.runInNewContext(readFileSync(join(setDir, "manifest.js"), "utf8"), box);
  const m = box.PIANO_LISTEN;
  assert.equal(m.format, "note.piano-listen/1");
  assert.ok(m.items.length > 0);
  // A preference set (M5: two renders, no recording) asks its own question
  // and names what each clip is.
  if (m.kind !== undefined) {
    assert.equal(m.kind, "prefer");
    assert.ok(m.question && m.engine_label && m.recording_label);
  }
  for (const it of m.items) {
    // A set may name its own groups of pairs (`registers`, M9's A/B).
    const groups = m.registers || A.REGISTERS;
    assert.ok(groups.includes(it.register) && A.DYNAMICS.includes(it.dynamic), it.id);
    for (const f of [it.recording, it.engine]) {
      assert.ok(existsSync(join(setDir, f)), f);
      assert.ok(statSync(join(setDir, f)).size > 44, f);
    }
  }
  const trials = A.makeTrials(m.items, { seed: 1 });
  assert.equal(trials.length, m.items.length);
});
