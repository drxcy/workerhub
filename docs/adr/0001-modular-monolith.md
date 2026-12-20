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
