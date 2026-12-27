//ports.rs
use domain::booking::{Booking, TransitionError};
use domain::ids::{BookingId, WorkerId};
use domain::time::Timestamp;
use domain::worker::{Worker, WorkerError};
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreError {
    #[error("Resource not found")]
    NotFound,
    #[error("Resource conflict")]
    Conflict,
    #[error("Resource unavailable")]
    Unavailable,
}
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AppError {
    #[error(transparent)]
    WorkerError(#[from] WorkerError),
    #[error(transparent)]
    BookingError(#[from] TransitionError),
    #[error(transparent)]
    StoreError(#[from] StoreError),
}
/// Port for reading the current time, keeping use cases deterministic in tests.
pub trait Clock {
    fn now(&self) -> Timestamp;
}
/// Unit-of-work handle scoped to a single database transaction.
///`*_for_update` locks the record until the transaction ends.
/// Always acquire `worker_for_update` before `booking_for_update` to prevent
/// AB-BA deadlocks across concurrent use cases.
///
pub trait Tx {
    fn booking_for_update(&mut self, id: BookingId) -> Result<Booking, StoreError>;
    fn worker_for_update(&mut self, id: WorkerId) -> Result<Worker, StoreError>;
    fn save_booking(&mut self, booking: &Booking) -> Result<(), StoreError>;
    fn save_worker(&mut self, worker: &Worker) -> Result<(), StoreError>;
}
/// Transaction boundary port.
///
/// Because `transaction` is generic over `T`, `Store` is not object-safe (`dyn Store`).
/// Use cases accept it as a generic parameter `S: Store`.
pub trait Store {
    fn transaction<T>(
        &self,
        f: impl FnOnce(&mut dyn Tx) -> Result<T, AppError>,
    ) -> Result<T, AppError>;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domain_and_store_errors_convert_into_app_error() {
        let from_worker: AppError = WorkerError::Overlaps.into();
        let from_transition: AppError = TransitionError::Illegal.into();
        let from_store: AppError = StoreError::NotFound.into();

        assert!(matches!(from_worker, AppError::WorkerError(_)));
        assert!(matches!(from_transition, AppError::BookingError(_)));
        assert!(matches!(from_store, AppError::StoreError(_)));
        assert_eq!(from_store.to_string(), StoreError::NotFound.to_string());
    }
}
