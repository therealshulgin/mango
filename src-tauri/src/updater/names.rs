//! Ids, file names and repository names coming from catalogs and releases, checked before
//! they become paths or URLs.

use super::*;
use crate::guards::is_device_name;

pub(super) fn validate_safe_id(raw: &str, field: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("NAME_REFUSED|{}", field));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn validate_single_filename(raw: &str, field: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || raw != trimmed
        || trimmed.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
        || is_device_name(trimmed)
    {
        return Err(format!("NAME_REFUSED|{}", field));
    }
    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(format!("NAME_REFUSED|{}", field)),
    }
}

pub(super) fn valid_repo_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 100
        && seg != "."
        && seg != ".."
        && seg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}
