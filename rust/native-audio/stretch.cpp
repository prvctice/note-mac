// A small C interface to Signalsmith Stretch (vendor/), used off the audio
// thread by src/audio_import/stretch.rs. No C++ exception crosses it.
#include "signalsmith-stretch/signalsmith-stretch.h"

namespace {
using Stretch = signalsmith::stretch::SignalsmithStretch<float>;
}

extern "C" {

// A fixed seed: the same take stretched twice is the same file.
void *note_stretch_new(int channels, int block, int interval) {
	try {
		auto *stretch = new Stretch(1);
		stretch->configure(channels, block, interval);
		return stretch;
	} catch (...) {
		return nullptr;
	}
}

void note_stretch_free(void *stretch) {
	delete static_cast<Stretch *>(stretch);
}

int note_stretch_input_latency(const void *stretch) {
	return static_cast<const Stretch *>(stretch)->inputLatency();
}

int note_stretch_output_latency(const void *stretch) {
	return static_cast<const Stretch *>(stretch)->outputLatency();
}

int note_stretch_interval(const void *stretch) {
	return static_cast<const Stretch *>(stretch)->intervalSamples();
}

int note_stretch_output_seek(void *stretch, const float *const *in, int frames) {
	try {
		static_cast<Stretch *>(stretch)->outputSeek(in, frames);
		return 1;
	} catch (...) {
		return 0;
	}
}

int note_stretch_process(void *stretch, const float *const *in, int in_frames, float *const *out, int out_frames) {
	try {
		static_cast<Stretch *>(stretch)->process(in, in_frames, out, out_frames);
		return 1;
	} catch (...) {
		return 0;
	}
}

int note_stretch_flush(void *stretch, float *const *out, int out_frames, float playback_rate) {
	try {
		static_cast<Stretch *>(stretch)->flush(out, out_frames, playback_rate);
		return 1;
	} catch (...) {
		return 0;
	}
}

}
