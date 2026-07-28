use std::{collections::HashSet, path::Path};

use crate::{
    database::Database,
    domain::{
        error::{DomainError, ErrorCode},
        models::{
            BatchOperationFailure, BatchOperationResult, BatchOperationSuccess, ExportResult,
        },
    },
    repositories::{DocumentRepository, TopicRepository},
};

use super::{atomic_file::atomic_write, ShellAdapter, ShellService, SystemShellAdapter};

const CSV_HEADER: [&str; 8] = [
    "文件名",
    "主题名",
    "完整路径",
    "扩展名",
    "大小",
    "创建时间",
    "修改时间",
    "可用状态",
];

pub struct BatchFileService<'a, A = SystemShellAdapter> {
    database: &'a Database,
    shell: ShellService<'a, A>,
}

impl<'a> BatchFileService<'a, SystemShellAdapter> {
    pub fn new(database: &'a Database) -> Self {
        Self {
            database,
            shell: ShellService::new(database),
        }
    }
}

impl<'a, A: ShellAdapter> BatchFileService<'a, A> {
    pub fn with_adapter(database: &'a Database, adapter: A) -> Self {
        Self {
            database,
            shell: ShellService::with_adapter(database, adapter),
        }
    }

    pub fn batch_copy_paths(&self, document_ids: &[String]) -> BatchOperationResult {
        self.batch_paths(document_ids, |shell, document_id| {
            shell.validated_document_path(document_id)
        })
    }

    pub fn batch_reveal_documents(&self, document_ids: &[String]) -> BatchOperationResult {
        self.batch_paths(document_ids, |shell, document_id| {
            shell.reveal_document_path(document_id)
        })
    }

    pub fn export_document_metadata(
        &self,
        document_ids: &[String],
        target_path: &str,
    ) -> Result<ExportResult, DomainError> {
        let target = Path::new(target_path);
        if target_path.trim().is_empty() || target.file_name().is_none() {
            return Err(invalid_target_path());
        }

        let document_repository = DocumentRepository::new(self.database);
        let topic_repository = TopicRepository::new(self.database);
        let document_ids = unique_document_ids(document_ids);
        let mut csv = Vec::new();
        csv.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        append_csv_row(&mut csv, CSV_HEADER.iter().copied());

        for document_id in &document_ids {
            let document = document_repository
                .get(document_id)?
                .ok_or_else(|| document_not_found(document_id))?;
            let topic = topic_repository
                .get(&document.topic_id)?
                .ok_or_else(|| topic_not_found(&document.topic_id))?;
            let size = document.size_bytes.to_string();
            append_csv_row(
                &mut csv,
                [
                    document.file_name.as_str(),
                    topic.display_name.as_str(),
                    document.absolute_path.as_str(),
                    document.extension.as_str(),
                    size.as_str(),
                    document.created_at.as_deref().unwrap_or(""),
                    document.modified_at.as_deref().unwrap_or(""),
                    document.availability.as_str(),
                ],
            );
        }

        atomic_write(target, &csv).map_err(|_| export_file_error())?;
        Ok(ExportResult {
            exported_count: document_ids.len(),
            path: target_path.into(),
        })
    }

    fn batch_paths(
        &self,
        document_ids: &[String],
        operation: impl Fn(&ShellService<'a, A>, &str) -> Result<std::path::PathBuf, DomainError>,
    ) -> BatchOperationResult {
        let mut successes = Vec::new();
        let mut failures = Vec::new();
        for document_id in unique_document_ids(document_ids) {
            match operation(&self.shell, &document_id) {
                Ok(path) => successes.push(BatchOperationSuccess {
                    document_id,
                    path: path.to_string_lossy().into_owned(),
                }),
                Err(error) => failures.push(BatchOperationFailure {
                    document_id,
                    error_code: error.code,
                }),
            }
        }
        BatchOperationResult {
            successes,
            failures,
        }
    }
}

fn unique_document_ids(document_ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    document_ids
        .iter()
        .filter(|document_id| seen.insert(document_id.as_str()))
        .cloned()
        .collect()
}

fn append_csv_row<'a>(output: &mut Vec<u8>, fields: impl IntoIterator<Item = &'a str>) {
    for (index, field) in fields.into_iter().enumerate() {
        if index > 0 {
            output.push(b',');
        }
        append_csv_field(output, field);
    }
    output.extend_from_slice(b"\r\n");
}

fn append_csv_field(output: &mut Vec<u8>, field: &str) {
    if field.contains(',') || field.contains('"') || field.contains('\r') || field.contains('\n') {
        output.push(b'"');
        for byte in field.bytes() {
            if byte == b'"' {
                output.push(b'"');
            }
            output.push(byte);
        }
        output.push(b'"');
    } else {
        output.extend_from_slice(field.as_bytes());
    }
}

fn document_not_found(document_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::DocumentNotFound,
        message: "选中的文档在本地索引中不存在。".into(),
        field: Some(document_id.into()),
    }
}

fn topic_not_found(topic_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::TopicNotFound,
        message: "选中文档所属的主题不存在。".into(),
        field: Some(topic_id.into()),
    }
}

fn invalid_target_path() -> DomainError {
    DomainError {
        code: ErrorCode::InvalidInput,
        message: "CSV 导出路径无效。".into(),
        field: Some("targetPath".into()),
    }
}

fn export_file_error() -> DomainError {
    DomainError {
        code: ErrorCode::FileSystemError,
        message: "CSV 元数据文件写入失败。".into(),
        field: Some("targetPath".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io, sync::Arc};

    use tempfile::TempDir;

    use super::*;
    use crate::repositories::{
        DocumentRecord, IndexSourceRecord, IndexSourceRepository, TopicRecord,
    };

    #[derive(Clone)]
    struct SelectiveAdapter {
        revealed: Arc<std::sync::Mutex<Vec<String>>>,
        failing_name: String,
    }

    impl ShellAdapter for SelectiveAdapter {
        fn open_document(&self, _path: &Path) -> io::Result<()> {
            Ok(())
        }

        fn reveal_document(&self, path: &Path) -> io::Result<()> {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            self.revealed.lock().unwrap().push(name.clone());
            if name == self.failing_name {
                Err(io::Error::other("reveal failed"))
            } else {
                Ok(())
            }
        }
    }

    fn fixture() -> (TempDir, Database) {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("source");
        fs::create_dir(&source_path).unwrap();
        let database = Database::open_in_memory().unwrap();
        IndexSourceRepository::new(&database)
            .upsert(&IndexSourceRecord {
                id: "source-a".into(),
                path: source_path.to_string_lossy().into_owned(),
                display_name: "Source".into(),
                enabled: true,
                status: "ready".into(),
                added_at: "2026-07-28T08:00:00Z".into(),
                last_scan_at: None,
                last_success_at: None,
            })
            .unwrap();
        TopicRepository::new(&database)
            .upsert(&TopicRecord {
                id: "topic-a".into(),
                canonical_name: "topic".into(),
                display_name: "主题,\"甲\"\r\n续".into(),
                display_name_manual: false,
                grouping_confidence: "high".into(),
                newest_created_document_id: None,
                recently_modified_document_id: None,
                created_at: "2026-07-28T08:00:00Z".into(),
                updated_at: "2026-07-28T08:00:00Z".into(),
            })
            .unwrap();
        (directory, database)
    }

    fn insert_document(
        database: &Database,
        directory: &TempDir,
        id: &str,
        file_name: &str,
        availability: &str,
        create_file: bool,
    ) -> String {
        let path = directory.path().join("source").join(file_name);
        if create_file {
            fs::write(&path, b"test").unwrap();
        }
        DocumentRepository::new(database)
            .upsert_batch(&[DocumentRecord {
                id: id.into(),
                source_id: "source-a".into(),
                topic_id: "topic-a".into(),
                absolute_path: path.to_string_lossy().into_owned(),
                file_identity: None,
                file_name: file_name.into(),
                normalized_name: file_name.into(),
                extension: "csv".into(),
                version_label: None,
                version_sort_key: None,
                size_bytes: 4,
                created_at: Some("2026-07-20T01:02:03Z".into()),
                modified_at: Some("2026-07-28T04:05:06Z".into()),
                availability: availability.into(),
                manual_topic: false,
                indexed_at: "scan-a".into(),
            }])
            .unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn batch_operations_deduplicate_and_isolate_each_failure() {
        let (directory, database) = fixture();
        insert_document(&database, &directory, "ok", "ok.csv", "available", true);
        insert_document(
            &database,
            &directory,
            "shell-failure",
            "fail.csv",
            "available",
            true,
        );
        insert_document(
            &database,
            &directory,
            "missing",
            "missing.csv",
            "missing",
            false,
        );
        let revealed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let service = BatchFileService::with_adapter(
            &database,
            SelectiveAdapter {
                revealed: revealed.clone(),
                failing_name: "fail.csv".into(),
            },
        );

        let copied = service.batch_copy_paths(&["ok".into(), "missing".into(), "ok".into()]);
        assert_eq!(copied.successes.len(), 1);
        assert_eq!(copied.successes[0].document_id, "ok");
        assert!(Path::new(&copied.successes[0].path).is_absolute());
        assert_eq!(copied.failures.len(), 1);
        assert_eq!(copied.failures[0].document_id, "missing");
        assert_eq!(copied.failures[0].error_code, ErrorCode::FileSystemError);

        let result = service.batch_reveal_documents(&[
            "ok".into(),
            "shell-failure".into(),
            "missing".into(),
            "unknown".into(),
            "ok".into(),
        ]);

        assert_eq!(result.successes.len(), 1);
        assert_eq!(result.successes[0].document_id, "ok");
        assert_eq!(
            result
                .failures
                .iter()
                .map(|failure| (failure.document_id.as_str(), failure.error_code))
                .collect::<Vec<_>>(),
            [
                ("shell-failure", ErrorCode::FileSystemError),
                ("missing", ErrorCode::FileSystemError),
                ("unknown", ErrorCode::DocumentNotFound),
            ]
        );
        assert_eq!(*revealed.lock().unwrap(), ["ok.csv", "fail.csv"]);
    }

    #[test]
    fn export_uses_bom_crlf_rfc4180_and_database_availability() {
        let (directory, database) = fixture();
        let path = insert_document(
            &database,
            &directory,
            "missing",
            "计划,\"甲\".csv",
            "missing",
            false,
        );
        let inaccessible_path = insert_document(
            &database,
            &directory,
            "inaccessible",
            "无权限.csv",
            "inaccessible",
            false,
        );
        let target = directory.path().join("metadata.csv");
        fs::write(&target, b"existing target").unwrap();

        let result = BatchFileService::new(&database)
            .export_document_metadata(
                &["missing".into(), "inaccessible".into(), "missing".into()],
                &target.to_string_lossy(),
            )
            .unwrap();

        let escaped_path = path.replace('"', "\"\"");
        let expected = format!(
            "\u{feff}文件名,主题名,完整路径,扩展名,大小,创建时间,修改时间,可用状态\r\n\
             \"计划,\"\"甲\"\".csv\",\"主题,\"\"甲\"\"\r\n续\",\"{escaped_path}\",csv,4,2026-07-20T01:02:03Z,2026-07-28T04:05:06Z,missing\r\n\
             无权限.csv,\"主题,\"\"甲\"\"\r\n续\",{inaccessible_path},csv,4,2026-07-20T01:02:03Z,2026-07-28T04:05:06Z,inaccessible\r\n"
        );
        assert_eq!(fs::read(&target).unwrap(), expected.as_bytes());
        assert_eq!(result.exported_count, 2);
        assert_eq!(result.path, target.to_string_lossy());
    }
}
