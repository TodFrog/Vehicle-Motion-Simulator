//! Photos inside JSON files.

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Value of every digit, 64 for anything else.
const VALUES: [u8; 256] = {
    let mut values = [64; 256];
    let mut k = 0;
    while k < DIGITS.len() {
        values[DIGITS[k] as usize] = k as u8;
        k += 1;
    }
    values
};

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let word = part
            .iter()
            .enumerate()
            .fold(0, |w, (i, &b)| w | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= part.len() {
                char::from(DIGITS[(word >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let end = text.iter().rposition(|&b| b != b'=').map_or(0, |k| k + 1);
    if text.len() - end > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for part in text[..end].chunks(4) {
        let mut word = 0;
        for (i, b) in part.iter().enumerate() {
            let value = VALUES[usize::from(*b)];
            if value > 63 {
                return None;
            }
            word |= u32::from(value) << (18 - 6 * i);
        }
        out.extend(&word.to_be_bytes()[1..part.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(bytes.as_bytes()), text);
            assert_eq!(decode(text).unwrap(), bytes.as_bytes());
        }
        for bad in ["Zg", "Z===", "Zg=a", "Z g=", "===="] {
            assert!(decode(bad).is_none(), "{bad}");
        }
    }
}
