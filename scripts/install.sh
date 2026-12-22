#!/bin/sh
# Install NOTE or upgrade an older copy:
#   curl -fsSL https://prvctice.com/note/install.sh | sh
#
# macOS system tools only. For local fixtures use NOTE_NO_OPEN=1, an isolated
# NOTE_INSTALL_DIR, NOTE_DESKTOP_DATA_DIR and a file://…/download NOTE_BASE_URL.
set -eu
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
unset CDPATH
umask 077

BASE_URL=${NOTE_BASE_URL:-https://prvctice.com/note/download}
BASE_URL=${BASE_URL%/}
FEED=${BASE_URL%/download}
ZIP=NOTE-mac-arm64.zip
MIN_MACOS=13.3
MIN_RELEASE=0.9.14
BUNDLE_ID=com.prvctice.note
# NOTE's developer, the same as in src-tauri/src/update/feed.rs.
SIGNER='anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "D3W56L223F"'

say() { printf '%s\n' "$*"; }
die() { printf 'NOTE was not installed. %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || die "NOTE runs on a Mac."
case "$(uname -m)" in
    arm64) ;;
    x86_64)
        [ "$ZIP" = NOTE-mac-universal.zip ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] ||
            die "This installer is for the Apple silicon build of NOTE."
        ;;
    *) die "NOTE needs a 64-bit Intel or Apple silicon Mac." ;;
esac
macos=$(sw_vers -productVersion)

at_least() {
    awk -v have="$1" -v need="$2" 'BEGIN {
        split(have, h, "."); split(need, n, ".")
        for (i = 1; i <= 3; i++) if (h[i]+0 != n[i]+0) exit (h[i]+0 < n[i]+0)
    }'
}
release_number() {
    awk -v v="$1" 'BEGIN {
        if (split(v, n, ".") != 3) exit 1
        for (i=1; i<=3; i++) if (length(n[i])>9 || n[i] !~ /^(0|[1-9][0-9]*)$/) exit 1
    }'
}
exists() { [ -e "$1" ] || [ -L "$1" ]; }
plist() { /usr/libexec/PlistBuddy -c "Print :$2" "$1"; }
version_of() { plist "$1/Contents/Info.plist" CFBundleShortVersionString; }
is_note() {
    [ -d "$1" ] && [ ! -L "$1" ] && [ ! -L "$1/Contents" ] &&
    [ -x "$1/Contents/MacOS/note-desktop" ] && [ ! -L "$1/Contents/MacOS/note-desktop" ] &&
    [ "$(plist "$1/Contents/Info.plist" CFBundleIdentifier)" = "$BUNDLE_ID" ] &&
    [ "$(plist "$1/Contents/Info.plist" CFBundleExecutable)" = note-desktop ] &&
    [ "$(plist "$1/Contents/Info.plist" CFBundlePackageType)" = APPL ]
}
# file ships with macOS. The lipo tool may need a developer tools install.
# Inspect just the Mach-O description, not the enclosing directory name.
has_slices() {
    [ -f "$1" ] && [ ! -L "$1" ] || return 1
    LC_ALL=C file -b "$1" | awk -v arch="$architecture" '
        NR == 1 && /^Mach-O / {
            arm = /(^|[^[:alnum:]_])arm64([^[:alnum:]_]|$)/
            intel = /(^|[^[:alnum:]_])x86_64([^[:alnum:]_]|$)/
        }
        END {exit !(arm && (arch == "arm64" || intel))}'
}
compatible_bundle() {
    has_slices "$1/Contents/MacOS/note-desktop" &&
    has_slices "$1/Contents/MacOS/note-mcp" &&
    has_slices "$1/Contents/Frameworks/libnote_mp3.dylib"
}
verify_bundle() {
    is_note "$1" && [ "$(version_of "$1")" = "$version" ] &&
    [ "$(plist "$1/Contents/Info.plist" LSMinimumSystemVersion)" = "$minimum" ] &&
    [ -x "$1/Contents/MacOS/note-mcp" ] &&
    compatible_bundle "$1" &&
    plutil -convert xml1 -o "$tmp/release.plist" "$1/Contents/Resources/release.json" &&
    [ "$(plist "$tmp/release.plist" version)" = "$version" ] &&
    codesign --verify --all-architectures --deep --strict -R="identifier \"$BUNDLE_ID\" and $SIGNER" "$1"
}

fetch() {
    # Ignore local .curlrc options. Test fixtures may only use local files.
    curl -q -fsSL --proto "$proto" --proto-redir "$proto" --connect-timeout 20 \
        --max-time "$3" --max-filesize "$4" -H 'Cache-Control: no-cache' -o "$2" "$1" ||
        die "Could not download ${1##*/}. Please try again later."
}
# A slow connection may take as long as it needs. One that stops is continued
# from where it was, a few times.
fetch_app() {
    tries=0
    while :; do
        code=0
        curl -q -fsSL --proto "$proto" --proto-redir "$proto" --connect-timeout 20 \
            --speed-limit 1024 --speed-time 60 --max-filesize "$bytes" -C - -o "$2" "$1" || code=$?
        case $code in
            0) return ;;
            22) die "The NOTE release server could not send the app. Please try again later." ;;
            23) die "The disk is full. Free up some space and try again." ;;
        esac
        tries=$((tries + 1))
        [ -s "$2" ] || die "Could not reach the NOTE release server. Check your connection and try again."
        [ "$tries" -lt 5 ] || die "The download stopped because the connection was lost or too slow. Please try again."
        say "The connection was lost. Continuing the download..."
        sleep 2
    done
}
gigabytes() { awk -v kb="$1" -v up="$2" 'BEGIN {printf "%.1f", int(kb * 1024 / 1e8 + up) / 10}'; }
check_room() {
    # The download, the unpacked app, and copies of the Library and the old app.
    needed=$((bytes / 1024 * 7 / 3))
    for folder in "$target" "$data"; do
        if exists "$folder"; then needed=$((needed + $(du -sk "$folder" | awk '{print $1}'))); fi
    done
    free=$(df -Pk "$dir" | awk 'NR == 2 {print $4}')
    [ "$free" -ge "$needed" ] ||
        die "It needs $(gigabytes "$needed" 1) GB of free space, and there is $(gigabytes "$free" 0) GB. Free up some space and try again."
}
read_release() {
    # Pin the release key, not the adjacent checksum. Verify the original
    # manifest bytes before reading any version, hash or size from it.
    cat > "$tmp/release.pem" <<'PEM'
-----BEGIN PUBLIC KEY-----
MIIBojANBgkqhkiG9w0BAQEFAAOCAY8AMIIBigKCAYEA34PVAZiE9QHZcE1E8DSl
4GpovNhIEjVaMmPNAXMGa/yLuxWXH0zbOJMAJKXxdRM76cvZFWI5EFIXWqV3Y0cO
00DjLPb6ar4fQxNra4UvrJ6Mx9Y3U/EM2hK/EAM0ZWQvL4TE2I4dOLuqSMptIC5+
W+J/CP9VwiU+Qw8PRCQzhcxFwEEW30TiKGhdZxa/0vOO4PVg12oPiiZl4P3spU7H
nA+m59AMFyrA/ZKibWkPlxUIcWA9BJT8pAAJGIwoeXVQIaeufQp1R56rtsuZOuJD
/CabTr4lfY1ozU24HFqDhBno1aTSjPSJRQ5dKYbDXRLlb8G9KO5LfyrD+V0fzlpL
wXs1kKeAfdH+MX/QhXjHyTZXncietLfIpLv9nML4Zzc1GAWmVfyiqFeousd5u66N
7weD/4xrQzzOaUtqxmEQWdd+JXvgU4tcnugdkdsbNuFlaJ5kgAeD0gOpgJGZBClV
B/xNJithusWKez+wq27yhIz1APkXfO9RkBSISm/SwQJXAgMBAAE=
-----END PUBLIC KEY-----
PEM
    fetch "$FEED/version.json" "$tmp/version.json" 45 65536
    fetch "$FEED/version.json.sig" "$tmp/version.json.sig" 45 4096
    openssl dgst -sha256 -verify "$tmp/release.pem" -signature "$tmp/version.json.sig" "$tmp/version.json" >/dev/null ||
        die "The release signature did not verify. Please try again later."
    plutil -convert xml1 -o "$tmp/feed.plist" "$tmp/version.json" || die "Unreadable release information."
    feed_field() { plist "$tmp/feed.plist" "$1"; }
    version=$(feed_field version) && minimum=$(feed_field minimumMacOS) &&
        bytes=$(feed_field bytes) && expected=$(feed_field sha256) || die "Incomplete release information."
    case "$ZIP" in NOTE-mac-arm64.zip) architecture=arm64;; *) architecture=universal;; esac
    [ "$(feed_field uncommittedChanges 2>/dev/null || printf false)" = false ] &&
        [ "$(feed_field name)" = NOTE ] && [ "$(feed_field file)" = "$ZIP" ] &&
        [ "$(feed_field architecture)" = "$architecture" ] &&
        release_number "$version" && at_least "$version" "$MIN_RELEASE" &&
        [ "$bytes" -gt 0 ] && [ "$bytes" -le 2000000000 ] &&
        [ "${#expected}" = 64 ] || die "This release is stale or for a different Mac."
    at_least "$macos" "$minimum" || die "NOTE $version needs macOS $minimum or later."
}
download() {
    check_room
    say "Downloading NOTE $version..."
    fetch "$BASE_URL/$ZIP.sha256" "$tmp/checksum" 45 4096
    [ "$(awk 'NR==1 {print $1}' "$tmp/checksum")" = "$expected" ] ||
        die "The checksum and signed release disagree. Please try again later."
    fetch_app "$BASE_URL/$ZIP" "$tmp/$ZIP"
    [ "$(stat -f %z "$tmp/$ZIP")" = "$bytes" ] &&
        [ "$(shasum -a 256 "$tmp/$ZIP" | awk '{print $1}')" = "$expected" ] ||
        die "The download does not match the signed release."
    ditto -x -k "$tmp/$ZIP" "$stage" && verify_bundle "$incoming" ||
        die "The downloaded app failed its identity, version or code signature check."
    # A signed release must be able to start its non-graphical CLI before
    # we ask the user's current app to quit.
    "$incoming/Contents/MacOS/note-desktop" --bridge-version </dev/null | grep -Eq '^NOTE-DESKTOP-PROTOCOL:[0-9]+$' ||
        die "The downloaded version could not start on this Mac."
    rm -f "$tmp/$ZIP"
}

# Ask exactly the running app at this path to quit. Never address a different
# copy by name, force it to close, or replace its files while it is saving.
running() {
    [ "$fixture" = 0 ] || return 0
    /usr/bin/osascript -l JavaScript - "$target" "$1" <<'JXA'
ObjC.import('AppKit');
function run(args) {
    const apps = () => $.NSRunningApplication.runningApplicationsWithBundleIdentifier('com.prvctice.note');
    const list = apps();
    if (!list.count) return;
    if (list.count !== 1 || ObjC.unwrap(list.objectAtIndex(0).bundleURL.path) !== args[0]) {
        throw Error('Another copy of NOTE is running. Quit it and check which copy to keep.');
    }
    if (args[1] !== 'quit' || !list.objectAtIndex(0).terminate) throw Error('Quit NOTE before continuing.');
    for (let tries=0; tries<120; tries++) {
        delay(0.25);
        if (!apps().count) return;
    }
    throw Error('NOTE is still saving or waiting for you. Quit it and try again.');
}
JXA
}

choose_target() {
    system=/Applications
    personal=$HOME/Applications
    if [ "$fixture" = 1 ]; then
        system=$NOTE_INSTALL_DIR
        personal=$NOTE_INSTALL_DIR
    fi
    dir=''
    for folder in "$system" "$personal"; do
        for other in "$folder"/NOTE*.app; do
            if [ "$other" != "$folder/NOTE.app" ] && is_note "$other" 2>/dev/null; then
                die "I found $other. Keep one copy named NOTE.app in Applications before installing."
            fi
        done
        for candidate in "$folder/NOTE.app" "$folder/.NOTE.install-previous"; do
            if exists "$candidate"; then
                [ -z "$dir" ] || [ "$dir" = "$folder" ] ||
                    die "Both Applications folders contain NOTE. Keep one copy and try again."
                is_note "$candidate" || die "I cannot identify $candidate as NOTE. It was left in place."
                dir=$folder
            fi
        done
    done
    if [ -z "$dir" ]; then
        if [ "$fixture" = 1 ] || [ -w "$system" ]; then dir=$system; else dir=$personal; fi
    fi
    [ ! -L "$dir" ] && mkdir -p "$dir" && [ -w "$dir" ] ||
        die "Cannot write to $dir. Move your existing NOTE.app to a writable Applications folder."
    target=$dir/NOTE.app
    previous=$dir/.NOTE.install-previous
}

cleanup() {
    # A signal or failed check after the first rename must restore that
    # installation. A killed process leaves the same recovery path for reruns.
    trap - EXIT HUP INT TERM
    set +e
    if [ "$swapping" = 1 ]; then
        if exists "$target" && ! exists "$incoming"; then mv "$target" "$incoming"; fi
        if exists "$previous" && ! exists "$target"; then mv "$previous" "$target"; fi
        if exists "$previous"; then say "Your earlier app is still at $previous." >&2; fi
    fi
    if [ -n "$stage" ]; then rm -rf "$stage"; fi
    if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
    if [ "$locked" = 1 ]; then rm -f "$lock"; fi
}

install_note() {
    at_least "$macos" "$MIN_MACOS" || die "NOTE needs macOS $MIN_MACOS or later."
    fixture=0
    if [ "${NOTE_NO_OPEN:-}" = 1 ] || [ -n "${NOTE_INSTALL_DIR:-}" ] || [ -n "${NOTE_DESKTOP_DATA_DIR:-}" ] || [ "$BASE_URL" != https://prvctice.com/note/download ]; then
        [ "${NOTE_NO_OPEN:-}" = 1 ] && [ -n "${NOTE_INSTALL_DIR:-}" ] && [ -n "${NOTE_DESKTOP_DATA_DIR:-}" ] ||
            die "A test installation needs isolated app and data folders and NOTE_NO_OPEN=1."
        case "$NOTE_INSTALL_DIR" in /*) ;; *) die "Use an absolute test app path.";; esac
        case "$NOTE_DESKTOP_DATA_DIR" in /*) ;; *) die "Use an absolute test data path.";; esac
        fixture=1
    fi
    case $BASE_URL in file://*) proto='=file';; https://*) proto='=https';; *) die "Invalid download address.";; esac
    data=${NOTE_DESKTOP_DATA_DIR:-"$HOME/Library/Application Support/NOTE"}
    choose_target
    locked=0 swapping=0 stage='' tmp=''
    lock=$dir/.NOTE.install-lock
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM
    # shlock will not reclaim an abandoned PID file in its creation second.
    if ! shlock -p "$$" -f "$lock"; then
        sleep 1
        shlock -p "$$" -f "$lock" || die "Another NOTE installation is in progress."
    fi
    locked=1
    if exists "$previous"; then
        if exists "$target"; then
            # Interruption after both renames. Keep the installed copy and
            # retain the displaced app, outside the paths used by the swap.
            running check && codesign --verify --deep --strict "$target" ||
                die "Check $target and $previous before continuing."
            recovered=$(mktemp -d "$dir/.NOTE.recovered.XXXXXX")
            mv "$previous" "$recovered/previous" || die "Unable to preserve the interrupted installation."
            say "The interrupted installation left a previous copy in $recovered/previous."
        else
            mv "$previous" "$target" || die "Could not restore the previous app at $previous."
            say "Restored the previous NOTE.app after an interrupted installation."
        fi
    fi
    was=''
    if exists "$target"; then
        is_note "$target" && was=$(version_of "$target") && release_number "$was" ||
            die "Cannot verify the existing NOTE.app version."
    fi
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/note-install.XXXXXX")
    read_release
    if [ -n "$was" ]; then
        if [ "$was" = "$version" ]; then
            # Permit a same-version migration from a thin to a universal app.
            if compatible_bundle "$target"; then say "NOTE $version is already installed in $dir."; return; fi
        elif at_least "$was" "$version"; then
            die "NOTE $was is newer than $version. Keeping the newer app."
        fi
    fi
    stage=$(mktemp -d "$dir/.NOTE.stage.XXXXXX")
    incoming=$stage/NOTE.app
    download
    running quit || die "Could not safely close NOTE. Quit NOTE and try again."
    if [ -n "$was" ] || exists "$data"; then
        say "Backing up the NOTE library..."
        "$incoming/Contents/MacOS/note-desktop" --snapshot-library </dev/null ||
            die "The library backup did not complete. Check the free disk space."
    fi
    if [ -n "$was" ]; then
        backups="${data%/*}/NOTE Backups/Apps"
        [ ! -L "${data%/*}/NOTE Backups" ] && [ ! -L "$backups" ] && mkdir -p "$backups" || die "Could not create a backup folder."
        backup=$(mktemp -d "$backups/NOTE-$was-$(date +%Y%m%d-%H%M%S).XXXXXX")
        ditto -c -k --keepParent "$target" "$backup/NOTE.app.zip" &&
            unzip -tq "$backup/NOTE.app.zip" >/dev/null || die "Could not save your previous app."
        say "Previous app saved in $backup/NOTE.app.zip"
    fi
    running check || die "NOTE was reopened. Quit it and try again."
    if [ -n "$was" ]; then
        is_note "$target" && [ "$(version_of "$target")" = "$was" ] && ! exists "$previous" ||
            die "The installed copy changed. Please start again."
        swapping=1
        mv "$target" "$previous"
    elif exists "$target"; then
        die "A copy appeared in $dir. Please start again."
    fi
    mv "$incoming" "$target" || die "Could not put NOTE in $dir."
    verify_bundle "$target" || die "The installed app could not be verified."
    swapping=0
    if [ -n "$was" ]; then mv "$previous" "$stage/previous"; fi
    say "Installed NOTE $version in $dir."
    say "For future updates, open Settings → General → Updates in NOTE."
    if [ "${NOTE_NO_OPEN:-}" != 1 ]; then
        open "$target" || say "Open $target from Finder when you are ready."
    fi
}
# Keep the transaction in a complete function when the script is piped to sh.
install_note
