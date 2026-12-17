use anyhow::Result;
use dove_runtime::board::Care::{self, Careful, Harmless};
use serde_json::json;

use crate::{Reading, reads_as, screen};

fn key(key: &str, primary: bool, shift: bool) -> Reading {
    Reading::Call(
        "key".to_owned(),
        json!({ "key": key, "primary": primary, "alternate": false, "control": false, "shift": shift }),
    )
}

fn page_down() -> Reading {
    key("page_down", false, false)
}

fn page_up() -> Reading {
    key("page_up", false, false)
}

fn enter() -> Reading {
    key("return", false, false)
}

fn escape() -> Reading {
    key("escape", false, false)
}

fn tab() -> Reading {
    key("tab", false, false)
}

fn previous() -> Reading {
    key("tab", false, true)
}

fn back() -> Reading {
    key("[", true, false)
}

fn copy() -> Reading {
    key("c", true, false)
}

fn cut() -> Reading {
    key("x", true, false)
}

fn paste() -> Reading {
    key("v", true, false)
}

fn undo() -> Reading {
    key("z", true, false)
}

fn redo() -> Reading {
    key("z", true, true)
}

fn all() -> Reading {
    key("a", true, false)
}

/// Each phrase with what it should do, written apart from the table it is read from.
fn english() -> Vec<(&'static str, Reading, Care)> {
    vec![
        ("scroll down", page_down(), Harmless),
        ("Scroll up.", page_up(), Harmless),
        ("press enter", enter(), Careful),
        ("Press return!", enter(), Careful),
        ("press escape", escape(), Careful),
        ("press tab", tab(), Harmless),
        ("go back", back(), Careful),
        ("Next", tab(), Harmless),
        ("previous", previous(), Harmless),
        ("copy", copy(), Harmless),
        ("cut", cut(), Careful),
        ("paste", paste(), Careful),
        ("undo", undo(), Careful),
        ("redo", redo(), Careful),
        ("select all", all(), Harmless),
        ("stop", Reading::Stop, Harmless),
    ]
}

fn french() -> Vec<(&'static str, Reading, Care)> {
    vec![
        ("Défile vers le bas", page_down(), Harmless),
        ("defile vers le haut", page_up(), Harmless),
        ("appuie sur Entrée", enter(), Careful),
        ("appuie sur échap", escape(), Careful),
        ("appuie sur tab", tab(), Harmless),
        ("appuie sur tabulation", tab(), Harmless),
        ("reviens en arrière", back(), Careful),
        ("retour", back(), Careful),
        ("suivant", tab(), Harmless),
        ("précédent", previous(), Harmless),
        ("copie", copy(), Harmless),
        ("coupe", cut(), Careful),
        ("colle", paste(), Careful),
        ("défais", undo(), Careful),
        ("rétablis", redo(), Careful),
        ("sélectionne tout", all(), Harmless),
        ("Arrête !", Reading::Stop, Harmless),
    ]
}

fn arabic() -> Vec<(&'static str, Reading, Care)> {
    vec![
        ("مرر للأسفل", page_down(), Harmless),
        ("مَرِّر للاعلى", page_up(), Harmless),
        ("اضغط ادخال", enter(), Careful),
        ("اضغط هروب", escape(), Careful),
        ("اضغط تاب", tab(), Harmless),
        ("ارجع", back(), Careful),
        ("التالي", tab(), Harmless),
        ("السابق", previous(), Harmless),
        ("انْسَخ", copy(), Harmless),
        ("قص", cut(), Careful),
        ("الصق", paste(), Careful),
        ("تراجع", undo(), Careful),
        ("حدد الكل", all(), Harmless),
        ("توقف", Reading::Stop, Harmless),
    ]
}

#[test]
fn each_phrase_in_english_french_and_arabic_does_its_one_thing() -> Result<()> {
    let screen = screen(Vec::new())?;
    for (words, reading, care) in english().into_iter().chain(french()).chain(arabic()) {
        reads_as(words, &screen, (reading, care))?;
    }
    Ok(())
}

#[test]
fn words_around_a_phrase_or_a_word_with_two_meanings_are_left_to_the_planner() -> Result<()> {
    let screen = screen(Vec::new())?;
    for words in [
        "scroll down please",
        "please stop",
        "copy that to the notes",
        "annule",
        "cancel",
        "",
        "   ",
        "...",
    ] {
        assert_eq!(crate::reading(words, &screen)?, None, "{words:?}");
    }
    Ok(())
}
