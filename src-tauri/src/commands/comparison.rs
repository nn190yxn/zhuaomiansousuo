use std::sync::Arc;

use tauri::State;

use crate::{
    domain::{error::CommandResult, models::ComparisonSession},
    services::{ComparisonService, ScanCoordinator},
};

use super::indexing::result;

#[tauri::command]
pub fn create_comparison_session(
    left_document_id: String,
    right_document_id: String,
    comparison_service: State<'_, Arc<ComparisonService>>,
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<ComparisonSession> {
    result(
        comparison_service.create_session(&left_document_id, &right_document_id),
        coordinator.database(),
    )
}

#[tauri::command]
pub fn close_comparison_session(
    session_id: String,
    comparison_service: State<'_, Arc<ComparisonService>>,
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<()> {
    result(
        comparison_service.close_session(&session_id),
        coordinator.database(),
    )
}
