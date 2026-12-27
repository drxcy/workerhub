use domain::booking::Booking;
use domain::ids::{BookingId, WorkerId};
use domain::time::Timestamp;
use domain::worker::Worker;
/// MemoryStore holds a Mutex around a struct with two HashMaps, bookings keyed by BookingId and workers keyed by WorkerId.
/// transaction locks the mutex, clones the data, runs the closure on a MemoryTx that wraps the clone, and writes the clone back only if the closure returned Ok. Dropping the clone is the rollback.
/// MemoryTx implements Tx. The loads return StoreError::NotFound for a missing id.
/// Add a FixedClock(Timestamp) that implements Clock.
/// In-memory fakes of the application ports, for tests only.
///
/// No business rules live here. The fake only stores and loads, and emulates what
/// ADR-0003 promises: a transaction commits if the closure returns `Ok`, rolls back
/// if it returns `Err`, and runs one at a time (which stands in for the row locks).
use std::collections::HashMap;
use std::sync::Mutex;

use crate::ports::{AppError, Clock, Store, StoreError, Tx};

#[derive(Debug, Clone, Default)]
struct Data {
    bookings: HashMap<BookingId, Booking>,
    workers: HashMap<WorkerId, Worker>,
}

#[derive(Debug, Default)]
pub struct MemoryStore {
    data: Mutex<Data>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Test helper: put a booking straight into the store.
    pub fn insert_booking(&self, booking: Booking) {
        self.data
            .lock()
            .unwrap()
            .bookings
            .insert(booking.id, booking);
    }

    /// Test helper: put a worker straight into the store.
    pub fn insert_worker(&self, worker: Worker) {
        self.data
            .lock()
            .unwrap()
            .workers
            .insert(worker.id(), worker);
    }

    /// Test helper: read a booking back, outside any transaction.
    pub fn booking(&self, id: BookingId) -> Option<Booking> {
        self.data.lock().unwrap().bookings.get(&id).cloned()
    }

    /// Test helper: read a worker back, outside any transaction.
    pub fn worker(&self, id: WorkerId) -> Option<Worker> {
        self.data.lock().unwrap().workers.get(&id).cloned()
    }
}

/// A transaction works on its own copy of the data. The copy replaces the real data
/// only when the transaction commits. Dropping it is the rollback.
struct MemoryTx {
    data: Data,
}

impl Tx for MemoryTx {
    fn booking_for_update(&mut self, id: BookingId) -> Result<Booking, StoreError> {
        self.data
            .bookings
            .get(&id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    fn worker_for_update(&mut self, id: WorkerId) -> Result<Worker, StoreError> {
        self.data
            .workers
            .get(&id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    fn save_booking(&mut self, booking: &Booking) -> Result<(), StoreError> {
        self.data.bookings.insert(booking.id, booking.clone());
        Ok(())
    }

    fn save_worker(&mut self, worker: &Worker) -> Result<(), StoreError> {
        self.data.workers.insert(worker.id(), worker.clone());
        Ok(())
    }
}

impl Store for MemoryStore {
    fn transaction<T>(
        &self,
        f: impl FnOnce(&mut dyn Tx) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        // Holding the lock for the whole transaction means only one runs at a time,
        // which stands in for the `SELECT ... FOR UPDATE` locks of a real database.
        let mut guard = self.data.lock().map_err(|_| StoreError::Unavailable)?;
        let mut tx = MemoryTx {
            data: Data::clone(&guard),
        };
        // On `Err` we return here, the copy is dropped, and nothing was changed.
        let out = f(&mut tx)?;
        // On `Ok` we commit by swapping the copy in.
        *guard = tx.data;
        Ok(out)
    }
}

/// A clock that always returns the same time, so tests control "now".
#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub Timestamp);

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ids::CustomerId;
    use domain::time_slot::TimeSlot;
    use uuid::Uuid;

    fn worker_id(n: u128) -> WorkerId {
        WorkerId(Uuid::from_u128(n))
    }

    fn booking_id(n: u128) -> BookingId {
        BookingId(Uuid::from_u128(n))
    }

    fn slot() -> TimeSlot {
        TimeSlot::new(1000, 2000).unwrap()
    }

    fn new_worker(n: u128) -> Worker {
        Worker::new(worker_id(n))
    }

    fn new_booking(n: u128) -> Booking {
        Booking::new(booking_id(n), CustomerId(Uuid::from_u128(n)), slot())
    }

    #[test]
    fn committed_changes_are_visible_to_the_next_transaction() {
        let store = MemoryStore::new();
        let w = new_worker(1).reserve(booking_id(1), slot()).unwrap();

        store
            .transaction(|tx| {
                tx.save_worker(&w)?;
                Ok(())
            })
            .unwrap();

        let loaded = store
            .transaction(|tx| {
                let w = tx.worker_for_update(worker_id(1))?;
                Ok(w)
            })
            .unwrap();
        assert_eq!(loaded, w);
    }

    #[test]
    fn failed_transaction_rolls_back_a_new_record() {
        let store = MemoryStore::new();

        let result: Result<(), AppError> = store.transaction(|tx| {
            tx.save_worker(&new_worker(1))?;
            Err(StoreError::Conflict.into())
        });

        assert_eq!(result, Err(AppError::from(StoreError::Conflict)));
        assert_eq!(store.worker(worker_id(1)), None);
    }

    #[test]
    fn failed_transaction_restores_the_previous_value() {
        let store = MemoryStore::new();
        let before = new_worker(1);
        store.insert_worker(before.clone());

        let result: Result<(), AppError> = store.transaction(|tx| {
            let w = tx.worker_for_update(worker_id(1))?;
            let changed = w.reserve(booking_id(1), slot()).unwrap();
            tx.save_worker(&changed)?;
            Err(StoreError::Unavailable.into())
        });

        assert!(result.is_err());
        assert_eq!(store.worker(worker_id(1)), Some(before));
    }

    #[test]
    fn missing_records_are_not_found() {
        let store = MemoryStore::new();

        let booking: Result<(), AppError> = store.transaction(|tx| {
            tx.booking_for_update(booking_id(1))?;
            Ok(())
        });
        let worker: Result<(), AppError> = store.transaction(|tx| {
            tx.worker_for_update(worker_id(1))?;
            Ok(())
        });

        assert_eq!(booking, Err(AppError::from(StoreError::NotFound)));
        assert_eq!(worker, Err(AppError::from(StoreError::NotFound)));
    }

    #[test]
    fn a_transaction_sees_its_own_writes() {
        let store = MemoryStore::new();

        store
            .transaction(|tx| {
                let w = new_worker(1).reserve(booking_id(1), slot()).unwrap();
                tx.save_worker(&w)?;
                let loaded = tx.worker_for_update(worker_id(1))?;
                assert_eq!(loaded, w);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn seeded_records_can_be_loaded() {
        let store = MemoryStore::new();
        store.insert_booking(new_booking(1));

        let loaded = store
            .transaction(|tx| {
                let b = tx.booking_for_update(booking_id(1))?;
                Ok(b)
            })
            .unwrap();

        assert_eq!(loaded, new_booking(1));
        assert_eq!(store.booking(booking_id(1)), Some(new_booking(1)));
    }

    #[test]
    fn fixed_clock_returns_its_time() {
        assert_eq!(FixedClock(42).now(), 42);
    }
}
