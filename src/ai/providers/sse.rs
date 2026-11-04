/// Incremental line buffer for SSE and NDJSON streams.
///
/// Decoding only happens once a full line is available. That matters for
/// multibyte UTF-8: a network chunk can split a character in half, and
/// `String::from_utf8_lossy` on each chunk would replace it with `�`.
#[derive(Debug, Default)]
pub struct LineBuffer {
    buffer: Vec<u8>,
}

impl LineBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) {
        self.buffer.extend_from_slice(chunk);
    }

    /// Returns the next complete line without the trailing `\n` / `\r\n`.
    pub fn next_line(&mut self) -> Option<String> {
        let newline = self.buffer.iter().position(|byte| *byte == b'\n')?;

        let mut end = newline;
        if end > 0 && self.buffer[end - 1] == b'\r' {
            end -= 1;
        }

        let line = String::from_utf8_lossy(&self.buffer[..end]).into_owned();
        self.buffer.drain(..=newline);
        Some(line)
    }
}

/// Returns the payload of an SSE `data:` line.
pub fn sse_data(line: &str) -> Option<&str> {
    let data = line.strip_prefix("data:")?;
    Some(data.strip_prefix(' ').unwrap_or(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_multiple_lines_from_one_chunk() {
        let mut buffer = LineBuffer::new();
        buffer.push(b"data: one\ndata: two\n");
        assert_eq!(buffer.next_line().as_deref(), Some("data: one"));
        assert_eq!(buffer.next_line().as_deref(), Some("data: two"));
        assert_eq!(buffer.next_line(), None);
    }

    #[test]
    fn handles_crlf_and_partial_lines() {
        let mut buffer = LineBuffer::new();
        buffer.push(b"data: hel");
        assert_eq!(buffer.next_line(), None);
        buffer.push(b"lo\r\n");
        assert_eq!(buffer.next_line().as_deref(), Some("data: hello"));
    }

    #[test]
    fn does_not_corrupt_multibyte_chars_split_across_chunks() {
        let mut buffer = LineBuffer::new();
        // "á" is 0xC3 0xA1; split it between two network chunks.
        buffer.push(b"data: {\"text\":\"\xC3");
        assert_eq!(buffer.next_line(), None);
        buffer.push(b"\xA1\"}\n");
        assert_eq!(
            buffer.next_line().as_deref(),
            Some("data: {\"text\":\"á\"}")
        );
    }

    #[test]
    fn parses_sse_data_prefix() {
        assert_eq!(sse_data("data: hello"), Some("hello"));
        assert_eq!(sse_data("data:hello"), Some("hello"));
        assert_eq!(sse_data("event: ping"), None);
    }
}
