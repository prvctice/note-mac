#pragma once
#include <stdint.h>

// One exclusively owned engine per processor. Only create/destroy can allocate.
extern "C" {
void* note_create(double sampleRate);
void note_destroy(void*);
void note_reset(void*);
void note_instrument(void*, uint32_t index);
void note_event(void*, uint8_t status, uint8_t data1, uint8_t data2);
void note_controls(void*, float x, float y, float k1, float k2, float k3);
void note_render(void*, float* left, float* right, uint32_t frames);
uint32_t note_latency(void*);
uint32_t note_count();
uint32_t note_initial_instrument();
const char* note_name(uint32_t index);
const char* note_label(uint32_t index, uint32_t control);
float note_default(uint32_t index, uint32_t control);

// Visual-only voice bank. Message thread only.
void* note_sky_create();
void note_sky_destroy(void*);
void note_sky_on(void*, int32_t key, float velocity, double time, double yaw);
void note_sky_off(void*, int32_t key, double time);
void note_sky_frame(void*, float* rows); // 16 voices of 13 floats
}
