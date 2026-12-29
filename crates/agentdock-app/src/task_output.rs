use std::io::{self, Read};

use agentdock_core::redaction::display_text;

const MAX_LINE_BYTES: usize = 32 * 1024;

/// A bounded line buffer per pipe keeps UTF-8 and tokens intact across reads.
/// Once the history cap is reached, keep draining to avoid blocking the CLI.
pub(crate) fn read_output(mut reader: impl Read, mut emit: impl FnMut(&str, bool) -> bool) -> io::Result<()> {
    let mut buffer = [0_u8; 8192];
    let mut line = Vec::new();
    let mut oversized = false;
    let mut in_key = false;
    loop {
        let count = match reader.read(&mut buffer) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        let mut batch = String::new();
        let mut omitted = false;
        for &byte in buffer[..count].iter().chain((count == 0).then_some(&b'\n')) {
            if byte != b'\n' {
                if line.len() < MAX_LINE_BYTES {
                    line.push(byte);
                } else {
                    oversized = true;
                }
                continue;
            }
            if count == 0 && line.is_empty() {
                return Ok(());
            }
            let record = String::from_utf8_lossy(&line);
            if record.contains("-----BEGIN ") && record.contains("PRIVATE KEY-----") {
                in_key = true;
            }
            if oversized {
                omitted = true;
                batch.push_str("[...]");
            } else if in_key {
                batch.push_str("[redacted]");
                if record.contains("-----END ") && record.contains("PRIVATE KEY-----") {
                    in_key = false;
                }
            } else {
                batch.push_str(&display_text(&record));
            }
            if count != 0 {
                batch.push('\n');
            }
            oversized = false;
            line.clear();
        }
        if !batch.is_empty() && !emit(&batch, omitted) {
            io::copy(&mut reader, &mut io::sink())?;
            return Ok(());
        }
        if count == 0 {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_utf8_and_credentials_fragmented_across_reads() {
        let input = format!(
            "{}中文\r\nAuthorization: Bearer hidden\n-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----\n可见",
            "x".repeat(8191)
        );
        let mut text = String::new();
        let split = input.find("Authorization").unwrap() + 5;
        read_output(
            input.as_bytes()[..split].chain(&input.as_bytes()[split..]),
            |part, omitted| {
                assert!(!omitted);
                text.push_str(part);
                true
            },
        )
        .unwrap();
        assert!(text.ends_with("中文\n[redacted]\n[redacted]\n[redacted]\n[redacted]\n可见"));
        assert!(!text.contains('\u{fffd}'));
    }

    #[test]
    fn oversized_lines_are_omitted_and_pipe_still_drains() {
        let input = format!("{}\nnext\n{}", "x".repeat(MAX_LINE_BYTES + 1), "y".repeat(90_000));
        let mut reader = input.as_bytes();
        read_output(&mut reader, |part, omitted| {
            assert_eq!(part, "[...]\nnext\n");
            assert!(omitted);
            false
        })
        .unwrap();
        assert!(reader.is_empty());
    }
}
