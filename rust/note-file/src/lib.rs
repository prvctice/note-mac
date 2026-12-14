//! NOTE's file format. Everything a person makes in NOTE can become one
//! self-contained file that opens the same in another copy of NOTE: no
//! servers, no accounts, no links to files elsewhere.
//!
//! A file is a ZIP that any unzip tool opens ([`container`]): `mimetype`,
//! `manifest.json` ([`manifest`]), the document, then the assets it uses.
//! A song file (`.notesong`) holds the song exactly as NOTE saves it (its
//! music, tempo and mix) and, from the data folder, its recorded takes,
//! its drum samples and the library instruments and characters it plays
//! ([`kinds::song`]). What every NOTE has (built-in and stock instruments,
//! shipped characters) is never packed.
//!
//! The four steps, each a function here:
//!
//! ```text
//! pack_song(document, store, about, out)  → a .notesong
//! inspect(file)                           → SongFile: checked, readable (verify() reads every byte)
//! plan_import(&song_file, store)          → Plan: per asset reuse, install or install renamed
//! apply_import(&mut song_file, &plan, store) → Imported: the document to add as a song
//! ```
//!
//! The safety rules, in plain words:
//!
//! - A name inside a file is only a key: NOTE computes every path it
//!   writes. Names that are not plain, `..`, absolute paths, backslashes,
//!   duplicates, links, encryption, compression, ZIP64, damaged entries
//!   (CRC or SHA-256) and anything over the caps ([`limits`]) are refused
//!   with the entry named.
//! - A newer file or song is refused as "made by a newer NOTE".
//! - Instruments and characters pass the library's own check before
//!   anything reaches the library.
//! - Importing never overwrites: new files are staged out of sight, then
//!   each is renamed into a free place. A crash leaves only harmless
//!   additions ([`import`]).
//!
//! The same container carries one library instrument (`.noteinstrument`,
//! [`kinds::instrument`]) and one of the person's drum kits with its
//! samples (`.notekit`, [`kinds::kit`]); both import through the same plan
//! as a song's instruments and samples. Saved rack chains (`.notechain`,
//! [`kinds::chain`]) and characters (`.notecharacter`,
//! [`kinds::character`]) have no assets: they are plain JSON files, checked
//! by the engine's own rules and added to the library without overwriting.
//!
//! The data folder is reached through a [`Store`]: [`DataDir`] on disk,
//! [`Memory`] in tests. The `note-file` command line tool inspects,
//! verifies and unpacks files.
pub mod browser;
pub mod container;
mod error;
pub mod hash;
pub mod import;
pub mod kinds;
pub mod limits;
pub mod manifest;
mod open;
mod pack;
pub mod store;
mod validate;

pub use error::{Error, Result};
pub use import::{apply_import, plan_import, Action, Imported, Plan, Planned, SongAction};
pub use manifest::{Asset, Kind, Manifest, Role};
pub use open::{inspect, inspect_instrument, inspect_kit, instrument_id, kit_of, SongFile};
pub use pack::{pack_instrument, pack_kit, pack_song, About, Packed};
pub use store::{DataDir, Memory, Place, Store};
