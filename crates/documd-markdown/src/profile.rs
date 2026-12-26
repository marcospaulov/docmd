//! Profile-specific structural transformations (`standard`, `ai-ready`, `compact`).

use documd_core::{Document, DocumentElement, HeadingLevel, OutputProfile};

/// Applies profile-specific structural cleanup to a reconstructed [`Document`] without silently
/// discarding substantive text content.
pub fn apply_profile(document: &mut Document, profile: OutputProfile) {
    match profile {
        OutputProfile::Standard => {}
        OutputProfile::AiReady | OutputProfile::Compact => {
            normalize_heading_hierarchy(document);
            strip_decorative_images(document);
        }
    }
}

/// Ensures headings never skip hierarchy levels (e.g., `H1 -> H4` becomes `H1 -> H2`) while
/// preserving relative nesting depth across the document.
fn normalize_heading_hierarchy(document: &mut Document) {
    // Stack of `(original_level, normalized_level)` tracking active ancestor headings.
    let mut stack: Vec<(u8, u8)> = Vec::new();

    for page in &mut document.pages {
        for element in &mut page.elements {
            let DocumentElement::Heading(heading) = element else {
                continue;
            };

            let raw = heading.level.as_u8();
            while let Some(&(top_raw, _)) = stack.last() {
                if top_raw >= raw {
                    stack.pop();
                } else {
                    break;
                }
            }

            let normalized = stack
                .last()
                .map_or(1, |&(_, parent_norm)| parent_norm.saturating_add(1).min(6));

            stack.push((raw, normalized));
            heading.level = heading_level_from_u8(normalized);
        }
    }
}

/// Removes image placeholders that carry no meaningful alt text or caption, reducing noise for
/// AI context windows while preserving captioned images.
fn strip_decorative_images(document: &mut Document) {
    for page in &mut document.pages {
        page.elements.retain(|element| match element {
            DocumentElement::Image(image) => image
                .alt_text
                .as_deref()
                .is_some_and(has_meaningful_alt_text),
            _ => true,
        });
    }
}

fn has_meaningful_alt_text(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }

    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map_or(trimmed, str::trim);

    let lower = inner.to_ascii_lowercase();
    !(lower == "image" || lower.starts_with("image:"))
}

const fn heading_level_from_u8(level: u8) -> HeadingLevel {
    match level {
        0 | 1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

#[cfg(test)]
mod tests {
    use documd_core::{
        DocumentClassification, DocumentMetadata, ElementProvenance, Heading, Image, Page,
        PageClassification, PageNumber,
    };

    use super::*;

    #[test]
    fn ai_ready_normalizes_skipped_heading_levels_and_strips_blank_images()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H2,
                    text: "Root".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H5,
                    text: "Child".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H3,
                    text: "Sibling".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Image(Image {
                    alt_text: None,
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Image(Image {
                    alt_text: Some("[Image: Im1]".to_owned()),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Image(Image {
                    alt_text: Some("Fluxograma de processo".to_owned()),
                    provenance: ElementProvenance::new(p1),
                }),
            ],
        });

        apply_profile(&mut doc, OutputProfile::AiReady);
        let elems = &doc.pages[0].elements;
        assert_eq!(elems.len(), 4);
        assert!(matches!(&elems[0], DocumentElement::Heading(h) if h.level == HeadingLevel::H1));
        assert!(matches!(&elems[1], DocumentElement::Heading(h) if h.level == HeadingLevel::H2));
        assert!(matches!(&elems[2], DocumentElement::Heading(h) if h.level == HeadingLevel::H2));
        assert!(matches!(
            &elems[3],
            DocumentElement::Image(img) if img.alt_text.as_deref() == Some("Fluxograma de processo")
        ));
        Ok(())
    }

    #[test]
    fn standard_profile_leaves_headings_and_images_untouched()
    -> Result<(), Box<dyn std::error::Error>> {
        let p1 = PageNumber::new(1)?;
        let mut doc = Document::new(
            DocumentMetadata::default(),
            DocumentClassification::TextBased,
        );
        doc.pages.push(Page {
            number: p1,
            width: 595.0,
            height: 842.0,
            classification: PageClassification::TextBased,
            elements: vec![
                DocumentElement::Heading(Heading {
                    level: HeadingLevel::H3,
                    text: "Direct H3".to_owned(),
                    provenance: ElementProvenance::new(p1),
                }),
                DocumentElement::Image(Image {
                    alt_text: None,
                    provenance: ElementProvenance::new(p1),
                }),
            ],
        });

        apply_profile(&mut doc, OutputProfile::Standard);
        assert_eq!(doc.pages[0].elements.len(), 2);
        assert!(matches!(
            &doc.pages[0].elements[0],
            DocumentElement::Heading(h) if h.level == HeadingLevel::H3
        ));
        Ok(())
    }
}
