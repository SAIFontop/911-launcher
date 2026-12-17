//! Small text helpers: FiveM colour codes, server colours, time formatting.

/// Removes FiveM/GTA formatting: `^0`–`^9` colour codes and `~r~`-style tokens, collapses spaces.
pub fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '^' {
            if let Some(n) = chars.peek() {
                if n.is_ascii_digit() {
                    chars.next();
                    continue;
                }
            }
        }
        if c == '~' {
            // ~x~ / ~h~ / ~HUD_COLOUR_RED~ style tokens
            let rest: String = chars.clone().take(24).collect();
            if let Some(end) = rest.find('~') {
                let token = &rest[..end];
                if !token.is_empty() && token.chars().all(|t| t.is_ascii_alphanumeric() || t == '_') {
                    for _ in 0..=end {
                        chars.next();
                    }
                    continue;
                }
            }
        }
        out.push(c);
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim().to_string()
}

/// Deterministic accent colour for a server (DESIGN.md §3 "server colours"), used until a banner
/// colour is known. Saturated mid-lightness hues that read well on `--bg`.
pub fn color_for(key: &str) -> String {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    let hue = (h % 360) as f32;
    hsl_to_hex(hue, 0.78, 0.58)
}

fn hsl_to_hex(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02X}{:02X}{:02X}", to(r), to(g), to(b))
}

/// Unix ms → ISO-8601 (UTC).
pub fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// ISO-8601 → Unix ms.
pub fn parse_iso(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

/// Region of a locale such as `pt-BR` → `BR`. FiveM's "no locale" default `root-AQ` → None.
pub fn locale_region(locale: &str) -> Option<String> {
    let region = locale.split(['-', '_']).nth(1)?;
    if region.len() != 2 || !region.chars().all(|c| c.is_ascii_alphabetic()) || locale.starts_with("root") {
        return None;
    }
    Some(region.to_ascii_uppercase())
}

/// Language of a locale such as `pt-BR` → `pt`.
pub fn locale_language(locale: &str) -> Option<String> {
    let lang = locale.split(['-', '_']).next()?.to_ascii_lowercase();
    if lang.is_empty() || lang == "root" || lang.len() > 3 {
        return None;
    }
    Some(lang)
}

/// Truncates to `max` chars on a char boundary, adding `…`.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colour_codes() {
        assert_eq!(strip_codes("^1Night^7fall ^4| RP"), "Nightfall | RP");
        assert_eq!(strip_codes("~r~Red ~h~Bold~s~ end"), "Red Bold end");
        assert_eq!(strip_codes("100% ^ real ~ tilde"), "100% ^ real ~ tilde");
        assert_eq!(strip_codes("  a   b  "), "a b");
    }

    #[test]
    fn colours_are_stable_hex() {
        let c = color_for("abc123");
        assert_eq!(c, color_for("abc123"));
        assert!(c.starts_with('#') && c.len() == 7);
        assert_ne!(color_for("abc123"), color_for("zzz999"));
    }

    #[test]
    fn locales() {
        assert_eq!(locale_region("pt-BR").as_deref(), Some("BR"));
        assert_eq!(locale_region("root-AQ"), None);
        assert_eq!(locale_language("ar-SA").as_deref(), Some("ar"));
        assert_eq!(locale_language("root-AQ"), None);
    }

    #[test]
    fn iso_roundtrip() {
        let ms = 1_797_458_340_000;
        assert_eq!(parse_iso(&iso(ms)), Some(ms));
        assert_eq!(clip("abcdef", 4), "abc…");
    }
}
