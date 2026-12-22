//! Text normalization utilities applied before Markdown emission.

/// Normalizes line endings, trims trailing line whitespace, and collapses excessive blank lines.
pub fn normalize_text(input: &str) -> String {
    let unified = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = String::with_capacity(unified.len());
    let mut consecutive_empty = 0_usize;

    for raw_line in unified.lines() {
        let trimmed = raw_line.trim_end();
        if trimmed.is_empty() {
            consecutive_empty += 1;
            if consecutive_empty <= 1 && !output.is_empty() {
                output.push('\n');
            }
        } else {
            consecutive_empty = 0;
            output.push_str(trimmed);
            output.push('\n');
        }
    }

    while output.ends_with("\n\n") {
        output.pop();
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_crlf_trailing_spaces_and_extra_blank_lines() {
        let raw = "Linha 1   \r\n\r\n\r\n\r\nLinha 2\t \r\n";
        let normalized = normalize_text(raw);
        assert_eq!(normalized, "Linha 1\n\nLinha 2\n");
    }
}
