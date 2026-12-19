#pragma once
#include <juce_audio_processors/juce_audio_processors.h>
#include "Engine.h"

// Use the same display clock for an open editor and offline frame captures.
struct NoteEditor : juce::AudioProcessorEditor
{
    using juce::AudioProcessorEditor::AudioProcessorEditor;
    virtual void advanceDisplay(float seconds) = 0;
};

class NoteProcessor final : public juce::AudioProcessor
{
public:
    NoteProcessor();
    const juce::String getName() const override { return JucePlugin_Name; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override
    {
        return selectedPatch() == (int)note_initial_instrument() ? 18.0 : 12.0;
    }
    bool isBusesLayoutSupported(const BusesLayout&) const override;
    void prepareToPlay(double sampleRate, int maxFrames) override;
    void releaseResources() override;
    void reset() override;
    void processBlock(juce::AudioBuffer<float>&, juce::MidiBuffer&) override;

    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram(int) override {}
    const juce::String getProgramName(int) override { return {}; }
    void changeProgramName(int, const juce::String&) override {}
    void getStateInformation(juce::MemoryBlock&) override;
    void setStateInformation(const void*, int) override;
    bool hasEditor() const override { return true; }
    NoteEditor* createEditor() override;

    // Parameter memory belongs to AudioProcessor. IDs and their order are stable.
    juce::AudioParameterChoice* instrument;
    juce::AudioParameterChoice* pianoModel;
    int selectedPatch() const noexcept;
    void choosePatch(int patch);
    std::array<juce::AudioParameterFloat*, 5> controls;
    juce::AudioParameterFloat* output;
    static float soundValue(int sound, int control, float offset);
    void preview(int key) { requestedKey.store(key); }
    bool keyDown(int key) const { return keys[(size_t) key].load(std::memory_order_relaxed); }
    float meter() { return peak.exchange(0.0f); }
    // One monotonically changing stamp per pitch, including taps that
    // finish between frames. The render thread never calls the visual code.
    uint32_t hit(int note) const { return hits[(size_t)note].load(std::memory_order_relaxed); }
    std::atomic<bool> showScene {true};
    std::atomic<int> pattern {0};
    bool ready() const { return !failed.load(); }

private:
    std::unique_ptr<void, decltype(&note_destroy)> engine {nullptr, note_destroy};
    juce::SmoothedValue<float> level;
    int currentSound = -1, playingKey = -1;
    bool transportRunning = false;
    std::atomic<bool> failed {false};
    std::atomic<float> peak {0.0f};
    std::atomic<int> requestedKey {-1};
    std::array<std::atomic<bool>, 128> keys {};
    std::array<std::atomic<uint32_t>, 128> hits {};
    void clearKeys();
    void dispatch(uint8_t status, uint8_t a, uint8_t b);
    float targetGain() const;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(NoteProcessor)
};
