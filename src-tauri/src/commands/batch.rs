use std::sync::Arc;

use tauri::State;

use crate::{
    domain::{
        error::CommandResult,
        models::{BatchOperationResult, ExportResult},
    },
    services::{BatchFileService, ScanCoordinator},
};

use super::indexing::result;

#[tauri::command]
pub fn batch_copy_paths(
    document_ids: Vec<String>,
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<BatchOperationResult> {
    result(
        Ok(BatchFileService::new(coordinator.database()).batch_copy_paths(&document_ids)),
        coordinator.database(),
    )
}

#[tauri::command]
pub fn batch_reveal_documents(
    document_ids: Vec<String>,
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<BatchOperationResult> {
    result(
        Ok(BatchFileService::new(coordinator.database()).batch_reveal_documents(&document_ids)),
        coordinator.database(),
    )
}

#[tauri::command]
pub fn export_document_metadata(
    document_ids: Vec<String>,
    target_path: String,
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<ExportResult> {
    result(
        BatchFileService::new(coordinator.database())
            .export_document_metadata(&document_ids, &target_path),
        coordinator.database(),
    )
}
