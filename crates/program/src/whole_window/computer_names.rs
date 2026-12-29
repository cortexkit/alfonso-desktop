//! Backup & Restore calls a computer what every page calls it, also where two
//! have one name.

use alfonso_desktop::state::App;
use alfonso_desktop::test_support::names::{ROOMY, follows, label_of, name_all, said, says, scene};
use alfonso_desktop::test_support::settle;
use rune::Runtime;

/// Gives each other computer of the backup a machine id, by which Connected
/// Devices knows it.
fn backup_machines(s: &mut App) -> Vec<String> {
    let listed = s.data.backup.computers.iter_mut().flatten();
    listed
        .filter(|computer| !computer.this_computer)
        .enumerate()
        .map(|(at, computer)| {
            let machine = format!("{:032x}", 0xabcd_1234_u128 + ((at as u128) << 100));
            computer.machine = Some(machine.clone());
            machine
        })
        .collect()
}

#[test]
fn backup_tells_two_of_one_name_apart_and_shows_a_rename() {
    super::set_areas();
    follows("backup-rest", backup_machines);
}

/// The row of a computer whose removal isn't finished, too, whose button says
/// which computer it is for.
#[test]
fn a_removal_to_finish_names_its_computer_as_every_page_does() {
    super::set_areas();
    let mut rt = scene("backup-removal-unfinished", ROOMY);
    let mut ids = Vec::new();
    rt.update(|s, _| {
        ids = backup_machines(s);
        name_all(s, &ids, "Twin");
    });
    settle(&mut rt, 2);
    let finish = alfonso_core::panes::backup::removal::FINISH;
    let owed = to_remove(&rt);
    let label = label_of(&rt, &owed);
    assert!(label.starts_with("Twin \u{b7} "), "{label}");
    assert!(says(&rt, &format!("{finish} {label}")), "{:#?}", said(&rt));
}

/// The machine id of the computer whose removal is to be finished.
fn to_remove(rt: &Runtime<App>) -> String {
    let mut listed = rt.state.data.backup.computers.iter().flatten();
    let owed = listed.find(|computer| computer.key_change_owed);
    let machine = owed.and_then(|computer| computer.machine.clone());
    machine.expect("a computer whose removal isn't finished")
}
