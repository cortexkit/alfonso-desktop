//! One versioned, length-prefixed JSON header per pipe message. A ShowPage
//! header also declares the lengths of the raw file bodies that follow it.

use std::io::{self, Read, Write};

use alfonso_core::wire::page::{Bundle, MAX_FILE_BYTES, MAX_FILES, MAX_TOTAL_BYTES, Network};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

const VERSION: u8 = 1;
const MAX_HEADER: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum Command {
    ShowPage {
        parent: u32,
        bounds: Rect,
        bundle: Page,
    },
    Measure {
        parent: u32,
        bounds: Rect,
    },
    SetBounds(Rect),
    SetVisible(bool),
    ReturnKeyboard,
    Close,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum Event {
    Ready,
    NavigationRefused(String),
    OpenLink(String),
    KeyboardReturn,
    Failed(String),
    Report(MeasurementReport),
}

/// A report expected only from the helper's built-in probe.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementReport {
    pub code: i32,
    pub rows: Vec<String>,
    pub tcp: usize,
    pub udp: usize,
    pub verdict: String,
}

impl MeasurementReport {
    pub fn print(&self) {
        for row in &self.rows {
            println!("  {row}");
        }
        println!(
            "probe: reached the listener: {} TCP connections, {} UDP datagrams",
            self.tcp, self.udp
        );
        println!("probe: {}", self.verdict);
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Page {
    entry: String,
    network: PageNetwork,
    files: Vec<File>,
}

#[derive(Debug, Deserialize, Serialize)]
enum PageNetwork {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Deserialize, Serialize)]
struct File {
    name: String,
    mime: String,
    len: usize,
}

pub fn send_page(
    pipe: &mut impl Write,
    parent: u32,
    bounds: Rect,
    bundle: &Bundle,
) -> io::Result<()> {
    let files: Vec<_> = bundle.checked_files().collect();
    let page = Page {
        entry: bundle.entry.clone(),
        network: match bundle.network {
            Network::Yes => PageNetwork::Yes,
            Network::No => PageNetwork::No,
            Network::Unknown => PageNetwork::Unknown,
        },
        files: files
            .iter()
            .map(|(name, file)| File {
                name: (*name).to_owned(),
                mime: file.mime.clone(),
                len: file.bytes.len(),
            })
            .collect(),
    };
    page.check_lengths()?;
    send(
        pipe,
        &Command::ShowPage {
            parent,
            bounds,
            bundle: page,
        },
    )?;
    for (_, file) in files {
        pipe.write_all(&file.bytes)?;
    }
    pipe.flush()
}

impl Page {
    fn check_lengths(&self) -> io::Result<()> {
        if self.files.len() > MAX_FILES {
            return Err(invalid("too many files in the page view message"));
        }
        let mut total = 0;
        for file in &self.files {
            if file.len as u64 > MAX_FILE_BYTES {
                return Err(invalid("file in the page view message is too large"));
            }
            total += file.len as u64;
        }
        if total > MAX_TOTAL_BYTES {
            return Err(invalid("page view message contains too many file bytes"));
        }
        Ok(())
    }

    pub fn receive_files(self, pipe: &mut impl Read) -> io::Result<Bundle> {
        self.check_lengths()?;
        let mut files = Vec::with_capacity(self.files.len());
        for file in self.files {
            let mut bytes = vec![0; file.len];
            exact(pipe, &mut bytes, "page view file body ended early")?;
            files.push((file.name, file.mime, bytes));
        }
        let network = match self.network {
            PageNetwork::Yes => Network::Yes,
            PageNetwork::No => Network::No,
            PageNetwork::Unknown => Network::Unknown,
        };
        Bundle::from_renderer_pipe(self.entry, network, files)
            .ok_or_else(|| invalid("invalid file path or entry in the page view message"))
    }
}

pub fn send(pipe: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    check_header_size(data.len())?;
    pipe.write_all(&[VERSION])?;
    pipe.write_all(&(data.len() as u32).to_be_bytes())?;
    pipe.write_all(&data)?;
    pipe.flush()
}

pub fn receive<T: DeserializeOwned>(pipe: &mut impl Read) -> io::Result<Option<T>> {
    let mut version = [0];
    match pipe.read_exact(&mut version) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    if version != [VERSION] {
        return Err(invalid("unsupported page view message version"));
    }
    let mut length = [0; 4];
    exact(pipe, &mut length, "page view message length ended early")?;
    let length = u32::from_be_bytes(length) as usize;
    check_header_size(length)?;
    let mut data = vec![0; length];
    exact(pipe, &mut data, "page view message body ended early")?;
    // A parse error can quote strings from the pipe. Use a fixed diagnostic
    // rather than passing untrusted text on to a log or terminal.
    serde_json::from_slice(&data)
        .map(Some)
        .map_err(|_| invalid("invalid page view message JSON"))
}

fn check_header_size(length: usize) -> io::Result<()> {
    if !(1..=MAX_HEADER).contains(&length) {
        return Err(invalid("invalid page view message length"));
    }
    Ok(())
}

fn exact(pipe: &mut impl Read, buffer: &mut [u8], early: &str) -> io::Result<()> {
    pipe.read_exact(buffer).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            io::Error::new(io::ErrorKind::UnexpectedEof, early.to_owned())
        } else {
            error
        }
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}
