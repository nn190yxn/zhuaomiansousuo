use rusqlite::Connection;

use crate::{
    database::Database,
    domain::{
        error::DomainError,
        models::{IndexStatistics, SourceStatistics, StatisticsBucket},
    },
};

pub struct StatisticsRepository<'a> {
    database: &'a Database,
}

impl<'a> StatisticsRepository<'a> {
    pub fn new(database: &'a Database) -> Self {
        Self { database }
    }

    pub fn get(&self) -> Result<IndexStatistics, DomainError> {
        self.database.read(|connection| {
            let (document_count, topic_count, total_size_bytes) = connection.query_row(
                "SELECT COUNT(*), COUNT(DISTINCT topic_id), COALESCE(SUM(size_bytes), 0) FROM documents",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let pending_organization_count = connection.query_row(
                "SELECT COUNT(*) FROM grouping_suggestions WHERE status = 'pending'",
                [],
                |row| row.get(0),
            )?;
            let (failure_count, updated_at) = connection.query_row(
                "SELECT COALESCE((
                     SELECT failure_count FROM scan_runs
                     WHERE status IN ('completed', 'cancelled', 'failed')
                     ORDER BY completed_at DESC, id DESC LIMIT 1
                 ), 0), (
                     SELECT completed_at FROM scan_runs
                     WHERE status IN ('completed', 'cancelled', 'failed')
                     ORDER BY completed_at DESC, id DESC LIMIT 1
                 )",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;

            Ok(IndexStatistics {
                document_count,
                topic_count,
                total_size_bytes,
                pending_organization_count,
                failure_count,
                updated_at,
                by_source: source_statistics(connection)?,
                by_extension: buckets(
                    connection,
                    "SELECT extension, COUNT(*) AS item_count FROM documents
                     GROUP BY extension ORDER BY item_count DESC, extension COLLATE NOCASE ASC",
                )?,
                by_availability: buckets(
                    connection,
                    "SELECT availability, COUNT(*) AS item_count FROM documents
                     GROUP BY availability ORDER BY item_count DESC, availability ASC",
                )?,
                by_grouping_confidence: buckets(
                    connection,
                    "SELECT t.grouping_confidence, COUNT(*) AS item_count
                     FROM topics t
                     WHERE EXISTS (SELECT 1 FROM documents d WHERE d.topic_id = t.id)
                     GROUP BY t.grouping_confidence
                     ORDER BY item_count DESC, t.grouping_confidence ASC",
                )?,
            })
        })
    }
}

fn source_statistics(connection: &Connection) -> rusqlite::Result<Vec<SourceStatistics>> {
    let mut statement = connection.prepare(
        "SELECT s.id, s.display_name, COUNT(d.id) AS item_count
         FROM index_sources s JOIN documents d ON d.source_id = s.id
         GROUP BY s.id, s.display_name
         ORDER BY item_count DESC, s.display_name COLLATE NOCASE ASC, s.id ASC",
    )?;
    let statistics = statement
        .query_map([], |row| {
            Ok(SourceStatistics {
                source_id: row.get(0)?,
                display_name: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect();
    statistics
}

fn buckets(connection: &Connection, sql: &str) -> rusqlite::Result<Vec<StatisticsBucket>> {
    let mut statement = connection.prepare(sql)?;
    let buckets = statement
        .query_map([], |row| {
            Ok(StatisticsBucket {
                value: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect();
    buckets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_metadata_with_stable_buckets() {
        let database = Database::open_in_memory().unwrap();
        database
            .transaction(|transaction| {
                transaction.execute_batch(
                    "INSERT INTO index_sources(id, path, display_name, enabled, status, added_at)
                     VALUES ('source-a', 'C:/A', '资料 A', 1, 'ready', '2026-07-28T08:00:00Z'),
                            ('source-b', 'C:/B', '资料 B', 1, 'ready', '2026-07-28T08:00:00Z');
                     INSERT INTO topics(id, canonical_name, display_name, display_name_manual, grouping_confidence, created_at, updated_at)
                     VALUES ('topic-a', 'alpha', 'Alpha', 0, 'high', '2026-07-28T08:00:00Z', '2026-07-28T08:00:00Z'),
                            ('topic-b', 'beta', 'Beta', 0, 'low', '2026-07-28T08:00:00Z', '2026-07-28T08:00:00Z');
                     INSERT INTO documents(id, source_id, topic_id, absolute_path, file_name, normalized_name, extension, size_bytes, availability, indexed_at)
                     VALUES ('doc-a', 'source-a', 'topic-a', 'C:/A/a.pdf', 'a.pdf', 'a', 'pdf', 100, 'available', 'scan-1'),
                            ('doc-b', 'source-a', 'topic-a', 'C:/A/b.pdf', 'b.pdf', 'b', 'pdf', 200, 'missing', 'scan-1'),
                            ('doc-c', 'source-b', 'topic-b', 'C:/B/c.docx', 'c.docx', 'c', 'docx', 300, 'inaccessible', 'scan-1');
                     INSERT INTO grouping_suggestions(id, source_topic_ids_json, proposed_display_name, confidence, score, evidence_json, status, created_at, updated_at)
                     VALUES ('suggestion-a', '[]', '合并', 'medium', 0.8, '[]', 'pending', '2026-07-28T08:00:00Z', '2026-07-28T08:00:00Z');
                     INSERT INTO scan_runs(id, source_ids_json, status, completed_at, failure_count)
                     VALUES ('scan-1', '[]', 'completed', '2026-07-28T09:00:00Z', 2);",
                )?;
                Ok(())
            })
            .unwrap();

        let statistics = StatisticsRepository::new(&database).get().unwrap();
        assert_eq!(statistics.document_count, 3);
        assert_eq!(statistics.topic_count, 2);
        assert_eq!(statistics.total_size_bytes, 600);
        assert_eq!(statistics.pending_organization_count, 1);
        assert_eq!(statistics.failure_count, 2);
        assert_eq!(
            statistics.updated_at.as_deref(),
            Some("2026-07-28T09:00:00Z")
        );
        assert_eq!(statistics.by_source[0].source_id, "source-a");
        assert_eq!(statistics.by_extension[0].value, "pdf");
        assert_eq!(
            statistics
                .by_extension
                .iter()
                .map(|item| item.count)
                .sum::<u64>(),
            3
        );
        assert_eq!(
            statistics
                .by_availability
                .iter()
                .map(|item| item.count)
                .sum::<u64>(),
            3
        );
        assert_eq!(
            statistics
                .by_grouping_confidence
                .iter()
                .map(|item| item.count)
                .sum::<u64>(),
            2
        );
    }

    #[test]
    fn empty_index_returns_zero_totals_and_empty_distributions() {
        let database = Database::open_in_memory().unwrap();
        let statistics = StatisticsRepository::new(&database).get().unwrap();

        assert_eq!(statistics.document_count, 0);
        assert_eq!(statistics.total_size_bytes, 0);
        assert!(statistics.updated_at.is_none());
        assert!(statistics.by_source.is_empty());
        assert!(statistics.by_extension.is_empty());
    }
}
