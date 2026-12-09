//! Rendering of fenced `svg` code blocks.
//!
//! A Markdown author who writes a diagram as SVG source expects to see the
//! diagram, not its markup. The block is turned into a data: URI and shown as
//! an image: the drawing still scales like a vector, while a document can never
//! inject its own script or stylesheet into the reader page through it.
//!
//! A fence tagged `svg` is always treated as SVG source. An untagged fence (or
//! one tagged `xml`) is treated as SVG only when it actually starts with an
//! `<svg>` element, which is how most generated documents write it.

use base64::Engine;
use regex::Regex;
use std::sync::OnceLock;

/// Replace fenced SVG blocks in comrak's HTML with rendered figures.
pub fn process_svg_blocks(html: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?s)<pre><code(?: class="language-([^"]*)")?>(.*?)</code></pre>"#).unwrap()
    });

    re.replace_all(html, |caps: &regex::Captures| {
        let language = caps
            .get(1)
            .map_or("", |m| m.as_str())
            .trim()
            .to_ascii_lowercase();
        let source = html_decode(&caps[2]);
        let tagged_svg = language == "svg";
        let plausible = matches!(language.as_str(), "" | "xml" | "svg") && looks_like_svg(&source);
        if !tagged_svg && !plausible {
            return caps[0].to_string();
        }
        let Some((width, height)) = svg_dimensions(&source) else {
            // Invalid SVG source stays readable as an ordinary code block.
            return caps[0].to_string();
        };
        svg_figure(&source, width, height)
    })
    .to_string()
}

/// The figure wrapper. A header names the format; the drawing itself is a
/// single `<img>` so the page's CSP and sanitiser have only one thing to allow.
fn svg_figure(source: &str, width: u32, height: u32) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(source.as_bytes());
    format!(
        "<figure class=\"svg-embed\"><div class=\"svg-embed-head\"><span class=\"svg-embed-kind\"><span class=\"svg-dot\"></span>SVG</span><span class=\"svg-embed-note\">矢量图 · 点击放大</span></div><div class=\"svg-embed-stage\"><img src=\"data:image/svg+xml;base64,{encoded}\" width=\"{width}\" height=\"{height}\" alt=\"SVG 图示\" decoding=\"async\"></div></figure>"
    )
}

/// Whether the source is an SVG document. XML declarations, doctypes and
/// leading comments are skipped, because writers emit them.
fn looks_like_svg(source: &str) -> bool {
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("<?xml") {
            match after.find("?>") {
                Some(end) => rest = after[end + 2..].trim_start(),
                None => return false,
            }
            continue;
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            match after.find("-->") {
                Some(end) => rest = after[end + 3..].trim_start(),
                None => return false,
            }
            continue;
        }
        if rest.starts_with("<!DOCTYPE") || rest.starts_with("<!doctype") {
            match rest.find('>') {
                Some(end) => rest = rest[end + 1..].trim_start(),
                None => return false,
            }
            continue;
        }
        break;
    }
    let lower = rest.to_ascii_lowercase();
    lower.starts_with("<svg") && lower.contains("</svg")
}

/// Parse the drawing with the same hardened options every other SVG path in mdr
/// uses: external file references are refused, embedded data is left alone.
/// The intrinsic size is written onto the `<img>` so the page reserves the
/// right height before the data URI has decoded.
fn svg_dimensions(source: &str) -> Option<(u32, u32)> {
    let tree = usvg::Tree::from_str(source, &crate::core::svg::options()).ok()?;
    let size = tree.size();
    let width = size.width().round() as u32;
    let height = size.height().round() as u32;
    (width > 0 && height > 0).then_some((width, height))
}

fn html_decode(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIAGRAM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" viewBox="0 0 120 80"><rect x="4" y="4" width="112" height="72" rx="10" fill="#f4e7d8"/><circle cx="60" cy="40" r="18" fill="#b35532"/></svg>"##;

    #[test]
    fn a_tagged_svg_fence_becomes_a_figure() {
        let html = format!(
            "<pre><code class=\"language-svg\">{}</code></pre>",
            DIAGRAM.replace('<', "&lt;").replace('>', "&gt;")
        );
        let out = process_svg_blocks(&html);
        assert!(out.contains("class=\"svg-embed\""), "{out}");
        assert!(out.contains("data:image/svg+xml;base64,"), "{out}");
        assert!(!out.contains("<pre><code"), "{out}");
    }

    #[test]
    fn an_untagged_svg_fence_is_detected() {
        let html = format!(
            "<pre><code>{}</code></pre>",
            DIAGRAM.replace('<', "&lt;").replace('>', "&gt;")
        );
        let out = process_svg_blocks(&html);
        assert!(out.contains("svg-embed"), "{out}");
    }

    #[test]
    fn an_xml_declaration_does_not_hide_the_svg() {
        let source = format!("<?xml version=\"1.0\"?>\n{DIAGRAM}");
        let html = format!(
            "<pre><code class=\"language-xml\">{}</code></pre>",
            source.replace('<', "&lt;").replace('>', "&gt;")
        );
        let out = process_svg_blocks(&html);
        assert!(out.contains("svg-embed"), "{out}");
    }

    #[test]
    fn invalid_svg_keeps_the_code_block() {
        let html = "<pre><code class=\"language-svg\">not an svg</code></pre>";
        let out = process_svg_blocks(html);
        assert!(out.contains("<pre><code"), "{out}");
        assert!(!out.contains("svg-embed"), "{out}");
    }

    #[test]
    fn other_code_blocks_are_untouched() {
        let html = "<pre><code class=\"language-rust\">fn main() {}</code></pre>";
        assert_eq!(process_svg_blocks(html), html);
    }
}
