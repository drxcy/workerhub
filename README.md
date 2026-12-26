# WorkerHub

[![CI](https://github.com/drxcy/workerhub/actions/workflows/ci.yml/badge.svg)](https://github.com/drxcy/workerhub/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/rust-stable-orange)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

A booking backend for **daily-wage workers**: electricians, painters, gardeners and labourers, booked by time and rate and matched to a nearby available worker, in the spirit of Rapido or Urban Company.

This is a learning project with a serious goal: to build a backend the way a senior engineer would, with a correct, scalable core that stays intact as the system grows, rather than a set of CRUD endpoints.

> **Status:** early development. The domain core and its tests exist. The matching engine, persistence and API are planned.

## What makes it more than CRUD

- **A booking state machine** that cannot reach an invalid state, with every illegal transition rejected.
- **Offer, accept, reject and expire flow** with a time limit, so a job can move on to the next worker.
- **Real-time matching and dispatch** (planned): spatial index, ranking, and an offer cascade.
- **Concurrency safety** (planned): no double booking, idempotent requests, safe retries.
- **A reliable money ledger** (planned): commissions, refunds and payouts.
- **Production engineering** (planned): events, observability, load testing and a simulator.

## Architecture

A **modular monolith** with a pure domain core (hexagonal architecture). Dependencies point inward only:

```
api  ->  application  ->  domain
              ^
        adapters (Postgres, ...)
```

The `domain` crate has no I/O. It never touches a database, a network or the system clock, and time is passed in as data. That keeps the core deterministic and fast to test.

```
crates/
├── domain/              # entities, state machine, rules (pure Rust)
├── matching/            # planned: spatial index + ranking
├── application/         # planned: use cases + ports
├── adapters_postgres/   # planned: persistence with sqlx
├── api/                 # planned: HTTP layer with axum
└── simulator/           # planned: fake workers and customers for load tests
```

See [`docs/adr/0001-modular-monolith.md`](docs/adr/0001-modular-monolith.md) for why.

## Booking lifecycle

```
Requested -> Offered -> Accepted -> EnRoute -> InProgress -> Completed
    ^           |
    +-----------+    Reject / Expire (the worker is remembered and not offered again)

Cancel is allowed before work starts.  Completed and Cancelled are terminal.
```

An offer is live for 60 seconds. Accept and reject are only valid until the deadline, and expire is only valid after it. The full transition table and the list of invariants are in [`docs/PROJECT_GUIDE.md`](docs/PROJECT_GUIDE.md).

## Getting started

**Requirements:** Rust (stable) with `rustfmt` and `clippy`. On Windows, use WSL (Ubuntu).

```bash
git clone https://github.com/drxcy/workerhub.git
cd workerhub

cargo test --workspace
```

Before pushing, run the same three checks CI runs:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Testing

- **Unit tests** cover each transition rule, including the exact deadline boundary.
- **Property tests** (`crates/domain/tests/booking_props.rs`) generate random sequences of events and check the invariants after every step, for example that terminal states never change, a declined worker is never re-offered, and an expired offer is never accepted.

## Roadmap

- [x] Workspace, CI, design doc and first ADR
- [x] Booking state machine with unit and property tests
- [x] Reject and expire transitions with offer time limit
- [ ] `Worker` model with the no-overlapping-bookings rule
- [ ] Application layer (ports and use cases)
- [ ] PostgreSQL adapter and migrations
- [ ] HTTP API with idempotency keys
- [ ] Spatial index and matching engine
- [ ] Simulator, load tests and observability
- [ ] Money ledger

## Documentation

- [`docs/PROJECT_GUIDE.md`](docs/PROJECT_GUIDE.md): how the project works, all commands, and a troubleshooting log
- [`docs/design.md`](docs/design.md): v1 scope and invariants
- [`docs/adr/`](docs/adr/): architecture decision records

## Contributing workflow

Every change goes through a branch and a pull request with green CI:

```bash
git switch -c feat/short-name
# make changes, run the three checks above
git push -u origin feat/short-name
gh pr create --base main
```

Commit messages follow `type(scope): summary`, for example `feat(domain): add reject/expire transitions`.
