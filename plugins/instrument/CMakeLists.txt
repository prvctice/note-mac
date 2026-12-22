cmake_minimum_required(VERSION 3.22)
project(NoteInstruments VERSION 0.2.0 LANGUAGES C CXX)
if(APPLE)
    set(note_formats VST3 AU)
elseif(WIN32)
    if(NOT MSVC OR NOT CMAKE_SIZEOF_VOID_P EQUAL 8 OR CMAKE_CXX_COMPILER_ARCHITECTURE_ID MATCHES "ARM")
        message(FATAL_ERROR "Use the x64 Visual Studio developer environment and the x64 MSVC Rust target.")
    endif()
    set(note_formats VST3)
    # Match Rust's -C target-feature=+crt-static with /MT in Release.
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
    # JUCE's amalgamated modules are large. Keep UTF-8 labels independent
    # of the Windows system code page and don't pass C++ flags to rc.exe.
    add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:/bigobj>" "$<$<COMPILE_LANGUAGE:CXX>:/utf-8>")
else()
    message(FATAL_ERROR "NOTE Instruments supports macOS and Windows x64.")
endif()
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN YES)

if(POLICY CMP0135)
    cmake_policy(SET CMP0135 NEW)
endif()
include(FetchContent)
FetchContent_Declare(JUCE
    URL https://codeload.github.com/juce-framework/JUCE/tar.gz/refs/tags/7.0.12
    URL_HASH SHA256=94e3b35e1990cd67f59736bb5e1eff1cfd9590b16fea82696f309a8f59452434)
# JUCE 7 uses the pre-3.31 TARGET form of add_custom_command.
if(POLICY CMP0175)
    set(CMAKE_POLICY_DEFAULT_CMP0175 OLD)
endif()
FetchContent_MakeAvailable(JUCE)

set(NOTE_RUST_LIBRARY "" CACHE FILEPATH "Path to libnote_plugin.a (macOS) or note_plugin.lib (Windows x64)")
if(NOT EXISTS "${NOTE_RUST_LIBRARY}")
    message(FATAL_ERROR "Build rust/note-plugin first and pass the static library as NOTE_RUST_LIBRARY.")
endif()

juce_add_plugin(NoteInstruments
    COMPANY_NAME "prvctice"
    BUNDLE_ID com.prvctice.note.instruments
    PLUGIN_MANUFACTURER_CODE Prvc
    PLUGIN_CODE Ntin
    PRODUCT_NAME "NOTE Instruments"
    FORMATS ${note_formats}
    IS_SYNTH TRUE
    NEEDS_MIDI_INPUT TRUE
    NEEDS_MIDI_OUTPUT FALSE
    EDITOR_WANTS_KEYBOARD_FOCUS FALSE
    COPY_PLUGIN_AFTER_BUILD FALSE
    AU_SANDBOX_SAFE TRUE
    AU_MAIN_TYPE kAudioUnitType_MusicDevice
    VST3_CATEGORIES Instrument Synth)

set(note_flags JUCE_WEB_BROWSER=0 JUCE_USE_CURL=0 JUCE_VST3_CAN_REPLACE_VST2=0
    JUCE_DISPLAY_SPLASH_SCREEN=0 JUCE_REPORT_APP_USAGE=0)
target_sources(NoteInstruments PRIVATE Processor.cpp Editor.cpp Constellation.cpp)
target_compile_definitions(NoteInstruments PUBLIC ${note_flags})
target_link_libraries(NoteInstruments PRIVATE juce::juce_audio_processors "${NOTE_RUST_LIBRARY}")
if(WIN32)
    # MSVC Rust runtime and Windows SDK imports for WaitOnAddress and WakeByAddress*.
    target_link_libraries(NoteInstruments PRIVATE kernel32 ntdll userenv ws2_32 dbghelp synchronization)
endif()

# Reuse the app's actual logo and small display font. Only include the glyphs
# used by the instrument selector, not TypeScript source or a web runtime.
set(logo "${CMAKE_CURRENT_SOURCE_DIR}/../../assets/note-logo.svg")
set(font "${CMAKE_CURRENT_SOURCE_DIR}/../../src/ui/display-glyphs.ts")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${logo}" "${font}")
file(READ "${logo}" svg)
file(READ "${font}" faces)
string(REGEX MATCH "const SMALL = [^{]*[{][^}]*" small "${faces}")
# Names a person typed can carry punctuation the stock names do not.
string(REGEX MATCHALL "'[a-zA-Z0-9 .,()&+!?#:/-]': '[.# ]+'" rows "${small}")
set(glyphs "")
foreach(row IN LISTS rows)
    string(REGEX REPLACE "'(.)': '(.+)'" "{'\\1', \"\\2\"}," pair "${row}")
    string(APPEND glyphs "${pair}\n")
endforeach()
if(NOT glyphs)
    message(FATAL_ERROR "Could not read NOTE's display glyphs")
endif()
configure_file(Artwork.h.in Artwork.h @ONLY NEWLINE_STYLE LF)
target_include_directories(NoteInstruments PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")

option(NOTE_TEST_HOST "Build local offline verification tools" OFF)
if(NOTE_TEST_HOST)
    juce_add_console_app(NoteHostProbe PRODUCT_NAME "NoteHostProbe")
    target_sources(NoteHostProbe PRIVATE tests/HostProbe.cpp)
    target_compile_definitions(NoteHostProbe PRIVATE ${note_flags} JUCE_PLUGINHOST_VST3=1)
    target_link_libraries(NoteHostProbe PRIVATE juce::juce_audio_processors juce::juce_audio_formats)
    if(APPLE)
        target_compile_definitions(NoteHostProbe PRIVATE JUCE_PLUGINHOST_AU=1)
        target_link_libraries(NoteHostProbe PRIVATE "-framework CoreAudioKit")
    endif()

    if(MSVC)
        # This disposable host doesn't need optimized copies of all GUI modules.
        # The tested plug-in itself is always the normal Release binary.
        target_compile_options(NoteHostProbe PRIVATE "$<$<COMPILE_LANGUAGE:CXX>:/Od>")
    endif()
    add_executable(NoteSnapshot tests/Snapshot.cpp)
    target_include_directories(NoteSnapshot PRIVATE $<TARGET_PROPERTY:NoteInstruments,INCLUDE_DIRECTORIES>)
    target_compile_definitions(NoteSnapshot PRIVATE $<TARGET_PROPERTY:NoteInstruments,COMPILE_DEFINITIONS>)
    target_link_libraries(NoteSnapshot PRIVATE NoteInstruments)
endif()
