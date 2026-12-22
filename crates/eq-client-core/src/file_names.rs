//! Names for the files this client writes in the game's folder, where the
//! name holds words the server sent.

/// A default file name as one bare file name: each character Windows
/// refuses in a name (path separators, a drive's colon, `*?"<>|` and
/// control characters) becomes `_`, and a name that is only dots or blank
/// becomes `_`. This client's own guard: a guild, character or world name
/// from the server can't place a file outside the folder it is written in.
#[must_use]
pub fn bare_name(name: &str) -> String {
    let bare: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if bare
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .is_empty()
    {
        "_".to_owned()
    } else {
        bare
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_the_server_is_one_file_name() {
        for hostile in [
            "..\\..\\Windows\\evil-20261209-010203.txt",
            "../../etc/evil.txt",
            "C:\\evil.txt",
            "a*b?c\"d<e>f|g\u{1}.txt",
        ] {
            let name = bare_name(hostile);
            assert!(
                !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\u{1}']),
                "{name}"
            );
        }
        for dots in ["", ".", "..", "...", " . "] {
            assert_eq!(bare_name(dots), "_", "{dots:?}");
        }
        assert_eq!(bare_name("Guild of Note-x.txt"), "Guild of Note-x.txt");
    }
}
