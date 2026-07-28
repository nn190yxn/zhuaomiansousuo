use crate::{
    database::Database,
    domain::{error::DomainError, models::IndexStatistics},
    repositories::StatisticsRepository,
};

pub struct StatisticsService<'a> {
    database: &'a Database,
}

impl<'a> StatisticsService<'a> {
    pub fn new(database: &'a Database) -> Self {
        Self { database }
    }

    pub fn get(&self) -> Result<IndexStatistics, DomainError> {
        StatisticsRepository::new(self.database).get()
    }
}
