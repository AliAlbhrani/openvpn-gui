pub fn parse_version(s: &str) -> Option<(u32, u32)> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let digits = |t: &str| t.chars().take_while(char::is_ascii_digit).collect::<String>();
    let major = digits(s).parse().ok()?;
    let rest = &s[digits(s).len()..];
    let minor = rest.strip_prefix('.').and_then(|r| digits(r).parse().ok()).unwrap_or(0);
    Some((major, minor))
}

pub fn meets_min(found: (u32, u32), min: (u32, u32)) -> bool {
    found >= min
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn parses_v27_2() { assert_eq!(parse_version("v27.2"), Some((27, 2))); }
    #[test] fn parses_major_only() { assert_eq!(parse_version("v24"), Some((24, 0))); }
    #[test] fn parses_suffix() { assert_eq!(parse_version("v25_beta"), Some((25, 0))); }
    #[test] fn rejects_garbage() { assert_eq!(parse_version("git:abc"), None); }
    #[test] fn compares() { assert!(meets_min((27,2),(24,0))); assert!(!meets_min((23,9),(24,0))); assert!(meets_min((24,0),(24,0))); }
}
