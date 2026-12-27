//ports.rs
use domain::booking::{Booking,TransitionError};
use domain::ids::{BookingId,WorkerId};
use domain::time::Timestamp;
use domain::worker::{Worker,WorkerError};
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
/// `save_*` methods must be called before the transaction ends to persist changes. 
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
