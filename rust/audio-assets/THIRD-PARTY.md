# Audio preparation references

FLAC decoding uses Claxon 0.4.3 (Apache-2.0), pinned in Cargo.lock. Its license
is distributed with the crate. No native codec library is required.

The offline resampler adapts the windowed-sinc construction and bounded phase
accumulation described in Chromium's `media/base/sinc_resampler.cc` and the
32-tap compatibility selection in Blink's `platform/audio/audio_bus.cc`.
The Rust implementation uses owned PCM and scalar convolution rather than the
browser's streaming callback and architecture-specific vector routines.
The signed-16-bit positive/negative normalization follows Chromium's
`media/base/audio_sample_types.h`; 24-bit recordings retain power-of-two scaling.

- https://github.com/chromium/chromium/blob/main/media/base/sinc_resampler.cc
- https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/platform/audio/audio_bus.cc

Copyright 2012 The Chromium Authors

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.
* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.
* Neither the name of Google LLC nor the names of its contributors may be used
  to endorse or promote products derived from this software without specific
  prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE
GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
