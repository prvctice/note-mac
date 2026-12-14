// The listening page: loads a set written by `piano-study listen`
// (`<set>/manifest.js`, which sets window.PIANO_LISTEN, and its WAVs),
// runs a blind "which one is the real piano?" session planned by abx.js, and shows and keeps the
// results (localStorage, and a JSON download).
//
// A manifest with `"kind": "prefer"` (`piano-study release-listen`, M5)
// has no recording: each pair is two renders, and the page asks its own
// `question` and counts how often the "engine" clip (`engine_label`) is
// picked over the other (`recording_label`); the plan, the order and the
// scoring are the same. Such a set may name its own groups of pairs in
// `registers` (each item's `register` is one of them) and their heading in
// `register_label` (the M9 A/B: the app before against the new Piano, and
// the tested voice against it); otherwise the groups are the registers.
//
// Open: index.html?set=<folder of the set> (a file:// URL or a path
// relative to this page; default "set", e.g. a symlink beside the page).
(function () {
  "use strict";
  var Abx = window.PianoAbx;
  var params = new URLSearchParams(location.search);
  var set = (params.get("set") || "set").replace(/\/+$/, "");
  var $ = function (id) { return document.getElementById(id); };
  var show = function (id) {
    document.querySelectorAll("section").forEach(function (s) { s.classList.toggle("on", s.id === id); });
  };

  var manifest = null;
  var trials = [];
  var answers = {};
  var current = 0;
  var heard = {};
  var audio = new Audio();
  var playing = null;
  var session = null;

  function stop() {
    audio.pause();
    playing = null;
    document.querySelectorAll("[data-play]").forEach(function (b) { b.classList.remove("playing"); });
  }

  function play(which) {
    var t = trials[current];
    var file = which === "a" ? t.a : t.b;
    stop();
    audio.src = set + "/" + file;
    audio.currentTime = 0;
    audio.play();
    playing = which;
    document.querySelector('[data-play="' + which + '"]').classList.add("playing");
    heard[which] = true;
    if (heard.a && heard.b) {
      document.querySelectorAll("[data-guess]").forEach(function (b) { b.disabled = false; });
    }
  }
  audio.addEventListener("ended", stop);

  function checks(containerId, values, name) {
    var box = $(containerId);
    box.innerHTML = "";
    values.forEach(function (v) {
      var n = manifest.items.filter(function (it) { return it[name] === v; }).length;
      if (!n) return;
      var label = document.createElement("label");
      label.innerHTML = '<input type="checkbox" checked value="' + v + '"> ' + v + " (" + n + ")";
      box.appendChild(label);
    });
  }
  function checked(containerId) {
    return Array.prototype.map.call($(containerId).querySelectorAll("input:checked"), function (i) { return i.value; });
  }

  // The preference mode's words (M5).
  function prefer() {
    return Boolean(manifest && manifest.kind === "prefer");
  }
  // The set's groups of pairs (its registers unless it names its own).
  function registers() {
    return (manifest && manifest.registers) || Abx.REGISTERS;
  }
  function engineLabel() {
    return manifest.engine_label || "first kind";
  }
  function words() {
    if (!prefer()) return;
    if (manifest.intro) $("intro").textContent = manifest.intro;
    $("caveat").textContent = "Misclicked? Back returns to the question before, and your new answer replaces the old one.";
    if (manifest.question) $("question").textContent = manifest.question;
    var pick = manifest.pick || "sounds more real";
    document.querySelectorAll("[data-guess]").forEach(function (b) {
      b.textContent = (b.getAttribute("data-guess") === "A" ? "1 " : "2 ") + pick;
    });
    $("results-note").textContent = "Chance: the probability of picking the " + engineLabel() +
      " at least that many times by tossing a coin. Far above half means they sound more real than the " +
      (manifest.recording_label || "other kind") + "; far below half, the opposite; about half, no difference you could hear.";
  }

  function setup() {
    words();
    $("set-info").textContent = manifest.items.length + " pairs, " + manifest.seconds + " s each, from " + set + ".";
    checks("registers", registers(), "register");
    var legend = document.querySelector("#registers").parentNode.querySelector("legend");
    if (legend && manifest.register_label) legend.textContent = manifest.register_label;
    checks("dynamics", Abx.DYNAMICS, "dynamic");
    $("seed").value = 1 + Math.floor(Math.random() * 999999);
    show("setup");
  }

  function showTrial() {
    var t = trials[current];
    heard = {};
    var notes = (session && session.notes) || {};
    $("note").value = notes[t.index] || "";
    $("trial-title").textContent = "Trial " + (current + 1) + " of " + trials.length;
    $("trial-meta").textContent = t.key + ", " + t.dynamic;
    // A trial answered before (reached with Back) can be answered again at
    // once; a new one waits until both clips have been heard.
    var before = answers[t.index];
    document.querySelectorAll("[data-guess]").forEach(function (b) { b.disabled = !before; });
    $("answered").textContent = before ? "Your answer: " + (before === "A" ? "1" : "2") + (prefer() ? "" : " is real") + ". Pick again to change it." : "";
    $("back").disabled = current === 0;
    stop();
  }

  function save() {
    var all = JSON.parse(localStorage.getItem("piano-listen-results") || "[]");
    all = all.filter(function (s) { return s.started !== session.started; });
    all.push(session);
    localStorage.setItem("piano-listen-results", JSON.stringify(all));
  }

  function results() {
    stop();
    var s = Abx.summarize(trials, answers);
    session.finished = new Date().toISOString();
    session.summary = s;
    save();
    var pct = function (x) { return x.total ? Math.round((100 * x.correct) / x.total) + " %" : "-"; };
    var picked = prefer() ? "picked the " + engineLabel() : "picked the real piano";
    $("overall").textContent = s.overall.correct + " of " + s.overall.total + " " + picked + " (" + pct(s.overall) + "), chance " + s.overall.chance.toFixed(3) + ".";
    var rows = "<tr><th>" + (manifest.register_label || "Register") + "</th><th>Dynamic</th><th>" + (prefer() ? "Picked the " + engineLabel() : "Picked the real one") + "</th><th>Of</th><th>Chance</th></tr>";
    registers().forEach(function (r) {
      Abx.DYNAMICS.forEach(function (d) {
        var c = s.cell[r + " " + d];
        if (!c) return;
        rows += "<tr><td>" + r + "</td><td>" + d + '</td><td class="n">' + c.correct + '</td><td class="n">' + c.total + '</td><td class="n">' + c.chance.toFixed(3) + "</td></tr>";
      });
      var g = s.register[r];
      if (g) rows += "<tr><th>" + r + "</th><th>all</th><th class=\"n\">" + g.correct + '</th><th class="n">' + g.total + '</th><th class="n">' + g.chance.toFixed(3) + "</th></tr>";
    });
    $("by-cell").innerHTML = rows;
    var notes = session.notes || {};
    var list = trials.filter(function (t) { return notes[t.index]; }).map(function (t) {
      var esc = function (x) { return x.replace(/[&<>]/g, function (c) { return {"&": "&amp;", "<": "&lt;", ">": "&gt;"}[c]; }); };
      return "<li>" + t.key + ", " + t.dynamic + ": " + esc(notes[t.index]) + "</li>";
    });
    $("notes").innerHTML = list.length ? "<p>Your notes:</p><ul>" + list.join("") + "</ul>" : "";
    show("results");
  }

  $("start").addEventListener("click", function () {
    var seed = parseInt($("seed").value, 10) || 1;
    var options = { seed: seed, repeats: parseInt($("repeats").value, 10) || 1, registers: checked("registers"), dynamics: checked("dynamics") };
    trials = Abx.makeTrials(manifest.items, options);
    if (!trials.length) return;
    answers = {};
    current = 0;
    session = { started: new Date().toISOString(), set: set, options: options, trials: trials, answers: answers };
    showTrial();
    show("trial");
  });
  document.querySelectorAll("[data-play]").forEach(function (b) {
    b.addEventListener("click", function () { play(b.getAttribute("data-play")); });
  });
  $("stop").addEventListener("click", stop);
  document.querySelectorAll("[data-guess]").forEach(function (b) {
    b.addEventListener("click", function () {
      var t = trials[current];
      if (!(heard.a && heard.b) && !answers[t.index]) return;
      var note = $("note").value.trim();
      var notes = session.notes || (session.notes = {});
      if (note) notes[t.index] = note; else delete notes[t.index];
      current = Abx.answer(trials, answers, current, b.getAttribute("data-guess"));
      save();
      if (current >= trials.length) results(); else showTrial();
    });
  });
  // Back one question: its answer stays saved until it is answered again.
  $("back").addEventListener("click", function () {
    if (current === 0) return;
    current = Abx.back(current);
    save();
    showTrial();
  });
  $("finish").addEventListener("click", results);
  $("again").addEventListener("click", setup);
  $("download").addEventListener("click", function () {
    // Every session this browser has kept, newest last, so nothing answered
    // earlier is left behind.
    var all = JSON.parse(localStorage.getItem("piano-listen-results") || "[]");
    var blob = new Blob([JSON.stringify(all, null, 2)], { type: "application/json" });
    var a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "piano-listen-all-" + session.started.replace(/[:.]/g, "-") + ".json";
    a.click();
  });

  // Load the set's manifest as a script (fetch is refused on file://).
  var script = document.createElement("script");
  script.src = set + "/manifest.js";
  script.onload = function () {
    manifest = window.PIANO_LISTEN;
    if (!manifest || !manifest.items || !manifest.items.length) {
      $("load-message").innerHTML = '<span class="error">The set has no pairs.</span>';
      return;
    }
    setup();
  };
  script.onerror = function () {
    $("load-message").innerHTML = '<span class="error">No listening set at ' + set + '/manifest.js.</span> Write one with <code>piano-study listen --tables &lt;tables.json&gt; --out &lt;folder&gt;</code> and open this page with <code>?set=&lt;folder&gt;</code>.';
  };
  document.head.appendChild(script);
})();
