# WorkerHub v1 Design

## Goal
Book daily-wage workers (electrician, painter, gardener, labourer) by time and rate,
with real-time matching of nearby available workers.

## In scope (v1)
- Booking state machine with enforced invariants
- Matching: spatial index + ranking + offer/timeout cascade
- No double booking, idempotent APIs
- Ledger for commissions and payouts (fake payment gateway)
- Simulator for load and correctness tests

## Out of scope (v1)
- Mobile/web UI, real payments, multi-city, ML pricing

## Invariants
1. A booking has at most one assigned worker.
2. Terminal states never transition.
3. Money is integer paise, never negative.
4. An expired offer cannot be accepted.
5. A worker never has two overlapping accepted bookings.
