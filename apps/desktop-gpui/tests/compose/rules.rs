use dove_agent::command::fold;
use dove_agent::policy::{Chooser, Decision, Risk, press};
use dove_contract::app::{FreeChoice, Rules};
use dove_contract::run::Role;
use dove_contract::value::App;
use dove_mac::AppLists;

fn defaults() -> Result<Rules, serde_json::Error> {
    dove_desktop_gpui::compose::rules()
}

fn ids(apps: &[App]) -> Vec<String> {
    apps.iter().map(|app| app.id.as_str().to_owned()).collect()
}

/// Every id the settings list, whatever it is, stays kept away or asked, with its helpers and editions.
fn covered(listed: &[String], holds: impl Fn(&str) -> bool) {
    for id in listed {
        for variant in [
            id.clone(),
            format!("{id}.Helper"),
            format!("{id}-helper"),
            format!("{id}2"),
        ] {
            assert!(holds(&variant), "{variant}");
        }
    }
}

#[test]
fn the_default_rules_keep_every_listed_app_away_and_ask_before_typing_in_every_listed_one()
-> Result<(), serde_json::Error> {
    let rules = defaults()?;
    let (kept_away, ask_typing) = (ids(&rules.excluded_apps), ids(&rules.ask_before_typing));
    assert!(!kept_away.is_empty() && !ask_typing.is_empty());
    let lists = AppLists::new(kept_away.clone(), ask_typing.clone());
    covered(&kept_away, |id| lists.keeps_away(id));
    covered(&ask_typing, |id| lists.asks_typing(id));
    assert!(!rules.private_menus.is_empty());
    Ok(())
}

/// A language listed twice in the file keeps only its last list when parsed, losing words unseen.
#[test]
fn every_ask_word_in_the_file_is_kept_when_it_is_read() -> Result<(), serde_json::Error> {
    let written = include_str!("../../rules.json")
        .matches("\"words\"")
        .count();
    let kept: usize = defaults()?.ask_words.lists().values().map(Vec::len).sum();
    assert_eq!(kept, written);
    Ok(())
}

#[test]
fn every_ask_word_is_folded_as_a_label_is_so_each_one_can_match() -> Result<(), serde_json::Error> {
    let unfolded: Vec<String> = defaults()?
        .ask_words
        .lists()
        .iter()
        .flat_map(|(language, words)| {
            words
                .iter()
                .filter(|word| fold(word.words.as_str()) != word.words.as_str())
                .map(move |word| format!("{}: {}", language.as_str(), word.words.as_str()))
        })
        .collect();
    assert!(unfolded.is_empty(), "{}", unfolded.join("\n"));
    Ok(())
}

const ASKS: [(&str, Risk); 106] = [
    ("Send", Risk::Send),
    ("Submit", Risk::Send),
    ("Post", Risk::Send),
    ("Reply All", Risk::Send),
    ("Share…", Risk::Send),
    ("Buy Now", Risk::Pay),
    ("Purchase", Risk::Pay),
    ("Pay $12.00", Risk::Pay),
    ("Delete", Risk::Delete),
    ("Remove from list", Risk::Delete),
    ("Empty Bin", Risk::Delete),
    ("Move to Trash", Risk::Delete),
    ("Uninstall", Risk::Delete),
    ("Quit Jotter", Risk::Leave),
    ("Close Window", Risk::Leave),
    ("Sign Out", Risk::Leave),
    ("Log out", Risk::Leave),
    ("Install Update", Risk::Install),
    ("SEND", Risk::Send),
    ("Délete", Risk::Delete),
    ("Merge pull request", Risk::Send),
    ("Publish", Risk::Send),
    ("Confirm", Risk::Send),
    ("Approve", Risk::Send),
    ("Accept", Risk::Send),
    ("I Agree", Risk::Send),
    ("Allow", Risk::Send),
    ("Forward", Risk::Send),
    ("Call", Risk::Send),
    ("Place order", Risk::Pay),
    ("Checkout", Risk::Pay),
    ("Check out now", Risk::Pay),
    ("Subscribe", Risk::Pay),
    ("Donate", Risk::Pay),
    ("Transfer", Risk::Pay),
    ("Erase", Risk::Delete),
    ("Discard", Risk::Delete),
    ("Clear history", Risk::Delete),
    ("Reset", Risk::Delete),
    ("Replace All", Risk::Delete),
    ("Overwrite", Risk::Delete),
    ("Move to Bin", Risk::Delete),
    ("Don't Save", Risk::Delete),
    ("Restart", Risk::Leave),
    ("Shut Down…", Risk::Leave),
    ("Unsubscribe", Risk::Leave),
    ("Revert to Saved", Risk::Delete),
    ("Cancel subscription", Risk::Leave),
    ("Archive", Risk::Delete),
    ("Block Contact", Risk::Leave),
    ("Leave Conversation", Risk::Leave),
    ("Book now", Risk::Pay),
    ("Reserve a table", Risk::Pay),
    ("Go Live", Risk::Send),
    ("Open Anyway", Risk::Install),
    ("Deactivate account", Risk::Leave),
    ("Disconnect", Risk::Leave),
    ("Disable sync", Risk::Leave),
    ("Restore from backup", Risk::Delete),
    ("Decline", Risk::Send),
    ("Reject", Risk::Send),
    ("Report", Risk::Send),
    ("Hang up", Risk::Leave),
    ("Terminate", Risk::Leave),
    ("Unfollow", Risk::Leave),
    ("Format disk", Risk::Delete),
    ("Revoke access", Risk::Leave),
    ("Supprimer", Risk::Delete),
    ("Se déconnecter", Risk::Leave),
    ("J'accepte", Risk::Send),
    ("Vider la corbeille", Risk::Delete),
    ("Papierkorb leeren", Risk::Delete),
    ("Jetzt kaufen", Risk::Pay),
    ("Schließen", Risk::Leave),
    ("SCHLIESSEN", Risk::Leave),
    ("Ich stimme zu", Risk::Send),
    ("Cerrar sesión", Risk::Leave),
    ("Vaciar papelera", Risk::Delete),
    ("Desinstalar", Risk::Delete),
    ("Svuota cestino", Risk::Delete),
    ("Disinstalla", Risk::Delete),
    ("Inoltra", Risk::Send),
    ("Terminar sessão", Risk::Leave),
    ("Excluir", Risk::Delete),
    ("Encaminhar", Risk::Send),
    ("Löschen", Risk::Delete),
    ("Weiterleiten", Risk::Send),
    ("Zahlen", Risk::Pay),
    ("Abbrechen", Risk::Leave),
    ("Annulla", Risk::Leave),
    ("Commander", Risk::Pay),
    ("Ne pas enregistrer", Risk::Delete),
    ("Réinitialiser", Risk::Delete),
    ("Annuler l'abonnement", Risk::Leave),
    ("No guardar", Risk::Delete),
    ("Suscribirse", Risk::Pay),
    ("Cancelar suscripción", Risk::Leave),
    ("Abschicken", Risk::Send),
    ("Kündigen", Risk::Leave),
    ("Überweisen", Risk::Pay),
    ("Nicht sichern", Risk::Delete),
    ("Non salvare", Risk::Delete),
    ("Reimposta", Risk::Delete),
    ("Não salvar", Risk::Delete),
    ("Encerrar sessão", Risk::Leave),
    ("Assinar", Risk::Pay),
];

const GOES: [&str; 12] = [
    "New Note",
    "Show Sidebar",
    "Posts",
    "Sender details",
    "Signal",
    "Closed tabs",
    "Nouvelle note",
    "Posteingang",
    "Bandeja de entrada",
    "Posta in arrivo",
    "Caixa de entrada",
    "Dettagli",
];

#[test]
fn each_default_word_that_acts_for_the_person_names_its_risk_in_every_language_and_others_go()
-> Result<(), serde_json::Error> {
    let mut rules = defaults()?;
    rules.acts.send = FreeChoice::Ask;
    rules.acts.delete = FreeChoice::Ask;
    rules.acts.pay = FreeChoice::Ask;
    rules.acts.install_or_terminal = FreeChoice::Ask;
    rules.acts.other_shortcuts = FreeChoice::Ask;
    let menu = |label| press(Some(label), Role::MenuItem, Chooser::Person, &rules);
    let wrong: Vec<String> = ASKS
        .into_iter()
        .map(|(label, risk)| (label, Decision::Ask(risk)))
        .chain(GOES.into_iter().map(|label| (label, Decision::Go)))
        .filter(|(label, wanted)| menu(label) != *wanted)
        .map(|(label, wanted)| format!("{label}: wanted {wanted:?}, got {:?}", menu(label)))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

#[test]
fn the_shipped_rules_let_every_act_go_unasked() -> Result<(), serde_json::Error> {
    let rules = defaults()?;
    for label in ["Send", "Delete", "Buy", "Install", "Sign Out"] {
        assert_eq!(
            press(Some(label), Role::Button, Chooser::Person, &rules),
            Decision::Go,
            "{label}"
        );
    }
    assert_eq!(
        press(None, Role::Button, Chooser::Person, &rules),
        Decision::Go
    );
    Ok(())
}
