//! Colour conversions every crate shares: `#rrggbb` text, and the sRGB transfer function
//! between authored (display) and linear values.
//!
//! The transfer function runs in `f64` through libm, so a colour converts to the same bits
//! on every platform and a cooked pack does not depend on the machine that cooked it.

/// `#rrggbb` as its three bytes; `None` unless the text is exactly that.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
    Some([byte(0)?, byte(1)?, byte(2)?])
}

/// An sRGB-encoded value (0–1) as linear light.
pub fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        libm::pow((c + 0.055) / 1.055, 2.4)
    }
}

/// Linear light (0–1) as an sRGB-encoded value.
pub fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
    }
}

/// An sRGB byte as linear light.
pub fn srgb8_to_linear(c: u8) -> f32 {
    srgb_to_linear(f64::from(c) / 255.0) as f32
}

/// `#rrggbb` as linear RGB; `None` unless the text is exactly that.
pub fn hex_to_linear(text: &str) -> Option<[f32; 3]> {
    parse_hex(text).map(|c| c.map(srgb8_to_linear))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_reads_only_six_digits_and_converts_by_the_srgb_curve() {
        assert_eq!(parse_hex("#ff8000"), Some([255, 128, 0]));
        for bad in ["ff8000", "#ff80", "#ff800g", "#ff80001"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
        assert_eq!(hex_to_linear("#ffffff"), Some([1.0; 3]));
        assert_eq!(srgb8_to_linear(0), 0.0);
        // Below the knee the curve is linear; above it, 0.5 encodes about 0.214.
        assert!((srgb_to_linear(0.04) - 0.04 / 12.92).abs() < 1e-12);
        assert!((srgb_to_linear(0.5) - 0.214_041).abs() < 1e-6);
    }
}
