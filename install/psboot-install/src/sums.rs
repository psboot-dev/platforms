//! `SHA256SUMS`: the files of a kernel bundle, as sha256sum writes them.
use crate::Res;
use bundle_format::kept;

pub use bundle_format::SUMS;
/// The most files it may list.
const FILES_MAX: usize = 256;
/// What a FAT name cannot have, besides control characters.
const NOT_FAT: &str = ":*?\"<>|\\";

/// A file `SHA256SUMS` lists: its name, its SHA-256 in lowercase hex.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub path: String,
    pub sha256: String,
}

/// sha256sum's lines (`<hex>  <path>`, or `<hex> *<path>`): a path with `./` first has it taken off. One that is no
/// name of a bundle's file ([`kept`]) or that FAT cannot name is refused, and so is the whole list.
pub fn parse(text: &str) -> Res<Vec<Listed>> {
    let mut v: Vec<Listed> = vec![];
    for (n, l) in text.lines().enumerate() {
        let l = l.trim_end_matches('\r');
        if l.is_empty() {
            continue;
        }
        let at = |e: &str| format!("{SUMS}, line {}: {e}", n + 1);
        let (hex, rest) = l
            .split_at_checked(64)
            .filter(|(h, _)| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| at("no SHA-256 first"))?;
        let path = rest
            .strip_prefix("  ")
            .or_else(|| rest.strip_prefix(" *"))
            .ok_or_else(|| at("no path after the SHA-256"))?;
        let path = path.strip_prefix("./").unwrap_or(path);
        path_ok(path).map_err(|e| at(&format!("{path}: {e}")))?;
        let key = path.to_lowercase();
        if v.iter().any(|o| o.path.to_lowercase() == key) {
            return Err(at(&format!("{path} is listed twice")));
        }
        if v.len() == FILES_MAX {
            return Err(format!("{SUMS}: more than {FILES_MAX} files"));
        }
        v.push(Listed { path: path.into(), sha256: hex.to_ascii_lowercase() });
    }
    if v.is_empty() {
        return Err(format!("{SUMS} lists no file"));
    }
    Ok(v)
}

/// Why `path` is no file's of a bundle, to write on an ESP too, if it is not.
fn path_ok(path: &str) -> Res {
    if !kept(path) {
        return Err("no name of a bundle's file".into());
    }
    if path.chars().any(|c| c.is_control() || NOT_FAT.contains(c)) {
        return Err("a character FAT has in no name".into());
    }
    // FAT drops them.
    if path.ends_with(['.', ' ']) {
        return Err("a dot or a space at the end".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_as_sha256sum_writes_it() {
        let a = "a".repeat(64);
        let text = format!("{a}  vmlinuz\r\n{}  ./bundle.img\n\n{} *psboot.efi\n", "B".repeat(64), "c".repeat(64));
        let l = parse(&text).unwrap();
        let got: Vec<(&str, &str)> = l.iter().map(|l| (l.path.as_str(), l.sha256.as_str())).collect();
        let (b, c) = ("b".repeat(64), "c".repeat(64));
        assert_eq!(got, [("vmlinuz", a.as_str()), ("bundle.img", &b), ("psboot.efi", &c)]);
    }

    #[test]
    fn a_list_with_a_bad_line_is_refused() {
        let a = "a".repeat(64);
        let bad = |path: &str| parse(&format!("{a}  ok\n{a}  {path}\n")).unwrap_err();
        for (path, why) in [
            ("a/b", "no name of a bundle's file"),
            ("", "no name of a bundle's file"),
            ("a\\b", "a character FAT has in no name"),
            ("a:b", "a character FAT has in no name"),
            ("a\tb", "a character FAT has in no name"),
            ("a.", "a dot or a space at the end"),
        ] {
            assert_eq!(bad(path), format!("SHA256SUMS, line 2: {path}: {why}"));
        }
        assert_eq!(bad("OK"), "SHA256SUMS, line 2: OK is listed twice");
        let short = parse(&format!("{}  x\n", "a".repeat(63))).unwrap_err();
        assert_eq!(short, "SHA256SUMS, line 1: no SHA-256 first");
        assert_eq!(parse(&format!("{}  x\n", "g".repeat(64))).unwrap_err(), "SHA256SUMS, line 1: no SHA-256 first");
        assert_eq!(parse(&format!("{a} x\n")).unwrap_err(), "SHA256SUMS, line 1: no path after the SHA-256");
        assert_eq!(parse(&format!("\\{a}  x\\\\y\n")).unwrap_err(), "SHA256SUMS, line 1: no SHA-256 first");
        assert_eq!(parse("\n").unwrap_err(), "SHA256SUMS lists no file");
        let many = |n: usize| (0..n).map(|n| format!("{a}  f{n}\n")).collect::<String>();
        assert_eq!(parse(&many(FILES_MAX + 1)).unwrap_err(), format!("SHA256SUMS: more than {FILES_MAX} files"));
        assert_eq!(parse(&many(FILES_MAX)).unwrap().len(), FILES_MAX);
    }
}
