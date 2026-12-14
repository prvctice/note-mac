// Frozen setup oracle; its two original track helpers are frozen here too.
const trackCount = count => Number.isInteger(count) && count >= 1 ? count : 2;
const trackIds = (count = 2) => Array.from({length: count}, (_, t) => t);
const clone = (value) => JSON.parse(JSON.stringify(value));
export function createSetups(host) {
    async function apply(setup, open) {
        host.releaseAll();
        host.click.stop();
        // A setup without a loop keeps the current one: its tracks keep what they play while the selection changes.
        const looper = host.looper();
        if (setup.loop)
            looper?.load?.(setup.loop, 'Setup loop ready · paused');
        else
            host.instruments.keepTrackInstruments(host.settings().instrument);
        const settings = host.adopt(setup.settings);
        // A fresh load opens every session with the click off; a setup carries its own.
        settings.metronomeOn = !!setup.settings.metronomeOn;
        host.save();
        host.applyGround();
        host.buildKeyboard();
        host.applyKeyboardMin();
        host.applySound();
        host.publishMixer();
        host.refreshControls();
        host.click.showTempo();
        const ready = await host.instruments.select((setup.loop ? host.instruments.armedInstrument() : null) || host.settings().instrument) !== false;
        if (!ready && open)
            return false;
        host.setMuted(!!setup.muted || host.hardMuted());
        if (host.settings().metronomeOn)
            host.click.start();
        host.click.sync();
        return ready;
    }
    function capture() {
        const looper = host.looper();
        return { version: 1, muted: host.muted(), settings: clone(host.settings()),
            loop: looper?.snapshot?.() || null };
    }
    async function restore(setup) {
        if (!setup || setup.version !== 1 || !setup.settings)
            throw new Error('This setup cannot be opened.');
        if (host.recording())
            throw new Error('Finish your recording before opening a setup.');
        const previous = capture(), loopBefore = !!previous.loop, looper = host.looper();
        // An empty loop is not in the setup, but its tracks can still have instruments: put them back as they were.
        const tracksBefore = looper?.instrument ? trackIds(trackCount(looper.tracks)).map(t => looper.instrument(t)) : null;
        if (await apply(setup, true))
            return;
        await apply(previous, false);
        if (!loopBefore) {
            if (setup.loop)
                looper?.clear?.();
            if (tracksBefore)
                tracksBefore.forEach((id, t) => { looper.setInstrument(t, id); });
        }
        throw new Error('This setup could not open because the piano samples did not load. Your current setup is unchanged; try again.');
    }
    return { capture, restore, apply };
}
