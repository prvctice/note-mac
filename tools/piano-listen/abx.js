// Blind "which one is the real piano?" test for the synthesized piano: the trial plan and the scoring,
// with no page or audio in it, so it can be checked headlessly
// (abx.test.mjs). The page (index.html) loads this as a classic script
// (it runs from file://, where module scripts are refused) and finds it as
// `PianoAbx`; the test loads it the same way into a sandbox.
(function (root) {
  "use strict";

  // A small seeded generator (mulberry32): the same seed gives the same
  // session, so a run can be repeated.
  function rng(seed) {
    var s = seed >>> 0;
    return function () {
      s = (s + 0x6d2b79f5) >>> 0;
      var t = s;
      t = Math.imul(t ^ (t >>> 15), t | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function shuffle(list, random) {
    var a = list.slice();
    for (var i = a.length - 1; i > 0; i--) {
      var j = Math.floor(random() * (i + 1));
      var t = a[i];
      a[i] = a[j];
      a[j] = t;
    }
    return a;
  }

  // The trials for a session: every chosen item `repeats` times, in a
  // random order; in each, clip 1 (A) is the recording or the engine at
  // random, and the listener picks which clip is the real piano.
  function makeTrials(items, options) {
    var o = options || {};
    var random = rng(o.seed === undefined ? 1 : o.seed);
    var repeats = Math.max(1, Math.floor(o.repeats || 1));
    var chosen = items.filter(function (it) {
      return (!o.registers || o.registers.indexOf(it.register) >= 0) &&
        (!o.dynamics || o.dynamics.indexOf(it.dynamic) >= 0);
    });
    var plan = [];
    for (var r = 0; r < repeats; r++) {
      for (var i = 0; i < chosen.length; i++) plan.push(chosen[i]);
    }
    return shuffle(plan, random).map(function (it, n) {
      var aIsRecording = random() < 0.5;
      return {
        index: n,
        id: it.id,
        key: it.key,
        register: it.register,
        dynamic: it.dynamic,
        a: aIsRecording ? it.recording : it.engine,
        b: aIsRecording ? it.engine : it.recording,
        aIs: aIsRecording ? "recording" : "engine",
        // The clip that is the real piano: what the listener has to pick.
        real: aIsRecording ? "A" : "B",
      };
    });
  }

  // Whether a guess ("A" or "B", shown as 1 and 2) picks the real piano.
  function isCorrect(trial, guess) {
    return guess === trial.real;
  }

  // P(at least k right of n) by guessing (one-sided binomial, p = 1/2).
  function chance(k, n) {
    if (n === 0) return 1;
    var total = 0;
    var c = 1; // C(n, 0)
    for (var i = 0; i <= n; i++) {
      if (i >= k) total += c;
      c = (c * (n - i)) / (i + 1);
    }
    return total / Math.pow(2, n);
  }

  function tally() {
    return { correct: 0, total: 0 };
  }

  // Correct / total overall, per register, per dynamic and per register x
  // dynamic, for the answered trials. `answers` maps a trial index to "A"
  // or "B".
  function summarize(trials, answers) {
    var out = { overall: tally(), register: {}, dynamic: {}, cell: {} };
    trials.forEach(function (t) {
      var g = answers[t.index];
      if (g !== "A" && g !== "B") return;
      var ok = isCorrect(t, g) ? 1 : 0;
      var cellKey = t.register + " " + t.dynamic;
      [out.overall,
        out.register[t.register] || (out.register[t.register] = tally()),
        out.dynamic[t.dynamic] || (out.dynamic[t.dynamic] = tally()),
        out.cell[cellKey] || (out.cell[cellKey] = tally())].forEach(function (s) {
        s.correct += ok;
        s.total += 1;
      });
    });
    function withChance(s) {
      s.chance = chance(s.correct, s.total);
      return s;
    }
    withChance(out.overall);
    ["register", "dynamic", "cell"].forEach(function (g) {
      Object.keys(out[g]).forEach(function (k) { withChance(out[g][k]); });
    });
    return out;
  }

  // Moving through a session. `answer` records the guess for the trial at
  // position `at` (replacing any earlier one) and returns the next
  // position; `back` returns the previous position (never before the
  // first), whose answer stays in `answers` until it is answered again, so
  // the results always count each trial's final answer.
  function answer(trials, answers, at, guess) {
    if (at < 0 || at >= trials.length || (guess !== "A" && guess !== "B")) return at;
    answers[trials[at].index] = guess;
    return at + 1;
  }
  function back(at) {
    return Math.max(0, at - 1);
  }

  var api = {
    rng: rng,
    answer: answer,
    back: back,
    shuffle: shuffle,
    makeTrials: makeTrials,
    isCorrect: isCorrect,
    chance: chance,
    summarize: summarize,
    REGISTERS: ["bass", "middle", "treble"],
    DYNAMICS: ["soft", "medium", "loud"],
  };
  root.PianoAbx = api;
})(typeof globalThis !== "undefined" ? globalThis : this);
