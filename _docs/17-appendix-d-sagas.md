---
title: "Saga State & Compensation"
marker: "D"
label: "Appendix D"
order: 17
part: "Deep-dive appendices"
description: "The deep mechanics behind the saga: where the orchestrator keeps state so it survives a crash, how compensation unwinds committed steps in reverse, and how to thread one step's output to the next without coupling the services."
duration: 20 minutes
---

The Data chapter drew the happy path of a saga. This appendix is the three hard
parts that picture glosses over: **where the state lives**, **how compensation
unwinds a failure**, and **how step B gets data that only step A produced**, without coupling B to A.

## Where the saga keeps its state

The orchestrator must survive a crash mid-flow, so in-memory state is a
non-starter: a pod restart would strand every in-flight saga with no idea what to
compensate. The workhorse option is a **DB-backed state machine**: one row per saga
instance holding its `status`, a `step_index`, and a `context` blob, with *you*
owning the transitions. The state update and the next command commit
**together** in one transaction: the same outbox discipline from the Data chapter,
applied to the saga's own progress.

{% include excalidraw.html
   file="17-saga-state"
   alt="Four ways a saga can keep its state. In-memory: a dict or object only, lost on pod restart, not for production. DB state machine: one row per saga instance with status and context JSON, and you own the transitions. Event-sourced: append step events and rebuild by replay, with full audit history. Workflow engine: Temporal or Camunda, durable execution with retries and timers built in. Whatever the store, the state transition and the outbound command must commit together."
   caption="Figure D.1: Where saga state can live; the DB-backed state machine is the workhorse, but the commit-together rule is the same for all" %}

{% include codetabs.html langs="C++" %}

```cpp
// saga_orchestrator.cc — DB-backed state machine; advance one step per call
constexpr std::array steps = {"charge_payment", "reserve_stock", "book_shipping"};

void advance(PGconn* conn, std::string_view saga_id) {
  PQclear(PQexec(conn, "BEGIN"));                // libpq: state + command commit together
  auto s = get_saga_for_update(conn, saga_id);   // row lock (SELECT … FOR UPDATE)
  if (s.status != "RUNNING") return;             // idempotent: already done/failed
  auto step = steps[s.step_index];
  auto result = invoke(step, s.context);         // call the owning service
  s.context[step] = result;                      // accumulate output into context
  ++s.step_index;
  if (s.step_index == steps.size()) s.status = "COMPLETED";
  update_saga(conn, s);
  PQclear(PQexec(conn, "COMMIT"));
}
```

Because `advance` is idempotent and the row is locked, **resuming after a crash** is
trivial: on startup, scan for sagas still `RUNNING` and call `advance` again. It
picks up exactly where it left off.

## Compensation unwinds a failed saga

There is no cross-service rollback: when `book_shipping` fails, the `charge_payment`
that already committed in the payment service is *real money*. So compensation
runs a defined **semantic inverse** for each step that completed (`charge → refund`,
`reserve → release`), **in reverse order**, and only for the steps that
finished.

{% include excalidraw.html
   file="17-saga-compensation"
   alt="Forward path: charge_payment then reserve_stock then book_shipping, which fails. On failure the saga compensates in reverse: release_stock then refund_payment, only the steps that completed, newest first"
   caption="Figure D.2: On failure, run each completed step's inverse, newest first" %}

{% include codetabs.html langs="C++" %}

```cpp
// main.cpp (excerpt): COMPENSATING undoes the completed steps, newest first
if (status == "COMPENSATING") {
  for (int i : cndp::saga::compensation_order(progress.step_index)) {  // n-1 .. 0
    auto& step = g_steps[i];             // charge_payment -> refund_payment, ...
    if (!logStep(db.conn, sagaId, step.compensationName, "compensate",
                 step.compensate(context))) { abandon(); return; }
  }
  sm.process_event(cndp::saga::Compensated{});
  setState(db.conn, sagaId, cndp::saga::status_of(sm), progress.step_index, nullptr);
  exec(db.conn, "COMMIT");                  // one transaction for the unwind
}

// A forward step that throws is logged, then StepFailed moves the saga
// from RUNNING to COMPENSATING; the next advance() runs the block.
catch (const std::exception& e) {
  logStep(db.conn, sagaId, step.name, "failed", failResult);
  sm.process_event(cndp::saga::StepFailed{});
  setState(db.conn, sagaId, cndp::saga::status_of(sm), progress.step_index, nullptr);
}
```

Compensations themselves can fail, so each must be **idempotent and retryable**: a
refund that times out gets retried until it sticks, and a saga stuck compensating is
an alert, not a silent loss.

## When step B needs data only step A produced

A common source of bad designs: the orchestrator calls A, then B, but B needs a
value only A produced (a `reservation_id`, a warehouse region). The tempting wrong
answer is to have **B call A directly**, which recreates the exact service-to-service
coupling the architecture exists to avoid, and hides a dependency the orchestrator
can't see.

The right answer is already in the code: A's result goes into the saga's
**`context` blob** (`s.context[step] = result`), and the orchestrator passes that
context into B. The data flows *through the orchestrator*, the only component that
legitimately knows the whole flow. B stays unaware of A, and because the context is
persisted with the saga state, it survives a crash too: resume rehydrates it for
free.

{% include excalidraw.html
   file="17-saga-context"
   alt="The orchestrator owns the saga context. It calls service A, which returns a reservation_id and warehouse region; that output is persisted into the saga context (reservation_id r-77, region eu-1) written after A and read before B; the orchestrator then calls service B with the context, which supplies the reservation_id B needs. If the orchestrator crashes between persisting A's output and calling B, on restart it loads the saga context, sees A is done, and resumes at B without re-calling A."
   caption="Figure D.3: A's output flows to B through the orchestrator's persisted context; B never calls A, and a crash resumes cleanly" %}

## Build, run, observe

Force the unhappy path. Run the saga with `book_shipping` rigged to fail, and
confirm the database shows `release_stock` then `refund_payment` executing in that
order, and that `cancel_shipping` does *not* run, because shipping never completed.
Then kill the orchestrator pod mid-flow and restart it: the `RUNNING` saga should
resume from its persisted `step_index` and `context`, not start over. Reverse-order
inverses over only the completed steps, plus a clean resume, shows the saga
works.

```bash
cd examples/17-sagas/cpp
docker compose up -d --build --wait
cd ..
./verify.sh
```

`verify.sh` runs the language-agnostic end-to-end checks against the running stack
(11/11 with the C++ services), asserting the happy-path saga runs
`charge_payment`, `reserve_stock`, and `book_shipping` in order with no compensation,
a saga with `book_shipping` rigged to fail ends `COMPENSATED` and compensates in
reverse order (`release_stock` then `refund_payment`), `cancel_shipping` never runs
because shipping never completed, and a saga force-set to `RUNNING` in Postgres
resumes to `COMPLETED` after the orchestrator container is stopped and restarted.
