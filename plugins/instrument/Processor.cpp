#include "Processor.h"
#include <cmath>

namespace {
constexpr int stateMagic = 0x4e544931; // NTI1
constexpr int stateVersion = 3;
constexpr float minimumDB = -60.0f;
constexpr int soundControls = 5;
constexpr int stateFloats = soundControls + 1;
using ID = juce::ParameterID;
}

NoteProcessor::NoteProcessor()
    : AudioProcessor(BusesProperties().withOutput("Output", juce::AudioChannelSet::stereo(), true))
{
    juce::StringArray names;
    // Preserve the eleven automation positions, including normalized VST3 values.
    for (uint32_t n = 0; n < note_count(); ++n)
        if (n != note_initial_instrument())
            names.add(juce::String::fromUTF8(note_name(n)));
    addParameter(instrument = new juce::AudioParameterChoice(ID{"instrument", 1}, "Instrument", names, 0));

    // Keep stable host lanes across patches. Zero means the actual stock setting.
    constexpr const char* ids[] = {"padX", "padY", "knob1", "knob2", "knob3"};
    constexpr const char* labels[] = {"Pad X", "Pad Y", "Control 1", "Control 2", "Control 3"};
    for (int i = 0; i < soundControls; ++i)
        addParameter(controls[(size_t)i] = new juce::AudioParameterFloat(
            ID{ids[i], 1}, labels[i], juce::NormalisableRange<float>(-100.0f, 100.0f, 0.1f), 0.0f,
            juce::AudioParameterFloatAttributes().withLabel("%")));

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
    for (auto& counter : hits) counter.store(0);
    clearKeys();
}

int NoteProcessor::selectedPatch() const noexcept
{
    const int index = instrument->getIndex();
    return index == 0 && pianoModel->getIndex() == 1 ? (int)note_initial_instrument() : index;
}

void NoteProcessor::choosePatch(int patch)
{
    if (patch < 0 || patch >= (int)note_count()) return;
    const bool studio = patch == (int)note_initial_instrument();
    const auto change = [](juce::AudioParameterChoice& lane, int index) {
        if (lane.getIndex() == index) return;
        lane.beginChangeGesture();
        lane.setValueNotifyingHost(lane.convertTo0to1((float)index));
        lane.endChangeGesture();
    };
    if (studio || patch == 0) change(*pianoModel, studio ? 1 : 0);
    change(*instrument, studio ? 0 : patch);
}

float NoteProcessor::soundValue(int sound, int control, float offset)
{
    const float base = note_default((uint32_t) sound, (uint32_t) control);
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
    engine.reset();
    engine.reset(note_create(rate));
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
    if (!engine || audio.getNumChannels() != 2)
    {
        audio.clear();
        midi.clear();
        return;
    }
    if (auto* playhead = getPlayHead())
        if (auto position = playhead->getPosition())
        {
            if (transportRunning && !position->getIsPlaying()) reset();
            transportRunning = position->getIsPlaying();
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
    note_controls(engine.get(), value(0), value(1), value(2), value(3), value(4));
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
    for (const auto* p : controls) stream.writeFloat(p->get());
    stream.writeFloat(output->get());
    stream.writeInt(showScene.load() ? 1 : 0);
    stream.writeInt(pattern.load());
    stream.writeInt(pianoModel->getIndex());
}

void NoteProcessor::setStateInformation(const void* bytes, int length)
{
    constexpr int v1Bytes = 12 + 4 * stateFloats;
    if (bytes == nullptr || length < v1Bytes) return;
    juce::MemoryInputStream stream(bytes, (size_t) length, false);
    if (stream.readInt() != stateMagic) return;
    const int version = stream.readInt();
    if (!((version == 1 && length == v1Bytes) || (version == 2 && length == v1Bytes + 8)
          || (version == stateVersion && length == v1Bytes + 12))) return;
    const auto sound = stream.readInt();
    if (sound < 0 || sound >= instrument->choices.size()) return;
    float values[stateFloats];
    for (auto& v : values)
    {
        v = stream.readFloat();
        if (!std::isfinite(v)) return;
    }
    for (int i = 0; i < soundControls; ++i)
        if (std::abs(values[i]) > 100.0f) return;
    if (values[soundControls] < minimumDB || values[soundControls] > 0.0f) return;
    const int show = version == 1 ? 1 : stream.readInt();
    const int shape = version == 1 ? 0 : stream.readInt();
    const int model = version < 3 ? 0 : stream.readInt();
    if (shape < 0 || shape >= 6 || (show != 0 && show != 1) || (model != 0 && model != 1)) return;
    showScene.store(show != 0);
    pattern.store(shape);
    for (int i = 0; i < soundControls; ++i) *controls[(size_t)i] = values[i];
    *output = values[soundControls];
    *pianoModel = model;
    *instrument = sound;
}

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() { return new NoteProcessor(); }
