#include "Processor.h"
#include "Artwork.h"
#include "Constellation.h"
#include <algorithm>

namespace {
using namespace juce;
const Colour ink {0xfff3f2ed}, dim {0xffaaa9a6}, paper {0xff0d0d0c}, panel {0xff1a1a19};
const Colour mint {0xff4cddbe}, gold {0xfff8df55}, pink {0xfff0a6cf}, blue {0xff94cff3};
constexpr int width = 752;
constexpr int height = 390;
constexpr int loaded = NoteProcessor::loadedSound;
constexpr int fileItem = 100, libraryItems = 1000;

const artwork::Letter* glyph(juce_wchar letter)
{
    for (const auto& g : artwork::letters)
        if ((juce_wchar) g.key == letter) return &g;
    return nullptr;
}

// Width in dots, and whether the display font has every character.
int dots(const String& text, bool& complete)
{
    int width = 0;
    complete = true;
    for (auto letter : text)
    {
        const auto* g = glyph(letter);
        if (g == nullptr) { complete = false; continue; }
        width += (int) String(g->rows).upToFirstOccurrenceOf(" ", false, false).length() + 1;
    }
    return width;
}

void display(Graphics& g, const String& text, float x, float y, float step, Colour colour)
{
    g.setColour(colour);
    for (auto letter : text)
        for (auto glyph : artwork::letters)
            if (glyph.key == letter)
            {
                int col = 0, row = 0;
                for (auto p = glyph.rows; *p != 0; ++p)
                {
                    if (*p == ' ') { ++row; col = 0; continue; }
                    if (*p == '#') g.fillEllipse(x + col * step, y + row * step, step * .8f, step * .8f);
                    ++col;
                }
                x += (col + 1) * step;
                break;
            }
}

String labelFor(int patch, int index)
{
    return String::fromUTF8(note_label((uint32_t) patch, (uint32_t) index))
        .upToFirstOccurrenceOf(" (", false, false);
}

struct Skin final : LookAndFeel_V4
{
    const NoteProcessor& processor;
    int patch = 0;
    explicit Skin(const NoteProcessor& p) : processor(p)
    {
        setColour(PopupMenu::backgroundColourId, panel);
        setColour(PopupMenu::textColourId, ink);
        setColour(PopupMenu::highlightedBackgroundColourId, gold);
        setColour(PopupMenu::highlightedTextColourId, paper);
    }
    void positionComboBoxText(ComboBox&, Label& l) override { l.setBounds({}); }
    void drawComboBox(Graphics& g, int w, int h, bool down, int, int, int, int, ComboBox& box) override
    {
        g.setColour(down || box.isMouseOver(true) ? panel.brighter(.08f) : panel);
        g.fillRoundedRectangle(0, 0, (float)w, (float)h, 10);
        // A long name takes smaller dots, one the font lacks takes plain type.
        bool complete;
        const float room = w - 56.f, needed = (float) dots(box.getText(), complete) * 3.25f;
        if (complete)
        {
            const float step = 3.25f * std::min(1.f, room / std::max(1.f, needed));
            display(g, box.getText(), 16, 16 + 3.5f * (3.25f - step), step, blue);
        }
        else
        {
            g.setColour(blue);
            g.setFont(Font(20.f, Font::bold));
            g.drawFittedText(box.getText(), 16, 0, (int) room, h, Justification::centredLeft, 1);
        }
        Path chevron;
        chevron.startNewSubPath(w - 30.f, 24);
        chevron.lineTo(w - 24.f, 30);
        chevron.lineTo(w - 18.f, 24);
        g.setColour(blue);
        g.strokePath(chevron, PathStrokeType(2.0f, PathStrokeType::curved, PathStrokeType::rounded));
    }

    void drawButtonBackground(Graphics& g, Button& b, const Colour&, bool over, bool down) override
    {
        g.setColour(down ? panel.brighter(.25f) : over ? panel.brighter(.1f) : panel);
        g.fillRoundedRectangle(b.getLocalBounds().toFloat(), 9);
    }
    void drawButtonText(Graphics& g, TextButton& b, bool over, bool) override
    {
        g.setColour(over ? gold : ink);
        if (b.getName() != "Previous" && b.getName() != "Next")
        {
            g.setFont(Font(14.0f, Font::bold));
            g.drawText(b.getButtonText(), b.getLocalBounds(), Justification::centred);
            return;
        }
        const float x = b.getWidth() * .5f, y = b.getHeight() * .5f;
        const float d = b.getName() == "Next" ? 4.0f : -4.0f;
        Path p;
        p.startNewSubPath(x - d, y - 8);
        p.lineTo(x + d, y);
        p.lineTo(x - d, y + 8);
        g.strokePath(p, PathStrokeType(2.3f, PathStrokeType::curved, PathStrokeType::rounded));
    }

    void drawRotarySlider(Graphics& g, int x, int y, int w, int h, float pos, float start, float end, Slider& s) override
    {
        const float cx = x + .5f*w, cy = y + .5f*h, r = std::min(w,h)*.5f - 5;
        const auto colour = s.findColour(Slider::rotarySliderFillColourId);
        const auto arc = [&](float a, float b, Colour c) {
            Path ring;
            ring.addCentredArc(cx, cy, r, r, 0, a, b, true);
            g.setColour(c);
            g.strokePath(ring, PathStrokeType(4.5f, PathStrokeType::curved, PathStrokeType::rounded));
        };
        // Draw the actual macro value while the host stores a patch-relative offset.
        if (const auto* data = s.getProperties().getVarPointer("macro"))
            pos = processor.soundValue(patch, (int)*data, (float)s.getValue());
        // A loaded instrument may not have this control.
        if (!s.isEnabled()) pos = 0;
        const float angle = start + pos * (end-start);
        arc(start, end, Colour(0xff393938));
        if (s.isEnabled()) arc(start, angle, colour);
        g.setColour(s.isMouseOverOrDragging() ? Colour(0xff333331) : Colour(0xff242423));
        g.fillEllipse(cx-r+7, cy-r+7, 2*r-14, 2*r-14);
        g.setColour(ink);
        g.drawLine(cx+std::sin(angle)*(r-22), cy-std::cos(angle)*(r-22),
                   cx+std::sin(angle)*(r-11), cy-std::cos(angle)*(r-11), 3.0f);
    }
};

// Edits both lanes as one gesture. Host zero corresponds to the patch default.
struct Pad final : Component
{
    explicit Pad(NoteProcessor& proc) : processor(proc)
    {
        setMouseCursor(MouseCursor::CrosshairCursor);
        setTitle("Sound pad");
    }
    ~Pad() override { endGesture(); }
    Rectangle<float> field() const { return getLocalBounds().toFloat().reduced(13, 12); }
    void paint(Graphics& g) override
    {
        const auto r = field();
        g.setColour(panel);
        g.fillRoundedRectangle(getLocalBounds().toFloat(), 10);
        g.setColour(Colour(0xff3a3a38));
        for (int i=0; i<=28; ++i)
            for (int j=0; j<=14; ++j)
                g.fillEllipse(r.getX()+r.getWidth()*i/28-1, r.getY()+r.getHeight()*j/14-1, 2, 2);
        if (!isEnabled()) return;
        const int patch = processor.selectedPatch();
        auto v = [&](int i) { return processor.soundValue(patch, i, processor.controls[(size_t)i]->get()); };
        const float x = r.getX() + r.getWidth()*v(0), y = r.getBottom() - r.getHeight()*v(1);
        g.setColour(mint.withAlpha(.3f));
        g.drawHorizontalLine(roundToInt(y), r.getX(), r.getRight());
        g.drawVerticalLine(roundToInt(x), r.getY(), r.getBottom());
        g.setColour(mint.withAlpha(.18f));
        g.fillEllipse(x-12, y-12, 24, 24);
        g.setColour(mint);
        g.fillEllipse(x-6, y-6, 12, 12);
    }
    void mouseDown(const MouseEvent& e) override
    {
        const bool restore = e.getNumberOfClicks() > 1 || e.mods.isAltDown();
        for (int i=0; i<2; ++i) processor.controls[(size_t)i]->beginChangeGesture();
        active = true;
        if (!restore) { mouseDrag(e); return; }
        for (int i=0; i<2; ++i) processor.controls[(size_t)i]->setValueNotifyingHost(.5f);
        endGesture();
    }
    void mouseDrag(const MouseEvent& e) override
    {
        if (!active) return;
        const auto r = field();
        const float xy[] = {(e.position.x - r.getX())/r.getWidth(), (r.getBottom() - e.position.y)/r.getHeight()};
        for (int i=0; i<2; ++i)
        {
            const float def = processor.defaultOf(processor.selectedPatch(), i);
            const float delta = jlimit(0.f, 1.f, xy[i]) - def;
            const float span = delta < 0 ? def : 1.f - def;
            processor.controls[(size_t)i]->setValueNotifyingHost(span == 0 ? .5f : .5f + .5f*delta/span);
        }
        repaint();
    }
    void endGesture()
    {
        if (active) for (int i=0; i<2; ++i) processor.controls[(size_t)i]->endChangeGesture();
        active = false;
    }
    void mouseUp(const MouseEvent&) override { endGesture(); }
    NoteProcessor& processor;
    bool active = false;
};

// The mouse only updates an atomic request. DSP and MIDI stay on the render thread.
struct Keys final : Component
{
    explicit Keys(NoteProcessor& proc) : processor(proc)
    {
        setTitle("Audition keyboard");
        setMouseCursor(MouseCursor::PointingHandCursor);
    }
    ~Keys() override { processor.preview(-1); }
    void paint(Graphics& g) override
    {
        eachKey([&](int n, Rectangle<float> r, bool black) {
            const bool on = processor.keyDown(n) || n == held;
            const auto c = black ? Colour(0xff101010) : Colour(0xff30302f);
            g.setColour(on ? gold : n == hover ? c.brighter(.24f) : c);
            g.fillRoundedRectangle(r, 4);
            if (n % 12 == 0)
            {
                g.setFont(Font(12.0f));
                g.setColour(on ? paper : dim);
                g.drawText("C" + String(n / 12 - 1), r.toNearestInt().removeFromBottom(27), Justification::centred);
            }
        });
    }
    void mouseDown(const MouseEvent& e) override { mouseDrag(e); }
    void mouseDrag(const MouseEvent& e) override { held=hit(e); processor.preview(held); repaint(); }
    void mouseMove(const MouseEvent& e) override { hover=hit(e); repaint(); }
    void mouseExit(const MouseEvent&) override { hover=-1; repaint(); }
    void mouseUp(const MouseEvent&) override { held=-1; processor.preview(-1); repaint(); }
    void visibilityChanged() override { if (!isShowing()) { held = -1; processor.preview(-1); } }
    template<class F> void eachKey(F draw) const
    {
        const float w = getWidth() / 22.f;
        constexpr int notes[] = {0, 2, 4, 5, 7, 9, 11};
        for (int i=0; i<22; ++i)
            draw(48 + 12*(i/7) + notes[i%7], Rectangle<float>(w*i+1, 0, w-2, (float)getHeight()), false);
        for (int i=1; i<21; ++i)
            if (i%7 != 0 && i%7 != 3)
                draw(48 + 12*(i/7) + notes[i%7]-1, Rectangle<float>(w*(i-.32f), 0, w*.64f, getHeight()*.63f), true);
    }
    int hit(const MouseEvent& e) const
    {
        int found=-1;
        eachKey([&](int n, Rectangle<float> r, bool) { if (r.contains(e.position)) found=n; });
        return found;
    }
    NoteProcessor& processor;
    int held=-1, hover=-1;
};

// The instrument menu reads the library each time it opens.
struct Menu final : ComboBox
{
    std::function<void()> opening;
    void showPopup() override
    {
        if (opening) opening();
        ComboBox::showPopup();
    }
};

class Editor final : public NoteEditor, private Timer
{
public:
    explicit Editor(NoteProcessor& p)
        : NoteEditor(p), proc(p), skin(p), pad(p), keyboard(p), scene(p)
    {
        setLookAndFeel(&skin);
        if (const auto svg = parseXML(artwork::logo)) logo = Drawable::createFromSVG(*svg);
        // Keep the DAW's saved indices, but put Studio Piano first in the menu.
        for (int i=0; i<NoteProcessor::savedSounds; ++i)
            order.push_back(((int)note_initial_instrument()+i) % NoteProcessor::savedSounds);
        for (int i=NoteProcessor::savedSounds; i<(int)note_count(); ++i) order.push_back(i);
        menu.setTitle("Instrument");
        menu.opening = [this] { library = NoteProcessor::libraryInstruments(); fillMenu(); };
        menu.onChange = [this] { choose(menu.getSelectedId()); };
        addAndMakeVisible(menu);
        addChildComponent(load);
        load.setMouseCursor(MouseCursor::PointingHandCursor);
        load.onClick = [this] { openFile(); };
        addAndMakeVisible(pad);
        addAndMakeVisible(keyboard);
        addAndMakeVisible(scene);
        scene.resizeEditor = [this] { setSize(width, height+scene.preferredHeight()+8); };
        for (auto* button : {&back, &next, &reset})
        {
            addAndMakeVisible(button);
            button->setMouseCursor(MouseCursor::PointingHandCursor);
        }
        back.onClick = [this] { browse(-1); };
        next.onClick = [this] { browse(1); };
        reset.setTitle("Reset sound controls");
        reset.onClick = [this] {
            for (auto* parameter : proc.controls)
            {
                parameter->beginChangeGesture();
                parameter->setValueNotifyingHost(parameter->convertTo0to1(0.f));
                parameter->endChangeGesture();
            }
        };
        const Colour colours[] = {pink, blue, mint, blue, gold};
        for (size_t i=0; i<knobs.size(); ++i)
        {
            auto& s = knobs[i];
            s.setSliderStyle(Slider::RotaryHorizontalVerticalDrag);
            if ((int)i != outputKnob) s.getProperties().set("macro", control((int)i));
            s.setTextBoxStyle(Slider::NoTextBox, false, 0, 0);
            s.setColour(Slider::rotarySliderFillColourId, colours[i]);
            auto* param = (int)i == outputKnob ? proc.output : proc.controls[(size_t)control((int)i)];
            bindings[i] = std::make_unique<SliderParameterAttachment>(*param, s);
            s.setDoubleClickReturnValue(true, (int)i == outputKnob ? -6 : 0);
            addAndMakeVisible(s);
        }
        scene.resizeEditor();
        refreshSound();
        startTimerHz(25);
    }
    ~Editor() override { stopTimer(); setLookAndFeel(nullptr); }
    void resized() override
    {
        const int offset = scene.preferredHeight()+8;
        scene.setBounds(8, 8, width-16, offset-8);
        back.setBounds(173, offset+16, 44, 56);
        menu.setBounds(224, offset+16, 310, 56);
        next.setBounds(541, offset+16, 44, 56);
        reset.setBounds(663, offset+25, 69, 38);
        load.setBounds(663, offset+237, 69, 31);
        pad.setBounds(20, offset+96, 246, 124);
        keyboard.setBounds(18, offset+282, 716, 92);
        placeKnobs();
    }
    void paint(Graphics& g) override
    {
        g.fillAll(paper);
        g.addTransform(AffineTransform::translation(0, (float) (scene.getBottom())));
        if (logo) logo->drawWithin(g, {19,20,46,48}, RectanglePlacement::centred, 1);
        display(g, "NOTE", 76, 34, 2.9f, ink);
        g.setColour(dim);
        g.setFont(Font(14.f));
        const auto position = std::find(order.begin(), order.end(), patch);
        if (position != order.end())
            g.drawText(String((int)(position - order.begin())+1).paddedLeft('0',2) + " / " + String((int)order.size()),
                       593, 16, 60, 56, Justification::centred);
        for (int i=0; i<2; ++i)
        {
            const int y = 228 + 19*i;
            if (label(i).isEmpty()) continue;
            g.setColour(mint);
            g.setFont(Font(13,Font::bold));
            g.drawText(i==0 ? "X" : "Y", 22, y, 14, 18, Justification::centredLeft);
            g.setColour(ink);
            g.setFont(Font(14));
            g.drawText(label(i), 42, y, 213, 18, Justification::centredLeft);
        }
        for (int i=0; i<=outputKnob; ++i)
        {
            auto& s = knobs[(size_t)i];
            if (!s.isVisible()) continue;
            const int x = s.getBounds().getCentreX() - column/2;
            g.setFont(Font(15,Font::bold));
            g.setColour(ink);
            g.drawText(s.getTitle(), x, 95, column, 22, Justification::centred);
            const auto value = (float)s.getValue();
            String amount = i==outputKnob ? (value <= -60.f ? "Mute" : String(value, 1) + " dB")
                : !s.isEnabled() ? String()
                : String(roundToInt(100 * proc.soundValue(patch, control(i), value))) + "%";
            g.setFont(Font(15.f));
            g.setColour(s.findColour(Slider::rotarySliderFillColourId));
            g.drawText(amount, x, 209, column, 21, Justification::centred);
        }
        for (int i=0; i<55; ++i)
        {
            const Colour c = i<43 ? mint : i<51 ? gold : pink;
            g.setColour(i < 55*meter ? c : Colour(0xff2e2e2d));
            g.fillRoundedRectangle(297.f + i*7.8f, 247, 5.6f, 9, 1.f);
        }
        // One message at a time takes the meter's place.
        const bool needsFile = patch == loaded && instrument.needsFile;
        const String message = !proc.ready() ? String("Engine unavailable at this sample rate")
            : instrument.problem.isNotEmpty() ? instrument.problem
            : needsFile ? String("Instrument file needed") : String();
        if (message.isNotEmpty())
        {
            g.setColour(paper);
            g.fillRect(285, 235, 451, 35);
            g.setColour(gold);
            g.setFont(Font(message.length() > 60 ? 12.5f : 15.f));
            g.drawFittedText(message, 285, 235, needsFile ? 370 : 451, 35, Justification::centred, 2);
        }
    }

private:
    void browse(int direction)
    {
        auto sounds = order;
        if (instrument.held) sounds.push_back(loaded);
        const int n = (int)sounds.size();
        const auto found = std::find(sounds.begin(), sounds.end(), proc.selectedPatch());
        const int at = found == sounds.end() ? 0 : (int)(found - sounds.begin());
        proc.choosePatch(sounds[(size_t)((at+direction+n)%n)]);
    }
    // The knobs are the sound's three, a synth's Glide and Output.
    static constexpr int glide = 3, outputKnob = 4;
    static int control(int knob) { return knob + 2; }
    // Glide has a place only where the sound has it, always beside Output.
    void placeKnobs()
    {
        std::vector<Slider*> row;
        for (int i=0; i<outputKnob; ++i)
        {
            auto& knob = knobs[(size_t)i];
            knob.setVisible(i != glide || knob.isEnabled());
            if (knob.isVisible()) row.push_back(&knob);
        }
        std::stable_partition(row.begin(), row.end(), [](Slider* s) { return s->getTitle() != "Glide"; });
        row.push_back(&knobs[outputKnob]);
        column = 452 / (int)row.size();
        const int size = jmin(91, column-6), middle = scene.getBottom()+166;
        for (size_t i=0; i<row.size(); ++i)
            row[i]->setBounds(Rectangle<int>(size, size).withCentre({280 + (int)i*column + column/2, middle}));
    }
    String label(int control) const
    {
        return (patch == loaded ? instrument.labels[(size_t)control] : labelFor(patch, control)).upToFirstOccurrenceOf(" (", false, false);
    }
    void fillMenu()
    {
        menu.clear(dontSendNotification);
        for (int sound : order)
            menu.addItem(String::fromUTF8(note_name((uint32_t)sound)), sound+1);
        if (instrument.held || patch == loaded)
            menu.addItem(instrument.held ? instrument.name : String("No instrument"), loaded+1);
        menu.addSeparator();
        if (!library.empty())
        {
            PopupMenu own;
            for (size_t i=0; i<library.size(); ++i)
                own.addItem(libraryItems+(int)i, library[i].second);
            menu.getRootMenu()->addSubMenu("Your instruments", own);
        }
        menu.addItem(String::fromUTF8("Load instrument file\u2026"), fileItem);
        menu.setSelectedId(patch+1, dontSendNotification);
    }
    void choose(int item)
    {
        if (item <= 0) return;
        if (item == fileItem || item >= libraryItems)
        {
            // The box keeps showing what sounds until the new one is ready.
            menu.setSelectedId(patch+1, dontSendNotification);
            if (item == fileItem) openFile();
            else if (item-libraryItems < (int)library.size())
                proc.loadLibrary(library[(size_t)(item-libraryItems)].first);
        }
        else proc.choosePatch(item-1);
    }
    void openFile()
    {
        chooser = std::make_unique<FileChooser>("Load instrument file", File(), "*.noteinstrument");
        chooser->launchAsync(FileBrowserComponent::openMode | FileBrowserComponent::canSelectFiles,
                             [this](const FileChooser& chosen)
        {
            if (chosen.getResult() != File()) proc.loadFile(chosen.getResult());
        });
    }
    void refreshSound()
    {
        patch = proc.selectedPatch();
        seen = proc.loadedChanges();
        instrument = proc.loadedInstrument();
        fillMenu();
        skin.patch = patch;
        for (int i=0; i<outputKnob; ++i)
        {
            auto& knob = knobs[(size_t)i];
            const auto name = label(control(i));
            knob.setTitle(name);
            knob.setEnabled(name.isNotEmpty());
        }
        knobs[outputKnob].setTitle("Output");
        placeKnobs();
        pad.setEnabled(label(0).isNotEmpty() || label(1).isNotEmpty());
        load.setVisible(patch == loaded && instrument.needsFile && instrument.problem.isEmpty() && proc.ready());
        pad.repaint();
        repaint();
    }
    void timerCallback() override
    {
        const auto now = Time::getMillisecondCounterHiRes();
        const auto elapsed = (float)((now - lastFrame) * .001);
        lastFrame = now;
        if (isShowing()) advanceDisplay(elapsed);
    }
    void advanceDisplay(float elapsed) override
    {
        if (scene.preferredHeight() != scene.getHeight()) scene.resizeEditor();
        scene.advance(elapsed);
        if (patch != proc.selectedPatch() || seen != proc.loadedChanges()) refreshSound();
        const float level = Decibels::gainToDecibels(proc.meter(), -60.f);
        const float previous = meter;
        meter = std::max((level+60.f)/60.f, meter-.05f);
        if (meter != previous || proc.ready() != available)
        {
            available = proc.ready();
            repaint(284, scene.getBottom()+234, 455, 35);
        }
        for (size_t i=0; i<values.size(); ++i)
        {
            const auto value = i == proc.controls.size() ? proc.output->get() : proc.controls[i]->get();
            if (values[i] == value) continue;
            values[i] = value;
            if (i < 2) pad.repaint();
            else repaint(280, scene.getBottom()+208, 452, 24);
        }
        uint64_t mask = 0;
        for (int k=48; k<=84; ++k) if (proc.keyDown(k)) mask |= uint64_t(1) << (k-48);
        if (mask != keyboardMask) { keyboardMask = mask; keyboard.repaint(); }
    }
    NoteProcessor& proc;
    Skin skin;
    std::unique_ptr<Drawable> logo;
    Pad pad;
    Keys keyboard;
    Constellation scene;
    double lastFrame=Time::getMillisecondCounterHiRes();
    Menu menu;
    TextButton back {"Previous"}, next {"Next"}, reset {"Reset"}, load {"Load"};
    std::vector<int> order;
    std::vector<std::pair<String, String>> library;
    NoteProcessor::LoadedInstrument instrument;
    std::unique_ptr<FileChooser> chooser;
    uint32_t seen=0;
    std::array<Slider,outputKnob+1> knobs;
    std::array<std::unique_ptr<SliderParameterAttachment>,outputKnob+1> bindings;
    int patch=0, column=113;
    float meter=0;
    bool available=true;
    uint64_t keyboardMask=0;
    std::array<float,7> values {};
};
} // namespace

NoteEditor* NoteProcessor::createEditor() { return new Editor(*this); }
