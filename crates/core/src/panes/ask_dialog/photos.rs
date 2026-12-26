//! The photos a person adds to an answer, or to a question for the agent, in
//! an ask's dialog: when they can be added, how many, which files count as
//! photos, and what removing one forgets. Each app keeps the staged files and
//! draws their tiles.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::attachments::{self, MAX_FILES, MAX_PHOTO_SOURCE_BYTES, Staged};
use crate::history::Document;
use crate::model::{Ask, Attached, Photo};
use crate::wire::outbox::Upload;

/// The line shown when more files were added than the field has room for;
/// the ones that fit are still taken.
pub const TOO_MANY: &str = "An answer or question carries up to four photos.";
/// The line shown for a file that is not a picture once prepared.
pub const ONLY_PHOTOS: &str = "Only photos can be attached here.";
/// The line shown, in place of sending, after the person pressed a send
/// while a photo it would carry was still being prepared.
pub const WAIT_FOR_PHOTOS: &str = "Wait for the photos to finish preparing, then send again.";

/// The line shown when files were chosen for a question that can't take them
/// any more. `computer` names the computer that asked the question, where the
/// reason is that it can't be reached.
pub fn not_attached(computer: Option<&str>) -> String {
    match computer {
        Some(computer) => {
            format!("{computer} can\u{2019}t be reached right now, so nothing was attached.")
        }
        None => "This question can\u{2019}t take files right now, so nothing was attached.".into(),
    }
}

/// Whether a send that carries one field's photos was pressed while one of
/// them was still being prepared (read, turned upright and encoded). The
/// controls look the same while photos are prepared, so nothing changes
/// under the person's pointer; only a press shows why it can't go yet. Such
/// a press sends nothing, and nothing is sent later on its behalf: the app
/// sends only on a press, so the person presses again once the photos are
/// ready.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wait {
    pressed: bool,
}

impl Wait {
    /// A press on a send that carries this field's photos, `preparing` while
    /// any of them is still being prepared. Returns whether the press may go
    /// on to send. One that may not leaves the line showing.
    pub fn press(&mut self, preparing: bool) -> bool {
        if preparing {
            self.pressed = true;
        }
        !preparing
    }

    /// Whether [`WAIT_FOR_PHOTOS`] shows: after a press that had to wait,
    /// and only while the field's photos are still being prepared, so it goes
    /// by itself once they are ready.
    pub fn shows(self, preparing: bool) -> bool {
        self.pressed && preparing
    }

    /// Takes note of whether the field's photos are still being prepared.
    /// Once none is, the press that waited is forgotten, so photos added
    /// later don't bring the line back without another press. Returns
    /// whether anything changed.
    pub fn settle(&mut self, preparing: bool) -> bool {
        let forgets = self.pressed && !preparing;
        if forgets {
            self.pressed = false;
        }
        forgets
    }
}

/// How far the bytes and display copy of a conversation photo have come.
pub enum Preview<'a> {
    Unheld,
    Held { mime: &'a str, made: bool },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Frame,
    Picture,
    Chip,
}

/// Unknown files and image types wait in a frame until the stored MIME is
/// known. Only PNG or JPEG can fill the frame, and the stored type wins over
/// the conversation entry's type hint. A failed read leaves a chip.
pub fn tile(hint: Option<&str>, preview: Preview<'_>) -> Tile {
    match preview {
        Preview::Unheld if hint.is_none_or(|mime| mime.starts_with("image/")) => Tile::Frame,
        Preview::Held {
            mime: "image/png" | "image/jpeg",
            made,
        } => {
            if made {
                Tile::Picture
            } else {
                Tile::Frame
            }
        }
        _ => Tile::Chip,
    }
}

/// The largest frame a conversation photo takes, in points. It is also the
/// frame of a photo whose size isn't known when it is first drawn.
pub const LARGEST_FRAME: (f32, f32) = (240., 180.);

/// Fit without enlarging, in whole points, with a minimum on each side so
/// even an extremely thin image has a frame that can be pressed.
///
/// A photo of unknown size gets the largest frame. The frame keeps the size
/// it was first drawn at while the ask stays open, and the picture is drawn
/// inside it, so nothing around it moves when the picture comes. A smaller
/// frame would show every such picture smaller than it could be.
pub fn frame_size(pixels: Option<(u32, u32)>) -> (f32, f32) {
    let Some((w, h)) = pixels else {
        return LARGEST_FRAME;
    };
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (LARGEST_FRAME.0 / w).min(LARGEST_FRAME.1 / h).min(1.);
    ((w * scale).round().max(24.), (h * scale).round().max(24.))
}

pub fn title(photo: &Photo) -> &str {
    if photo.title.is_empty() {
        "Photo"
    } else {
        &photo.title
    }
}

/// An attached file opens through its ask; any other photo opens as an
/// artifact. This is the reader's address, not the inline preview's read.
pub fn stored(ask: &Ask, photo: &Photo) -> Document {
    for attachment in &ask.attachments {
        if let Attached::File {
            artifact,
            mime,
            source_path,
            ..
        } = &attachment.what
            && artifact == &photo.artifact_id
        {
            return Document::Attachment {
                ask: ask.id.clone(),
                index: attachment.index,
                artifact: artifact.clone(),
                title: title(photo).into(),
                mime: mime.clone(),
                source_path: source_path.clone(),
            };
        }
    }
    Document::Artifact {
        id: photo.artifact_id.clone(),
    }
}

/// Whether a field takes photos now. Three things must hold: the ask allows
/// photos (`answer_photos`), the dialog can still act on the ask, and the
/// field has no send waiting for a retry. When a send's reply was lost the
/// dialog keeps that send, files included, so that a retry sends exactly the
/// same bytes; adding or removing a photo would change them.
pub fn can_stage(answer_photos: bool, can_act: bool, kept_send: bool) -> bool {
    answer_photos && can_write(can_act, kept_send)
}

/// A pending retry must keep its original draft, including paths and photos.
pub fn can_write(can_act: bool, kept_send: bool) -> bool {
    can_act && !kept_send
}

/// Whether a field's paperclip, the button that attaches photos, stands in
/// its place: wherever the field takes photos ([`can_stage`]), and also
/// while a send is on its way (`sending`). For that moment it keeps its
/// place and takes no press, so the dialog doesn't change while the send
/// is out. A field whose send waits for a retry has none.
pub fn shows_paperclip(answer_photos: bool, can_act: bool, sending: bool, kept_send: bool) -> bool {
    answer_photos && !kept_send && (can_act || sending)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SplitPaths {
    pub photos: Vec<PathBuf>,
    pub text: Vec<PathBuf>,
    pub note: Option<String>,
}

/// Sort by name and kind before reading any file. A photo can travel with the
/// answer, but a local path is only useful on this computer.
pub fn split_paths(
    paths: Vec<PathBuf>,
    takes_photos: bool,
    elsewhere: Option<(&str, &str)>,
) -> SplitPaths {
    let mut split = SplitPaths::default();
    for path in paths {
        let name = path
            .file_name()
            .map_or_else(|| "the file".into(), |name| name.to_string_lossy());
        if takes_photos && attachments::mime_of(&name).starts_with("image/") && path.is_file() {
            split.photos.push(path);
        } else if let Some((alfonso, computer)) = elsewhere {
            split.note = Some(format!(
                "{alfonso} runs on {computer}, so {name} was left out."
            ));
        } else {
            split.text.push(path);
        }
    }
    split
}

/// Count both the files in the tray and the places reserved while preparing.
pub fn room(staged: usize, preparing: usize) -> usize {
    MAX_FILES.saturating_sub(staged.saturating_add(preparing))
}

/// Check the type after preparation: a picture the system converted to PNG
/// or JPEG is sent as that type, not the type it was picked as.
pub fn stage(name: &str, bytes: Vec<u8>) -> Result<Staged, String> {
    let file = attachments::stage(name, bytes)?;
    if matches!(
        file.mime.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) {
        Ok(file)
    } else {
        Err(ONLY_PHOTOS.into())
    }
}

/// Bound disk reads before preparation, which enforces the sending limit.
pub fn read(path: &Path) -> Result<(String, Vec<u8>), String> {
    let name = path.file_name().map_or_else(
        || "Photo".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let unreadable = || format!("{name} could not be read.");
    let size = std::fs::metadata(path).map_err(|_| unreadable())?.len();
    if size > MAX_PHOTO_SOURCE_BYTES {
        return Err(format!("{name} is too large to attach."));
    }
    let bytes = std::fs::read(path).map_err(|_| unreadable())?;
    Ok((name, bytes))
}

/// A removed file's progress must not be reused, even if the person then
/// attaches another file with identical contents.
pub fn remove(staged: &mut Vec<Staged>, uploads: &mut Vec<(Staged, Upload)>, index: usize) -> bool {
    if index >= staged.len() {
        return false;
    }
    let removed = staged.remove(index);
    uploads.retain(|(file, _)| !Arc::ptr_eq(&file.bytes, &removed.bytes));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ask_thread_photo_form_depends_on_the_stored_type_and_read() {
        for hint in [None, Some("image/jpeg"), Some("image/gif")] {
            assert_eq!(tile(hint, Preview::Unheld), Tile::Frame);
            assert_eq!(tile(hint, Preview::Failed), Tile::Chip);
        }
        assert_eq!(tile(Some("text/plain"), Preview::Unheld), Tile::Chip);
        for mime in ["image/png", "image/jpeg"] {
            assert_eq!(tile(None, Preview::Held { mime, made: false }), Tile::Frame);
            assert_eq!(
                tile(Some("text/plain"), Preview::Held { mime, made: true }),
                Tile::Picture
            );
        }
        assert_eq!(
            tile(
                Some("image/png"),
                Preview::Held {
                    mime: "image/webp",
                    made: true
                }
            ),
            Tile::Chip
        );
    }

    #[test]
    fn ask_thread_photo_frame_fits_both_axes_and_reserves_the_largest_for_an_unknown_size() {
        assert_eq!(frame_size(None), (240., 180.));
        assert_eq!(frame_size(Some((600, 300))), (240., 120.));
        assert_eq!(frame_size(Some((300, 600))), (90., 180.));
        assert_eq!(frame_size(Some((100, 20))), (100., 24.));
        assert_eq!(frame_size(Some((900, 1))), (240., 24.));
    }

    #[test]
    fn ask_photos_require_a_waiting_ask_that_takes_them_and_no_kept_send() {
        for photos in [false, true] {
            for active in [false, true] {
                for kept in [false, true] {
                    assert_eq!(can_write(active, kept), active && !kept);
                    assert_eq!(
                        can_stage(photos, active, kept),
                        (photos, active, kept) == (true, true, false)
                    );
                }
            }
        }
    }

    #[test]
    fn ask_paperclips_stay_in_place_while_a_send_is_on_its_way() {
        // Where photos can be added the paperclip stands, as it does while
        // a send is out and nothing can be added for that moment.
        assert!(shows_paperclip(true, true, false, false));
        assert!(shows_paperclip(true, false, true, false));
        // An ask over, or one that takes no photos, has none; nor has a
        // field whose send waits for a retry, which keeps its photos as sent.
        assert!(!shows_paperclip(true, false, false, false));
        assert!(!shows_paperclip(false, true, false, false));
        assert!(!shows_paperclip(false, false, true, false));
        assert!(!shows_paperclip(true, true, false, true));
        assert!(!shows_paperclip(true, false, true, true));
    }

    #[test]
    fn ask_paths_split_by_name_and_kind_before_reading() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let photo = fixtures.join("aft-page-collect-v1/site/img/logo mark.png");
        let text = PathBuf::from("/project/release notes.txt");
        let folder =
            std::env::temp_dir().join(format!("alfonso-ask-folder-{}.png", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let paths = vec![photo.clone(), text.clone(), folder.clone()];
        let split = split_paths(paths.clone(), true, None);
        let without_photos = split_paths(paths.clone(), false, None);
        std::fs::remove_dir(&folder).unwrap();

        assert_eq!(split.photos, [photo]);
        assert_eq!(split.text, [text, folder]);
        assert_eq!(split.note, None);
        assert_eq!(without_photos.text, paths);
        assert!(without_photos.photos.is_empty());
        assert_eq!(without_photos.note, None);
    }

    #[test]
    fn an_ask_elsewhere_can_take_photos_but_cannot_read_paths_here() {
        let photo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/aft-page-collect-v1/site/img/logo mark.png");
        let text = PathBuf::from("/project/release notes.txt");
        let paths = vec![photo.clone(), text];
        for takes_photos in [true, false] {
            let split = split_paths(paths.clone(), takes_photos, Some(("Iris", "Studio")));
            assert!(split.text.is_empty());
            assert_eq!(
                split.photos,
                if takes_photos {
                    vec![photo.clone()]
                } else {
                    vec![]
                }
            );
            assert_eq!(
                split.note.as_deref(),
                Some("Iris runs on Studio, so release notes.txt was left out.")
            );
        }
    }

    #[test]
    fn ask_paths_use_the_message_box_spacing_and_backticks() {
        use crate::panes::chat_files::path_words;

        assert_eq!(
            path_words(
                ["/project/release notes.txt".into(), "/project/img".into()],
                "look",
                "here"
            ),
            " `/project/release notes.txt` /project/img "
        );
        assert_eq!(
            path_words(["/project/img".into()], "look ", " here"),
            "/project/img"
        );
        assert_eq!(path_words(["/project/img".into()], "", ""), "/project/img ");
    }

    #[test]
    fn ask_photo_room_counts_unfinished_preparation() {
        assert_eq!(room(0, 0), 4);
        assert_eq!(room(1, 2), 1);
        assert_eq!(room(2, 2), 0);
        assert_eq!(room(4, 1), 0);
        assert_eq!(TOO_MANY, "An answer or question carries up to four photos.");
    }

    #[test]
    fn ask_dialog_send_waits_for_preparing_photos_and_says_so_only_after_a_press() {
        let mut wait = Wait::default();
        // Nothing shows while photos are prepared until a send is pressed.
        assert!(!wait.shows(true));
        // A press while they are prepared sends nothing and shows the line.
        assert!(!wait.press(true));
        assert!(wait.shows(true));
        // Another photo finishing while one is still prepared keeps it.
        assert!(!wait.settle(true));
        assert!(wait.shows(true));
        // Once none is being prepared the line goes by itself, and the
        // press is forgotten: it never sends on its own.
        assert!(!wait.shows(false));
        assert!(wait.settle(false));
        assert!(!wait.settle(false));
        // Photos added later don't bring the line back without a press.
        assert!(!wait.shows(true));
        // A press once they are ready may send, and shows nothing.
        assert!(wait.press(false));
        assert!(!wait.shows(true));
        assert_eq!(wait, Wait::default());
        assert_eq!(
            WAIT_FOR_PHOTOS,
            "Wait for the photos to finish preparing, then send again."
        );
    }

    #[test]
    fn ask_photo_types_are_checked_after_preparation() {
        assert_eq!(
            stage("notes.txt", b"words".to_vec()).unwrap_err(),
            "Only photos can be attached here."
        );
        let bitmap = image::DynamicImage::new_rgb8(2, 2);
        for (name, format) in [
            ("photo.png", image::ImageFormat::Png),
            ("photo.jpg", image::ImageFormat::Jpeg),
            ("photo.webp", image::ImageFormat::WebP),
            ("photo.gif", image::ImageFormat::Gif),
            ("photo.bmp", image::ImageFormat::Bmp),
        ] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            bitmap.write_to(&mut bytes, format).unwrap();
            let file = stage(name, bytes.into_inner()).unwrap();
            assert!(matches!(file.mime.as_str(), "image/png" | "image/jpeg"));
        }
    }

    #[test]
    fn an_ask_photo_path_is_bounded_before_reading() {
        let name = format!("alfonso-ask-photo-{}.png", std::process::id());
        let path = std::env::temp_dir().join(&name);
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_PHOTO_SOURCE_BYTES + 1)
            .unwrap();
        let refused = read(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            refused.unwrap_err(),
            format!("{name} is too large to attach.")
        );
        assert_eq!(
            read(&path).unwrap_err(),
            format!("{name} could not be read.")
        );
    }

    #[test]
    fn removing_an_ask_photo_forgets_only_its_own_upload() {
        let make = || Staged {
            name: "photo.png".into(),
            mime: "image/png".into(),
            bytes: Arc::from(vec![1, 2]),
        };
        let first = make();
        let second = make();
        let mut staged = vec![first.clone(), second.clone()];
        let mut uploads = vec![
            (first, Upload::Done("first".into())),
            (second, Upload::Done("second".into())),
        ];
        assert!(!remove(&mut staged, &mut uploads, 2));
        assert!(remove(&mut staged, &mut uploads, 0));
        assert_eq!(staged.len(), 1);
        assert_eq!(uploads.len(), 1);
        assert_eq!(uploads[0].1, Upload::Done("second".into()));
    }
}
