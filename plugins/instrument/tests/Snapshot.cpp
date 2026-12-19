#include "../Constellation.h"
#include <filesystem>
#include <fstream>
#include <iostream>

namespace {
constexpr int sampleRate = 48000, fps = 25, framesPerStep = sampleRate / fps;

void playPhrase(juce::MidiBuffer& notes, int frame)
{
    // Original two-bar phrase. Each row is {on, off, pitch, velocity}.
    constexpr int events[][4] = {
        {6,44,50,82}, {9,43,57,74}, {11,45,60,85}, {14,44,65,77}, {17,34,69,83},
        {35,47,72,86}, {47,81,55,85}, {49,85,59,75}, {52,83,62,71}, {54,86,65,73},
        {60,71,69,86}, {72,85,67,80}, {87,143,48,89}, {90,142,55,80}, {93,144,59,81},
        {97,144,64,80}, {100,119,67,84}, {109,121,71,76}, {121,145,74,75}, {130,146,76,78}
    };
    for (const auto& e : events)
    {
        if (frame == e[0]) notes.addEvent(juce::MidiMessage::noteOn(1, e[2], (juce::uint8)e[3]), 0);
        if (frame == e[1]) notes.addEvent(juce::MidiMessage::noteOff(1, e[2]), 0);
    }
}

// Verify artwork in the captured pixels, independent of the OS font renderer.
// A transparent, blank or incorrectly scaled editor must fail the PNG check.
bool checkArtwork(const juce::Image& image)
{
    if (image.getWidth() != 2*752 || image.getHeight() != 2*654) return false;
    const juce::Image::BitmapData bitmap(image, juce::Image::BitmapData::readOnly);
    const auto hasInk = [&](int x, int y, int w, int h) {
        int ink = 0;
        for (int j=2*y; j<2*(y+h); ++j)
            for (int i=2*x; i<2*(x+w); ++i)
            {
                const auto pixel = bitmap.getPixelColour(i,j);
                if (pixel.getAlpha() > 128 && pixel.getBrightness() > .5f && ++ink >= 64)
                    return true;
            }
        return false;
    };
    const int bar = Constellation::expanded + 8;
    return hasInk(19, bar+20, 46, 48)             // NOTE logo
        && hasInk(76, bar+34, 90, 24)             // Dot-matrix wordmark
        && hasInk(240, bar+32, 240, 28)           // Current instrument
        && hasInk(248, 8, 256, 256);               // Constellation
}

bool checkLegacySelectors()
{
    NoteProcessor old;
    for (int version : {1, 2})
    {
        for (int i=0; i<11; ++i)
        {
            juce::MemoryOutputStream state;
            state.writeInt(0x4e544931);
            state.writeInt(version);
            state.writeInt(i);
            for (int n=0; n<5; ++n) state.writeFloat((float)n);
            state.writeFloat(-9.f);
            if (version == 2) { state.writeInt(1); state.writeInt(4); }
            old.choosePatch((int)note_initial_instrument());
            old.setStateInformation(state.getData(), (int)state.getDataSize());
            if (old.selectedPatch() != i || old.pianoModel->getIndex() != 0
                || std::abs(old.controls[4]->get()-4.f) > .001f || std::abs(old.output->get()+9.f) > .001f)
                return false;
            old.instrument->setValueNotifyingHost(0.f);
            if (old.selectedPatch() != 0) return false;
            old.instrument->setValueNotifyingHost((float)i / 10.f);
            if (old.selectedPatch() != i) return false;
        }
    }
    return true;
}

bool checkDisplay(NoteProcessor& synth, NoteEditor& editor)
{
    juce::RangedAudioParameter* level = synth.output;
    const auto parsed = [level](const juce::String& text) {
        return level->convertFrom0to1(level->getValueForText(text));
    };
    if (parsed("") > -5.99f || parsed("bad input") > -5.99f || parsed("10000") > -5.99f
        || parsed("Mute") > -59.99f || parsed(juce::String::fromUTF8("-∞")) > -59.99f
        || std::abs(parsed("-12.5 dB")+12.5f) > .01f) return false;
    const int height = editor.getHeight();
    synth.showScene.store(false);
    synth.pattern.store(2);
    editor.advanceDisplay(.04f);
    const int small = editor.getHeight();
    if (height-small != Constellation::expanded-Constellation::folded) return false;
    juce::MemoryBlock state;
    synth.getStateInformation(state);
    NoteProcessor next;
    next.setStateInformation(state.getData(), (int)state.getSize());
    std::unique_ptr<NoteEditor> reopened(next.createEditor());
    if (next.selectedPatch() != synth.selectedPatch()) return false;
    if (next.showScene.load() || next.pattern.load()!=2 || reopened->getHeight()!=small) return false;
    next.showScene.store(true);
    for (int i=0; i<6; ++i)
    {
        next.pattern.store(i);
        reopened->advanceDisplay(.04f);
    }
    if (reopened->getHeight()!=height) return false;
    synth.showScene.store(true);
    synth.pattern.store(0);
    editor.advanceDisplay(0);
    return true;
}
} // namespace

#if JUCE_WINDOWS
int wmain(int argc, wchar_t** argv)
#else
int main(int argc, char** argv)
#endif
{
    if (argc < 2) return 2;
   #if JUCE_WINDOWS
    const juce::String destination(argv[1]);
   #else
    const auto destination = juce::String::fromUTF8(argv[1]);
   #endif
    const bool demo = destination == "--demo";
    if (demo && argc != 3) return 2;
    juce::ScopedJuceInitialiser_GUI initialiser;
    NoteProcessor synth;
    if (synth.selectedPatch() != (int)note_initial_instrument() || !checkLegacySelectors()) return 7;
    std::cout << "Both legacy session formats and 11 automation positions restored.\n";
    if (demo) *synth.instrument = 2;
    else if (argc > 2 && juce::String(argv[2]) != "default")
        synth.choosePatch(juce::String(argv[2]).getIntValue());
    std::unique_ptr<NoteEditor> editor(synth.createEditor());
    if (!checkDisplay(synth, *editor)) return 4;
    std::ofstream video, stereo;
    if (demo)
    {
        video.open(std::filesystem::path(argv[2]).concat(".bgra"), std::ios::binary);
        stereo.open(std::filesystem::path(argv[2]).concat(".f32"), std::ios::binary);
        if (!video || !stereo) return 5;
        std::cout << 2*editor->getWidth() << "x" << 2*editor->getHeight() << " at " << fps << " fps\n";
    }
    const int frames = demo ? 185 : argc > 3 ? juce::String(argv[3]).getIntValue() : 0;
    if (frames > 0)
    {
        synth.prepareToPlay(sampleRate, framesPerStep);
        if (!synth.ready()) return 3;
        if (argc > 4) synth.pattern.store(juce::jlimit(0,5,juce::String(argv[4]).getIntValue()));
        juce::MidiBuffer notes;
        juce::AudioBuffer<float> audio(2,framesPerStep);
        double displayMs=0;
        for (int n=0; n<frames; ++n)
        {
            playPhrase(notes,n);
            synth.processBlock(audio, notes);
            if (demo && n==77) synth.pattern.store(2);
            const auto start = juce::Time::getMillisecondCounterHiRes();
            editor->advanceDisplay(1.f/fps);
            displayMs += juce::Time::getMillisecondCounterHiRes()-start;
            if (!demo) continue;
            std::array<float,framesPerStep*2> pcm;
            for (int i=0; i<framesPerStep; ++i)
                for (int c=0; c<2; ++c) pcm[2*i+c]=audio.getSample(c,i);
            stereo.write(reinterpret_cast<const char*>(pcm.data()),sizeof(pcm));
            auto image=editor->createComponentSnapshot(editor->getLocalBounds(),true,2)
                           .convertedToFormat(juce::Image::ARGB);
            const juce::Image::BitmapData data(image,juce::Image::BitmapData::readOnly);
            for (int y=0; y<image.getHeight(); ++y)
                video.write(reinterpret_cast<const char*>(data.getLinePointer(y)),image.getWidth()*4);
            if (!video || !stereo) return 6;
        }
        std::cout << frames << " frames, mean display update " << displayMs/frames << " ms\n";
    }
    if (demo) return 0;
    const auto image=editor->createComponentSnapshot(editor->getLocalBounds(),true,2);
    if (!checkArtwork(image))
    {
        std::cerr << "Expected the 1504 x 1308 editor with logo, display glyphs and scene.\n";
        return 7;
    }
    juce::FileOutputStream file(juce::File::getCurrentWorkingDirectory().getChildFile(destination));
    if (!file.openedOk() || !file.setPosition(0) || file.truncate().failed()) return 1;
    return juce::PNGImageFormat{}.writeImageToStream(image,file) ? 0 : 1;
}
