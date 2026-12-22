#pragma once
#include <juce_audio_processors/juce_audio_processors.h>
#include "Engine.h"

// Use the same display clock for an open editor and offline frame captures.
struct NoteEditor : juce::AudioProcessorEditor
{
    using juce::AudioProcessorEditor::AudioProcessorEditor;
    virtual void advanceDisplay(float seconds) = 0;
};

class NoteProcessor final : public juce::AudioProcessor,
                            private juce::AsyncUpdater,
                            private juce::Timer
{
public:
    // The Instrument lane keeps the twelve sounds it has always had. Later
    // ones, and the instrument a person loaded, have a lane of their own.
    static constexpr int savedSounds = 12;
    static constexpr int loadedSound = 15;

    NoteProcessor();
    ~NoteProcessor() override;
    const juce::String getName() const override { return JucePlugin_Name; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override
    {
        const int sound = selectedPatch();
        return sound == (int)note_initial_instrument() || sound == loadedSound ? 18.0 : 12.0;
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
    juce::AudioParameterChoice* moreInstruments;
    int selectedPatch() const noexcept;
    void choosePatch(int patch);
    std::array<juce::AudioParameterFloat*, 6> controls; // Pad X and Y, three knobs, Glide
    juce::AudioParameterFloat* output;
    float defaultOf(int sound, int control) const;
    float soundValue(int sound, int control, float offset) const;

    // Both read, check and prepare off the audio thread. The old sound plays
    // until the new one is ready, and then it is selected.
    void loadFile(const juce::File&);
    void loadLibrary(const juce::String& id);
    static std::vector<std::pair<juce::String, juce::String>> libraryInstruments(); // id, name
    struct LoadedInstrument
    {
        juce::String name, problem; // problem: why the last load was refused
        bool held = false, needsFile = false;
        std::array<juce::String, 6> labels;
    };
    LoadedInstrument loadedInstrument() const;
    uint32_t loadedChanges() const { return changes.load(); }
    // A larger instrument file is not stored in the project.
    juce::int64 embedLimit = 100 * 1024 * 1024;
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
    struct Instrument
    {
        juce::String id, name, hash;
        juce::MemoryBlock file;       // empty while the file is needed
        std::shared_ptr<void> source; // null while the file is needed
    };
    static Instrument openInstrument(juce::MemoryBlock, juce::String& error);
    static juce::String packFromLibrary(const juce::String& id, juce::MemoryBlock&);
    bool publish(Instrument, int asked, bool choose);
    void load(std::function<juce::String(juce::MemoryBlock&)> read);
    void restore(Instrument);
    void handleAsyncUpdate() override;
    void timerCallback() override;

    juce::CriticalSection building; // ordinary threads only
    Instrument held;
    juce::String problem;
    int request = 0;
    double preparedRate = 0;
    std::atomic<void*> incoming {nullptr}, outgoing {nullptr}; // whole engines
    std::atomic<bool> swapping {false}; // one engine is on its way from the first to the second
    std::atomic<int> latency {0};
    std::atomic<bool> chooseLoaded {false};
    std::atomic<uint32_t> changes {0};
    std::array<std::atomic<float>, 6> loadedDefaults {};
    juce::ThreadPool loader {1};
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
    void releaseAll();
    void dispatch(uint8_t status, uint8_t a, uint8_t b);
    float targetGain() const;
    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR(NoteProcessor)
};
