#include "Constellation.h"
#include <cmath>

namespace {
using namespace juce;
constexpr float pi = MathConstants<float>::pi;
constexpr int lines = 40, beads = 120;
constexpr int pixels = 2 * Constellation::expanded;
constexpr float radius = pixels * .383f;
constexpr const char* names[] = {"Meridians", "Latitude", "Spiral", "Waves", "Shells", "Harmonic"};

struct V
{
    float x=0, y=0, z=0;
    V operator+(V b) const { return {x+b.x, y+b.y, z+b.z}; }
    V operator-(V b) const { return {x-b.x, y-b.y, z-b.z}; }
    V operator*(float k) const { return {x*k, y*k, z*k}; }
    float dot(V b) const { return x*b.x+y*b.y+z*b.z; }
    V cross(V b) const { return {y*b.z-z*b.y, z*b.x-x*b.z, x*b.y-y*b.x}; }
    V unit() const { return *this * (1.f / std::sqrt(std::max(.000001f, dot(*this)))); }
};

float clamp(float v) { return std::max(0.f, std::min(1.f, v)); }
float ease(float t) { t=clamp(t); return t*t*(3-2*t); }
struct Turn
{
    explicit Turn(float a) : c(std::cos(a)), s(std::sin(a)) {}
    V yaw(V v) const { return {v.x*c-v.z*s, v.y, v.x*s+v.z*c}; }
    V tilt(V v) const { return {v.x, v.y*c-v.z*s, v.y*s+v.z*c}; }
    float c, s;
};

// Native equivalents of scenes/constellation/app-scene.ts patternDir,
// mirrored bandForT, and the original 1972 computer-film palette.
constexpr V palette[] = {{1.45f,.55f,.85f},{.60f,.56f,1.28f},{.22f,.30f,1.35f},{.22f,.85f,1.05f},
    {.55f,1.05f,1.10f},{1.30f,.95f,.22f},{.72f,1.25f,.18f},{1.55f,.30f,.08f}};
constexpr float diameters[] = {6.5f,4.8f,5.5f,5.2f,5.f,3.8f,3.6f,5.3f};
int band(float t)
{
    const float d = std::abs(t-.5f)*2;
    return d>.90f ? 0 : d>.80f ? 1 : d>.66f ? 2 : d>.52f ? 3 : d>.38f ? 4 : d>.24f ? 5 : d>.05f ? 6 : 7;
}
V sphere(float theta, float phi)
{
    return {std::sin(theta)*std::cos(phi), std::cos(theta), std::sin(theta)*std::sin(phi)};
}
V home(int pattern, int line, float t)
{
    const float az = line * (2*pi/lines), theta = t*pi;
    switch (pattern)
    {
        case 1: return sphere(az*.5f, 2*theta);
        case 2: return sphere(theta, az+theta*5.2f);
        case 3: return sphere(theta, az+.34f*std::sin(6*theta+line*.35f));
        case 5: return sphere(1.5708f+.56f*std::sin(theta*4+line*.35f), az+theta*2.7f);
        default: return sphere(theta,az);
    }
}
struct Particle
{
    V from, to, drift, velocity;
    float seed=0;
};
struct Light
{
    V dir;
    float strength, spread, swirl, distance, width, lift, spark;
};
} // namespace

struct Constellation::Sky
{
    explicit Sky(NoteProcessor& proc) : processor(proc), pattern(proc.pattern.load())
    {
        for (int i=0; i<128; ++i) events[i] = proc.hit(i);
        for (int l=0; l<lines; ++l)
            for (int k=0; k<beads; ++k)
            {
                auto& p = points[l*beads+k];
                const double seed = std::sin((l*911+k*7.3+1)*127.1 + 311.7)*43758.5453;
                p.seed = (float)(seed - std::floor(seed));
                p.from = p.to = home(pattern,l,k/(beads-1.f));
            }
        for (int i=0; i<(int) curve.size(); ++i)
            curve[i] = (uint8_t) std::round(244.f * (1.f - std::exp(-i/600.f)));
    }

    void readLights()
    {
        if (!voices) return;
        for (int i=0; i<128; ++i)
        {
            const auto value = processor.hit(i);
            const bool down = processor.keyDown(i);
            if (value != events[i] || (down && !held[i]))
            {
                note_sky_on(voices.get(), i, (value & 127)/127.f, time, yaw);
                events[i] = value;
                held[i] = true;
            }
            if (!down && held[i])
            {
                note_sky_off(voices.get(), i, time);
                held[i] = false;
            }
        }
        // This bank is the same one that feeds NOTE's WebGL scene. It is
        // created, updated and destroyed on the message thread.
        float uniforms[16*13] {};
        note_sky_frame(voices.get(), uniforms);
        lightCount=0;
        for (int n=0; n<16; ++n)
        {
            const float* v = uniforms + n*13;
            const float age = time-v[3];
            if (v[5]<=0 || age<0 || (time-v[4] > v[9] && age*v[10]>pi+.6f)) continue;
            const float envelope = ease(age/v[8]) * clamp(1-(time-v[4])/v[9]);
            lights[lightCount++] = {{v[0],v[1],v[2]}, v[5]*envelope, .5f/(v[6]*v[6]), v[7],
                                   age*v[10], 2/v[11], v[12], v[5]*std::exp(-age*3.5f)};
        }
    }

    // Add a subpixel point with a soft core. Only rasterize the tiny
    // neighbourhood the light can reach. The working surface is reused.
    void glow(float x, float y, float r, V rgb)
    {
        x += pixels*.5f; y = pixels*.5f-y;
        const int x0=std::max(0,(int)(x-r)), x1=std::min(pixels-1,(int)(x+r));
        const int y0=std::max(0,(int)(y-r)), y1=std::min(pixels-1,(int)(y+r));
        const float inv = 1/(r*r);
        for (int j=y0; j<=y1; ++j)
        {
            const float row = 1-(j-y)*(j-y)*inv;
            for (int i=x0; i<=x1; ++i)
            {
                float s = row-(i-x)*(i-x)*inv;
                if (s <= 0) continue;
                auto& point = surface[j*pixels+i];
                point = point + rgb*(s*s*s);
            }
        }
    }

    // The ring and angled rectangle in assets/note-logo.svg, sampled in
    // the orbiting light. An inner reverse reflection follows the motion.
    void badge()
    {
        const Turn turn(.48f*std::sin(time*.6f)+.25f);
        auto mark = [&](float x,float y,float phase) {
            const auto q = turn.yaw({(x-32)*1.38f, (32-y)*1.38f, 0});
            const float wave = phase + time*.73f;
            const V c = {.59f+.4f*std::cos(wave), .6f+.33f*std::sin(wave), .63f-.34f*std::cos(wave)};
            glow(q.x,q.y,3.f,c*.49f);
            glow(q.x,q.y,6.7f,c*.028f);
        };
        for (int k=0; k<130; ++k)
        {
            const float angle=2*pi*k/130;
            mark(29.75f+15.8f*std::cos(angle),27.5f+15.8f*std::sin(angle),angle*3);
        }
        for (int k=0; k<176; ++k)
        {
            const int edge = k/44;
            const float s = (k%44)/44.f;
            const float u = 43.675f*(edge==0?s:edge==1?1.f:edge==2?1-s:0.f);
            const float v = 24.894f*(edge==0?0.f:edge==1?s:edge==2?1.f:1-s);
            mark(10.912f+.866f*u+.5f*v,38.726f-.5f*u+.866f*v,k*.11f);
        }
    }

    void step(float dt)
    {
        time += dt;
        yaw += dt*.082f;
        morph = std::min(1.f, morph+dt/1.7f);
        readLights();
        const int wanted = processor.pattern.load();
        if (wanted != pattern)
        {
            oldPattern = pattern;
            pattern = wanted;
            for (int i=0; i<lines*beads; ++i)
            {
                auto& p = points[i];
                const float t = (i%beads)/(beads-1.f);
                const float mix = ease((morph-t*.6f)*2.5f);
                p.from = (p.from*(1-mix)+p.to*mix).unit();
                p.to = home(pattern, i/beads,t);
            }
            morph=0;
        }
        const Turn spin(yaw), nod(tilt+.115f*std::sin(time*.31f));
        const Turn shells[] = {Turn(.83f*std::sin(time*.54f)), Turn(.62f*std::cos(time*.43f)), Turn(0)};
        std::fill(surface.begin(), surface.end(), V{});
        badge();
        const float follow = 1.f-std::exp(-dt*8.f), decay=std::exp(-dt*1.75f);
        for (int i=0; i<lines*beads; ++i)
        {
            Particle& p = points[i];
            const float t = (i%beads)/(beads-1.f);
            const int layer = (i/beads)%3;
            const float mix = ease((morph-t*.6f)*2.5f);
            const float shell = (oldPattern==4 ? 1-mix:0) + (pattern==4 ? mix:0);
            auto origin = (p.from*(1-mix)+p.to*mix).unit();
            if (shell>0) origin=(origin*(1-shell)+shells[layer].tilt(origin)*shell).unit();
            V flow {};
            float flare=0, lift=0, wave=0;
            for (int k=0; k<lightCount; ++k)
            {
                const auto& light=lights[k];
                const float d = std::acos(jlimit(-1.f,1.f,origin.dot(light.dir)));
                const float local = std::exp(-d*d*light.spread);
                const auto tangent = light.dir.cross(origin).unit();
                flow = flow + (tangent*light.swirl + origin.cross(tangent)*.38f)*(local*light.strength);
                flare += light.spark*local + .3f*local*light.strength;
                const float crest = (d-light.distance)*light.width;
                if (std::abs(crest)<1.f)
                {
                    const float glowAtPoint = (.5f+.5f*std::cos(pi*crest))*std::exp(-d*.55f);
                    lift += glowAtPoint*light.lift;
                    wave += glowAtPoint;
                }
            }
            p.velocity = p.velocity*(1-follow)+flow*follow;
            p.drift = p.drift*decay+p.velocity*(dt*.68f);
            const float scale = (1-.16f*(2-layer)*shell)*(1+.12f*std::tanh(lift/.12f));
            const auto pos = nod.tilt(spin.yaw((origin+p.drift).unit()*scale));
            const float perspective = 2.6f/(2.6f-pos.z);
            const float x = pos.x*radius*perspective, y=pos.y*radius*perspective;
            const float front=clamp(.5f+.5f*pos.z);
            const float hot=clamp(flare*.75f+wave*.94f);
            const int b=band(t);
            const float size = std::max(1.15f,diameters[b]*(radius/340)*(.6f+.4f*front)*perspective*(1+.29f*hot));
            const float energy = (.25f+.75f*front)*(.45f+.6f*p.seed)*(1+.66f*hot);
            const V color = (palette[b]*(1-.52f*hot)+V{1.5f,1.5f,1.6f}*(.52f*hot))*energy;
            glow(x,y,size*.93f,color*1.12f);
            glow(x,y,size*2.8f,color*.053f);
        }

        // Soft exposure rolloff preserves the colour of overlapping beads.
        Image::BitmapData image(frame,Image::BitmapData::writeOnly);
        const auto channel=[&](float v, int floor) {
            return (uint8_t) std::min(255, floor+(int)curve[(size_t)std::min(4095, (int)(v*545.f))]);
        };
        for (int y=0; y<pixels; ++y)
        {
            auto* out = reinterpret_cast<PixelARGB*>(image.getLinePointer(y));
            const V* row = surface.data()+y*pixels;
            for (int x=0; x<pixels; ++x)
            {
                const V rgb = row[x];
                out[x].setARGB(255,channel(rgb.x,9),channel(rgb.y,8),channel(rgb.z,15));
            }
        }
    }
    NoteProcessor& processor;
    std::unique_ptr<void,decltype(&note_sky_destroy)> voices{note_sky_create(), note_sky_destroy};
    std::array<uint32_t,128> events {};
    std::array<bool,128> held {};
    std::array<Light,16> lights {};
    std::array<Particle,lines*beads> points {};
    std::array<uint8_t,4096> curve {};
    std::vector<V> surface = std::vector<V>(pixels*pixels);
    Image frame{Image::ARGB,pixels,pixels,true,SoftwareImageType()};
    int pattern, oldPattern=0, lightCount=0;
    float time=0, yaw=.46f, tilt=-.11f, morph=1;
};

Constellation::Constellation(NoteProcessor& proc) : processor(proc)
{
    setTitle("Constellation");
    setMouseCursor(MouseCursor::PointingHandCursor);
    if (processor.showScene.load()) advance(0);
}
Constellation::~Constellation() = default;

int Constellation::preferredHeight() const { return processor.showScene.load() ? expanded : folded; }
void Constellation::advance(float dt)
{
    if (!processor.showScene.load()) { sky.reset(); return; }
    if (!sky) sky=std::make_unique<Sky>(processor);
    sky->step(jlimit(0.f,.08f,dt));
    repaint();
}
void Constellation::paint(Graphics& g)
{
    const auto r = getLocalBounds().toFloat();
    const bool open = processor.showScene.load();
    g.setColour(Colour(0xff09080f));
    g.fillRoundedRectangle(r,10);
    if (open && sky)
        g.drawImage(sky->frame, r.withSizeKeepingCentre(expanded,expanded));
    g.setFont(Font(14.f));
    g.setColour(Colour(0xffc1c0c9));
    g.drawText("Constellation", 32, 0, 117, 32, Justification::centredLeft);
    Path arrow;
    arrow.addTriangle(13,13,21,13,17,19);
    if (!open) arrow.applyTransform(AffineTransform::rotation(-pi*.5f,17,16));
    g.fillPath(arrow);
    if (open)
    {
        const int x = getWidth()-135;
        g.drawText(names[processor.pattern.load()],x,0,103,32,Justification::centredRight);
        Path next;
        next.startNewSubPath(x+112.f,12); next.lineTo(x+116.f,16); next.lineTo(x+112.f,20);
        g.strokePath(next,PathStrokeType(1.8f));
    }
}
void Constellation::mouseDown(const MouseEvent& e)
{
    if (!processor.showScene.load() || (e.x<150 && e.y<36))
    {
        processor.showScene.store(!processor.showScene.load());
        processor.updateHostDisplay(AudioProcessorListener::ChangeDetails{}.withNonParameterStateChanged(true));
        advance(0);
        if (resizeEditor) resizeEditor();
        repaint();
    }
    else if (e.x > getWidth()-150 && e.y < 36)
    {
        processor.pattern.store((processor.pattern.load()+1)%6);
        processor.updateHostDisplay(AudioProcessorListener::ChangeDetails{}.withNonParameterStateChanged(true));
    }
    else if (sky)
    {
        initialYaw=sky->yaw;
        initialTilt=sky->tilt;
        dragging=true;
    }
}
void Constellation::mouseDrag(const MouseEvent& e)
{
    if (dragging && sky)
    {
        sky->yaw=initialYaw+.011f*e.getDistanceFromDragStartX();
        sky->tilt=jlimit(-1.5f,1.5f,initialTilt-.009f*e.getDistanceFromDragStartY());
    }
}
void Constellation::mouseUp(const MouseEvent&) { dragging=false; }
