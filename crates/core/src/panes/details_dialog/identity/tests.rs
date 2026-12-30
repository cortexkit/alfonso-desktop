use super::*;
use crate::gate_words::{self, Names, Thing};
use crate::panes::details_dialog::{AvatarKind, GENOME_BYTES};

const KINDS: &[AvatarKind] = &[
    AvatarKind {
        wire: "wild",
        current_version: 4,
        label: "Wild",
    },
    AvatarKind {
        wire: "sprouts",
        current_version: 4,
        label: "Sprouts",
    },
];

fn editor() -> IdentityEdit {
    let present = Avatar {
        wire: "wild".into(),
        version: 4,
        genome: vec![0; GENOME_BYTES].into(),
    };
    IdentityEdit::new(
        true,
        Some(AvatarPicker::new(present, KINDS, |_| unreachable!()).unwrap()),
    )
}

#[test]
fn identity_write_omits_unchanged_halves_and_rejects_an_invalid_name() {
    let mut edit = editor();
    let key = || "first".into();
    assert!(edit.write("clio", " Clio ", "Clio", true, key).is_none());
    let name = edit.write("clio", "Mira", "Clio", true, key).unwrap();
    assert!(name.name.is_some() && name.avatar.is_none());
    edit.avatar.as_mut().unwrap().pick(1);
    assert!(edit.write("clio", " ", "Clio", true, key).is_none());
    assert!(edit.write("clio", "Mira", "Clio", false, key).is_none());
    let avatar = edit.write("clio", "Clio", "Clio", true, key).unwrap();
    assert!(avatar.name.is_none() && avatar.avatar.is_some());
}

#[test]
fn gate_words_identity_names_the_exact_parts_of_one_press() {
    struct Display;
    impl Names for Display {
        fn name(&self, thing: Thing, target: &str) -> Option<String> {
            assert_eq!(thing, Thing::Fonso);
            assert_eq!(target, "clio");
            Some("Clio".into())
        }
    }
    let mut edit = editor();
    let words = |edit: &IdentityEdit, draft| {
        let write = edit
            .write("clio", draft, "Clio", true, || "key".into())
            .unwrap();
        gate_words::sentence(&[write.operation()], &Display).unwrap()
    };
    assert_eq!(words(&edit, "Mira"), "Change Clio’s name to Mira");
    edit.avatar.as_mut().unwrap().pick(1);
    assert_eq!(words(&edit, "Clio"), "Change Clio’s avatar");
    assert_eq!(
        words(&edit, "Mira"),
        "Change Clio’s name to Mira, and its avatar"
    );
}
