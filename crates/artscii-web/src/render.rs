//! HTML rendering of conversion results for the live preview.

use artscii_img::AsciiResult;

/// Render the ASCII grid as an HTML fragment for the preview pane.
///
/// Delegates to [`AsciiResult::to_html_fragment`] so HTML escaping and span
/// formatting stay single-sourced in `artscii-img`.
pub fn render_fragment(result: &AsciiResult) -> String {
    result.to_html_fragment()
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    fn sample(colored: bool) -> AsciiResult {
        AsciiResult {
            width: 2,
            height: 2,
            chars: vec!['.', ':', '8', '@'],
            colors: vec![
                Rgb([255, 0, 0]),
                Rgb([0, 255, 0]),
                Rgb([0, 0, 255]),
                Rgb([1, 2, 3]),
            ],
            colored,
        }
    }

    #[test]
    fn plain_output_is_newline_delimited() {
        assert_eq!(render_fragment(&sample(false)), ".:\n8@\n");
    }

    #[test]
    fn plain_output_matches_to_plain_text() {
        let result = sample(false);
        assert_eq!(render_fragment(&result), result.to_plain_text());
    }

    #[test]
    fn colored_output_wraps_each_char_in_a_span() {
        let html = render_fragment(&sample(true));
        assert_eq!(html.matches("<span").count(), 4);
        assert_eq!(html.matches("<br>").count(), 2);
        assert!(
            html.starts_with("<span style=\"color:rgb(255,0,0)\">.</span>"),
            "unexpected prefix: {html}"
        );
    }

    #[test]
    fn html_special_chars_are_escaped() {
        let mut result = sample(false);
        result.chars[0] = '<';
        assert_eq!(render_fragment(&result), "&lt;:\n8@\n");
    }
}
