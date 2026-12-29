//! Which words a place says when the system can't open a file or show a folder.
//! That the places show them is tested in `crates/program`, which has the page of
//! every area.

use std::path::Path;

use super::*;

const NO_APP_FILE: &str = "Nothing on this computer opens this file. It’s here:";
const NO_APP_FOLDER: &str = "Nothing on this computer shows folders. It’s here:";
const OTHER_FILE: &str = "The file couldn’t be opened. It’s here:";
const OTHER_FOLDER: &str = "The folder couldn’t be opened. It’s here:";

#[test]
fn failure_words_come_from_the_error_kind_not_its_english_words() {
    let path = Path::new("/home/ada/log.txt");
    for action in [Action::OpenFile, Action::RevealFile] {
        let none = Failure::for_error(action, &alfonso_open_with::Error::NoApplication, path);
        assert_eq!(none.head, NO_APP_FILE);
        assert_eq!(none.path(), "/home/ada/log.txt");
        // Even when another failure's words read like the sentence, `Other`
        // gives the file-couldn't-be-opened sentence, never "nothing opens".
        let other = Failure::for_error(
            action,
            &alfonso_open_with::Error::Other("No application is available for this file".into()),
            path,
        );
        assert_eq!(other.head, OTHER_FILE);
    }
    let folder = Failure::for_error(
        Action::OpenFolder,
        &alfonso_open_with::Error::NoApplication,
        path,
    );
    assert_eq!(folder.head, NO_APP_FOLDER);
    let folder_other = Failure::for_error(
        Action::OpenFolder,
        &alfonso_open_with::Error::Other("busy".into()),
        path,
    );
    assert_eq!(folder_other.head, OTHER_FOLDER);
}
