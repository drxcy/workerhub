# WorkerHub Project Guide

A living document: how the project works, how to work on it, and every command and lesson picked up along the way. Update it whenever something new is learned.

---

## 1. What we are building

A **labour/worker booking marketplace** (think Rapido, but for daily-wage workers). Customers book electricians, painters, gardeners and labourers by time and rate, and the system matches them with a nearby available worker.

**Goal of the project:** learn to build like a senior backend engineer. The focus is a correct, scalable core, not CRUD screens.

**Hard parts we want to build (the reason this is not just CRUD):**
- Real-time matching and dispatch (spatial index, ranking, offer and timeout flow)
- A booking state machine that can never reach an invalid state
- No double booking, idempotent APIs, safe retries
- A reliable money ledger (commissions, refunds, payouts)
- Events, observability, load testing, and a simulator to prove it scales

**Decisions already made**
- Language: **Rust** for the core, plus SQL (PostgreSQL + PostGIS) and Docker around it
- Architecture: **modular monolith** with a pure domain core (hexagonal / ports and adapters)
- Frontend: deferred until the backend is solid
- Engineering habits: ADRs, design docs, small commits, branches and pull requests, CI on every push

---

## 2. Architecture

### Workspace layout

```
workerhub/
├── Cargo.toml              # workspace + shared lints
├── clippy.toml             # allow unwrap/expect inside tests
├── .github/workflows/ci.yml
├── docs/
│   ├── design.md           # v1 scope and invariants
│   └── adr/0001-modular-monolith.md
└── crates/
    ├── domain/             # pure core: entities, state machine, rules (NO I/O)
    │   ├── src/{lib,ids,money,booking}.rs
    │   └── tests/booking_props.rs
    ├── matching/           # (planned) spatial index + ranking
    ├── application/        # (planned) use cases + ports (traits)
    ├── adapters_postgres/  # (planned) implements ports with sqlx
    ├── api/                # (planned) axum HTTP layer
    └── simulator/          # (planned) fake workers/customers for load tests
```

### The dependency rule

Arrows point inward only: `api -> application -> domain`.

The `domain` crate must **never** import `sqlx`, `axum`, `tokio`, or anything that does I/O. Time is passed in as data (`Timestamp`), never read from the system clock inside the domain. This keeps the core deterministic and testable in milliseconds with no database and no network.

### Why a modular monolith

One deployable with strict module boundaries is simpler to run and refactor than microservices. A module is extracted into its own service only when measurements justify it (see ADR-0001).

---

## 3. The domain core (what exists today)

### Booking states

```
Requested -> Offered -> Accepted -> EnRoute -> InProgress -> Completed
     ^          |
     +----------+   (Reject / Expire)

Cancel is allowed from Requested, Offered, Accepted, EnRoute -> Cancelled
Completed and Cancelled are terminal.
```

### Events

| Event | Meaning |
|---|---|
| `Offer { worker, now }` | Offer the booking to a worker. The domain sets `expires_at = now + OFFER_TTL_SECS` |
| `Accept { now }` | Worker accepts the live offer |
| `Reject { now }` | Worker declines the live offer |
| `Expire { now }` | The offer deadline has passed with no answer |
| `Depart` | Worker is on the way |
| `Start { now }` | Work begins |
| `Finish { total }` | Work done, with the total in paise |
| `Cancel` | Cancel before work starts |

### Transition rules

| From | Event | Rule | Result |
|---|---|---|---|
| `Requested` | `Offer` | worker not in `declined`, else `AlreadyDeclined`; deadline must not overflow, else `TimeOverflow` | `Offered` |
| `Offered` | `Accept` | `now <= expires_at`, else `OfferExpired` | `Accepted` |
| `Offered` | `Reject` | `now <= expires_at`, else `OfferExpired` | `Requested` + worker added to `declined` |
| `Offered` | `Expire` | `now > expires_at`, else `NotExpired` | `Requested` + worker added to `declined` |
| `Accepted` | `Depart` | none | `EnRoute` |
| `EnRoute` | `Start` | none | `InProgress` |
| `InProgress` | `Finish` | none | `Completed` |
| non-terminal (before work) | `Cancel` | none | `Cancelled` |
| anything else | any | none | `Illegal` |

**Design decisions**
- `OFFER_TTL_SECS = 60` is a placeholder; tune it later with the simulator.
- An offer that expires counts as declined, so the matcher never re-offers the job to someone who ignored it.
- `apply(&self, event)` is a **pure function**: it returns a new `Booking` or an error and never mutates.
- `Money` is an integer number of paise, never a float, never negative.
- IDs are newtypes (`WorkerId`, `BookingId`, `CustomerId`) so the wrong ID cannot be passed by mistake.

### Invariants (must hold for every possible event sequence)

1. A terminal state (`Completed`, `Cancelled`) never transitions again.
2. Once a worker is attached, consecutive states with a worker keep the same worker.
3. An expired offer can never be accepted or rejected, and only an expired offer can be expired.
4. A declined worker is never offered the same booking again.
5. The `declined` list changes only on Reject/Expire, and then grows by exactly the offered worker.
6. A booking's `id` and `customer` never change.
7. Offer deadline is always `offer time + OFFER_TTL_SECS`.
8. *(Planned)* A worker never has two overlapping accepted bookings. This needs a `Worker` aggregate or domain service, since one `Booking` cannot enforce it alone.

---

## 4. Testing approach

### Unit tests (`booking.rs`, bottom of file)
One test per rule: happy path, expiry, exact-deadline boundary, reject, expire, re-offer to a declined worker, overflow, terminal states.

### Property tests (`crates/domain/tests/booking_props.rs`)
Instead of hand-picking cases, generate thousands of random event sequences and assert the invariants after every step. When a property fails, proptest shrinks it to a minimal failing sequence.

Key ideas learned:
- **Generator design matters.** Use small value ranges (so `now` and `expires_at` collide around the 60s boundary) and weights (so `Cancel` is rare and sequences reach deep states).
- **Prove the test can fail (canary).** Temporarily add one line inside the loop, confirm `cargo test` fails, then delete it:
  - `prop_assert!(!matches!(booking.state, BookingState::Completed { .. }));` proves completion is reachable.
  - `prop_assert!(booking.declined.is_empty());` proves reject/expire paths are exercised.
- **Integration tests live in `tests/`.** Each file there compiles as a separate crate using only the public API (`use domain::...`). Test code that needs `proptest` or `use domain::...` must **never** be inside `src/`.
- If proptest finds a bug it writes `proptest-regressions/`. Commit that folder.

---

## 5. Environment setup (Windows + WSL)

Always use the **Ubuntu (WSL) terminal**, not Git Bash on a `//wsl.localhost/...` path. Mixing them causes slow builds and permission problems.

```bash
cd ~/Projects/"Learning Stuff"/workerhub

# Install Rust (one time)
sudo apt update && sudo apt install -y build-essential curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env
rustup component add rustfmt clippy
```

Optional: install the VS Code **WSL** and **rust-analyzer** extensions, then run `code .` from the Ubuntu terminal inside the project folder.

---

## 6. Command reference

### Cargo (build, check, test)

```bash
cargo check                                          # fast compile check, no binary
cargo fmt --all                                      # format code (CI checks this)
cargo fmt --all -- --check                           # check formatting without changing files
cargo clippy --workspace --all-targets -- -D warnings  # lints, warnings are errors
cargo test --workspace                               # run everything
cargo test -p domain --lib                           # only unit tests of the domain crate
cargo new crates/application --lib                   # add a new crate (auto-joins the workspace)
```

**The three commands CI runs, in order. Run them before every push:**

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Git basics

```bash
git init
git config --global user.name "Your Name"
git config --global user.email "you@example.com"   # use the GitHub email or the noreply address
git status
git add .                      # single dot = current folder (not two dots)
git commit -m "feat(domain): short clear message"
git branch -M main
git remote add origin https://github.com/<user>/workerhub.git
git push -u origin main
git log --oneline
```

### GitHub CLI (authentication, one time)

GitHub rejects account passwords for Git. Use `gh`.

```bash
sudo apt install -y gh
gh auth login                  # GitHub.com, HTTPS, yes to Git credentials, web browser
gh auth setup-git              # make Git use gh as its credential helper
gh auth status
gh auth refresh -h github.com -s workflow   # needed to push .github/workflows files
```

In WSL the browser does not open by itself. Open `https://github.com/login/device` in Windows and enter the one-time code. The "failed opening a web browser" message is harmless.

### The feature-branch workflow (use it for every change)

```bash
git switch -c feat/short-name          # 1. new branch from main
# ... write code, run the three CI commands ...
git add .
git commit -m "feat(domain): ..."
git push -u origin feat/short-name     # 2. push the branch
gh pr create --base main --title "..." --body "..."   # 3. open a pull request
gh pr checks --watch                   # 4. wait for CI
gh pr merge --squash --delete-branch   # 5. merge when green
git switch main && git pull            # 6. update local main
```

### When CI fails

```bash
gh pr checks 1 --watch                       # status of PR number 1
gh run view --job <JOB_ID> --log-failed      # error lines of the failed step
git switch feat/short-name                   # reproduce locally on the same branch
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

A failure after only 5 to 8 seconds usually means an early step failed (formatting or a compile error), not a slow test.

### Restoring or inspecting files

```bash
git checkout main -- crates/domain/src/booking.rs   # restore one file from main
git diff file_a.rs file_b.rs                        # compare (or: diff a b)
git branch                                          # list local branches
git branch -d old-branch                            # delete a merged local branch
ls crates/domain/tests                              # check which test files exist
```

### Commit message style

`type(scope): summary`, for example `feat(domain): add reject/expire transitions`, `test(domain): add property tests`, `fix: move property tests out of src`, `ci: fix fmt and clippy failures`, `chore: ...`, `docs: ...`.

---

## 7. Troubleshooting log (errors we actually hit)

| Error | Cause | Fix |
|---|---|---|
| `git add ..` says path is outside repository | Two dots mean the parent folder | Use `git add .` |
| `src refspec main does not match any` | No commit exists yet; `git add` only stages | `git commit` first, then push |
| `Author identity unknown` | Git does not know who you are | `git config --global user.name/user.email`, then commit |
| `Password authentication is not supported` | GitHub rejects passwords | `gh auth login`, then `gh auth setup-git` |
| `remote origin already exists` | Remote already set | Harmless; skip `git remote add` |
| `refusing to allow an OAuth App to create or update workflow ... without workflow scope` | Token lacks permission to push `.github/workflows` | `gh auth refresh -h github.com -s workflow` |
| `cannot find module or crate proptest` / `domain` in `src/booking.rs` | Test code was pasted into `src/` | Move it to `crates/domain/tests/`, restore `booking.rs` from main |
| `Event::Offer has no field named expires_at` | A public type changed; a test still uses the old shape | Update the test to the current shape (`now`) |
| CI red after 5 to 8 seconds | Early step: fmt or compile error | Reproduce locally with the three CI commands |
| clippy fails on `unwrap()` in tests | Workspace lint `unwrap_used` plus `-D warnings` | `clippy.toml` with `allow-unwrap-in-tests = true` |
| `cargo test` shows no `Running tests/...` section | Test file missing from the current branch | Check `git branch` and `ls crates/domain/tests` |

**Lessons behind the errors**
- When a public type changes, the compiler lists every stale usage. That is a to-do list, not a nuisance.
- Branch state matters: always check which branch you are on (the prompt shows it) before assuming a file exists.
- Fix the first compiler error first; the rest are often fallout.
- Never commit tokens or passwords.

---

## 8. Roadmap

**Done**
- [x] Workspace, lints, CI, design doc, ADR-0001
- [x] `domain` crate: IDs, `Money`, booking state machine
- [x] Unit tests and property tests with invariants
- [x] GitHub repo, authentication, branch and PR workflow
- [x] Reject/expire transitions with offer TTL and `declined` list (`feat/reject-expire`)

**In progress**
- [x] Reject/expire transitions with offer TTL and `declined` list (`feat/reject-expire`)

**Next**
- [ ] `Worker` model with availability and the no-overlapping-bookings rule (write an ADR for where this rule lives)
- [ ] `Disputed` state and cancellation reasons
- [ ] `application` crate: ports (`BookingRepo`, `Clock`) and first use cases
- [ ] `adapters_postgres` (sqlx), migrations that never break running code
- [ ] `api` crate (axum): idempotency keys, error mapping
- [ ] Spatial index and matching engine (`matching` crate)
- [ ] Simulator for correctness and load testing
- [ ] Outbox pattern, events, tracing, metrics, SLOs
- [ ] Money ledger (double-entry)
- [ ] Extract one module into its own service and write the ADR

---

## 9. Habits to keep

- Domain first, infrastructure later. The core must stay free of I/O.
- Make invalid states unrepresentable; return errors, never `unwrap()` in non-test code.
- Write an ADR for every significant decision (context, options, decision, consequences).
- Test invariants with property tests, and prove the tests can fail.
- Small commits, one branch per change, pull request, green CI, then merge.
- Update this guide when something new is learned.

---

## 10. Glossary

| Term | Meaning |
|---|---|
| **Invariant** | A rule that must be true in every reachable state |
| **State machine** | A set of states plus the only legal transitions between them |
| **Pure function** | Same input gives the same output, with no side effects |
| **Newtype** | A wrapper type like `WorkerId(Uuid)` that prevents mixing up values |
| **Hexagonal architecture** | Core logic in the middle, with I/O attached through traits (ports) and implementations (adapters) |
| **Modular monolith** | One deployable, split into modules with strict boundaries |
| **ADR** | Architecture Decision Record: a short note on why a decision was made |
| **Property test** | A test that checks a rule against many generated inputs |
| **Shrinking** | proptest reducing a failing input to the smallest one that still fails |
| **TTL** | Time to live: how long an offer stays valid |
| **Idempotency** | Repeating a request has the same effect as doing it once |
| **Outbox pattern** | Writing an event to the database in the same transaction as the change, then publishing it reliably |