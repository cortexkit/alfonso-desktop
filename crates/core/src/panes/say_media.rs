//! What a message can preview and what each attached item opens.

use crate::{
    panes::{chat_files, document::web_address},
    wire::{
        media::{Held, Name, Refused, VideoFacts},
        transcript::SayMedia,
    },
};

pub const WIDTH: f32 = 260.;
pub const HEIGHT: f32 = 160.;
pub const UNREADABLE: &str = "This picture couldn’t be read.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
    File,
    Link,
}

impl Kind {
    pub fn of(media: &SayMedia) -> Self {
        match media.kind.as_str() {
            "image" => Self::Picture,
            "video" => Self::Video,
            "link" => Self::Link,
            _ => Self::File,
        }
    }

    pub fn name(self, media: &SayMedia) -> &str {
        let name = match self {
            Self::Link => media.title.as_deref().or(media.url.as_deref()),
            _ => media.name.as_deref().or(media.title.as_deref()),
        };
        name.filter(|name| !name.trim().is_empty())
            .unwrap_or(match self {
                Self::Picture => "Picture",
                Self::Video => "Video",
                Self::File => "File",
                Self::Link => "Link",
            })
    }

    pub fn open_label(self, name: &str) -> String {
        let kind = match self {
            Self::Picture => "picture",
            Self::Video => "video",
            Self::File => "file",
            Self::Link => "link",
        };
        format!("Open {kind}: {name}")
    }
}

/// The item's bytes in prefrontal, when it names any.
pub fn artifact(media: &SayMedia) -> Option<&str> {
    media.artifact.as_deref().filter(|id| !id.trim().is_empty())
}

/// Only a picture is read in the chat. The other kinds wait for a press.
pub fn preview(media: &SayMedia) -> Option<&str> {
    if Kind::of(media) != Kind::Picture {
        return None;
    }
    artifact(media)
}

/// The read of the still of a file that `message` sends, when the file is a
/// video Occipital has read: a stored file whose item carries `video`. An
/// item without it is drawn as a file and nothing is read: Occipital didn't
/// read it as a video, or hadn't finished reading it when the page was made,
/// and a later page carries the facts.
pub fn video(media: &SayMedia, message: &str) -> Option<Name> {
    if Kind::of(media) != Kind::File || media.video.is_none() {
        return None;
    }
    Some(Name::Said {
        artifact: artifact(media)?.to_owned(),
        message: message.to_owned(),
    })
}

/// The facts a video a `say` sends is drawn from, as the same tile as a
/// video the person sends ([`chat_files::video_tile`]), or none to draw it as
/// a file. `thumb` is what is held for its still. Only an item that carries
/// `video` is a video here ([`video`]). One Occipital says the message
/// doesn't send is drawn as a file: the tile would wait for a still that is
/// never served.
pub fn video_tile<'a>(media: &'a SayMedia, thumb: Option<&'a Held>) -> Option<&'a VideoFacts> {
    if Kind::of(media) != Kind::File
        || artifact(media).is_none()
        || media.video.is_none()
        || matches!(thumb, Some(Held::Refused(Refused::UnknownMedia)))
    {
        return None;
    }
    chat_files::video_tile(media.video.as_ref(), thumb)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens<'a> {
    Artifact(&'a str),
    Browser(&'a str),
}

pub fn opens(media: &SayMedia) -> Option<Opens<'_>> {
    match Kind::of(media) {
        Kind::Link => media
            .url
            .as_deref()
            .filter(|url| web_address(url))
            .map(Opens::Browser),
        _ => artifact(media).map(Opens::Artifact),
    }
}

/// The frame of a picture or a video, in points, in a column `available`
/// wide: by the size its message gives, or else by `known`, what the app
/// knew of the picture when it was first drawn. A picture of unknown size
/// gets the largest frame and is drawn inside it once it comes, so that
/// nothing around it moves. A video's frame never fills with a picture, so
/// it stays small.
pub fn frame(media: &SayMedia, known: Option<[u32; 2]>, available: f32) -> [f32; 2] {
    let whole = |&[w, h]: &[u32; 2]| w > 0 && h > 0;
    let unknown = if preview(media).is_some() {
        [WIDTH as u32, HEIGHT as u32]
    } else {
        [108, 72]
    };
    let [w, h] = media
        .width
        .zip(media.height)
        .map(|(w, h)| [w, h])
        .filter(whole)
        .or(known.filter(whole))
        .unwrap_or(unknown);
    let (w, h) = (w as f32, h as f32);
    let scale = (available.clamp(0., WIDTH) / w).min(HEIGHT / h).min(1.);
    [w * scale, h * scale]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, artifact: Option<&str>) -> SayMedia {
        SayMedia {
            kind: kind.into(),
            artifact: artifact.map(str::to_owned),
            ..SayMedia::default()
        }
    }

    #[test]
    fn say_media_previews_only_stored_pictures() {
        assert_eq!(preview(&item("image", Some("picture"))), Some("picture"));
        assert_eq!(preview(&item("image", None)), None);
        for kind in ["video", "file", "link"] {
            assert_eq!(
                preview(&item(kind, Some("stored"))),
                None,
                "{kind} must wait for a press"
            );
        }
    }

    #[test]
    fn say_media_opens_files_by_id_and_only_web_links_in_the_browser() {
        for kind in ["image", "video", "file"] {
            assert_eq!(
                opens(&item(kind, Some("stored"))),
                Some(Opens::Artifact("stored"))
            );
            assert_eq!(opens(&item(kind, None)), None);
        }
        let mut link = item("link", Some("not-read"));
        link.url = Some("https://example.com".into());
        assert_eq!(opens(&link), Some(Opens::Browser("https://example.com")));
        link.url = Some("file:///somewhere".into());
        assert_eq!(opens(&link), None);
    }

    #[test]
    fn say_media_fits_the_known_or_decoded_shape_without_enlarging() {
        for nothing_to_read in [item("image", None), item("video", Some("stored"))] {
            assert_eq!(frame(&nothing_to_read, None, 300.), [108., 72.]);
        }
        let mut picture = item("image", Some("stored"));
        assert_eq!(frame(&picture, None, 300.), [260., 160.]);
        assert_eq!(frame(&picture, None, 130.), [130., 80.]);
        assert_eq!(frame(&picture, Some([160, 320]), 300.), [80., 160.]);
        picture.width = Some(260);
        picture.height = Some(120);
        assert_eq!(frame(&picture, Some([160, 320]), 130.), [130., 60.]);
        assert_eq!(frame(&picture, None, 300.), [260., 120.]);
    }

    fn facts(width: u32) -> VideoFacts {
        VideoFacts {
            duration_ms: Some(1000),
            width,
            height: 64,
            codec: "h264".into(),
        }
    }

    // A file item is the person's video tile only with the facts Occipital
    // read; without them, or once Occipital says the message doesn't send
    // it, it is drawn as a file.
    #[test]
    fn a_say_file_is_a_video_tile_only_with_its_facts() {
        use crate::wire::media::Thumbnail;
        let mut clip = item("file", Some("art_clip"));
        assert_eq!(video(&clip, "m2"), None, "no facts, nothing to read");
        assert_eq!(video_tile(&clip, None), None);
        let still = Held::Ready(std::sync::Arc::new(Thumbnail::Video {
            facts: facts(64),
            frame: None,
        }));
        assert_eq!(
            video_tile(&clip, Some(&still)),
            None,
            "a still read for another message doesn't make a file a video"
        );

        clip.video = Some(facts(64));
        assert_eq!(
            video(&clip, "m2"),
            Some(Name::Said {
                artifact: "art_clip".into(),
                message: "m2".into(),
            })
        );
        assert_eq!(video_tile(&clip, None), Some(&facts(64)));
        assert_eq!(video_tile(&clip, Some(&still)), Some(&facts(64)));
        let no_still = Held::Refused(Refused::NotImage);
        assert_eq!(
            video_tile(&clip, Some(&no_still)),
            Some(&facts(64)),
            "a clip with no still keeps its tile"
        );
        let not_sent = Held::Refused(Refused::UnknownMedia);
        assert_eq!(video_tile(&clip, Some(&not_sent)), None);

        // A file with no size on the page takes it from the still's read.
        clip.video = Some(facts(0));
        assert_eq!(video_tile(&clip, None), None);
        assert_eq!(video_tile(&clip, Some(&still)), Some(&facts(64)));

        clip.video = Some(facts(64));
        clip.artifact = None;
        assert_eq!(video(&clip, "m2"), None, "nothing stored to read");
        assert_eq!(video_tile(&clip, None), None);
        for kind in ["image", "video", "link"] {
            let mut other = item(kind, Some("art_clip"));
            other.video = Some(facts(64));
            assert_eq!(video(&other, "m2"), None, "{kind}");
            assert_eq!(video_tile(&other, None), None, "{kind}");
        }
    }
}
