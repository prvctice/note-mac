#include "Processor.h"
#include "Artwork.h"
#include "Constellation.h"

namespace {
using namespace juce;
const Colour ink {0xfff3f2ed}, dim {0xffaaa9a6}, paper {0xff0d0d0c}, panel {0xff1a1a19};
const Colour mint {0xff4cddbe}, gold {0xfff8df55}, pink {0xfff0a6cf}, blue {0xff94cff3};
constexpr int width = 752;
constexpr int height = 390;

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
    int patch = 0;
    Skin()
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
        display(g, box.getText(), 16, 16, 3.25f, blue);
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
        if (b.getName() == "Reset")
        {
            g.setFont(Font(14.0f, Font::bold));
            g.drawText("Reset", b.getLocalBounds(), Justification::centred);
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
            pos = NoteProcessor::soundValue(patch, (int)*data, (float)s.getValue());
        const float angle = start + pos * (end-start);
        arc(start, end, Colour(0xff393938));
        arc(start, angle, colour);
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
        const int patch = processor.selectedPatch();
        auto v = [&](int i) { return NoteProcessor::soundValue(patch, i, processor.controls[(size_t)i]->get()); };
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
            const float def = note_default((uint32_t)processor.selectedPatch(), (uint32_t)i);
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

class Editor final : public NoteEditor, private Timer
{
public:
    explicit Editor(NoteProcessor& p)
        : NoteEditor(p), proc(p), pad(p), keyboard(p), scene(p)
    {
        setLookAndFeel(&skin);
        if (const auto svg = parseXML(artwork::logo)) logo = Drawable::createFromSVG(*svg);
        // Keep the DAW's saved indices, but put Studio Piano first in the menu.
        for (uint32_t i=0; i<note_count(); ++i)
        {
            const auto index = (note_initial_instrument()+i) % note_count();
            menu.addItem(String::fromUTF8(note_name(index)), (int)index+1);
        }
        menu.setTitle("Instrument");
        menu.onChange = [this] { proc.choosePatch(menu.getSelectedId()-1); };
        addAndMakeVisible(menu);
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
        const Colour colours[] = {pink, blue, mint, gold};
        for (size_t i=0; i<knobs.size(); ++i)
        {
            auto& s = knobs[i];
            s.setSliderStyle(Slider::RotaryHorizontalVerticalDrag);
            if (i != 3) s.getProperties().set("macro", (int)i + 2);
            s.setTextBoxStyle(Slider::NoTextBox, false, 0, 0);
            s.setColour(Slider::rotarySliderFillColourId, colours[i]);
            auto* param = i == 3 ? proc.output : proc.controls[2+i];
            bindings[i] = std::make_unique<SliderParameterAttachment>(*param, s);
            s.setDoubleClickReturnValue(true, i == 3 ? -6 : 0);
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
        pad.setBounds(20, offset+96, 246, 124);
        keyboard.setBounds(18, offset+282, 716, 92);
        for (int i=0; i<4; ++i) knobs[(size_t)i].setBounds(291 + i*113, offset+121, 91, 91);
    }
    void paint(Graphics& g) override
    {
        g.fillAll(paper);
        g.addTransform(AffineTransform::translation(0, (float) (scene.getBottom())));
        if (logo) logo->drawWithin(g, {19,20,46,48}, RectanglePlacement::centred, 1);
        display(g, "NOTE", 76, 34, 2.9f, ink);
        g.setColour(dim);
        g.setFont(Font(14.f));
        g.drawText(String(menu.getSelectedItemIndex()+1).paddedLeft('0',2) + " / " + String((int)note_count()), 593, 16, 60, 56, Justification::centred);
        for (int i=0; i<2; ++i)
        {
            const int y = 228 + 19*i;
            g.setColour(mint);
            g.setFont(Font(13,Font::bold));
            g.drawText(i==0 ? "X" : "Y", 22, y, 14, 18, Justification::centredLeft);
            g.setColour(ink);
            g.setFont(Font(14));
            g.drawText(labelFor(patch,i), 42, y, 213, 18, Justification::centredLeft);
        }
        for (int i=0; i<4; ++i)
        {
            const int x = 280 + i*113;
            auto& s = knobs[(size_t)i];
            g.setFont(Font(15,Font::bold));
            g.setColour(ink);
            g.drawText(s.getTitle(), x, 95, 113, 22, Justification::centred);
            const auto value = (float)s.getValue();
            String amount = i==3 ? (value <= -60.f ? "Mute" : String(value, 1) + " dB")
                : String(roundToInt(100 * NoteProcessor::soundValue(patch, i+2, value))) + "%";
            g.setFont(Font(15.f));
            g.setColour(s.findColour(Slider::rotarySliderFillColourId));
            g.drawText(amount, x, 209, 113, 21, Justification::centred);
        }
        for (int i=0; i<55; ++i)
        {
            const Colour c = i<43 ? mint : i<51 ? gold : pink;
            g.setColour(i < 55*meter ? c : Colour(0xff2e2e2d));
            g.fillRoundedRectangle(297.f + i*7.8f, 247, 5.6f, 9, 1.f);
        }
        if (!proc.ready())
        {
            g.setColour(paper);
            g.fillRect(285, 235, 451, 35);
            g.setColour(gold);
            g.drawText("Engine unavailable at this sample rate", 285,235,451,35,Justification::centred);
        }
    }

private:
    void browse(int direction)
    {
        const int n = (int)note_count();
        proc.choosePatch((proc.selectedPatch()+direction+n)%n);
    }
    void refreshSound()
    {
        patch = proc.selectedPatch();
        menu.setSelectedId(patch+1, dontSendNotification);
        skin.patch = patch;
        repaint();
        for (int i=0; i<4; ++i)
            knobs[(size_t)i].setTitle(i == 3 ? "Output" : labelFor(patch, i+2));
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
        if (patch != proc.selectedPatch()) refreshSound();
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
            const auto value = i == 5 ? proc.output->get() : proc.controls[i]->get();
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
    ComboBox menu;
    TextButton back {"Previous"}, next {"Next"}, reset {"Reset"};
    std::array<Slider,4> knobs;
    std::array<std::unique_ptr<SliderParameterAttachment>,4> bindings;
    int patch=0;
    float meter=0;
    bool available=true;
    uint64_t keyboardMask=0;
    std::array<float,6> values {};
};
} // namespace

NoteEditor* NoteProcessor::createEditor() { return new Editor(*this); }
