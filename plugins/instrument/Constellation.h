#pragma once
#include "Processor.h"

// The display and its working memory belong solely to an open editor.
class Constellation final : public juce::Component
{
public:
    static constexpr int expanded = 256, folded = 32;
    explicit Constellation(NoteProcessor&);
    ~Constellation() override;
    void advance(float seconds);
    void paint(juce::Graphics&) override;
    void mouseDown(const juce::MouseEvent&) override;
    void mouseDrag(const juce::MouseEvent&) override;
    void mouseUp(const juce::MouseEvent&) override;
    int preferredHeight() const;
    std::function<void()> resizeEditor;
private:
    struct Sky;
    NoteProcessor& processor;
    std::unique_ptr<Sky> sky;
    float initialYaw = 0, initialTilt = 0;
    bool dragging = false;
};
