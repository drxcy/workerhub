# ADR-0002: Where the "no overlapping bookings" rule lives

## Status
- Proposed (draft, to be reviewed and confirmed by the project owner)
- Accepted for now (it can reviewed and redesign in future in comming days)

## Date
2026-12-26

## Context

Invariant 5 in `docs/design.md` says: **a worker never has two overlapping accepted bookings.**

A single `Booking` cannot enforce this, because it knows nothing about the worker's other bookings. Something else must own the rule. We also need to decide how it holds up under concurrency: two customers' bookings can be accepted for the same worker at nearly the same moment, and both checks can pass if they run side by side.

Two prerequisites are missing from the domain today:

1. **A booking has no scheduled time.** Overlap cannot be defined until each booking has a time slot. We add `TimeSlot { start, end }` with the invariant `start < end`, treated as a half-open interval `[start, end)`. Two slots overlap when `a.start < b.end && b.start < a.end`, so back-to-back jobs (one ends at 10:00, the next starts at 10:00) do not overlap.
2. **We must say which states hold the slot.** Only `Accepted`, `EnRoute` and `InProgress` do. `Offered` does not, `Completed` and `Cancelled` release it.

## Options considered

### A. A `Worker` aggregate owns its schedule
`Worker` holds the slots it has committed to, and exposes `reserve(booking_id, slot)` and `release(booking_id)`. `reserve` fails with `Overlaps` if the slot collides with an existing one.

- Pro: the invariant sits next to the data it protects and cannot be bypassed by calling the wrong function.
- Pro: pure, fast to test, and fits the existing style (a pure `apply`, errors as values, property tests).
- Con: accepting a booking now changes two aggregates (`Booking` becomes `Accepted`, `Worker` reserves the slot), so something must keep them consistent.

### B. A domain service checks a list of bookings
A function like `can_accept(existing: &[Booking], new: &Booking)` is called by the application layer, which loads the worker's bookings first.

- Pro: no second aggregate to model.
- Con: nothing stops a caller from skipping the check, so the invariant is enforced by convention rather than by the model.
- Con: it is easy to forget to load all the relevant bookings.

### C. Database constraint only
A PostgreSQL exclusion constraint on `(worker_id, time range)` with a GiST index rejects overlapping rows.

- Pro: the strongest guarantee under concurrency, because the database serializes conflicting writes.
- Con: the rule is invisible to the domain, so tests, simulation and matching cannot reason about it without a database, and the error surfaces late and in storage terms.

### D. Single-writer-per-worker (actor style)
All commands for one worker go through one serialized queue.

- Pro: no locking.
- Con: real infrastructure complexity for a v1 that does not need it. Worth revisiting if load tests show lock contention.

## Decision (proposed)

Combine A and C, in layers:

1. **Domain (A):** a `Worker` aggregate with a schedule of reserved slots. `Worker::reserve` enforces the no-overlap rule and `Worker::release` frees a slot. Both are pure functions that return a new `Worker` or an error.
2. **Application layer:** an `accept_booking` use case loads the `Worker` and the `Booking` in **one database transaction**, taking a row lock on the worker (`SELECT ... FOR UPDATE`). It then calls `worker.reserve(...)` followed by `booking.apply(Event::Accept { ... })`, and saves both. The same use case releases the slot on cancel and on completion.
3. **Database (C):** an exclusion constraint on active reservations as a **last line of defence**, so a bug in the layers above cannot corrupt data. A violation is mapped back to the domain's `Overlaps` error.

Offers do **not** reserve time. A worker may be offered overlapping jobs, and the conflict is resolved when they accept the first one. This keeps matching fast and avoids soft-hold bookkeeping in v1.

## Consequences

- Positive: the rule is testable in milliseconds with property tests, and still safe under concurrency.
- Positive: the aggregate boundary matches the consistency boundary (the worker's schedule).
- Negative: accepting a booking spans two aggregates, so the transaction and lock in the application layer are essential and must be tested.
- Negative: a stale offer can be accepted too late. The loser gets `Overlaps` and the matcher must offer the job to the next worker. The matching engine must handle this case.
- Follow-up work: add `TimeSlot` to `Booking`, add the `Worker` aggregate, add the `accept_booking` use case with ports (`WorkerRepo`, `BookingRepo`, and a transaction boundary), and add the database constraint with the Postgres adapter.

## Property tests to write

- For any sequence of `reserve` and `release` calls, no two reserved slots in a worker's schedule ever overlap.
- `reserve` of an overlapping slot fails and leaves the worker unchanged.
- A slot that touches another only at the boundary is accepted (half-open interval).
- After `release`, the same slot can be reserved again.
- `reserve` for a `booking_id` that already holds a slot is handled consistently (see open questions).

## Open questions

1. Should reserving the same `booking_id` twice be an **error** or an **idempotent no-op**? (Idempotent is friendlier to retries.)[for now 1. Reserving the same `booking_id` twice is an idempotent no-op (decided).]
2. Do we need a **travel-time buffer** between jobs? Not for v1, but the interval type should leave room for it.
3. What happens when a job **overruns** its slot? The v1 answer is that the slot stays as booked, and the overrun is a business problem handled outside the domain.
4. Should a worker be able to **block time** (lunch, a day off)? This would be the same mechanism with a reservation that has no booking.
```bash
git switch main && git pull
git switch -c docs/adr-0002
cp /mnt/c/Users/<YourWindowsUsername>/Downloads/0002-worker-schedule-and-overlap-rule.md docs/adr/
git add docs/adr
git commit -m "docs: add ADR-0002 worker schedule and overlap rule"
git push -u origin docs/adr-0002
gh pr create --base main --title "docs: ADR-0002 worker schedule" --body "Proposes where the no-overlap rule lives."

git add docs/adr
git commit -m "docs: accept ADR-0002 worker schedule and overlap rule"
git push -u origin docs/adr-0002
gh pr create --base main --title "docs: ADR-0002 worker schedule" --body "Accepted: Worker aggregate plus DB exclusion constraint."
gh pr checks --watch
gh pr merge --squash --delete-branch
git switch main && git pull
```