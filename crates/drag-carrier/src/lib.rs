//! The bounded pipe between the permission card and its native drag source.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const PROGRAM: &str = "alfonso-desktop-drag";
pub const READY_WAIT: Duration = Duration::from_secs(1);
pub const CHECK_WAIT: Duration = Duration::from_millis(100);
pub const STILL_WAIT: Duration = Duration::from_millis(100);
pub const REPLY_LINE: usize = 128;
const MAX_PIXELS: u16 = 512;
const MAX_PATH: usize = 4096;
const MAX_RGBA: usize = MAX_PIXELS as usize * MAX_PIXELS as usize * 4;
// A path can need six bytes for a single escaped control character.
pub const COMMAND_LINE: usize = MAX_RGBA.div_ceil(3) * 4 + MAX_PATH * 6 + 512;

/// A rectangle in AppKit's screen points, measured from the bottom left.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Frames {
    pub tile: Frame,
    pub card: Frame,
}

impl Frames {
    pub fn valid(self) -> bool {
        [self.tile, self.card].into_iter().all(|f| {
            [f.x, f.y, f.width, f.height]
                .into_iter()
                .all(f64::is_finite)
                && f.x.abs() <= 65536.
                && f.y.abs() <= 65536.
                && (0. ..=4096.).contains(&f.width)
                && (0. ..=4096.).contains(&f.height)
                && f.width > 0.
                && f.height > 0.
        }) && self.tile.x >= self.card.x
            && self.tile.y >= self.card.y
            && self.tile.x + self.tile.width <= self.card.x + self.card.width
            && self.tile.y + self.tile.height <= self.card.y + self.card.height
    }
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub width: u16,
    pub height: u16,
    rgba: String,
}

impl Picture {
    pub fn new(width: u16, height: u16, rgba: &[u8]) -> Self {
        Self {
            width,
            height,
            rgba: STANDARD.encode(rgba),
        }
    }

    pub fn pixels(&self) -> Option<Vec<u8>> {
        if !(1..=MAX_PIXELS).contains(&self.width) || !(1..=MAX_PIXELS).contains(&self.height) {
            return None;
        }
        let length = usize::from(self.width) * usize::from(self.height) * 4;
        if self.rgba.len() != length.div_ceil(3) * 4 {
            return None;
        }
        let bytes = STANDARD.decode(&self.rgba).ok()?;
        (bytes.len() == length).then_some(bytes)
    }
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Show {
        frames: Frames,
        path: String,
        picture: Picture,
        scale: f64,
    },
    Moved {
        frames: Frames,
    },
    Hide {},
    Go {},
    Changed {},
}

pub fn valid_path(path: &str) -> bool {
    path.len() <= MAX_PATH && !path.contains('\0') && Path::new(path).is_absolute()
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Ready {},
    Over {},
    Out {},
    Pressed {},
    Clicked {},
    Check {},
    Began {},
    Ended { accepted: bool },
}

/// Read no more than one line, including its newline. An incomplete last
/// line is not a message. The limit applies before allocating for JSON.
pub fn read_line<T: DeserializeOwned>(
    input: &mut impl BufRead,
    limit: usize,
) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(invalid())
            };
        }
        let newline = available.iter().position(|&b| b == b'\n');
        let used = newline.map_or(available.len(), |at| at + 1);
        if used > limit - line.len() || (used == limit - line.len() && newline.is_none()) {
            return Err(invalid());
        }
        line.extend_from_slice(&available[..used]);
        input.consume(used);
        if newline.is_some() {
            return serde_json::from_slice(&line)
                .map(Some)
                .map_err(|_| invalid());
        }
    }
}

pub fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid drag carrier message")
}

pub fn write_line(out: &mut impl Write, message: impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &message)?;
    out.write_all(b"\n")?;
    out.flush()
}

/// A new press must precede every click or check. A checked press is no
/// longer a click, even when it cannot start a drag.
#[derive(Clone, Copy, Default)]
pub enum Sequence {
    #[default]
    Starting,
    Idle,
    Pressed,
    Checked,
    Allowed,
    Dragging,
}

impl Sequence {
    pub fn receive(&mut self, reply: Reply) -> io::Result<()> {
        use Sequence::*;
        *self = match (*self, reply) {
            (Starting, Reply::Ready {}) => Idle,
            (Idle, Reply::Over {} | Reply::Out {}) => Idle,
            (Idle, Reply::Pressed {}) => Pressed,
            (Pressed, Reply::Clicked {} | Reply::Out {}) => Idle,
            (Pressed, Reply::Check {}) => Checked,
            (Allowed, Reply::Began {}) => Dragging,
            (Dragging, Reply::Ended { .. }) => Idle,
            _ => return Err(invalid()),
        };
        Ok(())
    }

    pub fn allow(&mut self) {
        debug_assert!(matches!(self, Self::Checked));
        *self = Self::Allowed;
    }
}

/// Neither an unsolicited answer nor one that outlives the mouse event
/// may authorize a drag. There is only one check at a time.
#[derive(Default)]
pub struct Check(Option<Instant>);

impl Check {
    pub fn begin(&mut self, now: Instant) {
        debug_assert!(self.0.is_none());
        self.0 = Some(now + CHECK_WAIT);
    }

    pub fn answer(&mut self, now: Instant, command: Command) -> io::Result<bool> {
        let deadline = self.0.take().ok_or_else(invalid)?;
        match command {
            Command::Go {} if now < deadline => Ok(true),
            Command::Changed {} => Ok(false),
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests;
