#!/bin/bash
# Package existing AU and VST3 builds. Never modify the inputs, install or notarize.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
umask 022

usage() {
    cat <<'USAGE'
Usage: scripts/package-instruments-mac.sh [--test] [--version X.Y.Z]
    --au ".../NOTE Instruments.component" --vst3 ".../NOTE Instruments.vst3"
    --output ".../NOTE Instruments.pkg"

Release builds require Developer ID Application signatures on both bundles
and NOTE_INSTALLER_IDENTITY set to the Developer ID Installer identity.
--test makes an unsigned package and accepts ad hoc bundle signatures.
--version checks the input version. TMPDIR controls scratch space.
USAGE
}
fail() { echo "Package error: $*" >&2; exit 1; }

au='' vst3='' output='' version='' test_mode=false
while [[ $# -gt 0 ]]; do
    case "$1" in
        --test) test_mode=true ;;
        --au) au=${2:?Missing AU path}; shift ;;
        --vst3) vst3=${2:?Missing VST3 path}; shift ;;
        --output) output=${2:?Missing package path}; shift ;;
        --version) version=${2:?Missing version}; shift ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
    shift
done
[[ $(uname -s) == Darwin ]] || fail "macOS is required."
[[ -d "$au" && -d "$vst3" && "$output" == *.pkg ]] || { usage >&2; exit 2; }
[[ ! -e "$output" && ! -L "$output" ]] || fail "Output already exists."
[[ $test_mode == true || -n ${NOTE_INSTALLER_IDENTITY:-} ]] || fail "Set NOTE_INSTALLER_IDENTITY or use --test."

scratch=$(cd "${TMPDIR:-/tmp}" && pwd -P)
work=$(mktemp -d "$scratch/note-package.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work"
mkdir "$work/packages"
bundle_id=com.prvctice.note.instruments
base=/Library/Audio/Plug-Ins
plist_value() { /usr/libexec/PlistBuddy -c "Print :$2" "$1"; }

component() {
    local format=$1 source=$2 name=$3 directory=$4 root="$work/$1"
    local bundle="$root/$name" plist="$root/$name/Contents/Info.plist"
    [[ ${source##*/} == "$name" && ! -L "$source" ]] || fail "Expected $name."
    mkdir "$root"
    [[ -z $(find "$source" \( -name '*.app' -o -type l \) -print -quit) ]] || fail "Unexpected app or link inside $name."
    ditto --norsrc --noextattr --noacl "$source" "$bundle"
    [[ $(plist_value "$plist" CFBundleIdentifier) == "$bundle_id" &&
       $(plist_value "$plist" CFBundleExecutable) == "NOTE Instruments" ]] || fail "Unexpected $format bundle."
    if [[ -z $version ]]; then version=$(plist_value "$plist" CFBundleVersion); fi
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ &&
       $(plist_value "$plist" CFBundleVersion) == "$version" &&
       $(plist_value "$plist" CFBundleShortVersionString) == "$version" ]] || fail "Expected matching version $version in $format."
    for notice in LICENSE.txt THIRD_PARTY_NOTICES.md; do
        [[ -s "$bundle/Contents/Resources/$notice" ]] || fail "Missing $notice in $format. Rebuild with scripts/build-instruments.sh."
    done
    lipo "$bundle/Contents/MacOS/NOTE Instruments" -verify_arch arm64 x86_64
    codesign --verify --strict --all-architectures "$bundle"
    if [[ $test_mode == false ]]; then
        codesign --verify --all-architectures -R='anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists' "$bundle"
    fi

    # The two products share a JUCE bundle ID. Keep each at its fixed path
    # with a distinct receipt and replace the entire older bundle on upgrade.
    cat > "$root.plist" <<PLIST
<plist version="1.0"><array><dict>
    <key>RootRelativeBundlePath</key><string>$name</string>
    <key>BundleIsRelocatable</key><false/>
    <key>BundleIsVersionChecked</key><true/>
    <key>BundleHasStrictIdentifier</key><true/>
    <key>BundleOverwriteAction</key><string>upgrade</string>
</dict></array></plist>
PLIST
    pkgbuild --root "$root" --component-plist "$root.plist" --ownership recommended \
        --identifier "$bundle_id.pkg.$format" --version "$version" \
        --install-location "$base/$directory" "$work/packages/$format.pkg"
}

component au "$au" 'NOTE Instruments.component' Components
component vst3 "$vst3" 'NOTE Instruments.vst3' VST3

cat > "$work/Distribution.xml" <<XML
<?xml version="1.0" encoding="UTF-8"?>
<installer-gui-script minSpecVersion="2">
    <title>NOTE Instruments $version</title>
    <options customize="always" require-scripts="false" hostArchitectures="arm64,x86_64"/>
    <domains enable_anywhere="false" enable_currentUserHome="false" enable_localSystem="true"/>
    <volume-check><allowed-os-versions><os-version min="11.0"/></allowed-os-versions></volume-check>
    <choices-outline>
        <line choice="au"/>
        <line choice="vst3"/>
    </choices-outline>
    <choice id="au" title="Audio Unit (AU)" start_selected="true"
            description="For Logic Pro, GarageBand and other Audio Unit hosts.">
        <pkg-ref id="$bundle_id.pkg.au"/>
    </choice>
    <choice id="vst3" title="VST3" start_selected="true"
            description="For Ableton Live, Cubase, REAPER and other VST3 hosts.">
        <pkg-ref id="$bundle_id.pkg.vst3"/>
    </choice>
    <pkg-ref id="$bundle_id.pkg.au" version="$version">#au.pkg</pkg-ref>
    <pkg-ref id="$bundle_id.pkg.vst3" version="$version">#vst3.pkg</pkg-ref>
</installer-gui-script>
XML

product=(productbuild --distribution "$work/Distribution.xml" --package-path "$work/packages")
if [[ $test_mode == false ]]; then
    product+=(--sign "$NOTE_INSTALLER_IDENTITY" --timestamp)
fi
pkg="$work/NOTE Instruments.pkg"
(cd "$work/packages" && "${product[@]}" "$pkg")
if [[ $test_mode == false ]]; then
    LC_ALL=C pkgutil --check-signature "$pkg" | grep -E '1\. Developer ID Installer:' >/dev/null || fail "Expected a Developer ID Installer signature."
fi

# Inspect only. These flags query Installer's choice state without installing.
pkgutil --expand-full "$pkg" "$work/expanded"
for format in au vst3; do
    part="$work/expanded/$format.pkg"
    diff -qr "$work/$format" "$part/Payload"
    [[ ! -e "$part/Scripts" ]] || fail "Unexpected scripts in $format."
done
installer -showChoicesXML -pkg "$pkg" -target / > "$work/choices.plist"
check_choice() {
    local choice="0:childItems:$1" choices="$work/choices.plist"
    [[ $(plist_value "$choices" "$choice:choiceIdentifier") == "$2" &&
       $(plist_value "$choices" "$choice:choiceIsEnabled") == true &&
       $(plist_value "$choices" "$choice:choiceIsVisible") == true &&
       $(plist_value "$choices" "$choice:choiceIsSelected") == 1 ]] || fail "Unexpected Installer choice for $2."
}
check_choice 0 au
check_choice 1 vst3

mkdir -p "$(dirname "$output")"
mv -n "$pkg" "$output"
[[ ! -e "$pkg" ]] || fail "Package was not moved to destination."
if [[ $test_mode == true ]]; then echo 'Unsigned test package only.'; fi
echo "Verified AU and VST3 package $version at $output"
