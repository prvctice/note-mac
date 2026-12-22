// Exercise a built or installed AU, or a built VST3, through its real plug-in interface.
// This process never opens an audio device or a MIDI port. All output stays in memory.
#include <juce_audio_processors/juce_audio_processors.h>
#if JUCE_MAC
 #include <AudioToolbox/AudioToolbox.h>
#endif
#include <algorithm>
#include <array>
#include <cmath>
#include <iostream>
#include <stdexcept>

namespace
{
using namespace juce;

void check (bool ok, const String& message)
{
    if (! ok)
        throw std::runtime_error (message.toStdString());
}

constexpr int maxBlock = 512;
constexpr int choices = 11; // Legacy Instrument lane. Studio Piano uses slot 0, model 1.
constexpr float silence = 1.0e-6f;
using Event = std::pair<int, MidiMessage>;

#if JUCE_PLUGINHOST_AU
// Registers a built component with this process alone, under a subtype of its
// own, so nothing is installed and an installed copy is never the one loaded.
String registerBuiltComponent (const File& bundle)
{
    const auto path = bundle.getFullPathName();
    const auto url = CFURLCreateFromFileSystemRepresentation (nullptr,
        reinterpret_cast<const UInt8*> (path.toRawUTF8()), (CFIndex) path.getNumBytesAsUTF8(), true);
    const auto loaded = url != nullptr ? CFBundleCreate (nullptr, url) : nullptr;
    check (loaded != nullptr && CFBundleLoadExecutable (loaded), "Could not load " + path);
    const auto list = static_cast<CFArrayRef> (CFBundleGetValueForInfoDictionaryKey (loaded, CFSTR ("AudioComponents")));
    check (list != nullptr && CFArrayGetCount (list) == 1, "Expected one AudioComponents entry");
    const auto entry = static_cast<CFDictionaryRef> (CFArrayGetValueAtIndex (list, 0));
    const auto name = static_cast<CFStringRef> (CFDictionaryGetValue (entry, CFSTR ("factoryFunction")));
    check (name != nullptr, "Missing factory function");
    const auto factory = reinterpret_cast<AudioComponentFactoryFunction> (CFBundleGetFunctionPointerForName (loaded, name));
    check (factory != nullptr, "Factory function not exported");
    const AudioComponentDescription built { kAudioUnitType_MusicDevice, 'Ntpr', 'Prvc', 0, 0 };
    check (AudioComponentRegister (&built, CFSTR ("prvctice: NOTE Instruments"), 0x000103, factory) != nullptr,
           "Could not register the built component");
    return "AudioUnit:Synths/aumu,Ntpr,Prvc";
}
#endif

struct Host
{
    std::unique_ptr<AudioPluginFormat> format;
    OwnedArray<PluginDescription> descriptions;
    double processingSeconds = 0, audioSeconds = 0;

    explicit Host (const String& target)
    {
        auto identifier = File::getCurrentWorkingDirectory().getChildFile (target).getFullPathName();
       #if JUCE_PLUGINHOST_AU
        if (target == "AU" || target.endsWithIgnoreCase (".component"))
        {
            format = std::make_unique<AudioUnitPluginFormat>();
            if (target == "AU")
                identifier = "AudioUnit:Synths/aumu,Ntin,Prvc";
            else
                identifier = registerBuiltComponent (File (identifier));
        }
        else
       #endif
        {
            check (target.endsWithIgnoreCase (".vst3"), "Expected the NOTE Instruments.vst3 bundle");
            format = std::make_unique<VST3PluginFormat>();
        }
        format->findAllTypesForFile (descriptions, identifier);
        check (descriptions.size() == 1, "Expected one instrument in " + identifier);
        const auto& desc = *descriptions[0];
        std::cout << desc.pluginFormatName << " | " << desc.name << " " << desc.version << std::endl;
        check (desc.isInstrument && desc.name.containsIgnoreCase ("NOTE Instruments"), "Unexpected instrument");
    }
};

struct Instance
{
    Instance (Host& owner, int sampleRate) : host (owner), rate (sampleRate)
    {
        String error;
        plugin = host.format->createInstanceFromDescription (*host.descriptions[0], rate, maxBlock, error);
        check (plugin != nullptr, "Could not instantiate " + error);
        plugin->setNonRealtime (true);
        plugin->prepareToPlay (rate, maxBlock);
        offline (true);
        check (plugin->acceptsMidi() && plugin->getTotalNumOutputChannels() == 2
               && plugin->getTotalNumInputChannels() == 0, "Expected MIDI in and stereo audio out");
    }

    ~Instance() { plugin->releaseResources(); }

    // JUCE's AU host keeps setNonRealtime to itself. Tell the unit as a DAW does.
    void offline (bool yes)
    {
        plugin->setNonRealtime (yes);
       #if JUCE_PLUGINHOST_AU
        if (host.format->getName() == "AudioUnit")
        {
            const UInt32 value = yes ? 1 : 0;
            check (AudioUnitSetProperty (static_cast<AudioUnit> (plugin->getPlatformSpecificData()),
                       kAudioUnitProperty_OfflineRender, kAudioUnitScope_Global, 0, &value, sizeof (value)) == noErr,
                   "Could not switch offline rendering");
        }
       #endif
    }

    AudioProcessorParameter& param (const String& name)
    {
        for (auto* p : plugin->getParameters())
            if (p->getName (128).equalsIgnoreCase (name))
                return *p;
        throw std::runtime_error ("Missing parameter " + name.toStdString());
    }

    void automate (const String& name, float value)
    {
        auto& p = param (name);
        check (p.isAutomatable(), "Cannot automate " + name);
        p.beginChangeGesture();
        p.setValueNotifyingHost (value);
        p.endChangeGesture();
    }

    // Offsets are relative to the entire render. Split the timeline into
    // uneven blocks, including single samples, exactly as a DAW may do.
    float render (int frames, std::initializer_list<Event> events = {}, int quietPrefix = 0,
                  int* onset = nullptr, double* energy = nullptr)
    {
        constexpr std::array<int, 7> sizes { 512, 1, 31, 64, 127, 256, 511 };
        juce::AudioBuffer<float> audio (2, maxBlock);
        MidiBuffer midi;
        int start = 0;
        size_t index = 0;
        float peak = 0;
        while (start < frames)
        {
            const int count = std::min (sizes[index++ % sizes.size()], frames - start);
            audio.setSize (2, count, false, false, true);
            audio.clear();
            midi.clear();
            for (const auto& [frame, event] : events)
                if (frame >= start && frame < start + count)
                    midi.addEvent (event, frame - start);

            const auto before = Time::getHighResolutionTicks();
            plugin->processBlock (audio, midi);
            host.processingSeconds += Time::highResolutionTicksToSeconds (Time::getHighResolutionTicks() - before);
            for (int ch = 0; ch < 2; ++ch)
            {
                const float* data = audio.getReadPointer (ch);
                for (int i = 0; i < count; ++i)
                {
                    const float level = std::abs (data[i]);
                    if (! std::isfinite (level) || level >= 1.0f)
                        throw std::runtime_error ("Non-finite sample or full-scale peak");
                    if (start + i < quietPrefix && level > silence)
                        throw std::runtime_error ("Sound before MIDI offset");
                    if (onset && level > silence && (*onset < 0 || start+i < *onset))
                        *onset = start+i;
                    if (energy) *energy += double (level) * level;
                    peak = std::max (peak, level);
                }
            }
            start += count;
        }
        host.audioSeconds += double (frames) / rate;
        return peak;
    }

    Host& host;
    int rate;
    std::unique_ptr<AudioPluginInstance> plugin;
};

void checkSounds (Host& host)
{
    for (int i = 0; i <= choices; ++i)
    {
        Instance synth (host, 48000);
        auto& sound = synth.param ("Instrument");
        check (sound.getNumSteps() == choices, "Incorrect instrument count");
        auto& model = synth.param ("Piano model");
        check (model.getNumSteps() == 2 && model.getValue() > 0.99f && sound.getValue() < 0.01f,
               "Wrong opening instrument");
        const bool studio = i == choices;
        if (!studio)
        {
            synth.automate ("Piano model", 0.f);
            synth.automate ("Instrument", float (i) / (choices - 1));
        }
        const auto peak = synth.render (24000, {
            { 379, MidiMessage::noteOn (1, 60, 0.83f) },
            { 512, MidiMessage::noteOn (1, 64, 0.65f) },
            { 7000, MidiMessage::noteOff (1, 60) },
            { 9400, MidiMessage::allNotesOff (1) }
        }, i == 0 ? 379 : 0);
        const auto name = studio ? model.getText (model.getValue(), 64)
                                 : sound.getText (sound.getValue(), 64);
        std::cout << "  " << name << "  peak " << peak << std::endl;
        if (i == 0) check (name == "Piano", "Legacy Piano index changed");
        if (studio) check (name == "Studio Piano", "New piano name changed");
        check (peak > 1.0e-5f, "Silent instrument " + name);
    }
}

void checkLaterSounds (Host& host)
{
    for (int i = 1; i <= 3; ++i)
    {
        Instance synth (host, 48000);
        auto& more = synth.param ("More instruments");
        check (more.getNumSteps() == 5 && more.getValue() < 0.01f, "Incorrect later instrument lane");
        synth.automate ("More instruments", float (i) / 4);
        const auto peak = synth.render (24000, { { 379, MidiMessage::noteOn (1, 48, 0.83f) } });
        const auto name = more.getText (more.getValue(), 64);
        std::cout << "  " << name << "  peak " << peak << std::endl;
        check (peak > 1.0e-5f, "Silent instrument " + name);
    }
}

// The plug-in's own state inside the wrapping each format's host expects.
MemoryBlock wrapState (Host& host, const MemoryBlock& current, const MemoryBlock& own)
{
    MemoryBlock result;
   #if JUCE_PLUGINHOST_AU
    if (host.format->getName() == "AudioUnit")
    {
        // A binary property list with the plug-in's state as one of its values.
        const auto data = CFDataCreate (nullptr, static_cast<const UInt8*> (current.getData()), (CFIndex) current.getSize());
        const auto parsed = CFPropertyListCreateWithData (nullptr, data, kCFPropertyListMutableContainers, nullptr, nullptr);
        check (parsed != nullptr && CFGetTypeID (parsed) == CFDictionaryGetTypeID(), "Unexpected Audio Unit state");
        const auto value = CFDataCreate (nullptr, static_cast<const UInt8*> (own.getData()), (CFIndex) own.getSize());
        CFDictionarySetValue ((CFMutableDictionaryRef) parsed, CFSTR ("jucePluginState"), value);
        const auto written = CFPropertyListCreateData (nullptr, parsed, kCFPropertyListBinaryFormat_v1_0, 0, nullptr);
        check (written != nullptr, "Could not write Audio Unit state");
        result.append (CFDataGetBytePtr (written), (size_t) CFDataGetLength (written));
        for (const void* object : { (const void*) written, (const void*) value, (const void*) parsed, (const void*) data })
            CFRelease (object);
        return result;
    }
   #endif
    ignoreUnused (current);
    XmlElement root ("VST3PluginState");
    root.createNewChildElement ("IComponent")->addTextElement (own.toBase64Encoding());
    AudioProcessor::copyXmlToBinary (root, result);
    return result;
}

// A project holding an instrument of the person's own, on a Mac without it.
MemoryBlock projectWith (const MemoryBlock& file, const String& id)
{
    MemoryBlock own;
    {
        MemoryOutputStream out (own, false);
        out.writeInt (0x4e544931);
        out.writeInt (4);
        out.writeInt (0);
        for (int i = 0; i < 5; ++i) out.writeFloat (0);
        out.writeFloat (-6);
        out.writeInt (1);
        out.writeInt (0);
        out.writeInt (1);
        out.writeInt (4); // The loaded instrument
        out.writeFloat (0); // Glide
        out.writeInt (file.isEmpty() ? 2 : 1);
        out.writeString (id);
        out.writeString ("Tape Bell");
        out.writeString ("");
        if (! file.isEmpty())
        {
            out.writeInt ((int) file.getSize());
            out.write (file.getData(), file.getSize());
        }
    }
    return own;
}

void checkLoaded (Host& host, const File& fixture)
{
    MemoryBlock file, current;
    check (fixture.loadFileAsData (file), "Missing fixture " + fixture.getFullPathName());
    const auto note = MidiMessage::noteOn (1, 48, 0.8f);
    for (const bool embedded : { true, false })
    {
        Instance a (host, 48000);
        a.plugin->getStateInformation (current);
        const auto state = wrapState (host, current,
            projectWith (embedded ? file : MemoryBlock(), embedded ? "tape-bell" : "not-on-this-mac"));
        a.plugin->setStateInformation (state.getData(), (int) state.getSize());
        const auto peak = a.render (24000, { { 100, note } });
        std::cout << "  " << (embedded ? "Embedded instrument" : "Missing instrument") << "  peak " << peak << std::endl;
        check (a.param ("More instruments").getValue() > 0.99f, "Loaded lane not restored");
        if (! embedded)
        {
            check (peak < silence, "Another sound stood in for a missing instrument");
            continue;
        }
        check (peak > 1.0e-4f, "Silent loaded instrument");
        MemoryBlock saved;
        a.plugin->getStateInformation (saved);
        check (saved.getSize() > file.getSize(), "The instrument left the project");
        Instance b (host, 48000);
        b.plugin->setStateInformation (saved.getData(), (int) saved.getSize());
        check (b.render (24000, { { 100, note } }) > 1.0e-4f, "Saved instrument silent when reopened");
    }
}

void checkPianoBounce (Host& host)
{
    // A fresh instance and a restored instance take the two host paths.
    // Neither opens an audio device. Compare the energy of the same phrase.
    double energy[2] = {};
    for (int model = 0; model <= 1; ++model)
    {
        Instance live (host, 48000), bounce (host, 48000);
        live.offline (false);
        live.automate ("Piano model", (float)model);
        MemoryBlock state;
        live.plugin->getStateInformation (state);
        bounce.plugin->setStateInformation (state.getData(), (int)state.getSize());
        check (std::abs (bounce.param ("Piano model").getValue() - (float)model) < 0.001f, "Piano recall");
        const auto phrase = [] (Instance& a) {
            double sum = 0;
            a.render (48000, {
                { 50, MidiMessage::noteOn (1, 43, 0.78f) },
                { 116, MidiMessage::noteOn (1, 50, 0.62f) },
                { 218, MidiMessage::noteOn (1, 59, 0.82f) },
                { 7219, MidiMessage::noteOn (1, 84, 0.95f) },
                { 9530, MidiMessage::noteOff (1, 84) },
                { 11401, MidiMessage::noteOn (1, 84, 0.55f) },
                { 33000, MidiMessage::allNotesOff (1) }
            }, 50, nullptr, &sum);
            return sum;
        };
        energy[model] = phrase (live);
        const auto offline = phrase (bounce);
        check (offline > 0 && std::abs (offline - energy[model]) < 0.0001 * offline,
               "Real-time and offline piano renders diverge");
    }
    check (std::abs (energy[1] - energy[0]) > 0.001 * energy[0], "The two pianos sound identical");
    std::cout << "  Piano and Studio Piano, live and restored bounce energy " << energy[0] << " " << energy[1] << std::endl;
}

struct Transport final : AudioPlayHead
{
    Optional<PositionInfo> getPosition() const override
    {
        PositionInfo info;
        info.setIsPlaying (playing);
        return info;
    }
    bool playing = false;
};

void checkTransport (Host& host)
{
    // Stopping the DAW lifts the keys and the pedal. The sound rings out, and
    // the next bounce of the same phrase comes out the same.
    Transport transport;
    Instance a (host, 48000);
    a.plugin->setPlayHead (&transport);
    double energy[2] = {};
    for (auto& sum : energy)
    {
        transport.playing = true;
        const auto held = a.render (24000, {
            { 0, MidiMessage::controllerEvent (1, 64, 127) },
            { 0, MidiMessage::noteOn (1, 48, 0.8f) },
            { 90, MidiMessage::noteOn (1, 64, 0.8f) }
        }, 0, nullptr, &sum);
        transport.playing = false;
        const auto ringing = a.render (480);
        std::cout << "  Transport stopped, playing " << held << "  just after " << ringing << std::endl;
        check (ringing > held * 0.1f, "Stopping the transport cut the sound");
    }
    check (energy[0] == energy[1], "Two bounces of one phrase differ");
    a.render (48000 * 18);
    check (a.render (480) < 1.0e-4f, "Stuck note after the transport stopped");
}

void checkEditor (Host& host)
{
    // Exercise the host wrapper too. A generic parameter list does not
    // count as the custom instrument editor with Constellation.
    Instance a (host, 48000);
    check (a.plugin->hasEditor(), "Plug-in did not advertise an editor");
    for (int visit = 0; visit != 2; ++visit)
    {
        std::unique_ptr<AudioProcessorEditor> view (a.plugin->createEditorIfNeeded());
        check (view != nullptr, "Could not create editor");
        std::cout << "  Editor " << visit + 1 << "  " << view->getWidth() << " x " << view->getHeight() << std::endl;
       #if JUCE_WINDOWS
        // A Win32 host may give physical rather than logical bounds at high DPI.
        // Snapshot checks the exact 2x raster independently of desktop scaling.
        const auto scale = double (view->getWidth()) / 752.0;
        check (scale >= 0.5 && std::abs (view->getHeight() - 654.0 * scale) <= 2.0,
               "Custom editor has unexpected geometry");
       #else
        check (view->getWidth() == 752 && view->getHeight() == 654, "Custom editor has unexpected geometry");
       #endif
        check (a.render (4096, {{ 0, MidiMessage::noteOn (1, 62, .73f) }}) > silence,
               "Instrument silent with editor open");
        view.reset();
        check (a.render (4096, {{ 1024, MidiMessage::noteOff (1, 62) }}) > silence,
               "Closing the editor stopped audio");
    }
}

void checkTiming (Host& host)
{
    // Measuring relative onsets includes the instrument's compressor lookahead
    // and catches a host that quantizes the two notes to the same block edge.
    int first = -1, later = -1;
    const auto on = MidiMessage::noteOn (1, 60, 0.8f);
    Instance a (host, 48000), b (host, 48000);
    a.render (4096, {{0, on}}, 0, &first);
    b.render (4096, {{379, on}}, 379, &later);
    std::cout << "  Note onsets " << first << " and " << later << std::endl;
    check (first >= 0 && later - first == 379, "Incorrect MIDI delivery offset");
}

void checkPiano (Host& host, float selection)
{
    // Move a soft third key across the 50 ms chord boundary. Only an
    // isolated hard strike should ease back when that third key joins.
    const auto energy = [&] (int third, int secondVelocity)
    {
        Instance piano (host, 48000);
        piano.automate ("Piano model", selection);
        piano.render (3360, {
            { 0, MidiMessage::noteOn (1, 61, (uint8) 127) },
            { 0, MidiMessage::noteOn (1, 55, (uint8) secondVelocity) },
            { third, MidiMessage::noteOn (1, 67, (uint8) 30) }
        });
        double sum = 0;
        piano.render (4800, {}, 0, nullptr, &sum); // 70 to 170 ms
        check (sum > 1.0e-6, "Silent Piano chord");
        return sum;
    };
    const auto changeDB = [&] (int v) { return 10.0 * std::log10 (energy (2352, v) / energy (2448, v)); };
    const auto isolated = changeDB (30), paired = changeDB (120);
    std::cout << "  Piano chord dB, isolated " << isolated << ", paired " << paired << std::endl;
    check (isolated < -1.0 && isolated > -6.0 && std::abs (paired) < 0.75, "Piano chord balance");

    Instance bass (host, 48000);
    bass.automate ("Piano model", selection);
    const auto on = MidiMessage::noteOn (1, 36, (uint8) 127);
    const auto off = MidiMessage::noteOff (1, 36);
    const auto peak = bass.render (8192, {{0, on}, {128, off}, {1536, on}, {1792, off}});
    std::cout << "  Piano quick restrike peak " << peak << std::endl;
    check (peak > 0.001f && peak < 0.49f, "Silent or overloaded Piano restrike at default output");
}

void checkSession (Host& host, int rate)
{
    Instance a (host, rate);
    const auto on = MidiMessage::noteOn (1, 60, 0.85f);
    const auto off = MidiMessage::noteOff (1, 60);
    const auto pedalDown = MidiMessage::controllerEvent (1, 64, 127);
    const auto pedalUp = MidiMessage::controllerEvent (1, 64, 0);
    a.automate ("Piano model", 0.f);
    a.automate ("Instrument", 3.0f / (choices - 1)); // Organ
    a.automate ("Output", 0.72f);
    a.automate ("Pad X", 0.65f);
    a.automate ("Pad Y", 0.33f);
    a.automate ("Control 1", 0.39f);
    a.automate ("Control 2", 0.55f);
    a.automate ("Control 3", 0.43f);
    a.render (rate, { { 0, on }, { 512, pedalDown }, { rate / 10, off } });
    const auto held = a.render (rate / 10);
    check (held > 1.0e-5f, "Sustain pedal did not hold the organ");

    MemoryBlock state;
    a.plugin->getStateInformation (state);
    check (state.getSize() > 0, "Empty host state");
    Instance b (host, rate);
    b.plugin->setStateInformation (state.getData(), int (state.getSize()));
    for (const auto* name : { "Instrument", "Piano model", "Output", "Pad X", "Pad Y", "Control 1", "Control 2", "Control 3" })
        check (std::abs (a.param (name).getValue() - b.param (name).getValue()) < 0.001f,
               String ("State did not restore ") + name);

    check (b.render (rate / 10) < silence, "A voice leaked into the restored instance");
    check (b.render (rate / 10, { { 89, on } }) > 1.0e-5f, "Restored instance silent");
    b.automate ("Output", 0.0f);
    b.render (rate / 10); // Allow the output ramp to finish.
    check (b.render (rate / 10) < silence, "Output automation did not mute");
    check (a.render (rate / 10) > 1.0e-5f, "Muting one instance affected another");
    b.render (maxBlock, { { 17, MidiMessage::allNotesOff (1) } });

    a.render (rate * 3, { { 0, pedalUp } });
    const auto tail = a.render (rate / 10);
    std::cout << "  " << rate << " Hz  pedal held " << held << "  released " << tail << std::endl;
    check (tail < held * 0.1f, "Stuck note after pedal release");
}
} // namespace

#if JUCE_WINDOWS
int wmain (int argc, wchar_t** argv)
#else
int main (int argc, char** argv)
#endif
{
    juce::ScopedJuceInitialiser_GUI initialise;
    try
    {
       #if JUCE_WINDOWS
        check (argc == 2 || argc == 3, "Usage: NoteHostProbe <path.vst3> [file.noteinstrument]");
        Host host { juce::String (argv[1]) };
       #else
        check (argc == 2 || argc == 3,
               "Usage: NoteHostProbe <path.vst3 | AU | built.component> [file.noteinstrument]");
        Host host (juce::String::fromUTF8 (argv[1]));
       #endif
        checkSounds (host);
        checkLaterSounds (host);
        if (argc == 3) checkLoaded (host, File::getCurrentWorkingDirectory().getChildFile (String (argv[2])));
        checkTiming (host);
        checkPianoBounce (host);
        checkPiano (host, 0.f); // Existing Piano
        checkPiano (host, 1.f); // Studio Piano
        checkTransport (host);
        checkEditor (host);
        for (const int rate : { 44100, 48000, 96000 })
            checkSession (host, rate);
        // Report timing without imposing a hardware-specific CI deadline.
        std::cout << "PASS  " << host.audioSeconds << " s of offline audio, "
                  << host.processingSeconds << " s in processBlock, no device output" << std::endl;
        return 0;
    }
    catch (const std::exception& error)
    {
        std::cerr << "FAIL  " << error.what() << std::endl;
        return 1;
    }
}
