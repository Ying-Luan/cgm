//! Shared helper functions.

/// Format IDs for display.
///
/// # Arguments
///
/// * `ids` - IDs to display.
///
/// # Returns
///
/// The IDs separated by commas.
pub(crate) fn format_ids(ids: &[usize]) -> String {
    ids.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parse a comma-separated ID list.
///
/// # Arguments
///
/// * `value` - Comma-separated integer IDs
///
/// # Returns
///
/// Parsed IDs or an error message.
pub(crate) fn parse_comma_separated_ids(value: &str) -> Result<Vec<usize>, String> {
    let mut ids = Vec::new();
    for value in value.split(',') {
        let value = value.trim();
        if value.is_empty() {
            return Err("ID cannot be empty".to_string());
        }

        let id = value
            .parse::<usize>()
            .map_err(|_| format!("Invalid ID: {}", value))?;
        if ids.contains(&id) {
            return Err(format!("Duplicate ID: {}", id));
        }
        ids.push(id);
    }

    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::parse_comma_separated_ids;

    #[test]
    fn parses_ids() {
        assert_eq!(parse_comma_separated_ids("0, 2").unwrap(), vec![0, 2]);
    }

    #[test]
    fn rejects_invalid_ids() {
        assert!(parse_comma_separated_ids("0,,2").is_err());
        assert!(parse_comma_separated_ids("0,a").is_err());
        assert!(parse_comma_separated_ids("0,0").is_err());
    }
}
