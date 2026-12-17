//! The words the reflex knows, in English, French and Arabic. A phrase that could mean two things
//! is left out, so the planner reads it; "annule" may mean undo or stop, so it is not here.

use dove_contract::live::Toward;
use dove_runtime::board::Care;

pub(crate) struct Fixed {
    pub(crate) words: &'static str,
    pub(crate) does: Does,
    pub(crate) care: Care,
}

#[derive(Clone, Copy)]
pub(crate) enum Does {
    /// What has the keyboard, or else the page.
    Scroll(Toward),
    Key(Chord),
    Stop,
}

/// A key with the neutral modifier names the key tool takes.
#[derive(Clone, Copy)]
pub(crate) struct Chord {
    pub(crate) key: &'static str,
    pub(crate) primary: bool,
    pub(crate) shift: bool,
}

const fn key(key: &'static str) -> Does {
    Does::Key(Chord {
        key,
        primary: false,
        shift: false,
    })
}

const fn shifted(key: &'static str) -> Does {
    Does::Key(Chord {
        key,
        primary: false,
        shift: true,
    })
}

const fn primary(key: &'static str) -> Does {
    Does::Key(Chord {
        key,
        primary: true,
        shift: false,
    })
}

const fn primary_shifted(key: &'static str) -> Does {
    Does::Key(Chord {
        key,
        primary: true,
        shift: true,
    })
}

const DOWN: Does = Does::Scroll(Toward::Down);
const UP: Does = Does::Scroll(Toward::Up);
const ENTER: Does = key("return");
const ESCAPE: Does = key("escape");
const TAB: Does = key("tab");
const NEXT: Does = key("tab");
const PREVIOUS: Does = shifted("tab");
const BACK: Does = primary("[");
const COPY: Does = primary("c");
const CUT: Does = primary("x");
const PASTE: Does = primary("v");
const UNDO: Does = primary("z");
const REDO: Does = primary_shifted("z");
const SELECT_ALL: Does = primary("a");

const fn harmless(words: &'static str, does: Does) -> Fixed {
    Fixed {
        words,
        does,
        care: Care::Harmless,
    }
}

const fn careful(words: &'static str, does: Does) -> Fixed {
    Fixed {
        words,
        does,
        care: Care::Careful,
    }
}

pub(crate) const FIXED: &[Fixed] = &[
    harmless("scroll down", DOWN),
    harmless("scroll up", UP),
    careful("press enter", ENTER),
    careful("press return", ENTER),
    careful("press escape", ESCAPE),
    harmless("press tab", TAB),
    careful("go back", BACK),
    harmless("next", NEXT),
    harmless("previous", PREVIOUS),
    harmless("copy", COPY),
    careful("cut", CUT),
    careful("paste", PASTE),
    careful("undo", UNDO),
    careful("redo", REDO),
    harmless("select all", SELECT_ALL),
    harmless("stop", Does::Stop),
    harmless("défile vers le bas", DOWN),
    harmless("défile vers le haut", UP),
    careful("appuie sur entrée", ENTER),
    careful("appuie sur échap", ESCAPE),
    harmless("appuie sur tab", TAB),
    harmless("appuie sur tabulation", TAB),
    careful("reviens en arrière", BACK),
    careful("retour", BACK),
    harmless("suivant", NEXT),
    harmless("précédent", PREVIOUS),
    harmless("copie", COPY),
    careful("coupe", CUT),
    careful("colle", PASTE),
    careful("défais", UNDO),
    careful("rétablis", REDO),
    harmless("sélectionne tout", SELECT_ALL),
    harmless("arrête", Does::Stop),
    harmless("مرر للأسفل", DOWN),
    harmless("مرر للأعلى", UP),
    careful("اضغط إدخال", ENTER),
    careful("اضغط هروب", ESCAPE),
    harmless("اضغط تاب", TAB),
    careful("ارجع", BACK),
    harmless("التالي", NEXT),
    harmless("السابق", PREVIOUS),
    harmless("انسخ", COPY),
    careful("قص", CUT),
    careful("الصق", PASTE),
    careful("تراجع", UNDO),
    harmless("حدد الكل", SELECT_ALL),
    harmless("توقف", Does::Stop),
];

/// Words before the name of an app to bring forward.
pub(crate) const OPEN: &[&str] = &[
    "open",
    "launch",
    "switch to",
    "ouvre",
    "lance",
    "passe à",
    "افتح",
    "شغل",
];

/// Words before the label of something to press.
pub(crate) const PRESS: &[&str] = &[
    "press",
    "click",
    "click on",
    "tap",
    "appuie sur",
    "clique sur",
    "اضغط",
    "اضغط على",
    "انقر على",
];

/// An app's name is a few words, and does not start like a thing in an app does ("open the
/// report"); those go to the planner.
pub(crate) const MOST_NAME_WORDS: usize = 3;
pub(crate) const NOT_A_NAME: &[&str] = &[
    "the", "a", "an", "my", "this", "that", "your", "new", "le", "la", "les", "l", "un", "une",
    "mon", "ma", "mes", "ce", "cette", "du", "des", "de", "هذا", "هذه",
];
/// Arabic writes "the" on the front of its word.
pub(crate) const NOT_A_NAME_START: &[&str] = &["ال"];
