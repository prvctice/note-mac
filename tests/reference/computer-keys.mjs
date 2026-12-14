/** Key -> semitones above the keyboard's lowest key. */
export const KEYMAP = new Map([
    ['a', 0], ['w', 1], ['s', 2], ['e', 3], ['d', 4], ['f', 5], ['t', 6], ['g', 7], ['y', 8], ['h', 9], ['u', 10], ['j', 11],
    ['k', 12], ['o', 13], ['l', 14], ['p', 15], [';', 16], ["'", 17],
]);
export function attachComputerKeys(target, bus, host) {
    const held = new Map();
    target.addEventListener('keydown', (e) => {
        if (e.repeat)
            return;
        // Cmd+S saves, Cmd+Z undoes — neither should play a note or move the
        // octave. Shift stays out of this: it is part of ordinary typing.
        // keyup is deliberately NOT guarded, so a key pressed plain and released
        // under a modifier still clears itself.
        if (e.metaKey || e.ctrlKey || e.altKey)
            return;
        if (e.key === 'Escape') {
            host.escape();
            return;
        }
        const el = e.target, plays = host.plays;
        // A text field, or the keys playing something else (the drums: host.plays, src/input/keys-target.ts): no note
        // starts. Focus never decides what they play.
        if (el && el.closest && el.closest('input,select,textarea,[contenteditable="true"]'))
            return;
        if (plays && !plays.call(host))
            return;
        const kl = e.key.toLowerCase();
        if (kl === 'z') {
            host.octave(-1);
            return;
        }
        if (kl === 'x') {
            host.octave(1);
            return;
        }
        const offset = KEYMAP.get(kl);
        if (offset === undefined || held.has(kl))
            return;
        host.ensureAudio();
        // The pitch is held before the note plays, so its key-up releases it even if a destination throws.
        const note = bus.normalize({ source: 'computer', offset });
        held.set(kl, note.midi);
        bus.on(note);
    });
    target.addEventListener('keyup', (e) => {
        const kl = e.key.toLowerCase();
        const midi = held.get(kl);
        held.delete(kl);
        if (midi !== undefined)
            bus.off({ source: 'computer', midi });
    });
    return { reset() { held.clear(); }, held };
}
