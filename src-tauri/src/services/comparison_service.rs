use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use similar::{ChangeTag, TextDiff};
use uuid::Uuid;

use crate::{
    database::Database,
    domain::{
        error::{DomainError, ErrorCode},
        models::{
            ComparisonContent, ComparisonDiffFragment, ComparisonDiffKind,
            ComparisonDocumentMetadata, ComparisonLimitReason, ComparisonMetadataField,
            ComparisonSession, DocumentAvailability, PreviewLimitReason,
        },
    },
    repositories::{DocumentRecord, DocumentRepository},
};

use super::{
    preview_service::{load_comparable_text, ComparableTextResult, COMPARABLE_TEXT_LIMIT},
    ShellService,
};

const MAX_COMPARISON_LINES: usize = 20_000;
const MAX_ACTIVE_COMPARISON_SESSIONS: usize = 16;

pub struct ComparisonService {
    database: Arc<Database>,
    active_sessions: Mutex<BTreeMap<String, ComparisonSession>>,
}

impl ComparisonService {
    pub fn new(database: Arc<Database>) -> Arc<Self> {
        Arc::new(Self {
            database,
            active_sessions: Mutex::new(BTreeMap::new()),
        })
    }

    pub fn create_session(
        &self,
        left_document_id: &str,
        right_document_id: &str,
    ) -> Result<ComparisonSession, DomainError> {
        if left_document_id == right_document_id {
            return Err(invalid_pair("请选择两个不同的文档版本。"));
        }
        let repository = DocumentRepository::new(&self.database);
        let left_record = repository
            .get(left_document_id)?
            .ok_or_else(|| document_not_found(left_document_id))?;
        let right_record = repository
            .get(right_document_id)?
            .ok_or_else(|| document_not_found(right_document_id))?;
        if left_record.topic_id != right_record.topic_id {
            return Err(invalid_pair("只能比较同一主题中的文档版本。"));
        }

        let left = comparison_metadata(&left_record);
        let right = comparison_metadata(&right_record);
        let metadata_differences = metadata_differences(&left, &right);
        let content = self.comparison_content(&left_record, &right_record)?;
        let session = ComparisonSession {
            id: Uuid::new_v4().to_string(),
            left,
            right,
            metadata_differences,
            content,
        };
        let mut active_sessions = self.active_sessions.lock().map_err(|_| lock_error())?;
        if active_sessions.len() >= MAX_ACTIVE_COMPARISON_SESSIONS {
            if let Some(stale_id) = active_sessions.keys().next().cloned() {
                active_sessions.remove(&stale_id);
            }
        }
        active_sessions.insert(session.id.clone(), session.clone());
        Ok(session)
    }

    fn comparison_content(
        &self,
        left: &DocumentRecord,
        right: &DocumentRecord,
    ) -> Result<ComparisonContent, DomainError> {
        let shell = ShellService::new(&self.database);
        let left_path = shell.validated_document_path(&left.id);
        let right_path = shell.validated_document_path(&right.id);
        let mut restricted_document_ids = Vec::new();
        if left_path.is_err() {
            restricted_document_ids.push(left.id.clone());
        }
        if right_path.is_err() {
            restricted_document_ids.push(right.id.clone());
        }
        if !restricted_document_ids.is_empty() {
            return Ok(ComparisonContent::Limited {
                reason: ComparisonLimitReason::DocumentUnavailable,
                restricted_document_ids,
            });
        }
        let left_path = left_path.expect("validated above");
        let right_path = right_path.expect("validated above");
        let left_extension = left.extension.to_ascii_lowercase();
        let right_extension = right.extension.to_ascii_lowercase();
        if !is_comparable_extension(&left_extension) || !is_comparable_extension(&right_extension) {
            return Ok(ComparisonContent::PreviewTargets);
        }
        let left_size = file_size(&left_path, &left.id);
        let right_size = file_size(&right_path, &right.id);
        let mut unavailable_ids = Vec::new();
        if left_size.is_err() {
            unavailable_ids.push(left.id.clone());
        }
        if right_size.is_err() {
            unavailable_ids.push(right.id.clone());
        }
        if !unavailable_ids.is_empty() {
            return Ok(limited_for(
                ComparisonLimitReason::DocumentUnavailable,
                unavailable_ids,
            ));
        }
        let (left_size, right_size) = match (left_size, right_size) {
            (Ok(left_size), Ok(right_size)) => (left_size, right_size),
            _ => unreachable!("file size failures handled above"),
        };
        if left_size.saturating_add(right_size) > COMPARABLE_TEXT_LIMIT {
            return Ok(limited_pair(
                ComparisonLimitReason::FileTooLarge,
                left,
                right,
            ));
        }
        let left_text = load_comparable_text(&left_path, &left_extension, left_size, &left.id);
        let right_text = load_comparable_text(&right_path, &right_extension, right_size, &right.id);
        let mut unavailable_ids = Vec::new();
        if left_text.is_err() {
            unavailable_ids.push(left.id.clone());
        }
        if right_text.is_err() {
            unavailable_ids.push(right.id.clone());
        }
        if !unavailable_ids.is_empty() {
            return Ok(limited_for(
                ComparisonLimitReason::DocumentUnavailable,
                unavailable_ids,
            ));
        }
        let (left_text, right_text) = match (left_text, right_text) {
            (Ok(left_text), Ok(right_text)) => (left_text, right_text),
            _ => unreachable!("text read failures handled above"),
        };
        if matches!(left_text, ComparableTextResult::NotText)
            || matches!(right_text, ComparableTextResult::NotText)
        {
            return Ok(ComparisonContent::PreviewTargets);
        }
        let mut restricted_ids = Vec::new();
        let mut limit_reason = ComparisonLimitReason::InvalidContent;
        for (document_id, text) in [(&left.id, &left_text), (&right.id, &right_text)] {
            if let ComparableTextResult::Limited(reason) = text {
                restricted_ids.push(document_id.clone());
                if preview_limit(*reason) == ComparisonLimitReason::FileTooLarge {
                    limit_reason = ComparisonLimitReason::FileTooLarge;
                }
            }
        }
        if !restricted_ids.is_empty() {
            return Ok(limited_for(limit_reason, restricted_ids));
        }
        let (left_text, right_text) = match (left_text, right_text) {
            (ComparableTextResult::Text(left_text), ComparableTextResult::Text(right_text)) => {
                (left_text, right_text)
            }
            _ => unreachable!("non-text and limited results handled above"),
        };
        if left_text.lines().count() + right_text.lines().count() > MAX_COMPARISON_LINES {
            return Ok(limited_pair(
                ComparisonLimitReason::TooManyLines,
                left,
                right,
            ));
        }
        Ok(ComparisonContent::TextDiff {
            fragments: line_diff(&left.id, &right.id, &left_text, &right_text),
        })
    }

    pub fn close_session(&self, session_id: &str) -> Result<(), DomainError> {
        let removed = self
            .active_sessions
            .lock()
            .map_err(|_| lock_error())?
            .remove(session_id);
        if removed.is_none() {
            return Err(DomainError {
                code: ErrorCode::InvalidInput,
                message: "比较会话已失效。".into(),
                field: Some(session_id.into()),
            });
        }
        Ok(())
    }

    pub fn active_session_count(&self) -> Result<usize, DomainError> {
        Ok(self.active_sessions.lock().map_err(|_| lock_error())?.len())
    }

    pub fn shutdown(&self) -> Result<(), DomainError> {
        self.active_sessions
            .lock()
            .map_err(|_| lock_error())?
            .clear();
        Ok(())
    }
}

fn is_comparable_extension(extension: &str) -> bool {
    matches!(
        extension,
        "txt" | "md" | "markdown" | "csv" | "json" | "xml" | "yaml" | "yml" | "toml" | "eml"
    )
}

fn line_diff(
    left_document_id: &str,
    right_document_id: &str,
    left: &str,
    right: &str,
) -> Vec<ComparisonDiffFragment> {
    let reversed = left_document_id > right_document_id;
    let (canonical_left, canonical_right) = if reversed {
        (right, left)
    } else {
        (left, right)
    };
    let diff = TextDiff::from_lines(canonical_left, canonical_right);
    let mut fragments = Vec::<ComparisonDiffFragment>::new();
    for change in diff.iter_all_changes() {
        let mut kind = match change.tag() {
            ChangeTag::Equal => ComparisonDiffKind::Unchanged,
            ChangeTag::Delete => ComparisonDiffKind::Removed,
            ChangeTag::Insert => ComparisonDiffKind::Added,
        };
        if reversed {
            kind = reverse_kind(kind);
        }
        if let Some(fragment) = fragments
            .last_mut()
            .filter(|fragment| fragment.kind == kind)
        {
            fragment.lines.push(change.value().to_owned());
        } else {
            fragments.push(ComparisonDiffFragment {
                kind,
                lines: vec![change.value().to_owned()],
            });
        }
    }
    fragments
}

fn reverse_kind(kind: ComparisonDiffKind) -> ComparisonDiffKind {
    match kind {
        ComparisonDiffKind::Added => ComparisonDiffKind::Removed,
        ComparisonDiffKind::Removed => ComparisonDiffKind::Added,
        ComparisonDiffKind::Unchanged => ComparisonDiffKind::Unchanged,
    }
}

fn comparison_metadata(record: &DocumentRecord) -> ComparisonDocumentMetadata {
    ComparisonDocumentMetadata {
        document_id: record.id.clone(),
        file_name: record.file_name.clone(),
        absolute_path: record.absolute_path.clone(),
        extension: record.extension.to_ascii_lowercase(),
        size_bytes: record.size_bytes.max(0) as u64,
        created_at: record.created_at.clone(),
        modified_at: record.modified_at.clone(),
        version_label: record.version_label.clone(),
        availability: match record.availability.as_str() {
            "missing" => DocumentAvailability::Missing,
            "inaccessible" => DocumentAvailability::Inaccessible,
            _ => DocumentAvailability::Available,
        },
    }
}

fn metadata_differences(
    left: &ComparisonDocumentMetadata,
    right: &ComparisonDocumentMetadata,
) -> Vec<ComparisonMetadataField> {
    let mut differences = Vec::new();
    if left.file_name != right.file_name {
        differences.push(ComparisonMetadataField::FileName);
    }
    if left.absolute_path != right.absolute_path {
        differences.push(ComparisonMetadataField::AbsolutePath);
    }
    if left.size_bytes != right.size_bytes {
        differences.push(ComparisonMetadataField::SizeBytes);
    }
    if left.created_at != right.created_at {
        differences.push(ComparisonMetadataField::CreatedAt);
    }
    if left.modified_at != right.modified_at {
        differences.push(ComparisonMetadataField::ModifiedAt);
    }
    if left.version_label != right.version_label {
        differences.push(ComparisonMetadataField::VersionLabel);
    }
    if left.availability != right.availability {
        differences.push(ComparisonMetadataField::Availability);
    }
    differences
}

fn limited_pair(
    reason: ComparisonLimitReason,
    left: &DocumentRecord,
    right: &DocumentRecord,
) -> ComparisonContent {
    limited_for(reason, vec![left.id.clone(), right.id.clone()])
}

fn limited_for(
    reason: ComparisonLimitReason,
    mut restricted_document_ids: Vec<String>,
) -> ComparisonContent {
    restricted_document_ids.sort();
    restricted_document_ids.dedup();
    ComparisonContent::Limited {
        reason,
        restricted_document_ids,
    }
}

fn preview_limit(reason: PreviewLimitReason) -> ComparisonLimitReason {
    match reason {
        PreviewLimitReason::FileTooLarge => ComparisonLimitReason::FileTooLarge,
        PreviewLimitReason::InvalidContent | PreviewLimitReason::UnsupportedFormat => {
            ComparisonLimitReason::InvalidContent
        }
    }
}

fn file_size(path: &std::path::Path, document_id: &str) -> Result<u64, DomainError> {
    path.metadata()
        .map(|metadata| metadata.len())
        .map_err(|_| DomainError {
            code: ErrorCode::FileSystemError,
            message: "无法读取用于比较的文档。".into(),
            field: Some(document_id.into()),
        })
}

fn invalid_pair(message: &str) -> DomainError {
    DomainError {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        field: Some("documentIds".into()),
    }
}

fn document_not_found(document_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::DocumentNotFound,
        message: "选中的文档在本地索引中不存在。".into(),
        field: Some(document_id.into()),
    }
}

fn lock_error() -> DomainError {
    DomainError {
        code: ErrorCode::InternalError,
        message: "比较服务暂时不可用。".into(),
        field: None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::repositories::{
        IndexSourceRecord, IndexSourceRepository, TopicRecord, TopicRepository,
    };

    struct Fixture {
        _directory: TempDir,
        database: Arc<Database>,
        service: Arc<ComparisonService>,
        source_path: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let source_path = directory.path().join("source");
            std::fs::create_dir(&source_path).unwrap();
            let database = Arc::new(Database::open_in_memory().unwrap());
            IndexSourceRepository::new(&database)
                .upsert(&IndexSourceRecord {
                    id: "source-a".into(),
                    path: source_path.to_string_lossy().into_owned(),
                    display_name: "Source".into(),
                    enabled: true,
                    status: "ready".into(),
                    added_at: "2026-07-24T08:00:00Z".into(),
                    last_scan_at: None,
                    last_success_at: None,
                })
                .unwrap();
            for topic_id in ["topic-a", "topic-b"] {
                TopicRepository::new(&database)
                    .upsert(&TopicRecord {
                        id: topic_id.into(),
                        canonical_name: topic_id.into(),
                        display_name: topic_id.into(),
                        display_name_manual: false,
                        grouping_confidence: "high".into(),
                        newest_created_document_id: None,
                        recently_modified_document_id: None,
                        created_at: "2026-07-24T08:00:00Z".into(),
                        updated_at: "2026-07-24T08:00:00Z".into(),
                    })
                    .unwrap();
            }
            let service = ComparisonService::new(database.clone());
            Self {
                _directory: directory,
                database,
                service,
                source_path,
            }
        }

        fn add_document(
            &self,
            id: &str,
            topic_id: &str,
            extension: &str,
            content: Option<&[u8]>,
            availability: &str,
        ) {
            let file_name = format!("{id}.{extension}");
            let path = self.source_path.join(&file_name);
            if let Some(content) = content {
                std::fs::write(&path, content).unwrap();
            }
            DocumentRepository::new(&self.database)
                .upsert_batch(&[DocumentRecord {
                    id: id.into(),
                    source_id: "source-a".into(),
                    topic_id: topic_id.into(),
                    absolute_path: path.to_string_lossy().into_owned(),
                    file_identity: None,
                    file_name,
                    normalized_name: "document".into(),
                    extension: extension.into(),
                    version_label: Some(id.into()),
                    version_sort_key: Some(id.into()),
                    size_bytes: content.map_or(0, |value| value.len()) as i64,
                    created_at: Some("2026-07-24T08:00:00Z".into()),
                    modified_at: Some(format!("2026-07-24T08:00:0{}Z", id.len())),
                    availability: availability.into(),
                    manual_topic: false,
                    indexed_at: "scan-a".into(),
                }])
                .unwrap();
        }
    }

    fn fragments(session: &ComparisonSession) -> &[ComparisonDiffFragment] {
        match &session.content {
            ComparisonContent::TextDiff { fragments } => fragments,
            content => panic!("expected text diff, got {content:?}"),
        }
    }

    #[test]
    fn compares_same_topic_text_and_all_required_metadata() {
        let fixture = Fixture::new();
        fixture.add_document(
            "document-a",
            "topic-a",
            "txt",
            Some(b"same\nold\n"),
            "available",
        );
        fixture.add_document(
            "document-bb",
            "topic-a",
            "txt",
            Some(b"same\nnewer\n"),
            "available",
        );

        let session = fixture
            .service
            .create_session("document-a", "document-bb")
            .unwrap();

        assert_eq!(session.left.document_id, "document-a");
        assert_eq!(session.right.document_id, "document-bb");
        assert_eq!(session.left.version_label.as_deref(), Some("document-a"));
        assert_eq!(
            session.metadata_differences,
            vec![
                ComparisonMetadataField::FileName,
                ComparisonMetadataField::AbsolutePath,
                ComparisonMetadataField::SizeBytes,
                ComparisonMetadataField::ModifiedAt,
                ComparisonMetadataField::VersionLabel,
            ]
        );
        assert_eq!(
            fragments(&session)
                .iter()
                .map(|fragment| fragment.kind)
                .collect::<Vec<_>>(),
            vec![
                ComparisonDiffKind::Unchanged,
                ComparisonDiffKind::Removed,
                ComparisonDiffKind::Added,
            ]
        );
    }

    #[test]
    fn swapping_versions_swaps_metadata_and_reverses_diff_kinds() {
        let fixture = Fixture::new();
        fixture.add_document(
            "document-a",
            "topic-a",
            "md",
            Some(b"same\nold\n"),
            "available",
        );
        fixture.add_document(
            "document-b",
            "topic-a",
            "md",
            Some(b"same\nnew\n"),
            "available",
        );
        let forward = fixture
            .service
            .create_session("document-a", "document-b")
            .unwrap();
        let reverse = fixture
            .service
            .create_session("document-b", "document-a")
            .unwrap();

        assert_eq!(forward.left, reverse.right);
        assert_eq!(forward.right, reverse.left);
        assert_eq!(forward.metadata_differences, reverse.metadata_differences);
        let expected = fragments(&forward)
            .iter()
            .map(|fragment| ComparisonDiffFragment {
                kind: reverse_kind(fragment.kind),
                lines: fragment.lines.clone(),
            })
            .collect::<Vec<_>>();
        assert_eq!(fragments(&reverse), expected);
    }

    #[test]
    fn rejects_duplicate_missing_and_cross_topic_documents() {
        let fixture = Fixture::new();
        fixture.add_document("document-a", "topic-a", "txt", Some(b"a"), "available");
        fixture.add_document("document-b", "topic-b", "txt", Some(b"b"), "available");

        assert_eq!(
            fixture
                .service
                .create_session("document-a", "document-a")
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            fixture
                .service
                .create_session("document-a", "unknown")
                .unwrap_err()
                .code,
            ErrorCode::DocumentNotFound
        );
        assert_eq!(
            fixture
                .service
                .create_session("document-a", "document-b")
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn returns_preview_targets_when_either_format_is_non_text() {
        let fixture = Fixture::new();
        fixture.add_document("document-a", "topic-a", "txt", Some(b"text"), "available");
        fixture.add_document("document-b", "topic-a", "pdf", Some(b"%PDF"), "available");

        let session = fixture
            .service
            .create_session("document-a", "document-b")
            .unwrap();
        assert_eq!(session.content, ComparisonContent::PreviewTargets);
    }

    #[test]
    fn preserves_metadata_when_a_document_is_unavailable_or_invalid() {
        let fixture = Fixture::new();
        fixture.add_document(
            "document-a",
            "topic-a",
            "xml",
            Some(b"<valid />"),
            "available",
        );
        fixture.add_document("document-b", "topic-a", "xml", None, "missing");
        let unavailable = fixture
            .service
            .create_session("document-a", "document-b")
            .unwrap();
        assert_eq!(
            unavailable.right.availability,
            DocumentAvailability::Missing
        );
        assert_eq!(
            unavailable.content,
            ComparisonContent::Limited {
                reason: ComparisonLimitReason::DocumentUnavailable,
                restricted_document_ids: vec!["document-b".into()],
            }
        );

        fixture.add_document(
            "document-c",
            "topic-a",
            "xml",
            Some(b"<broken>"),
            "available",
        );
        let invalid = fixture
            .service
            .create_session("document-a", "document-c")
            .unwrap();
        assert_eq!(
            invalid.content,
            ComparisonContent::Limited {
                reason: ComparisonLimitReason::InvalidContent,
                restricted_document_ids: vec!["document-c".into()],
            }
        );
    }

    #[test]
    fn supports_the_required_text_extensions_and_releases_sessions() {
        for extension in [
            "txt", "md", "markdown", "csv", "json", "xml", "yaml", "yml", "toml", "eml",
        ] {
            assert!(is_comparable_extension(extension));
        }
        assert!(!is_comparable_extension("pdf"));

        let fixture = Fixture::new();
        fixture.add_document("document-a", "topic-a", "txt", Some(b"a"), "available");
        fixture.add_document("document-b", "topic-a", "txt", Some(b"b"), "available");
        let first = fixture
            .service
            .create_session("document-a", "document-b")
            .unwrap();
        let second = fixture
            .service
            .create_session("document-b", "document-a")
            .unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(fixture.service.active_session_count().unwrap(), 2);
        fixture.service.close_session(&first.id).unwrap();
        assert_eq!(fixture.service.active_session_count().unwrap(), 1);
        fixture.service.close_session(&second.id).unwrap();
        assert_eq!(fixture.service.active_session_count().unwrap(), 0);
        fixture.service.shutdown().unwrap();
        fixture.service.shutdown().unwrap();
    }

    #[test]
    fn reports_both_limited_documents_independently_of_display_order() {
        let fixture = Fixture::new();
        fixture.add_document(
            "document-a",
            "topic-a",
            "xml",
            Some(b"<broken-a>"),
            "available",
        );
        fixture.add_document(
            "document-b",
            "topic-a",
            "xml",
            Some(b"<broken-b>"),
            "available",
        );

        let forward = fixture
            .service
            .create_session("document-a", "document-b")
            .unwrap();
        let reverse = fixture
            .service
            .create_session("document-b", "document-a")
            .unwrap();
        let expected = ComparisonContent::Limited {
            reason: ComparisonLimitReason::InvalidContent,
            restricted_document_ids: vec!["document-a".into(), "document-b".into()],
        };
        assert_eq!(forward.content, expected);
        assert_eq!(reverse.content, expected);
    }

    #[test]
    fn bounds_sessions_that_are_never_closed_by_the_renderer() {
        let fixture = Fixture::new();
        fixture.add_document("document-a", "topic-a", "txt", Some(b"first"), "available");
        fixture.add_document("document-b", "topic-a", "txt", Some(b"second"), "available");

        for _ in 0..MAX_ACTIVE_COMPARISON_SESSIONS + 2 {
            fixture
                .service
                .create_session("document-a", "document-b")
                .unwrap();
        }
        assert_eq!(
            fixture.service.active_session_count().unwrap(),
            MAX_ACTIVE_COMPARISON_SESSIONS
        );
    }
}
