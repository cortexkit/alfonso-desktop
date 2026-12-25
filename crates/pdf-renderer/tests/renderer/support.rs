//! Runs the real renderer program over pipes, as the app does, and builds
//! the few documents the shared generator doesn't make.

use alfonso_pdf_wire::{Measure, Render, RenderExpect, Request};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// The renderer Cargo built for these tests.
pub const RENDERER: &str = env!("CARGO_BIN_EXE_alfonso-desktop-pdf");

/// How long one run may take before the test fails. Far above what any run
/// here needs, so only a renderer that hangs reaches it.
const DEADLINE: Duration = Duration::from_secs(120);

/// The renderer's exit statuses when it gives no reply, as `src/main.rs`
/// numbers them. A test program can't use the renderer's own definitions,
/// since the renderer is a program, not a library.
pub mod status {
    pub const REQUEST: i32 = 2;
    pub const DOCUMENT: i32 = 3;
    pub const PAGE: i32 = 4;
    pub const MEMORY: i32 = 5;
    pub const OUTPUT: i32 = 6;
}

/// What one run of the renderer did.
pub struct Run {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Run {
    /// Checks that the renderer stopped with `code`, wrote no reply and
    /// logged nothing.
    #[track_caller]
    pub fn assert_failed(&self, code: i32) {
        assert_eq!(self.status.code(), Some(code), "exit status");
        assert!(
            self.stdout.is_empty(),
            "{} bytes of reply",
            self.stdout.len()
        );
        self.assert_quiet();
    }

    /// Checks that nothing was written to standard error.
    #[track_caller]
    pub fn assert_quiet(&self) {
        assert!(
            self.stderr.is_empty(),
            "the renderer wrote {} bytes to standard error",
            self.stderr.len()
        );
    }

    /// The reply to a measure request, checked as the app checks it.
    #[track_caller]
    pub fn measure(&self) -> Measure {
        assert!(self.status.success(), "exit status {:?}", self.status);
        self.assert_quiet();
        Measure::read_from(&mut self.stdout.as_slice()).expect("a valid measure reply")
    }

    /// The reply to a render request, checked against `expect`.
    #[track_caller]
    pub fn render(&self, expect: &RenderExpect) -> Render {
        assert!(self.status.success(), "exit status {:?}", self.status);
        self.assert_quiet();
        Render::read_from(&mut self.stdout.as_slice(), expect).expect("a valid render reply")
    }
}

/// Starts the renderer with nothing from this process's environment, as
/// the app starts it; Windows needs `SystemRoot` to start a program at all.
pub fn spawn(args: &[&str]) -> Child {
    let mut command = Command::new(RENDERER);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if cfg!(windows)
        && let Some(root) = std::env::var_os("SystemRoot")
    {
        command.env("SystemRoot", root);
    }
    command.spawn().expect("the renderer starts")
}

/// Runs the renderer with `args`, writes `input` to it and closes its
/// input, then collects what it writes until it exits.
pub fn run_with(args: &[&str], input: Vec<u8>) -> Run {
    let mut child = spawn(args);
    let mut stdin = child.stdin.take().expect("piped");
    // The renderer may stop reading early, as it should when it refuses a
    // request, so a failed write here is expected and the exit status says
    // what happened.
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let stdout = drain(child.stdout.take().expect("piped"));
    let stderr = drain(child.stderr.take().expect("piped"));
    let status = wait(&mut child);
    writer.join().expect("writer");
    Run {
        status,
        stdout: stdout.join().expect("stdout reader"),
        stderr: stderr.join().expect("stderr reader"),
    }
}

/// Runs the renderer on `input`.
pub fn run(input: Vec<u8>) -> Run {
    run_with(&[], input)
}

pub fn measure(document: &[u8]) -> Run {
    run(Request::measure(document)
        .expect("a valid request")
        .encode())
}

pub fn render(document: &[u8], page: u32, width: u32) -> Run {
    run(Request::render(document, page, width)
        .expect("a valid request")
        .encode())
}

/// What a reply for page `page` of `count`, `width` pixels wide, may be: the
/// width exactly and any height within the image limits, for a test that
/// checks the height itself.
pub fn expect(count: u32, page: u32, width: u32) -> RenderExpect {
    RenderExpect {
        count,
        page,
        width,
        heights: 1..=alfonso_pdf_wire::MAX_HEIGHT,
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).expect("read the pipe");
        bytes
    })
}

/// Waits for the child to exit, killing it and failing the test if it runs
/// past the deadline.
pub fn wait(child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("child status") {
            return status;
        }
        if start.elapsed() > DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the renderer ran past {DEADLINE:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// `document` with the one occurrence of `from` replaced by `to`, which is
/// the same length, so every byte offset the file records stays right.
#[track_caller]
pub fn patched(document: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len(), "a patch keeps the file's length");
    let at: Vec<usize> = document
        .windows(from.len())
        .enumerate()
        .filter(|(_, window)| *window == from.as_bytes())
        .map(|(at, _)| at)
        .collect();
    assert_eq!(at.len(), 1, "{from:?} occurs once");
    let mut out = document.to_vec();
    out[at[0]..at[0] + to.len()].copy_from_slice(to.as_bytes());
    out
}

/// The pixel at `x`, `y` of a reply: red, green, blue.
pub fn pixel(image: &Render, x: u32, y: u32) -> [u8; 3] {
    assert!(
        x < image.width() && y < image.height(),
        "{x},{y} is outside"
    );
    let at = 4 * (y as usize * image.width() as usize + x as usize);
    let rgba = image.rgba();
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

/// Whether a pixel is near black.
pub fn dark([r, g, b]: [u8; 3]) -> bool {
    r < 64 && g < 64 && b < 64
}

/// Whether a pixel is paper white.
pub fn white([r, g, b]: [u8; 3]) -> bool {
    r > 245 && g > 245 && b > 245
}

/// What [`swelling`]'s page draws before its run of spaces: a black fill
/// over the whole page, so a test can see the compressed content decoded.
const BLACK_PAGE: &[u8] = b"0 g 0 0 612 792 re f\n";

/// A one-page Letter document whose page content fills the page black and
/// then adds a run of spaces. Compress in small chunks so only the
/// renderer has to allocate the page's full contents.
pub fn swelling(spaces: usize) -> Vec<u8> {
    use flate2::{Compression, write::ZlibEncoder};

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(BLACK_PAGE).expect("encode the fill");
    let block = [b' '; 32 << 10];
    for _ in 0..spaces / block.len() {
        encoder.write_all(&block).expect("encode spaces");
    }
    encoder
        .write_all(&block[..spaces % block.len()])
        .expect("encode the tail");
    let content = encoder.finish().expect("finish the page stream");
    let mut stream = format!(
        "<< /Length {} /Filter /FlateDecode >>\nstream\n",
        content.len()
    )
    .into_bytes();
    stream.extend_from_slice(&content);
    stream.extend_from_slice(b"\nendstream");
    pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
        stream,
    ])
}

/// A PDF file of `objects`, numbered from 1, the first the catalog.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (number, body) in (1..).zip(objects) {
        offsets.push(out.len());
        out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}
