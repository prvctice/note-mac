#include "Processor.h"
#include <cmath>

namespace {
constexpr int stateMagic = 0x4e544931; // NTI1
constexpr int stateVersion = 4;
constexpr float minimumDB = -60.0f;
constexpr int soundControls = 6;
constexpr int firstControls = 5; // Glide came later and is stored last
constexpr int stateFloats = firstControls + 1;
using ID = juce::ParameterID;
constexpr juce::int64 largestFile = 512 * 1024 * 1024;
enum Stored { noInstrument, wholeInstrument, namedInstrument };

// A published engine nobody renders any more. Ordinary threads only.
void discard(std::atomic<void*>& slot)
{
    if (auto* engine = slot.exchange(nullptr)) note_destroy(engine);
}
}

NoteProcessor::NoteProcessor()
    : AudioProcessor(BusesProperties().withOutput("Output", juce::AudioChannelSet::stereo(), true))
{
    juce::StringArray names;
    // Preserve the eleven automation positions, including normalized VST3 values.
    for (uint32_t n = 0; n < savedSounds; ++n)
        if (n != note_initial_instrument())
            names.add(juce::String::fromUTF8(note_name(n)));
    addParameter(instrument = new juce::AudioParameterChoice(ID{"instrument", 1}, "Instrument", names, 0));

    // Keep stable host lanes across patches. Zero means the actual stock setting.
    constexpr const char* ids[] = {"padX", "padY", "knob1", "knob2", "knob3"};
    constexpr const char* labels[] = {"Pad X", "Pad Y", "Control 1", "Control 2", "Control 3"};
    const auto addControl = [this](int i, ID id, const char* label) {
        addParameter(controls[(size_t)i] = new juce::AudioParameterFloat(
            id, label, juce::NormalisableRange<float>(-100.0f, 100.0f, 0.1f), 0.0f,
            juce::AudioParameterFloatAttributes().withLabel("%")));
    };
    for (int i = 0; i < firstControls; ++i) addControl(i, ID{ids[i], 1}, labels[i]);

    addParameter(output = new juce::AudioParameterFloat(
        ID{"output", 1}, "Output", juce::NormalisableRange<float>(minimumDB, 0.0f, 0.1f), -6.0f,
        juce::AudioParameterFloatAttributes().withLabel("dB").withStringFromValueFunction(
            [](float db, int) { return db <= minimumDB ? juce::String("Mute") : juce::String(db, 1); })
            .withValueFromStringFunction([this](const juce::String& value) {
                auto text = value.trim();
                if (text.endsWithIgnoreCase("db")) text = text.dropLastCharacters(2).trimEnd();
                if (text.equalsIgnoreCase("Mute") || text.equalsIgnoreCase("-inf")
                    || text == juce::String::fromUTF8("-∞")) return minimumDB;
                // Hosts can submit arbitrary text. Never interpret a typo as full gain.
                const auto digits = text.startsWithChar('-') || text.startsWithChar('+')
                    ? text.substring(1) : text;
                if (!digits.containsAnyOf("0123456789") || !digits.containsOnly("0123456789.")
                    || digits.indexOfChar('.') != digits.lastIndexOfChar('.')) return output->get();
                const auto db = text.getFloatValue();
                return std::isfinite(db) && db <= 0.f ? std::max(minimumDB, db) : output->get();
            })));
    // Append the lane with a newer AU version hint. Older sessions restore
    // model 0 even if another patch was active when the session was saved.
    addParameter(pianoModel = new juce::AudioParameterChoice(ID{"pianoModel", 2}, "Piano model",
        juce::StringArray{note_name(0), note_name(note_initial_instrument())}, 1));
    juce::StringArray later {"Off"};
    for (uint32_t n = savedSounds; n < note_count(); ++n) later.add(juce::String::fromUTF8(note_name(n)));
    later.add("Loaded");
    addParameter(moreInstruments = new juce::AudioParameterChoice(ID{"moreInstruments", 3},
        "More instruments", later, 0));
    addControl(firstControls, ID{"glide", 3}, "Glide");
    for (auto& value : loadedDefaults) value.store(0.5f);
    for (auto& counter : hits) counter.store(0);
    clearKeys();
}

NoteProcessor::~NoteProcessor()
{
    {
        const juce::ScopedLock lock(building);
        ++request;
    }
    loader.removeAllJobs(true, -1);
    cancelPendingUpdate();
    stopTimer();
    discard(incoming);
    discard(outgoing);
}

int NoteProcessor::selectedPatch() const noexcept
{
    if (const int more = moreInstruments->getIndex()) return savedSounds - 1 + more;
    const int index = instrument->getIndex();
    return index == 0 && pianoModel->getIndex() == 1 ? (int)note_initial_instrument() : index;
}

void NoteProcessor::choosePatch(int patch)
{
    if (patch < 0 || patch > loadedSound) return;
    {
        const juce::ScopedLock lock(building);
        problem.clear();
    }
    const bool studio = patch == (int)note_initial_instrument();
    const auto change = [](juce::AudioParameterChoice& lane, int index) {
        if (lane.getIndex() == index) return;
        lane.beginChangeGesture();
        lane.setValueNotifyingHost(lane.convertTo0to1((float)index));
        lane.endChangeGesture();
    };
    if (patch >= savedSounds)
    {
        change(*moreInstruments, patch - savedSounds + 1);
        return;
    }
    if (studio || patch == 0) change(*pianoModel, studio ? 1 : 0);
    change(*instrument, studio ? 0 : patch);
    change(*moreInstruments, 0);
}

float NoteProcessor::defaultOf(int sound, int control) const
{
    return sound == loadedSound ? loadedDefaults[(size_t) control].load()
                                : note_default((uint32_t) sound, (uint32_t) control);
}

float NoteProcessor::soundValue(int sound, int control, float offset) const
{
    const float base = defaultOf(sound, control);
    // A stock value at either end still needs the full sweep of the knob.
    if (base <= 0.0f || base >= 1.0f)
        return juce::jlimit(0.0f, 1.0f, base + offset * 0.01f);
    return base + offset * 0.01f * (offset < 0 ? base : 1.0f - base);
}

bool NoteProcessor::isBusesLayoutSupported(const BusesLayout& layout) const
{
    return layout.getMainInputChannelSet().isDisabled()
        && layout.getMainOutputChannelSet() == juce::AudioChannelSet::stereo();
}

float NoteProcessor::targetGain() const
{
    return juce::Decibels::decibelsToGain(output->get(), minimumDB);
}

void NoteProcessor::prepareToPlay(double rate, int)
{
    {
        const juce::ScopedLock lock(building);
        discard(incoming);
        discard(outgoing);
        engine.reset();
        engine.reset(note_create_loaded(rate, held.source.get()));
        if (!engine && held.source)
        {
            // The stock sounds still play. The loaded seat stays silent.
            engine.reset(note_create(rate));
            problem = "The instrument could not be prepared at this sample rate.";
            ++changes;
        }
        preparedRate = rate;
    }
    failed.store(!engine);
    clearKeys();
    playingKey = -1;
    transportRunning = false;
    currentSound = selectedPatch();
    setLatencySamples(engine ? (int) note_latency(engine.get()) : 0);
    if (engine)
    {
        note_instrument(engine.get(), (uint32_t) currentSound);
        level.reset(rate, 0.012);
        level.setCurrentAndTargetValue(targetGain());
    }
}

void NoteProcessor::releaseResources()
{
    {
        const juce::ScopedLock lock(building);
        preparedRate = 0;
        discard(incoming);
        discard(outgoing);
    }
    engine.reset();
    clearKeys();
    playingKey = -1;
    requestedKey.store(-1);
}

void NoteProcessor::clearKeys()
{
    for (auto& k : keys) k.store(false, std::memory_order_relaxed);
}

void NoteProcessor::reset()
{
    if (engine) note_reset(engine.get());
    transportRunning = false;
    playingKey = -1;
    requestedKey.store(-1);
    clearKeys();
    peak.store(0.0f);
}

// The transport stopped: every key and pedal comes up, and what was played rings
// out through the room. A host that wants silence calls reset().
void NoteProcessor::releaseAll()
{
    for (uint8_t channel = 0; channel < 16; ++channel)
    {
        dispatch((uint8_t)(0xb0 | channel), 64, 0);
        dispatch((uint8_t)(0xb0 | channel), 123, 0);
        dispatch((uint8_t)(0xe0 | channel), 0, 64); // Only for the next notes: these are released.
    }
    playingKey = -1;
    requestedKey.store(-1);
}

void NoteProcessor::dispatch(uint8_t status, uint8_t a, uint8_t b)
{
    const int kind = status & 0xf0;
    if (a > 127 || b > 127) return;
    if (kind == 0x80 || kind == 0x90)
    {
        const bool down = kind == 0x90 && b != 0;
        if (down)
        {
            const auto next = (hits[a].load(std::memory_order_relaxed) + 128u) & ~127u;
            hits[a].store(next | b, std::memory_order_relaxed);
        }
        keys[a].store(down, std::memory_order_relaxed);
    }
    else if (kind == 0xb0 && (a == 120 || a == 123))
        clearKeys();
    note_event(engine.get(), status, a, b);
}

void NoteProcessor::processBlock(juce::AudioBuffer<float>& audio, juce::MidiBuffer& midi)
{
    juce::ScopedNoDenormals denormals;
    const int frames = audio.getNumSamples();
    // Take a newly loaded engine. The old one waits to be freed elsewhere.
    if (incoming.load() != nullptr && outgoing.load() == nullptr)
    {
        swapping.store(true);
        if (auto* next = incoming.exchange(nullptr))
        {
            outgoing.store(engine.release());
            engine.reset(next);
            failed.store(false);
            currentSound = -1;
        }
        swapping.store(false);
    }
    if (!engine || audio.getNumChannels() != 2)
    {
        audio.clear();
        midi.clear();
        return;
    }
    if (auto* playhead = getPlayHead())
        if (auto position = playhead->getPosition())
        {
            const bool running = position->getIsPlaying();
            if (transportRunning && !running) releaseAll();
            // Every bounce starts from a new engine, so two of the same song match.
            // reset() leaves the chorus, rotors and tape where they had turned to.
            if (!transportRunning && running && isNonRealtime()) prepareToPlay(getSampleRate(), frames);
            transportRunning = running;
        }

    const int sound = selectedPatch();
    if (sound != currentSound)
    {
        currentSound = sound;
        note_instrument(engine.get(), (uint32_t) sound);
        clearKeys();
        playingKey = -1;
    }
    const auto value = [&](int i) { return soundValue(sound, i, controls[(size_t)i]->get()); };
    note_controls(engine.get(), value(0), value(1), value(2), value(3), value(4), value(5));
    level.setTargetValue(targetGain());
    const int requested = requestedKey.load();
    if (playingKey != requested)
    {
        if (playingKey >= 0) dispatch(0x8f, (uint8_t)playingKey, 0);
        if (requested >= 0) dispatch(0x9f, (uint8_t)requested, 88);
        playingKey = requested;
    }

    auto* left = frames > 0 ? audio.getWritePointer(0) : nullptr;
    auto* right = frames > 0 ? audio.getWritePointer(1) : nullptr;
    int cursor = 0;
    const auto renderTo = [&](int end) {
        if (end <= cursor) return;
        note_render(engine.get(), left + cursor, right + cursor, (uint32_t)(end - cursor));
        cursor = end;
    };
    // Never allocate a MidiMessage for SysEx or quantize a note to a block edge.
    for (const auto packet : midi)
    {
        if (packet.numBytes != 3 || packet.data[0] >= 0xf0) continue;
        renderTo(juce::jlimit(0, frames, packet.samplePosition));
        dispatch(packet.data[0], packet.data[1], packet.data[2]);
    }
    midi.clear();
    renderTo(frames);

    float maximum = 0.0f;
    for (int i = 0; i < frames; ++i)
    {
        const float gain = level.getNextValue();
        auto safe = [gain](float sample) {
            return std::isfinite(sample) ? juce::jlimit(-0.98f, 0.98f, sample * gain) : 0.0f;
        };
        left[i] = safe(left[i]);
        right[i] = safe(right[i]);
        maximum = std::max(maximum, std::max(std::abs(left[i]), std::abs(right[i])));
    }
    if (maximum > peak.load(std::memory_order_relaxed)) peak.store(maximum, std::memory_order_relaxed);
}

void NoteProcessor::getStateInformation(juce::MemoryBlock& dest)
{
    juce::MemoryOutputStream stream(dest, false);
    stream.writeInt(stateMagic);
    stream.writeInt(stateVersion);
    stream.writeInt(instrument->getIndex());
    for (int i = 0; i < firstControls; ++i) stream.writeFloat(controls[(size_t)i]->get());
    stream.writeFloat(output->get());
    stream.writeInt(showScene.load() ? 1 : 0);
    stream.writeInt(pattern.load());
    stream.writeInt(pianoModel->getIndex());
    stream.writeInt(moreInstruments->getIndex());
    stream.writeFloat(controls[(size_t)firstControls]->get());
    const juce::ScopedLock lock(building);
    const auto size = (juce::int64) held.file.getSize();
    const auto kind = held.id.isEmpty() ? noInstrument
        : size > 0 && size <= embedLimit ? wholeInstrument : namedInstrument;
    stream.writeInt(kind);
    if (kind == noInstrument) return;
    stream.writeString(held.id);
    stream.writeString(held.name);
    stream.writeString(held.hash);
    if (kind == wholeInstrument)
    {
        stream.writeInt((int) size);
        stream.write(held.file.getData(), held.file.getSize());
    }
}

void NoteProcessor::setStateInformation(const void* bytes, int length)
{
    constexpr int v1Bytes = 12 + 4 * stateFloats;
    if (bytes == nullptr || length < v1Bytes) return;
    juce::MemoryInputStream stream(bytes, (size_t) length, false);
    if (stream.readInt() != stateMagic) return;
    const int version = stream.readInt();
    if (!((version == 1 && length == v1Bytes) || (version == 2 && length == v1Bytes + 8)
          || (version == 3 && length == v1Bytes + 12)
          || (version == stateVersion && length >= v1Bytes + 24))) return;
    const auto sound = stream.readInt();
    if (sound < 0 || sound >= instrument->choices.size()) return;
    float values[stateFloats];
    for (auto& v : values)
    {
        v = stream.readFloat();
        if (!std::isfinite(v)) return;
    }
    for (int i = 0; i < firstControls; ++i)
        if (std::abs(values[i]) > 100.0f) return;
    if (values[firstControls] < minimumDB || values[firstControls] > 0.0f) return;
    const int show = version == 1 ? 1 : stream.readInt();
    const int shape = version == 1 ? 0 : stream.readInt();
    const int model = version < 3 ? 0 : stream.readInt();
    if (shape < 0 || shape >= 6 || (show != 0 && show != 1) || (model != 0 && model != 1)) return;
    int more = 0, kind = noInstrument;
    float glide = 0.0f;
    Instrument stored;
    juce::MemoryBlock file;
    if (version == stateVersion)
    {
        more = stream.readInt();
        glide = stream.readFloat();
        kind = stream.readInt();
        if (more < 0 || more >= moreInstruments->choices.size()
            || !std::isfinite(glide) || std::abs(glide) > 100.0f
            || kind < noInstrument || kind > namedInstrument) return;
        if (kind != noInstrument)
        {
            stored.id = stream.readString();
            stored.name = stream.readString();
            stored.hash = stream.readString();
            if (stored.id.isEmpty()) return;
        }
        if (kind == wholeInstrument)
        {
            const auto size = stream.readInt();
            if (size <= 0 || size != stream.getNumBytesRemaining()) return;
            stream.readIntoMemoryBlock(file, size);
        }
        if (!stream.isExhausted()) return;
    }
    juce::String unused;
    if (kind == wholeInstrument)
    {
        auto opened = openInstrument(file, unused);
        if (opened.source) stored = std::move(opened);
        // Kept as it came, so saving again cannot lose what this build cannot read.
        else stored.file = std::move(file);
    }
    else if (kind == namedInstrument)
    {
        // Only the very same instrument may stand in for the file.
        juce::MemoryBlock packed;
        if (packFromLibrary(stored.id, packed).isEmpty())
        {
            auto opened = openInstrument(std::move(packed), unused);
            if (opened.hash == stored.hash) stored = std::move(opened);
        }
    }
    restore(std::move(stored));
    showScene.store(show != 0);
    pattern.store(shape);
    for (int i = 0; i < firstControls; ++i) *controls[(size_t)i] = values[i];
    *controls[(size_t)firstControls] = glide;
    *output = values[firstControls];
    *pianoModel = model;
    *instrument = sound;
    *moreInstruments = more;
}

NoteProcessor::Instrument NoteProcessor::openInstrument(juce::MemoryBlock file, juce::String& error)
{
    char message[512] {};
    Instrument result;
    result.source = std::shared_ptr<void>(
        note_source_open(static_cast<const uint8_t*>(file.getData()), file.getSize(), message, sizeof(message)),
        note_source_destroy);
    if (!result.source)
    {
        error = juce::String::fromUTF8(message);
        return {};
    }
    result.id = juce::String::fromUTF8(note_source_id(result.source.get()));
    result.name = juce::String::fromUTF8(note_source_name(result.source.get()));
    result.hash = juce::String::fromUTF8(note_source_hash(result.source.get()));
    result.file = std::move(file);
    return result;
}

// Returns why it could not be read, or nothing.
juce::String NoteProcessor::packFromLibrary(const juce::String& id, juce::MemoryBlock& file)
{
    char message[512] {};
    const std::unique_ptr<void, decltype(&note_bytes_destroy)> bytes {
        note_library_pack(id.toRawUTF8(), message, sizeof(message)), note_bytes_destroy};
    if (!bytes) return juce::String::fromUTF8(message);
    file.replaceAll(note_bytes_data(bytes.get()), (size_t) note_bytes_size(bytes.get()));
    return {};
}

std::vector<std::pair<juce::String, juce::String>> NoteProcessor::libraryInstruments()
{
    const std::unique_ptr<void, decltype(&note_bytes_destroy)> bytes {note_library_list(), note_bytes_destroy};
    std::vector<std::pair<juce::String, juce::String>> found;
    for (const auto& line : juce::StringArray::fromLines(juce::String::fromUTF8(
             reinterpret_cast<const char*>(note_bytes_data(bytes.get())), (int) note_bytes_size(bytes.get()))))
        if (line.containsChar('\t'))
            found.emplace_back(line.upToFirstOccurrenceOf("\t", false, false),
                               line.fromFirstOccurrenceOf("\t", false, false));
    return found;
}

// Builds the engine outside the lock, so the host can save meanwhile. False when
// a later request replaced this one or the engine could not be prepared.
bool NoteProcessor::publish(Instrument next, int asked, bool choose)
{
    for (;;)
    {
        double rate;
        {
            const juce::ScopedLock lock(building);
            if (asked != request) return false;
            rate = preparedRate;
        }
        std::unique_ptr<void, decltype(&note_destroy)> built {nullptr, note_destroy};
        if (rate > 0)
        {
            built.reset(note_create_loaded(rate, next.source.get()));
            if (!built) return false;
        }
        const juce::ScopedLock lock(building);
        if (asked != request) return false;
        if (!juce::exactlyEqual(rate, preparedRate)) continue;
        held = std::move(next);
        for (uint32_t i = 0; i < soundControls; ++i)
            loadedDefaults[i].store(held.source ? note_source_default(held.source.get(), i) : 0.5f);
        problem.clear();
        ++changes;
        if (choose) chooseLoaded.store(true);
        if (built)
        {
            latency.store((int) note_latency(built.get()));
            discard(outgoing);
            if (auto* stale = incoming.exchange(built.release())) note_destroy(stale);
        }
        return true;
    }
}

// A project is opening, on a thread that may take its time.
void NoteProcessor::restore(Instrument next)
{
    int asked;
    {
        const juce::ScopedLock lock(building);
        asked = ++request; // A project replaces any load still under way,
        chooseLoaded.store(false); // and one that has not been selected yet.
        // Nothing to change: keep the engine that is playing.
        if (next.hash == held.hash && next.id == held.id && !next.source == !held.source) return;
    }
    if (!publish(next, asked, false))
    {
        next.source.reset();
        publish(std::move(next), asked, false);
    }
    triggerAsyncUpdate();
}

void NoteProcessor::load(std::function<juce::String(juce::MemoryBlock&)> read)
{
    int asked;
    {
        const juce::ScopedLock lock(building);
        asked = ++request;
        problem.clear();
        ++changes;
    }
    loader.addJob([this, asked, read]
    {
        juce::MemoryBlock file;
        auto error = read(file);
        Instrument next;
        if (error.isEmpty()) next = openInstrument(std::move(file), error);
        if (error.isEmpty())
        {
            if (publish(std::move(next), asked, true))
            {
                triggerAsyncUpdate();
                return;
            }
            error = "The instrument could not be prepared at this sample rate.";
        }
        const juce::ScopedLock lock(building);
        if (asked != request) return;
        problem = error;
        ++changes;
    });
}

void NoteProcessor::loadFile(const juce::File& file)
{
    load([file](juce::MemoryBlock& bytes) -> juce::String
    {
        if (file.getSize() > largestFile) return "The file is too large. The limit is 512 MB.";
        if (!file.loadFileAsData(bytes)) return "The file could not be read.";
        return {};
    });
}

void NoteProcessor::loadLibrary(const juce::String& id)
{
    load([id](juce::MemoryBlock& bytes) { return packFromLibrary(id, bytes); });
}

NoteProcessor::LoadedInstrument NoteProcessor::loadedInstrument() const
{
    const juce::ScopedLock lock(building);
    LoadedInstrument result;
    result.problem = problem;
    result.held = held.id.isNotEmpty();
    result.needsFile = result.held && !held.source;
    result.name = held.name;
    if (held.source)
        for (uint32_t i = 0; i < soundControls; ++i)
            result.labels[i] = juce::String::fromUTF8(note_source_label(held.source.get(), i));
    return result;
}

void NoteProcessor::handleAsyncUpdate()
{
    if (chooseLoaded.exchange(false))
    {
        choosePatch(loadedSound);
        updateHostDisplay(ChangeDetails().withNonParameterStateChanged(true));
    }
    if (latency.load() > 0) setLatencySamples(latency.load());
    startTimer(100);
}

void NoteProcessor::timerCallback()
{
    // Ask before freeing. An engine that has not reached `outgoing` yet shows
    // here as waiting or swapping, and is freed on a later tick.
    const bool more = incoming.load() != nullptr || swapping.load();
    discard(outgoing);
    if (!more) stopTimer();
}

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() { return new NoteProcessor(); }
