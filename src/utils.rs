use std::time::SystemTime;

pub fn timestamp_seconds() -> String {
    let duration = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    duration.as_secs().to_string()
}

#[allow(dead_code)]
pub fn timestamp_millis() -> u64 {
    let duration = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    duration.as_millis() as u64
}

/// Merge collection variables with environment variables.
/// Collection variables take precedence over environment variables (like Postman).
pub fn merge_variables(
    collection_vars: &[(String, String)],
    env_vars: &[(String, String)],
) -> Vec<(String, String)> {
    let mut merged: Vec<(String, String)> = env_vars.to_vec();
    for (key, value) in collection_vars {
        if let Some(existing) = merged.iter_mut().find(|(k, _)| k == key) {
            *existing = (key.clone(), value.clone());
        } else {
            merged.push((key.clone(), value.clone()));
        }
    }
    merged
}

/// Truncates `s` to at most `max_bytes` bytes without splitting a UTF-8
/// character (a naive `&s[..max]` panics on multibyte text).
pub fn truncate_str(s: &str, max_bytes: usize) -> &str {
    let mut cut = max_bytes.min(s.len());
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    &s[..cut]
}

/// Returns the last `max_bytes` bytes of `s` without splitting a UTF-8
/// character (a naive `&s[s.len() - max..]` panics on multibyte text).
pub fn tail_str(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_str_respects_byte_limit_for_ascii() {
        assert_eq!(truncate_str("abcdefghij", 8), "abcdefgh");
    }

    #[test]
    fn truncate_str_never_splits_multibyte_chars() {
        // "ñ" is 2 bytes (positions 2..4); cutting at byte 3 would split it
        // without the boundary guard.
        assert_eq!(truncate_str("mañana!", 1), "m");
        assert_eq!(truncate_str("mañana!", 2), "ma");
        assert_eq!(truncate_str("mañana!", 3), "ma");
        assert_eq!(truncate_str("mañana!", 4), "mañ");
    }

    #[test]
    fn truncate_str_handles_emoji() {
        assert_eq!(truncate_str("🚀🚀🚀", 5), "🚀");
        assert_eq!(truncate_str("🚀🚀🚀", 8), "🚀🚀");
    }

    #[test]
    fn truncate_str_shorter_than_limit_is_unchanged() {
        assert_eq!(truncate_str("hola", 100), "hola");
        assert_eq!(truncate_str("", 10), "");
    }
}
