use std::fs;
use std::path::Path;

use calcite_vanilla::Vanilla;

use crate::shelf::{self, FILES, Mode, contents, copy, part_hash, read, remove, replaced, toolchain, write};

pub const FOLDER_SHELF: &str = "folders";
const NOTE: &str = "note";
const ORIGIN: &str = "origin";

pub struct FolderRun<'a> {
    pub manifest_dir: &'a str,
    pub label: &'a str,
    pub recipe: &'a [&'a [u8]],
    pub dir: &'a Path,
    pub texts: &'a [&'a str],
}

impl FolderRun<'_> {
    pub fn run(&self, live: impl FnOnce() -> String) -> String {
        let mode = shelf::mode();
        if mode == Mode::Live {
            return live();
        }
        let vanilla = Vanilla::locate(Path::new(self.manifest_dir));
        let start = part_hash(toolchain(&vanilla, &vanilla.java()), self.label.as_bytes());
        let key = contents(self.dir, self.recipe.iter().fold(start, |hash, part| part_hash(hash, part)));
        let tape = shelf::shelf(&vanilla, FOLDER_SHELF).join(self.label).join(format!("{key:016x}"));
        if mode == Mode::Replay && shelf::complete(&tape) {
            self.restore(&tape);
            shelf::touch(&tape);
            return String::from_utf8(read(&tape.join(NOTE))).expect("a tape's note is text");
        }
        let note = live();
        shelf::record(&tape, |recording| {
            write(&recording.join(NOTE), note.as_bytes());
            write(&recording.join(ORIGIN), self.dir.to_string_lossy().as_bytes());
            fs::create_dir_all(recording.join(FILES)).unwrap_or_else(|error| panic!("the tape {} can't be filled: {error}", recording.display()));
            copy(self.dir, &recording.join(FILES));
        });
        note
    }

    fn restore(&self, tape: &Path) {
        remove(self.dir);
        copy(&tape.join(FILES), self.dir);
        let origin = read(&tape.join(ORIGIN));
        let here = self.dir.to_string_lossy().into_owned();
        for text in self.texts {
            let path = self.dir.join(text);
            if path.is_file() {
                write(&path, &replaced(&read(&path), &origin, here.as_bytes()));
            }
        }
    }
}
