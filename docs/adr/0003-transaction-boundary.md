# ADR-0003: Transaction boundary for use cases

## Status
Proposed (draft, to be reviewed and confirmed by the project owner)

## Date
2026-12-27

## Context

ADR-0002 puts the no-overlap rule in the `Worker` aggregate and says accepting a booking must happen in **one transaction with a lock on the worker**. The `accept_booking` use case changes two aggregates:

1. `Worker::reserve(booking, slot)` adds the slot to the worker's schedule.
2. `Booking::apply(Event::Accept { now })` moves the booking to `Accepted`.

Both changes must be saved together or not at all.

**What goes wrong without atomicity**
- If the worker is saved and the booking save fails, the worker's time is blocked for a booking that was never accepted.
- If the booking is saved and the worker save fails, the booking is `Accepted` but the slot is not reserved, so a second booking can double-book the worker.
- If two accepts for the same worker run concurrently and each loads the worker before the other saves, both reserve overlapping slots (a lost update).

**Constraints**
- The `application` crate must not depend on `sqlx`, `axum` or `tokio` (ADR-0001, dependency rule).
- Use cases must be testable with an in-memory fake and no database.
- The first version is synchronous. The PostgreSQL adapter will be async, so the port has to survive that migration.
- The domain stays pure. It never learns that a transaction exists.

## Options considered

### A. A purpose-built port method
A method such as `save_accepted(booking, worker)` on a repository port, atomic by contract.

- Strength: the simplest thing that works, with nothing for the caller to forget.
- Weakness: the port is shaped around one use case. Each new multi-aggregate use case (cancel and release, complete and release) needs another method, and the port grows without a general rule.

### B. Unit of Work
`store.begin()` returns a transaction object, and the caller calls `commit()` or `rollback()`.

- Strength: general, and maps directly onto a database transaction.
- Weakness: the caller can forget to commit or roll back, or leave a transaction open on an early return. The fake must also emulate this lifecycle.

### C. Closure transaction
`store.transaction(|tx| { ... })` runs the closure, commits if it returns `Ok`, and rolls back if it returns `Err` or panics.

- Strength: general, and the caller cannot forget to commit or roll back, because the store owns the lifecycle.
- Weakness: closures become awkward with async code, and the signature is less obvious than plain methods.

### D. Save one, then the other, with compensation
Save the booking, then the worker, and undo the first save if the second fails.

- Strength: needs no transaction support.
- Weakness: not atomic. A crash between the saves leaves inconsistent data, and concurrent accepts can still interleave. It contradicts ADR-0002.

## Decision (proposed)

Use **Option C, the closure transaction.**

The `application` crate defines two ports:

```rust
pub trait Store {
    fn transaction<T>(
        &self,
        f: impl FnOnce(&mut dyn Tx) -> Result<T, AppError>,
    ) -> Result<T, AppError>;
}

pub trait Tx {
    fn booking_for_update(&mut self, id: BookingId) -> Result<Booking, StoreError>;
    fn worker_for_update(&mut self, id: WorkerId) -> Result<Worker, StoreError>;
    fn save_booking(&mut self, booking: &Booking) -> Result<(), StoreError>;
    fn save_worker(&mut self, worker: &Worker) -> Result<(), StoreError>;
}
```

**The lock is part of the port contract.** Methods named `*_for_update` guarantee that the record stays locked until the transaction ends. The PostgreSQL adapter implements them with `SELECT ... FOR UPDATE`, and the in-memory fake serializes transactions.

**Lock order is fixed: worker first, then booking.** Every use case that touches both must follow it, so two transactions can never wait on each other.

**Errors:** `StoreError` (`NotFound`, `Conflict`, `Unavailable`) belongs to the port, and adapters map their own errors into it. `AppError` wraps `WorkerError`, `TransitionError` and `StoreError`, so the use case can use `?` throughout.

**Time:** the use case reads `Clock::now()` once, outside the transaction, and passes it into the domain event. The domain never reads the clock.

## Consequences

- Positive: the atomicity rule lives in one place, and any future multi-aggregate use case (cancel, complete) reuses it with no new port method.
- Positive: the in-memory fake can emulate rollback simply. It clones its state, runs the closure on the clone, and swaps the clone in only on `Ok`.
- Positive: the domain stays free of transaction concepts.
- Negative: when the PostgreSQL adapter arrives, the traits become async. `async fn` in traits is stable in current Rust, but closures that borrow the transaction across an await are awkward. We accept this and will revisit the exact signature then, which may supersede this ADR.
- Negative: `Store::transaction` is generic, so `Store` cannot be used as `dyn Store`. Use cases take it as a generic parameter, and the API layer chooses the concrete store at compile time.
- Negative: the lock order is a convention. It needs a test and a comment in the use case.

**Follow-up work**
- Implement `accept_booking` against these ports, with a fake `Store`.
- Write a **contract test suite**, a set of functions that take any `Store`: a failed accept leaves both records unchanged, forcing `save_booking` to fail after `save_worker` succeeded rolls the worker back, an overlapping accept returns the overlap error, and a second accept of an already accepted booking is rejected. Run it against the fake now and against PostgreSQL later, so the fake can never quietly disagree with the real adapter.
- Add the matching PostgreSQL exclusion constraint (ADR-0002) as a backstop when the adapter is built.

## Rejected options

- **A:** fine for one use case, but it grows a method per use case and gives no general rule for atomicity.
- **B:** equivalent power to C, but it leaves commit and rollback to the caller, which is exactly the kind of mistake we want the design to prevent.
- **D:** not atomic, and it contradicts ADR-0002.

## Open questions

1. Should `StoreError::Conflict` (for example a serialization failure) be retried automatically by the store, or surfaced to the caller?
2. How long may a transaction hold its locks? Should the port expose a timeout?
3. Once there are many use cases, does a shared `UseCase` trait help, or is a plain function per use case enough?
