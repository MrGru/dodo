//! Container log output as the viewer renders it: a bounded tail of lines, each
//! tagged with the stream it came from.
//!
//! The Engine API does not hand back lines. It hands back **frames** — whatever
//! happened to be in the pipe when it flushed — so one frame can carry several
//! lines, and a line can be split across two frames. [`lines_from_frames`] is
//! that reassembly, and it is the reason this is a model rather than three lines
//! inside the service: it is pure, it has real edge cases (a frame ending
//! mid-line, stdout and stderr interleaving, `\r\n` from a Windows image), and it
//! is unit tested without a daemon.
//!
//! Deliberately *not* here, and noted as future work in `docker/mod.rs`: follow
//! mode (a live stream), a filter box, and ANSI colour rendering. Terminal escape
//! sequences are removed from each whole line: the viewer does not interpret
//! them, and GPUI draws everything after the invisible ESC byte as text.

/// Which of a container's two output streams a line came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogStream {
    Stdout,
    Stderr,
}

/// One line of container output.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LogLine {
    pub stream: LogStream,
    /// The line minus its terminator and any ANSI escape sequences. Never
    /// contains `\n`.
    pub text: String,
}

/// How many lines the viewer asks the engine for, and keeps. Docker Desktop
/// shows a comparable window: enough to see what a container has been doing,
/// bounded so a chatty container cannot turn the panel into an unbounded buffer
/// of elements. The engine applies the same bound with its `tail` parameter, so
/// this is a second belt on top of the braces.
pub const LOG_TAIL_LIMIT: usize = 500;

/// Reassembles engine frames into whole lines, in arrival order.
///
/// A frame that does not end in a newline is a partial line: its remainder is
/// held until the next frame **of the same stream** continues it, so a message
/// split across two flushes is one line, and an interleaved line on the other
/// stream does not get spliced into the middle of it. Anything still pending
/// when the stream ends is emitted as a final, unterminated line.
pub fn lines_from_frames(frames: impl IntoIterator<Item = (LogStream, String)>) -> Vec<LogLine> {
    let mut lines = Vec::new();
    let mut pending_out = String::new();
    let mut pending_err = String::new();

    for (stream, chunk) in frames {
        let pending = match stream {
            LogStream::Stdout => &mut pending_out,
            LogStream::Stderr => &mut pending_err,
        };
        pending.push_str(&chunk);
        // Everything before the final newline is complete; what follows it (which
        // is empty when the frame ended cleanly) stays pending.
        while let Some(index) = pending.find('\n') {
            let line: String = pending.drain(..=index).collect();
            lines.push(LogLine {
                stream,
                text: trim_terminator(&line),
            });
        }
    }

    for (stream, pending) in [
        (LogStream::Stdout, pending_out),
        (LogStream::Stderr, pending_err),
    ] {
        if !pending.is_empty() {
            lines.push(LogLine {
                stream,
                text: trim_terminator(&pending),
            });
        }
    }
    lines
}

/// The last `limit` lines, oldest first. A `limit` of zero keeps nothing.
pub fn tail(mut lines: Vec<LogLine>, limit: usize) -> Vec<LogLine> {
    if lines.len() > limit {
        lines.drain(..lines.len() - limit);
    }
    lines
}

/// Drops a trailing `\n` and the `\r` a CRLF image leaves in front of it, along
/// with any ANSI escape sequences.
fn trim_terminator(line: &str) -> String {
    let mut text = strip_ansi(line.trim_end_matches('\n'));
    text.truncate(text.trim_end_matches('\r').len());
    text
}

/// Removes the escape sequences that start with a real ESC byte: CSI, OSC and the
/// short forms. An unfinished one ends with the line it is on.
fn strip_ansi(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('\x1b') {
        text.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        // Every byte skipped up to `end` is ASCII, or is followed by an ASCII
        // terminator, so `end` is always a char boundary.
        let bytes = rest.as_bytes();
        let skip = |from: usize, low: u8, high: u8| {
            from + bytes[from..]
                .iter()
                .take_while(|byte| (low..=high).contains(*byte))
                .count()
        };
        let end = match bytes.first() {
            // CSI: parameters, intermediates, one final byte.
            Some(b'[') => {
                let end = skip(skip(1, 0x30, 0x3f), 0x20, 0x2f);
                end + usize::from(matches!(bytes.get(end), Some(0x40..=0x7e)))
            }
            // OSC: ends at BEL or ESC `\`. Any other ESC is left to start over.
            Some(b']') => match rest.find(['\x07', '\x1b']) {
                Some(end) if bytes[end] == 0x07 => end + 1,
                Some(end) if bytes.get(end + 1) == Some(&b'\\') => end + 2,
                Some(end) => end,
                None => rest.len(),
            },
            _ => {
                let end = skip(0, 0x20, 0x2f);
                end + usize::from(matches!(bytes.get(end), Some(0x30..=0x7e)))
            }
        };
        rest = &rest[end..];
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::{LOG_TAIL_LIMIT, LogLine, LogStream, lines_from_frames, tail};

    fn out(text: &str) -> (LogStream, String) {
        (LogStream::Stdout, text.to_string())
    }

    fn err(text: &str) -> (LogStream, String) {
        (LogStream::Stderr, text.to_string())
    }

    fn texts(lines: &[LogLine]) -> Vec<&str> {
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn one_frame_can_carry_several_lines() {
        let lines = lines_from_frames([out("first\nsecond\nthird\n")]);
        assert_eq!(texts(&lines), ["first", "second", "third"]);
        assert!(lines.iter().all(|line| line.stream == LogStream::Stdout));
    }

    #[test]
    fn a_line_split_across_frames_is_rejoined() {
        let lines = lines_from_frames([out("hello, "), out("world\n")]);
        assert_eq!(texts(&lines), ["hello, world"]);
    }

    #[test]
    fn an_interleaved_stream_does_not_splice_into_a_partial_line() {
        let lines = lines_from_frames([out("half "), err("boom\n"), out("done\n")]);
        assert_eq!(texts(&lines), ["boom", "half done"]);
        assert_eq!(lines[0].stream, LogStream::Stderr);
        assert_eq!(lines[1].stream, LogStream::Stdout);
    }

    #[test]
    fn an_unterminated_tail_is_still_a_line() {
        let lines = lines_from_frames([out("done\nno newline here")]);
        assert_eq!(texts(&lines), ["done", "no newline here"]);
    }

    #[test]
    fn crlf_terminators_are_trimmed() {
        let lines = lines_from_frames([out("windows\r\nunix\n")]);
        assert_eq!(texts(&lines), ["windows", "unix"]);
    }

    #[test]
    fn colour_codes_are_removed() {
        let lines = lines_from_frames([out(concat!(
            "\x1b[2m2026-12-23T15:19:52Z\x1b[0m \x1b[32m INFO\x1b[0m ready\n",
            "\x1b[38;5;208mindexed\x1b[m \x1b[1;38;2;10;20;30mtrue\x1b[0m\r\x1b[0m\n",
            "\x1b(B\x1b7saved\x1b8\x1b[?25l\x1b[2 q\n",
        ))]);
        assert_eq!(
            texts(&lines),
            ["2026-12-23T15:19:52Z  INFO ready", "indexed true", "saved"]
        );
    }

    #[test]
    fn osc_sequences_are_removed() {
        let lines = lines_from_frames([out(concat!(
            "\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ \x1b]0;tiêu đề\x07done\n",
            "\x1b]0;cut short\x1b[31mred\n",
        ))]);
        assert_eq!(texts(&lines), ["link done", "red"]);
    }

    #[test]
    fn a_sequence_split_across_frames_is_removed() {
        let lines = lines_from_frames([out("a\x1b[3"), err("x\n"), out("2mb\x1b"), out("[0mc\n")]);
        assert_eq!(texts(&lines), ["x", "abc"]);
    }

    #[test]
    fn an_unfinished_sequence_stays_on_its_own_line() {
        let lines = lines_from_frames([out(
            "a\x1b\nb\x1b[\nc\x1b[38;5\nd\x1b]0;title\ne\x1bé\nnext",
        )]);
        assert_eq!(texts(&lines), ["a", "b", "c", "d", "eé", "next"]);
    }

    #[test]
    fn text_without_an_escape_byte_is_untouched() {
        let line = "[2m] [INFO] arr[0m ]8;; Đã xong 🦤";
        assert_eq!(texts(&lines_from_frames([out(line)])), [line]);
        let coloured = format!("\x1b[32m{line}\x1b[0m");
        assert_eq!(texts(&lines_from_frames([out(&coloured)])), [line]);
    }

    #[test]
    fn a_container_with_no_output_yields_no_lines() {
        assert!(lines_from_frames([]).is_empty());
        assert!(lines_from_frames([out("")]).is_empty());
    }

    #[test]
    fn blank_lines_survive() {
        let lines = lines_from_frames([out("a\n\nb\n")]);
        assert_eq!(texts(&lines), ["a", "", "b"]);
    }

    #[test]
    fn tail_keeps_the_last_lines_oldest_first() {
        let lines = lines_from_frames([out("1\n2\n3\n4\n")]);
        assert_eq!(texts(&tail(lines.clone(), 2)), ["3", "4"]);
        // A tail wider than the log keeps everything.
        assert_eq!(
            texts(&tail(lines.clone(), LOG_TAIL_LIMIT)),
            ["1", "2", "3", "4"]
        );
        assert!(tail(lines, 0).is_empty());
    }
}
