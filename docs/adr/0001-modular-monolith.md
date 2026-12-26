# ADR-0001: Modular monolith with a pure domain core

## Status
Accepted

## Context
Solo developer, early stage. Need strong boundaries and testability without
the operational cost of microservices.

## Decision
One deployable, split into crates (domain, application, adapters, api).
Dependencies point inward only. The domain crate has no I/O dependencies.

## Consequences
+ Fast tests, simple deployment, easy refactoring.
+ Modules can be extracted into services later if measurements justify it.
- Boundaries are enforced by discipline and CI checks, not by the network.

### ADR means Architecture Decision Record.

- In software engineering, an ADR is a document that records an important technical or architectural decision made in a project.

- Example
- Suppose you're building your WorkerHub project and decide:

* Use Rust for the backend.

* Use PostgreSQL for the database.

* Use Tokio for asynchronous processing.

* Use a state machine for booking lifecycle management
# ADR-001: Use PostgreSQL as the Database

## Status
Accepted

## Context
We need a reliable database for storing bookings,
workers, and customers.

## Decision
We will use PostgreSQL.

## Consequences
- Strong transaction support.
- Relational data integrity.
- Additional database management overhead.

### Why are ADRs useful?
* Explain why a technical decision was made.

* Help new developers understand the architecture.

* Prevent repeatedly debating old decisions.

* Document trade-offs and alternatives.

* Preserve architectural knowledge over time.
