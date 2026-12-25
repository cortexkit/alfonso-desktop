//! Timing for one visible open, independent of how the window displays it.

use std::time::{Duration, Instant};

/// Bracket the read on the worker, before its reply is handed to the window.
#[derive(Clone, Copy)]
pub struct ReadSpan {
    pub sent: Instant,
    pub received: Instant,
}

/// A picture's way from its bytes to the screen: when the reader asked for
/// its decode, when the image decoders reached it, when it finished (Rune
/// scales a picture to its frame as it decodes it, so that is one step),
/// when a window's poll first ran after that, and when the poll ran that
/// saw it decoded, whose frame draws it. A stamp not seen is `None`. One
/// picture decoded before an open shows its own earlier stamps there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeSpan {
    pub asked: Instant,
    pub started: Option<Instant>,
    pub decoded: Option<Instant>,
    pub framed: Option<Instant>,
    pub seen: Option<Instant>,
}

impl DecodeSpan {
    pub fn new(asked: Instant) -> Self {
        Self {
            asked,
            started: None,
            decoded: None,
            framed: None,
            seen: None,
        }
    }

    /// How the time from `from`, when the bytes were there, to `at`, when
    /// the frame that drew the picture had drawn, divides, as the end of
    /// the reader's log line. Each stamp is kept between the one before it
    /// and `at`, so the parts add up to the whole. Without a start the
    /// whole wait counts as waiting for a decoder.
    fn split(&self, from: Instant, at: Instant) -> String {
        let decoded = self.decoded.unwrap_or(at);
        if decoded <= from {
            return ", the picture already decoded".to_owned();
        }
        let asked = self.asked.clamp(from, at);
        let decoded = decoded.clamp(asked, at);
        let started = self.started.unwrap_or(decoded).clamp(asked, decoded);
        let seen = self.seen.unwrap_or(at).clamp(decoded, at);
        let framed = self.framed.unwrap_or(seen).clamp(decoded, seen);
        format!(
            ": {} ms before the decode was asked for, {} ms waiting for a decoder, {} ms decoding and scaling, {} ms from decoded to the next poll of a window, {} ms from that poll to the one that saw it, {} ms from that poll to its frame drawn",
            (asked - from).as_millis(),
            (started - asked).as_millis(),
            (decoded - started).as_millis(),
            (framed - decoded).as_millis(),
            (seen - framed).as_millis(),
            (at - seen).as_millis(),
        )
    }
}

pub struct OpenTiming {
    visible: Option<Instant>,
}

impl OpenTiming {
    pub fn new(visible: Instant) -> Self {
        Self {
            visible: Some(visible),
        }
    }

    pub fn pending(&self) -> bool {
        self.visible.is_some()
    }

    /// Call only once bytes can be shown (for an image, once it has decoded,
    /// with its `decode` stamps).
    /// Even a quick draw consumes the open, so a later redraw cannot log it.
    pub fn drawn(
        &mut self,
        artifact: &str,
        at: Instant,
        read: Option<ReadSpan>,
        decode: Option<DecodeSpan>,
    ) {
        let Some(visible) = self.visible.take() else {
            return;
        };
        let total = at.saturating_duration_since(visible);
        if total < Duration::from_millis(300) {
            return;
        }
        // A shared read may have started before this reader opened. Count only
        // the time this open waited for bytes. None means they were held already.
        let (sent, received) = read.map_or((visible, visible), |read| {
            let received = read.received.clamp(visible, at);
            (read.sent.clamp(visible, received), received)
        });
        let split = decode.map_or_else(String::new, |span| span.split(received, at));
        crate::log_line!(
            "reader: {artifact}: drawn in {} ms ({} ms before the first read went out, {} ms reading, {} ms from the bytes to drawn{split})",
            total.as_millis(),
            (sent - visible).as_millis(),
            (received - sent).as_millis(),
            (at - received).as_millis(),
        );
    }
}

/// A read that waits longer than this after the draw that asked for it
/// is logged ([`ReadAsked::sent`]).
pub const SLOW_SEND: Duration = Duration::from_millis(100);

/// When a draw first showed something that needs reading, and when the
/// window was then asked for the frame whose poll sends the read. A draw only
/// reads the app, so the read itself leaves from a later poll; a window at
/// rest draws that frame only when something wakes it.
#[derive(Clone, Copy, Debug)]
pub struct ReadAsked {
    asked: Instant,
    woken: Option<Instant>,
}

impl ReadAsked {
    pub fn new(asked: Instant) -> Self {
        Self { asked, woken: None }
    }

    /// The window was asked for its next frame at `at`. Only the first ask
    /// counts.
    pub fn woken(&mut self, at: Instant) {
        self.woken.get_or_insert(at);
    }

    /// The poll that ran at `polled` sent the read of `artifact`. Logs the
    /// draw, the wake and the poll when that came more than [`SLOW_SEND`]
    /// after the draw, so a slow open shows whether the wake reached a poll.
    pub fn sent(&self, artifact: &str, polled: Instant) {
        let waited = polled.saturating_duration_since(self.asked);
        if waited <= SLOW_SEND {
            return;
        }
        let how = match self.woken {
            Some(woken) => format!(
                "the window was woken {} ms after the draw, and its poll ran {} ms after the wake",
                woken.saturating_duration_since(self.asked).as_millis(),
                polled.saturating_duration_since(woken).as_millis(),
            ),
            None => "no wake was asked for after the draw".to_owned(),
        };
        crate::log_line!(
            "reader: {artifact}: its read went out {} ms after the draw that showed it ({how})",
            waited.as_millis(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::capture;

    #[test]
    fn a_read_sent_late_logs_the_draw_the_wake_and_the_poll_and_a_prompt_one_logs_nothing() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let logs = capture(|| {
            let mut prompt = ReadAsked::new(now);
            prompt.woken(at(1));
            prompt.sent("prompt", at(100));
            let mut late = ReadAsked::new(now);
            late.woken(at(2));
            late.woken(at(50));
            late.sent("late", at(293));
            ReadAsked::new(now).sent("unwoken", at(101));
        });
        assert_eq!(logs.len(), 2, "{logs:?}");
        assert!(
            logs[0].contains(
                "reader: late: its read went out 293 ms after the draw that showed it (the window was woken 2 ms after the draw, and its poll ran 291 ms after the wake)"
            ),
            "{logs:?}"
        );
        assert!(
            logs[1].contains(
                "reader: unwoken: its read went out 101 ms after the draw that showed it (no wake was asked for after the draw)"
            ),
            "{logs:?}"
        );
    }

    #[test]
    fn reader_timing_includes_the_threshold_and_consumes_fast_and_slow_opens() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let read = Some(ReadSpan {
            sent: at(20),
            received: at(90),
        });
        let logs = capture(|| {
            let mut quick = OpenTiming::new(now);
            quick.drawn("fast", at(299), read, None);
            quick.drawn("fast", at(900), read, None);
            let mut slow = OpenTiming::new(now);
            slow.drawn("slow", at(300), read, None);
            slow.drawn("slow", at(901), read, None);
        });
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(logs[0].contains("reader: slow: drawn in 300 ms (20 ms before the first read went out, 70 ms reading, 210 ms from the bytes to drawn)"));
    }

    #[test]
    fn reader_timing_reopening_the_same_artifact_is_a_new_open_with_no_read() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let read = Some(ReadSpan {
            sent: at(10),
            received: at(100),
        });
        let logs = capture(|| {
            OpenTiming::new(now).drawn("same", at(500), read, None);
            OpenTiming::new(at(700)).drawn("same", at(1050), None, None);
        });
        assert_eq!(logs.len(), 2, "{logs:?}");
        assert!(logs[0].contains("reader: same: drawn in 500 ms"));
        assert!(logs[1].contains("reader: same: drawn in 350 ms (0 ms before the first read went out, 0 ms reading, 350 ms from the bytes to drawn)"));
    }

    /// A picture's bytes-to-drawn time divides into the wait before its
    /// decode was asked for, the wait for a decoder, the decode, the wait
    /// for a poll, the wait for the poll that saw it, and that poll's frame
    /// drawing it, adding up to the whole.
    #[test]
    fn a_slow_picture_logs_where_its_time_from_the_bytes_went() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let read = Some(ReadSpan {
            sent: at(10),
            received: at(50),
        });
        let decode = DecodeSpan {
            asked: at(70),
            started: Some(at(170)),
            decoded: Some(at(470)),
            framed: Some(at(480)),
            seen: Some(at(490)),
        };
        let logs = capture(|| {
            OpenTiming::new(now).drawn("split", at(500), read, Some(decode));
            // Decoded before this open: from the pictures kept after an
            // earlier one, say.
            let earlier = DecodeSpan {
                asked: now,
                started: Some(now),
                decoded: Some(at(5)),
                framed: Some(at(6)),
                seen: Some(at(6)),
            };
            OpenTiming::new(at(10)).drawn("kept", at(400), None, Some(earlier));
            // No start seen: all of the wait is for a decoder.
            let unstarted = DecodeSpan {
                started: None,
                ..decode
            };
            OpenTiming::new(now).drawn("unstarted", at(500), read, Some(unstarted));
        });
        assert_eq!(logs.len(), 3, "{logs:?}");
        assert!(
            logs[0].contains(
                "reader: split: drawn in 500 ms (10 ms before the first read went out, 40 ms reading, 450 ms from the bytes to drawn: 20 ms before the decode was asked for, 100 ms waiting for a decoder, 300 ms decoding and scaling, 10 ms from decoded to the next poll of a window, 10 ms from that poll to the one that saw it, 10 ms from that poll to its frame drawn)"
            ),
            "{logs:?}"
        );
        assert!(
            logs[1].contains(
                "reader: kept: drawn in 390 ms (0 ms before the first read went out, 0 ms reading, 390 ms from the bytes to drawn, the picture already decoded)"
            ),
            "{logs:?}"
        );
        assert!(
            logs[2].contains("20 ms before the decode was asked for, 400 ms waiting for a decoder, 0 ms decoding and scaling,"),
            "{logs:?}"
        );
    }
}
