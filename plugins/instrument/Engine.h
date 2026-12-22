#pragma once
#include <stdint.h>

// One exclusively owned engine per processor. Only create/destroy can allocate.
extern "C" {
void* note_create(double sampleRate);
void note_destroy(void*);
void note_reset(void*);
void note_instrument(void*, uint32_t index);
void note_event(void*, uint8_t status, uint8_t data1, uint8_t data2);
void note_controls(void*, float x, float y, float k1, float k2, float k3, float glide);
void note_render(void*, float* left, float* right, uint32_t frames);
uint32_t note_latency(void*);
uint32_t note_count();
uint32_t note_initial_instrument();
const char* note_name(uint32_t index);
const char* note_label(uint32_t index, uint32_t control);
float note_default(uint32_t index, uint32_t control);

// An instrument a person made, held in the loaded seat (index 15, silent while
// empty). Nothing here belongs on the audio thread. Errors are for the person.
void* note_source_open(const uint8_t* bytes, uint64_t length, char* error, uint32_t capacity);
void note_source_destroy(void*);
const char* note_source_id(const void*);
const char* note_source_name(const void*);
const char* note_source_hash(const void*);
const char* note_source_label(const void*, uint32_t control);
float note_source_default(const void*, uint32_t control);
void* note_create_loaded(double sampleRate, const void* source);

void* note_library_list(); // one "id\tname\n" line each
void* note_library_pack(const char* id, char* error, uint32_t capacity);
const uint8_t* note_bytes_data(const void*);
uint64_t note_bytes_size(const void*);
void note_bytes_destroy(void*);

// Visual-only voice bank. Message thread only.
void* note_sky_create();
void note_sky_destroy(void*);
void note_sky_on(void*, int32_t key, float velocity, double time, double yaw);
void note_sky_off(void*, int32_t key, double time);
void note_sky_frame(void*, float* rows); // 16 voices of 13 floats
}
