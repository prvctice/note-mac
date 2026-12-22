# Building and checking NOTE for macOS

Start with the [source setup](../../README.md#build-from-source) on Intel or Apple silicon. Use a clean checkout and keep the build and staging folders on APFS. The optional Signal, Shimmer and Blue Hour clips live outside Git. For a full build run `npm run fetch:media` and verify with `node scripts/fetch-signal-media.mjs --check`.

When bumping the Mac version in `src-tauri/Cargo.toml`, prepend its version to [releases.js](../../src/ui/home/releases.js) with what was added and what was fixed, one plain line each and up to 650 characters in all. No titles or selling. Home → What’s new shows the history offline. The updater uses the newest entry.

## Check the source

```sh
npm run check
node tests/preview-server.mjs
npm test
cargo test --locked --manifest-path rust/dsp/Cargo.toml --lib
cargo test --locked --manifest-path rust/instrument/Cargo.toml --test stock_piano
cargo test --locked --manifest-path rust/native-audio/Cargo.toml --lib
cargo test --locked --manifest-path rust/desktop-protocol/Cargo.toml
cargo test --locked --manifest-path rust/note-mcp/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

Run the audio and film tests with access to macOS codecs. Investigate render changes by listening and comparing affected instruments before updating individual entries in the baseline. Keep the other fingerprints unchanged.

## Build for Intel and Apple silicon

Run these commands after setup. The app, MCP helper and MP3 library must each include arm64 and x86_64. Add `--without-media` to the build command if you skipped downloading the films.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
sh scripts/setup.sh --universal
node tests/universal-mac.mjs
export NOTE_RELEASE_STAGE="$(mktemp -d)"
npm run release:mac -- --universal --keep
(cd dist/release-universal && shasum -a 256 -c NOTE-mac-universal.zip.sha256)
```

Keep the universal ZIP, installer and manifest together. Use an actual Intel Mac for audio, performance and interface testing. A Rosetta check covers startup on a translated CPU only. An ad hoc build cannot authorize a public update.

## Make an Apple silicon only local build

Run `npm run release:mac` with the footage or `npm run release:mac -- --without-media` for stills. The build signs the app ad hoc. It needs no Apple developer account. Check the archive locally.

```sh
(cd dist/release && shasum -a 256 -c NOTE-mac-arm64.zip.sha256)
cat dist/release/version.json
if [ -d .git ]; then git rev-parse HEAD; fi
```

For a Git checkout, compare the two revisions and check for uncommitted changes. A source ZIP has no Git revision.

## Test the packaged app

Run the playback regression in the same shell as the universal build above. For an Apple silicon build, set `NOTE_RELEASE_STAGE` as shown above and add `--keep` when packaging.

```sh
python3 scripts/test-desktop-held-notes.py "${NOTE_RELEASE_STAGE:?Set the staging folder before packaging}/NOTE.app"
```

This uses temporary songs with device output disabled. Both Track and Mixer Solo and Mute must leave the
72 scheduled piano voices intact and return to the uninterrupted playback level. A stop, unexpected attack,
overrun or audio fault fails the check.

Test playback, saved songs, recording, exports and [device behavior](../device-acceptance.md) on the packaged build. A local signature check cannot establish how macOS will treat a downloaded copy on another Mac. Packaging leaves all files local.

## Check the manual installer

On an Apple silicon development Mac, run `node tests/manual-installer.mjs`. It builds a throwaway
command-line fixture, signs test manifests with an ephemeral key and installs exclusively into a temporary
directory. The test covers corrupt and stale releases, duplicate copies, a failed Library backup, overlapping
installs, rollback on interruption and recovery after an uncatchable stop. It never launches or quits NOTE.

## Local builds and official releases

The public build uses an ad hoc signature for local execution. It does not access a developer account,
read a private key, submit software to Apple or publish files. A build from this repository cannot
authorize an update to someone else's installation.

The app and installer use a public verification key to authenticate official updates. The verification
key can be shared. The release credentials are held separately by the publisher. To check an official
package containing the archive, checksum, installer, manifest and detached signature, run the following.

~~~sh
node scripts/verify-desktop-release.mjs /path/to/official-release
~~~

This checks the manifest signature and verifies the ZIP hash, length and version. It expects an official
release for the same version as the checkout. Use an isolated Library when testing local builds.

## Publish an official release

NOTE downloads a new release by itself and, where it can, only what changed: the small archive holds the app without
the video files the previous public release already had. Make it from the final app, after it has been signed for
release, notarized, stapled and zipped, and before `version.json` is signed. Keep the previous release's zip to hand.

```sh
node scripts/small-update.mjs /path/to/official-release /path/to/previous/NOTE-mac-universal.zip
```

If a scene's clips changed, upload them to the media host at the paths in `scenes/signal/media-manifest.json` before the
source is published, so `npm run fetch:media` finds them.

Then sign `version.json` and check the folder with `verify-desktop-release.mjs`. Upload in this order, so the
manifest never names a file that is not there:

1. `download/NOTE-mac-universal-small.zip` (when the script made one)
2. `download/NOTE-mac-universal.zip` and its `.sha256`
3. `install.sh`
4. `version.json.sig` and `version.json`

Invalidate all of those paths, the new small archive's included, then run
`node scripts/verify-desktop-release.mjs --live`. The full zip keeps its name: NOTE 0.9.30 and the installer use it.
Without the small archive everything still works, with full downloads.

## Recover a Library

Quit every copy of NOTE. In Finder, use **Go → Go to Folder** to open
`~/Library/Application Support/NOTE Backups/`. Choose a complete `Library-…` folder. With NOTE 0.9.14 or
later, use the exact folder name in place of `Library-1234567890000` below. If the app lives in your home
Applications folder, start the command with `"$HOME/Applications/NOTE.app/Contents/MacOS/note-desktop"`.

```sh
/Applications/NOTE.app/Contents/MacOS/note-desktop --restore-library Library-1234567890000 --keep-current
```

This restores the selected Library and saves the current one as another snapshot. Keep both until you have
opened NOTE and checked the songs and recordings. The Terminal installer also stores the previous app in
`NOTE Backups/Apps/`. Restoring a Library leaves the installed app version unchanged.

## Check Ableton Link

The Mac app uses CMake, libclang from the Xcode command line tools, and the locked rusty_link crate.
The Link switches reset on launch. The session thread owns the SDK. Device callbacks use the existing
timed renderer and do no network work.

Run the following on a Mac with no other active Link sessions. Use a local app from this checkout and
set NOTE_APP to its absolute path. The separate peer and the app run on the same machine. The test
checks hard mute and zero device output, and uses a fresh temporary song library.

```sh
cargo build --locked --release --manifest-path rust/native-window/Cargo.toml --no-default-features --example link_peer
python3 scripts/test-desktop-link.py "$NOTE_APP" "${CARGO_TARGET_DIR:-rust/native-window/target}/release/examples/link_peer"
```

The test compares the native playhead at speaker time with the independent peer's four-beat phase.
It checks changing tempo while stopped and playing, the first piano note, local and remote transport,
revoking a queued remote launch, losing the peer and disabling discovery. It cannot establish physical
output latency or verify Ableton Live itself. For a Live check, use a simple four-beat loop in each
app, change tempo from each side, and try separate and shared start and stop. Confirm that closing
Live leaves NOTE playing and that neither app sends audio to the other.
