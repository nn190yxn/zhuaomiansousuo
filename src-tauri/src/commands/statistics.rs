use std::sync::Arc;

use tauri::State;

use crate::{
    domain::{error::CommandResult, models::IndexStatistics},
    services::{ScanCoordinator, StatisticsService},
};

use super::indexing::result;

#[tauri::command]
pub fn get_index_statistics(
    coordinator: State<'_, Arc<ScanCoordinator>>,
) -> CommandResult<IndexStatistics> {
    result(
        StatisticsService::new(coordinator.database()).get(),
        coordinator.database(),
    )
}
