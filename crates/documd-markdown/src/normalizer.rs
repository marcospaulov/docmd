//! Text normalization utilities applied during reconstruction and Markdown emission.

/// Replaces common PDF ligatures, strips invisible control characters, and collapses horizontal
/// whitespace runs inside a single text span or line.
pub fn normalize_inline_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;

    for ch in input.chars() {
        match ch {
            // Strip soft hyphens and zero-width format characters injected by PDF generators.
            '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' => {}
            '\u{FB00}' => {
                out.push_str("ff");
                prev_space = false;
            }
            '\u{FB01}' => {
                out.push_str("fi");
                prev_space = false;
            }
            '\u{FB02}' => {
                out.push_str("fl");
                prev_space = false;
            }
            '\u{FB03}' => {
                out.push_str("ffi");
                prev_space = false;
            }
            '\u{FB04}' => {
                out.push_str("ffl");
                prev_space = false;
            }
            '\u{FB05}' | '\u{FB06}' => {
                out.push_str("st");
                prev_space = false;
            }
            c if c == '\u{00A0}' || c.is_whitespace() => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
            c => {
                out.push(c);
                prev_space = false;
            }
        }
    }

    if out.ends_with(' ') {
        out.pop();
    }

    out
}

/// Joins two consecutive wrapped lines from the same paragraph or list item.
///
/// De-hyphenates line-end word breaks (`"consti-"` + `"tucional"` -> `"constitucional"`) while
/// preserving spaced dashes (`"Direito -"` + `"Resumo"`) and uppercase acronyms.
pub fn join_wrapped_lines(previous: &str, next: &str) -> String {
    let prev = previous.trim_end();
    let next = next.trim_start();

    if prev.is_empty() {
        return next.to_owned();
    }
    if next.is_empty() {
        return prev.to_owned();
    }

    if should_dehyphenate(prev, next) {
        let stem = prev.strip_suffix('-').unwrap_or(prev);
        let mut joined = String::with_capacity(stem.len() + next.len());
        joined.push_str(stem);
        joined.push_str(next);
        return joined;
    }

    let mut joined = String::with_capacity(prev.len() + 1 + next.len());
    joined.push_str(prev);
    joined.push(' ');
    joined.push_str(next);
    joined
}

fn should_dehyphenate(prev: &str, next: &str) -> bool {
    let Some(before_hyphen) = prev.strip_suffix('-') else {
        return false;
    };
    let ends_with_letter = before_hyphen
        .chars()
        .next_back()
        .is_some_and(char::is_alphabetic);
    let starts_with_lowercase = next.chars().next().is_some_and(char::is_lowercase);

    ends_with_letter && starts_with_lowercase
}

/// Normalizes line endings, cleans invisible characters, trims trailing line whitespace, and
/// collapses excessive blank lines across a rendered Markdown document.
pub fn normalize_text(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut consecutive_empty = 0_usize;

    for raw_line in input.split('\n') {
        let without_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let cleaned = clean_line_end(without_cr);

        if cleaned.is_empty() {
            consecutive_empty += 1;
            if consecutive_empty <= 1 && !output.is_empty() {
                output.push('\n');
            }
        } else {
            consecutive_empty = 0;
            output.push_str(&cleaned);
            output.push('\n');
        }
    }

    while output.ends_with("\n\n") {
        output.pop();
    }

    output
}

fn clean_line_end(line: &str) -> String {
    let mut cleaned = String::with_capacity(line.len());
    for ch in line.chars() {
        match ch {
            '\u{00A0}' => cleaned.push(' '),
            '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\r' => {}
            c => cleaned.push(c),
        }
    }
    let trimmed_len = cleaned.trim_end().len();
    cleaned.truncate(trimmed_len);
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_crlf_trailing_spaces_and_extra_blank_lines() {
        let raw = "\r\nLinha 1   \r\n\r\n\r\n\r\nLinha 2\t \r\n\r\n";
        let normalized = normalize_text(raw);
        assert_eq!(normalized, "Linha 1\n\nLinha 2\n");
    }

    #[test]
    fn normalizes_inline_ligatures_nbsp_and_invisible_characters() {
        let raw =
            "  \u{FEFF}Con\u{00AD}stituic\u{00A0}ao\t\t\u{FB01}scal\u{200B}  e  \u{FB02}uxo  ";
        assert_eq!(normalize_inline_text(raw), "Constituic ao fiscal e fluxo");
    }

    #[test]
    fn join_wrapped_lines_dehyphenates_word_breaks_only() {
        assert_eq!(
            join_wrapped_lines("Direito consti-", "tucional brasileiro."),
            "Direito constitucional brasileiro."
        );
        assert_eq!(
            join_wrapped_lines("Direito Constitucional -", "Resumo"),
            "Direito Constitucional - Resumo"
        );
        assert_eq!(
            join_wrapped_lines("Art. 1. A Republica", "Federativa do Brasil."),
            "Art. 1. A Republica Federativa do Brasil."
        );
    }

    #[test]
    fn normalize_text_strips_zero_width_and_soft_hyphens() {
        let raw = "\u{FEFF}Titulo\u{00A0}Principal\u{200B}\n\nTexto\u{00AD}limpo\n";
        assert_eq!(normalize_text(raw), "Titulo Principal\n\nTextolimpo\n");
    }
}
