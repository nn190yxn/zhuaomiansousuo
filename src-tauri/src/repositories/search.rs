use rusqlite::{params, params_from_iter, types::Value};

use crate::{
    database::Database,
    domain::{
        error::DomainError,
        models::{
            DocumentAvailability, SearchMatch, SearchMatchField, SearchQuery, SortDirection,
            SortField, TextRange,
        },
    },
};

const MAX_PAGE_SIZE: u32 = 100;
const HIGHLIGHT_START: &str = "\u{e000}\u{e001}";
const HIGHLIGHT_END: &str = "\u{e002}\u{e003}";

pub struct SearchTopicHit {
    pub topic_id: String,
    pub search_match: Option<SearchMatch>,
}

pub struct SearchRepository<'a> {
    database: &'a Database,
}

impl<'a> SearchRepository<'a> {
    pub fn new(database: &'a Database) -> Self {
        Self { database }
    }

    pub fn search_topic_ids(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<String>, DomainError> {
        let limit = limit.clamp(1, MAX_PAGE_SIZE);
        self.database.read(|connection| {
            let mut statement = connection.prepare(
                "SELECT DISTINCT topic_search.topic_id
                 FROM topic_search
                 JOIN documents ON documents.id = topic_search.document_id
                 WHERE topic_search MATCH ?1 AND documents.availability = 'available'
                 ORDER BY topic_search.topic_id ASC LIMIT ?2 OFFSET ?3",
            )?;
            let topic_ids = statement
                .query_map(params![query, limit, offset], |row| row.get(0))?
                .collect();
            topic_ids
        })
    }

    pub fn search_topics(
        &self,
        query: &SearchQuery,
    ) -> Result<(Vec<SearchTopicHit>, u64), DomainError> {
        let page = query.page.max(1);
        let page_size = query.page_size.clamp(1, MAX_PAGE_SIZE);
        let offset = u64::from(page - 1) * u64::from(page_size);
        let (from, filters, filter_params) = search_filters(query);
        let aggregate = match (query.sort_by, query.sort_direction) {
            (SortField::ModifiedAt, SortDirection::Asc) => "MIN(modified_at)",
            (SortField::ModifiedAt, SortDirection::Desc) => "MAX(modified_at)",
            (SortField::CreatedAt, SortDirection::Asc) => "MIN(created_at)",
            (SortField::CreatedAt, SortDirection::Desc) => "MAX(created_at)",
            (SortField::Version, SortDirection::Asc) => "MIN(version_sort_key)",
            (SortField::Version, SortDirection::Desc) => "MAX(version_sort_key)",
            (SortField::FileName, SortDirection::Asc) => "MIN(file_name COLLATE NOCASE)",
            (SortField::FileName, SortDirection::Desc) => "MAX(file_name COLLATE NOCASE)",
        };
        let direction = match query.sort_direction {
            SortDirection::Asc => "ASC",
            SortDirection::Desc => "DESC",
        };
        let count_sql = format!("SELECT COUNT(DISTINCT d.topic_id) FROM {from} WHERE {filters}");
        let limit_parameter = filter_params.len() + 1;
        let offset_parameter = filter_params.len() + 2;
        let has_text_query = fts_query(&query.text).is_some();
        let page_sql = if has_text_query {
            format!(
                "WITH matched_documents AS (
                    SELECT d.topic_id, d.id AS document_id, d.modified_at, d.created_at,
                           d.version_sort_key, d.file_name,
                           topic_search.topic_name, topic_search.normalized_name,
                           topic_search.absolute_path,
                           highlight(topic_search, 2, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}') AS topic_name_highlight,
                           highlight(topic_search, 3, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}') AS file_name_highlight,
                           highlight(topic_search, 4, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}') AS normalized_name_highlight,
                           highlight(topic_search, 5, '{HIGHLIGHT_START}', '{HIGHLIGHT_END}') AS absolute_path_highlight
                    FROM {from} WHERE {filters}
                 ),
                 matched_topics AS (
                    SELECT topic_id, {aggregate} AS sort_value
                    FROM matched_documents GROUP BY topic_id
                 ),
                 ranked_matches AS (
                    SELECT *, ROW_NUMBER() OVER (PARTITION BY topic_id ORDER BY document_id ASC) AS match_rank
                    FROM matched_documents
                 )
                 SELECT matched_topics.topic_id,
                        ranked_matches.topic_name, ranked_matches.topic_name_highlight,
                        ranked_matches.file_name, ranked_matches.file_name_highlight,
                        ranked_matches.normalized_name, ranked_matches.normalized_name_highlight,
                        ranked_matches.absolute_path, ranked_matches.absolute_path_highlight
                 FROM matched_topics
                 JOIN ranked_matches ON ranked_matches.topic_id = matched_topics.topic_id
                                    AND ranked_matches.match_rank = 1
                 ORDER BY sort_value IS NULL, sort_value COLLATE NOCASE {direction}, matched_topics.topic_id ASC
                 LIMIT ?{limit_parameter} OFFSET ?{offset_parameter}"
            )
        } else {
            format!(
                "WITH matched_documents AS (
                    SELECT d.topic_id, d.modified_at, d.created_at, d.version_sort_key, d.file_name
                    FROM {from} WHERE {filters}
                 ),
                 matched_topics AS (
                    SELECT topic_id, {aggregate} AS sort_value
                    FROM matched_documents GROUP BY topic_id
                 )
                 SELECT topic_id FROM matched_topics
                 ORDER BY sort_value IS NULL, sort_value COLLATE NOCASE {direction}, topic_id ASC
                 LIMIT ?{limit_parameter} OFFSET ?{offset_parameter}"
            )
        };

        self.database.read(|connection| {
            let total = connection.query_row(
                &count_sql,
                params_from_iter(filter_params.iter()),
                |row| row.get::<_, u64>(0),
            )?;
            let mut page_params = filter_params.clone();
            page_params.push(Value::from(i64::from(page_size)));
            page_params.push(Value::from(offset as i64));
            let mut statement = connection.prepare(&page_sql)?;
            let topic_hits = statement
                .query_map(params_from_iter(page_params.iter()), |row| {
                    let topic_id = row.get(0)?;
                    let search_match = if has_text_query {
                        let candidates = [
                            (
                                SearchMatchField::TopicName,
                                row.get::<_, String>(1)?,
                                row.get::<_, String>(2)?,
                            ),
                            (
                                SearchMatchField::FileName,
                                row.get::<_, String>(3)?,
                                row.get::<_, String>(4)?,
                            ),
                            (
                                SearchMatchField::NormalizedName,
                                row.get::<_, String>(5)?,
                                row.get::<_, String>(6)?,
                            ),
                            (
                                SearchMatchField::AbsolutePath,
                                row.get::<_, String>(7)?,
                                row.get::<_, String>(8)?,
                            ),
                        ];
                        candidates
                            .into_iter()
                            .find_map(|(field, original, highlighted)| {
                                parse_highlighted(field, &original, &highlighted)
                            })
                    } else {
                        None
                    };
                    Ok(SearchTopicHit {
                        topic_id,
                        search_match,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((topic_hits, total))
        })
    }

    pub fn rebuild(&self) -> Result<(), DomainError> {
        self.database.transaction(|transaction| {
            transaction.execute("DELETE FROM topic_search", [])?;
            transaction.execute(
                "INSERT INTO topic_search(document_id, topic_id, topic_name, file_name, normalized_name, absolute_path)
                 SELECT d.id, d.topic_id, t.display_name, d.file_name, d.normalized_name, d.absolute_path
                 FROM documents d JOIN topics t ON t.id = d.topic_id",
                [],
            )?;
            Ok(())
        })
    }
}

fn search_filters(query: &SearchQuery) -> (String, String, Vec<Value>) {
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    let from = if let Some(fts_query) = fts_query(&query.text) {
        values.push(Value::from(fts_query));
        clauses.push(format!("topic_search MATCH ?{}", values.len()));
        "topic_search JOIN documents d ON d.id = topic_search.document_id"
    } else {
        "documents d"
    };

    let availabilities = query
        .availabilities
        .iter()
        .map(|availability| match availability {
            DocumentAvailability::Available => "available",
            DocumentAvailability::Missing => "missing",
            DocumentAvailability::Inaccessible => "inaccessible",
        })
        .collect::<std::collections::BTreeSet<_>>();
    if availabilities.is_empty() {
        clauses.push("d.availability = 'available'".to_owned());
    } else {
        let placeholders = availabilities
            .into_iter()
            .map(|availability| {
                values.push(Value::from(availability.to_owned()));
                format!("?{}", values.len())
            })
            .collect::<Vec<_>>()
            .join(", ");
        clauses.push(format!("d.availability IN ({placeholders})"));
    }

    let source_ids = query
        .source_ids
        .iter()
        .map(|source_id| source_id.trim())
        .filter(|source_id| !source_id.is_empty())
        .collect::<std::collections::BTreeSet<_>>();
    if !source_ids.is_empty() {
        let placeholders = source_ids
            .into_iter()
            .map(|source_id| {
                values.push(Value::from(source_id.to_owned()));
                format!("?{}", values.len())
            })
            .collect::<Vec<_>>()
            .join(", ");
        clauses.push(format!("d.source_id IN ({placeholders})"));
    }

    let extensions = query
        .extensions
        .iter()
        .map(|extension| extension.trim().trim_start_matches('.').to_lowercase())
        .filter(|extension| !extension.is_empty())
        .collect::<std::collections::BTreeSet<_>>();
    if !extensions.is_empty() {
        let placeholders = extensions
            .into_iter()
            .map(|extension| {
                values.push(Value::from(extension));
                format!("?{}", values.len())
            })
            .collect::<Vec<_>>()
            .join(", ");
        clauses.push(format!("d.extension IN ({placeholders})"));
    }

    if let Some(directory) = query
        .directory
        .as_deref()
        .map(str::trim)
        .filter(|directory| !directory.is_empty())
    {
        let directory = directory.trim_end_matches(['/', '\\']);
        values.push(Value::from(directory.to_owned()));
        let parameter = values.len();
        clauses.push(format!(
            "(d.absolute_path = ?{parameter} COLLATE NOCASE
              OR substr(d.absolute_path, 1, length(?{parameter}) + 1) =
                 (?{parameter} || '/') COLLATE NOCASE
              OR substr(d.absolute_path, 1, length(?{parameter}) + 1) =
                 (?{parameter} || '\\') COLLATE NOCASE)"
        ));
    }

    push_range_filter(
        &mut clauses,
        &mut values,
        "d.created_at",
        ">=",
        query.created_from.as_deref(),
    );
    push_range_filter(
        &mut clauses,
        &mut values,
        "d.created_at",
        "<=",
        query.created_to.as_deref(),
    );
    push_range_filter(
        &mut clauses,
        &mut values,
        "d.modified_at",
        ">=",
        query.modified_from.as_deref(),
    );
    push_range_filter(
        &mut clauses,
        &mut values,
        "d.modified_at",
        "<=",
        query.modified_to.as_deref(),
    );

    (from.into(), clauses.join(" AND "), values)
}

fn push_range_filter(
    clauses: &mut Vec<String>,
    values: &mut Vec<Value>,
    column: &str,
    operator: &str,
    value: Option<&str>,
) {
    if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
        values.push(Value::from(value.to_owned()));
        clauses.push(format!("{column} {operator} ?{}", values.len()));
    }
}

fn fts_query(value: &str) -> Option<String> {
    let terms = value
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

fn parse_highlighted(
    field: SearchMatchField,
    original: &str,
    highlighted: &str,
) -> Option<SearchMatch> {
    let mut text = String::with_capacity(original.len());
    let mut ranges = Vec::new();
    let mut active_start = None;
    let mut position = 0;
    let mut remainder = highlighted;

    while !remainder.is_empty() {
        if let Some(next) = remainder.strip_prefix(HIGHLIGHT_START) {
            if active_start.is_some() {
                return None;
            }
            active_start = Some(position);
            remainder = next;
            continue;
        }
        if let Some(next) = remainder.strip_prefix(HIGHLIGHT_END) {
            let start = active_start.take()?;
            if start == position {
                return None;
            }
            ranges.push(TextRange {
                start,
                end: position,
            });
            remainder = next;
            continue;
        }
        let character = remainder.chars().next()?;
        text.push(character);
        position += 1;
        remainder = &remainder[character.len_utf8()..];
    }

    if active_start.is_some() || ranges.is_empty() || text != original {
        return None;
    }
    Some(SearchMatch {
        field,
        text,
        ranges,
    })
}

#[cfg(test)]
mod tests {
    use crate::domain::models::{SearchMatchField, TextRange};

    use super::{fts_query, parse_highlighted, HIGHLIGHT_END, HIGHLIGHT_START};

    #[test]
    fn fts_query_uses_safe_prefix_terms() {
        assert_eq!(
            fts_query("Quarterly plan (2026)"),
            Some("\"Quarterly\"* AND \"plan\"* AND \"2026\"*".into())
        );
        assert_eq!(fts_query(" -- "), None);
    }

    #[test]
    fn highlighted_ranges_use_unicode_character_offsets() {
        let highlighted = format!("A😀{HIGHLIGHT_START}年度{HIGHLIGHT_END}计划");
        let result = parse_highlighted(SearchMatchField::FileName, "A😀年度计划", &highlighted)
            .expect("valid highlight");

        assert_eq!(result.text, "A😀年度计划");
        assert_eq!(result.ranges, vec![TextRange { start: 2, end: 4 }]);
    }

    #[test]
    fn highlighted_ranges_reject_marker_collisions_and_unbalanced_markers() {
        let collision = format!("原始{HIGHLIGHT_START}文本");
        assert!(parse_highlighted(SearchMatchField::TopicName, &collision, &collision).is_none());
        assert!(parse_highlighted(
            SearchMatchField::TopicName,
            "年度计划",
            &format!("{HIGHLIGHT_START}年度计划")
        )
        .is_none());
    }
}
