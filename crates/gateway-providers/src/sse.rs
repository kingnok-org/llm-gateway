//! Incremental Server-Sent Events parser.
//!
//! Handles arbitrary chunk boundaries, CRLF line endings, multi-line `data:`
//! fields and comment lines. Used by the Anthropic and Gemini stream
//! translators; OpenAI-compatible streams are forwarded without parsing.

/// One parsed SSE event.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct SseEvent {
    /// Value of the `event:` field, if present.
    pub event: Option<String>,
    /// Joined `data:` lines.
    pub data: String,
}

/// Incremental SSE parser.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    /// Create an empty parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of bytes and return every event completed by it.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let line = String::from_utf8_lossy(&line).into_owned();
            self.process_line(&line, &mut events);
        }
        events
    }

    /// Flush any trailing line/event at end of stream.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if !self.buffer.is_empty() {
            let mut line = std::mem::take(&mut self.buffer);
            while matches!(line.last(), Some(b'\r' | b'\n')) {
                line.pop();
            }
            let line = String::from_utf8_lossy(&line).into_owned();
            self.process_line(&line, &mut events);
        }
        // A final event without a terminating blank line is still an event.
        if let Some(event) = self.flush() {
            events.push(event);
        }
        events
    }

    fn process_line(&mut self, line: &str, events: &mut Vec<SseEvent>) {
        if line.is_empty() {
            if let Some(event) = self.flush() {
                events.push(event);
            }
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_owned()),
            "data" => self.data.push(value.to_owned()),
            // `id`, `retry` and unknown fields are irrelevant for LLM streams.
            _ => {}
        }
    }

    fn flush(&mut self) -> Option<SseEvent> {
        if self.data.is_empty() {
            self.event = None;
            return None;
        }
        let data = self.data.join("\n");
        self.data.clear();
        Some(SseEvent {
            event: self.event.take(),
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_arbitrary_chunks() {
        let input = b"event: message_start\ndata: {\"a\":1}\n\nevent: content_block_delta\ndata: {\"b\":2}\n\n";
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        for byte in input.chunks(3) {
            events.extend(parser.push(byte));
        }
        events.extend(parser.finish());
        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: Some("message_start".to_owned()),
                    data: "{\"a\":1}".to_owned()
                },
                SseEvent {
                    event: Some("content_block_delta".to_owned()),
                    data: "{\"b\":2}".to_owned()
                },
            ]
        );
    }

    #[test]
    fn handles_crlf_comments_and_multiline_data() {
        let mut parser = SseParser::new();
        let mut events = parser.push(b": keep-alive\r\n\r\ndata: line1\r\ndata: line2\r\n\r\n");
        events.extend(parser.finish());
        assert_eq!(
            events,
            vec![SseEvent {
                event: None,
                data: "line1\nline2".to_owned()
            }]
        );
    }

    #[test]
    fn flushes_event_without_trailing_blank_line() {
        let mut parser = SseParser::new();
        let mut events = parser.push(b"data: {\"last\":true}");
        events.extend(parser.finish());
        assert_eq!(
            events,
            vec![SseEvent {
                event: None,
                data: "{\"last\":true}".to_owned()
            }]
        );
    }
}
