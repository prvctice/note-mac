// Independent receiver using Ableton's C API and no audio device.
#include <abl_link.h>
#include <stdint.h>
#include <stdio.h>
#include <stdatomic.h>
#include <string.h>

static struct abl_link peer;
static struct abl_link_audio_source source;
static _Atomic uint64_t packets, errors, left_and_right;
static _Atomic uint32_t expected_rate;
static struct abl_link_audio_channel_id last_id;

static void receive(const struct abl_link_audio_source_buffer *b, void *context) {
    (void)context;
    if (!b || !b->samples || b->info.num_channels != 2 ||
        !b->info.num_frames || b->info.num_frames > 240 || b->info.sample_rate != expected_rate ||
        !(b->info.tempo > 119.99 && b->info.tempo < 120.01)) {
        if (!errors && b) fprintf(stderr,"bad packet size %zu, channels %zu, rate %u, tempo %f\n", b->info.num_frames,b->info.num_channels,b->info.sample_rate,b->info.tempo);
        ++errors;
        return;
    }
    // The SDK packetizes into shorter chunks. Check the continuous
    // signed sequence and channel order, not the number of callbacks.
    size_t offset = left_and_right % 240;
    for (size_t i = 0; i < b->info.num_frames; ++i) {
        size_t n = (offset + i) % 240;
        int16_t expected = (int16_t)((int)(n < 120 ? n : 240-n)*20 - 1200);
        if (b->samples[2*i] != expected || b->samples[2*i+1] != -expected/2) {
            if (!errors) fprintf(stderr,"wrong frame %zu: %d / %d wanted %d at packet %llu after %llu frames\n", n, b->samples[2*i], b->samples[2*i+1], expected,b->info.count,left_and_right);
            ++errors;
            return;
        }
    }
    left_and_right += b->info.num_frames;
    ++packets;
}

void receiver_start(void) {
    peer = abl_link_create(120);
    abl_link_audio_set_peer_name(peer, "Silent verifier");
    abl_link_enable_start_stop_sync(peer, true);
    abl_link_enable(peer, true);
    abl_link_audio_enable_link_audio(peer, true);
}

bool receiver_playing(void) {
    abl_link_session_state state = abl_link_create_session_state();
    abl_link_capture_app_session_state(peer, state);
    bool playing = abl_link_is_playing(state);
    abl_link_destroy_session_state(state);
    return playing;
}

bool receiver_subscribe(uint32_t rate) {
    expected_rate = rate;
    if (source.impl) return true;
    struct abl_link_audio_channel_list list = abl_link_audio_get_channels(peer);
    for (size_t i = 0; i < list.count; ++i) {
        const struct abl_link_audio_channel *c = &list.channels[i];
        if (list.count == 1 && !strcmp(c->peer_name,"NOTE") && !strcmp(c->name,"Mix") &&
            memcmp(c->id.bytes, last_id.bytes, sizeof(last_id.bytes))) {
            last_id = c->id;
            source = abl_link_audio_source_create(peer,c->id,receive,NULL);
            break;
        }
    }
    abl_link_audio_free_channel_list(list);
    return source.impl != NULL;
}

uint64_t receiver_received(void) { return packets; }
uint64_t receiver_frames(void) { return left_and_right; }
uint64_t receiver_errors(void) { return errors; }

size_t receiver_channels(void) {
    struct abl_link_audio_channel_list list = abl_link_audio_get_channels(peer);
    size_t count = list.count;
    abl_link_audio_free_channel_list(list);
    return count;
}

void receiver_unsubscribe(void) {
    if (source.impl) abl_link_audio_source_destroy(source);
    source.impl = NULL;
    packets = errors = left_and_right = 0;
}
void receiver_stop(void) {
    receiver_unsubscribe();
    abl_link_audio_enable_link_audio(peer, false);
    abl_link_enable(peer, false);
    abl_link_destroy(peer);
}
