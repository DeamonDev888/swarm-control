//! Décodage UTF-8 par morceaux (un caractère peut être coupé entre deux lectures).

/// Extrait la partie décodable de `carry` ; garde une séquence incomplète en
/// fin de tampon pour le prochain morceau.
pub fn take_utf8(carry: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(carry) {
            Ok(s) => {
                out.push_str(s);
                carry.clear();
                return out;
            }
            Err(e) => {
                let valid = e.valid_up_to();
                if valid > 0 {
                    out.push_str(std::str::from_utf8(&carry[..valid]).expect("valid_up_to"));
                    carry.drain(..valid);
                }
                match e.error_len() {
                    Some(bad) => {
                        out.push('\u{FFFD}');
                        carry.drain(..bad);
                    }
                    None => return out,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::take_utf8;

    #[test]
    fn carries_a_split_character() {
        let bytes = "é".as_bytes();
        let mut carry = vec![b'a', bytes[0]];
        assert_eq!(take_utf8(&mut carry), "a");
        assert_eq!(carry, vec![bytes[0]]);
        carry.push(bytes[1]);
        assert_eq!(take_utf8(&mut carry), "é");
        assert!(carry.is_empty());
    }
}
