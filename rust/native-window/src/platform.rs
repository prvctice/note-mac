//! Small native preference adapter. Product meter behavior remains shared.
pub fn reduced_motion() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
    #[cfg(any(not(target_os = "macos"), test))]
    {
        false
    }
}

/// The host chooses a destination and confirms replacement. Musical encoding
/// and disk writes run on the export worker after this modal panel closes.
pub fn midi_destination() -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSSavePanel};
        use objc2_foundation::{NSArray, NSString};
        let mtm = MainThreadMarker::new().ok_or("Save dialog requires the main thread.")?;
        let panel = NSSavePanel::savePanel(mtm);
        panel.setTitle(Some(&NSString::from_str("Export MIDI")));
        panel.setNameFieldStringValue(&NSString::from_str("NOTE arrangement.mid"));
        panel.setMessage(Some(&NSString::from_str(
            "Both tracks, with your edits and tempo. MIDI contains notes; it does not contain audio or effects.",
        )));
        panel.setCanCreateDirectories(true);
        panel.setExtensionHidden(false);
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[NSString::from_str(
            "mid",
        )])));
        match panel.runModal() {
            response if response == NSModalResponseOK => panel
                .URL()
                .and_then(|u| u.to_file_path())
                .map(Some)
                .ok_or_else(|| "The selected MIDI destination could not be read.".into()),
            response if response == NSModalResponseCancel => Ok(None),
            _ => Err("The MIDI Save dialog could not be opened.".into()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    Err("The native MIDI Save dialog is currently available on macOS.".into())
}
