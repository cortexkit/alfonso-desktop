//! Read lines without keeping an arbitrarily large record in memory.

use std::io;

use tokio::io::{AsyncBufRead, AsyncBufReadExt};

pub(in crate::source) const LIMIT: usize = 4 * 1024 * 1024;

pub(in crate::source) enum Line<'a> {
    Bytes(&'a [u8]),
    Oversize,
    Eof,
}

pub(in crate::source) struct Lines<R> {
    reader: R,
    bytes: Vec<u8>,
    discarding: bool,
    delivered: bool,
}

impl<R: AsyncBufRead + Unpin> Lines<R> {
    pub(in crate::source) fn new(reader: R) -> Self {
        Self {
            reader,
            bytes: Vec::new(),
            discarding: false,
            delivered: false,
        }
    }

    /// A select can interrupt this call to close stdin. Keep any partial
    /// record in the reader, so the next call resumes at the same line.
    pub(in crate::source) async fn next(&mut self) -> io::Result<Line<'_>> {
        if std::mem::take(&mut self.delivered) {
            self.bytes.clear();
            self.discarding = false;
        }
        loop {
            let part = self.reader.fill_buf().await?;
            if part.is_empty() {
                if self.bytes.is_empty() && !self.discarding {
                    return Ok(Line::Eof);
                }
                break;
            }
            let newline = part.iter().position(|&byte| byte == b'\n');
            let size = newline.unwrap_or(part.len());
            if !self.discarding {
                if self.bytes.len() + size > LIMIT {
                    self.bytes.clear();
                    self.discarding = true;
                } else {
                    let len = self.bytes.len() + size;
                    if len > self.bytes.capacity() && self.bytes.capacity() > LIMIT / 2 {
                        self.bytes.reserve_exact(LIMIT - self.bytes.len());
                    }
                    self.bytes.extend_from_slice(&part[..size]);
                }
            }
            self.reader.consume(size + usize::from(newline.is_some()));
            if newline.is_some() {
                break;
            }
        }
        self.delivered = true;
        Ok(if self.discarding {
            Line::Oversize
        } else {
            Line::Bytes(&self.bytes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::BufReader;

    #[test]
    fn doctor_check_skips_an_overlong_line_without_holding_it_whole() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut stream = vec![b'x'; LIMIT + 64];
            stream.extend(b"\nnext\n");
            let mut reader = Lines::new(BufReader::with_capacity(4096, stream.as_slice()));
            assert!(
                matches!(reader.next().await.unwrap(), Line::Oversize),
                "an overlong check line must be discarded"
            );
            assert!(
                reader.bytes.capacity() <= LIMIT && reader.bytes.is_empty(),
                "an overlong check line was buffered whole"
            );
            assert!(matches!(reader.next().await.unwrap(), Line::Bytes(b"next")));
            assert!(matches!(reader.next().await.unwrap(), Line::Eof));
        });
    }
}
