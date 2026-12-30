//! Literal, vault-scoped FTS5 search. The cache is checked against file metadata.
use crate::{Error, Result, SearchReport, SkillRecord, vault::Vault};

pub fn search(vault: &Vault, query: &str) -> Result<SearchReport> {
    // A query that cannot be searched is refused before the vault is read.
    terms(query)?;
    search_read(vault, query, &vault.records()?)
}

/// [`search`] over the records this command has already read.
pub(crate) fn search_read(
    vault: &Vault,
    query: &str,
    records: &[SkillRecord],
) -> Result<SearchReport> {
    let mut items = crate::index::search(vault, &terms(query)?, records)?;
    let mut warnings = Vec::new();
    if items.len() > 100 {
        items.truncate(100);
        warnings
            .push("Showing the first 100 matches; refine the search to see other skills.".into());
    }
    Ok(SearchReport {
        query: query.trim().into(),
        items,
        warnings,
    })
}

/// The query as quoted literals joined by AND.
fn terms(query: &str) -> Result<String> {
    let query = query.trim();
    if query.len() > 4096 || query.contains('\0') {
        return Err(invalid());
    }
    let terms = query
        .split_whitespace()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();
    if terms.is_empty() || terms.len() > 32 {
        return Err(invalid());
    }
    Ok(terms.join(" AND "))
}

fn invalid() -> Error {
    Error::new(
        "INVALID_SEARCH_QUERY",
        "Search requires 1–32 literal terms containing letters or numbers, at most 4096 UTF-8 bytes, without NUL",
    )
}
