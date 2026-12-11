> Status: filed upstream as [anomalyco/rune#6477](https://github.com/anomalyco/rune/issues/6477). This is the historical pinned-revision draft.

# `Latest` cannot expose landed-but-untaken answers to headless settle logic

## Summary

`Latest::is_pending()` becomes false as soon as worker output lands in the slot, before the application has consumed that output with `take()` and rebuilt state. There is no public API that distinguishes these states:

1. no answer has landed yet;
2. an answer has landed but is still untaken;
3. the answer has been taken and applied.

This makes `App::settle_ready` predicates based on `Latest::is_pending()` capture stale loading UI. A worker can complete before the first captured frame, causing `is_pending()` to read false even though `poll` has not consumed the answer. The capture then proceeds immediately with the pre-async view.

## Evidence

At pinned revision `76271df103869e47017b6a0a32879c745e18b0ff`, `rune-core/src/latest.rs` implements:

- `take()` as the only consumer of `Request::Settled(answer)`;
- `is_pending()` as false for every `Request::Settled(_)`, including `Settled(Some(_))`;
- no public peek/has-answer method.

`App::settle_ready` checks readiness before draining pending wake/update work. Consequently this sequence captures stale UI:

1. a `Latest` worker completes before the capture frame;
2. the answer is stored in `Settled(Some(_))`;
3. `is_pending()` is false;
4. the readiness predicate returns true;
5. capture happens before `poll` calls `take()` and applies the answer.

Acta hit this in the CategoryBuilder scene: the worker completed with six events, but `--settle` captured the spinner until the application added independent state tracking for “core data still loading” and “requested answer not yet applied”.

## Minimal reproduction

`../repros/latest-settle-visibility` intentionally fails to compile because the desired `has_untaken_answer()` visibility API does not exist. It demonstrates why an application cannot express the correct readiness predicate without consuming the answer or duplicating worker bookkeeping.

## Desired API

One of:

- `Latest::has_untaken_answer() -> bool`;
- a public state enum such as `LatestStatus::{Idle, Pending, ReadyUntaken}`;
- or settle integration that treats a `Settled(Some(_))` slot as not ready until the next frame/poll has consumed it.

The API should not take or clone the answer. It only needs to expose whether `take()` would currently return `Some`.

## Workaround

Applications can duplicate async lifecycle state outside `Latest`: mark logical loading before the request, clear it only after applying the answer in `poll`, and include that state in `settle_ready`. This works but is repetitive for every loader and easy to miss.
