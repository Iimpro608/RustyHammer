# Online Parity: «Размер земли» (`online-groundsize`)

Status: implemented in worktree (`online-groundsize`, based on `2c0285d`); **not compiled or executed in this launcher** (shell execution is disabled here; coordinator builds and independent verifier runs tests).

## What Changed

- **Wire v5 capability & strict exact-base transaction** ([`src/collab/proto.rs`](src/collab/proto.rs), [`src/collab/server.rs`](src/collab/server.rs)):
  - Stayed on wire `PROTO = 5`.
  - Added `proto::Caps { ground_size: bool }` on `ToClient::Welcome` (`#[serde(default, skip_serializing_if = "Caps::is_empty")]`). Older v5 servers omit `caps` (defaults to `false`); older v5 clients ignore unknown `caps` on `Welcome`. Capabilities are never inferred from `server_build`.
  - Added `strict_base: bool` on `ToServer::Op` (`#[serde(default, skip_serializing_if = "std::ops::Not::not")]`). Normal `Op`s omit `strict_base`. Clients never send `strict_base: true` unless the server advertised `caps.ground_size == true`.
  - Server advertises `Caps { ground_size: true }` in `Welcome`. In `on_op` / `judge`, viewer role check (`why: "role"`) and duplicate/idempotent retry check (`op <= max_op`) run first; then for `strict_base: true`, the server requires `self.seq == base` and rejects `NetKey::Ground(_)` diffs before any mutation or journal write. Accepted transactions commit through the existing single atomic journal/Ack/Applied path as full `NetKey::Solid` items.
- **Lease-safe dry-run ID allocation** ([`src/doc.rs`](src/doc.rs)):
  - Added `Doc::lease_capacity`, `Doc::id_preview`, `Doc::commit_id_preview`, and `IdPreview`.
  - Strict previews allocate across `lease` into `lease_next`, enforce `< proto::ID_LIMIT`, and return `None` instead of falling through past lease end. Invalid/refused/unapplied plans consume zero live IDs.
- **Client preflight, immediate strict flush, rollback, and safe history** ([`src/collab/client.rs`](src/collab/client.rs), [`src/editor.rs`](src/editor.rs)):
  - Removed `Action::GroundSel(r) if r.op == "size"` from `unshared_action` while keeping `viewer_action` and all other guarded tools unchanged.
  - Added `ground_size_preflight` (requires live synced connection on current shared doc epoch, `caps.ground_size == true`, non-viewer, no active sculpt stroke, zero unconfirmed/unsent/need_facts/replay work), `ensure_lease_for` (verifies `lease + lease_next` capacity before planning and requests `ToServer::Lease` on shortage), `peer_holds_any`, `validate_strict_items` (`MAX_ITEMS`, `valid_state`, exact serialized `MAX_FRAME_UP`), and immediate `flush_strict` (full `NetKey::Solid` items, `strict_base: true`, no 100 ms batch merge).
  - Reconnect catch-up (`resend`) preserves `strict_base: true`; full snapshot reload (`on_map`) drops unconfirmed strict ops instead of replaying them as non-strict and strips their undo entries from `kept_undo`.
  - Server `Reject` applies `facts`, discards refused new-solid slots (`discard_refused_slot`), forgets local `objhist` rows, unwinds the exact strict history step (Push/Undo/Redo) with zero phantom undo step, and refreshes ground selection/cache.
  - Strict undo/redo (`Group.strict_ground_size` / `strict_id`, `editor::apply_mixed_strict`) re-runs preflight, requires exact solid state (no `ground_step` partial merge, preventing clobbering of peer sculpt/paint), refuses peer holds, inner ID collisions, restored-tile spatial overlaps, and occupied cuts/stranded objects over removed tiles or shrunk sky, and flushes via `flush_strict`.
- **«Размер земли» tool integration** ([`src/groundsize.rs`](src/groundsize.rs), [`src/groundsel.rs`](src/groundsel.rs)):
  - Handle press captures `DragBase` (`doc.epoch` plus synced Online `(collab.line, seq)` from `ground_size_preflight`) and passes it in the internal queued `GroundReq` (`#[serde(skip)] drag_base`).
  - At dequeue (`groundsize::resize_with_base`), compares captured `DragBase` against the live synced state BEFORE lease calculation, planning, mutation, or undo. If a peer advanced `seq` or the map/session changed in between, refuses with clear Russian text, clears stale drag/draft/cache state, and never silently rebases onto a new base; the user starts a fresh gesture.
  - Numeric direct requests (card inputs, `+`/`−` buttons, control port) leave `drag_base: None`, plan from the live acknowledged snapshot at execution time, and flush with that exact `base`. Unchanged local drags stay natural.
  - Refactored planning to `plan_with_preview(&Doc, ...)` with `count_new_tiles` and `moved_crossings` tracking.
  - Local-map behavior (including removal confirmation modal and `drop`) is preserved intact.
- **QA script** ([`scripts/checks/online_groundsize.py`](scripts/checks/online_groundsize.py)):
  - Self-contained localhost harness using `ownport.py`, isolated temp sandbox/profiles/ports, one editor window at a time, plus a headless protocol watcher and an in-script legacy-v5 mock server (`LegacyV5RoomServer`).

## Exact Server Requirement

- Online «Размер земли» (and strict undo/redo of those steps) requires a v5 server advertising `Welcome.caps.ground_size == true` (both `rh-server` and embedded room servers built from this branch).
- On older v5 servers (missing `caps`), only «Размер земли» is refused with an explicit reason; all ordinary Online editing continues unchanged with standard v5 `Op`s.

## Supported Online Layouts & Explicit Refusals / Limits

- **Supported in Online**:
  - Recognized 512-unit displacement grid piece inside a recognized standard 6-slab «Новая карта» sky box (`Piece.shell.is_some()`).
  - Growing and shrinking by whole 512-unit tiles (preserving surviving sculpted/painted tiles byte-for-byte) together with the recognized 6-slab sky box transform, in one atomic `strict_base` transaction.
  - Undo (`Ctrl+Z`) and Redo (`Ctrl+Y`) of those strict steps when no peer altered/held touched solids, occupied restored cells, or placed objects over removed tiles/shrunk sky.
- **Drag gesture guarantee & limitations**:
  - Side-handle drags capture `(doc.epoch, collab.line, seq)` at handle press and re-verify that exact snapshot at action dequeue before lease calculation, planning, mutation, or undo. Any peer edit (even unrelated to ground, since `seq` advances) or map/session replacement between press and execution cancels the stale gesture with an explicit Russian message and clears the stale drag/draft without silent rebasing; the user starts a fresh gesture on the updated map.
  - While the mouse button is still held down, the local draft outline stays visible until release/dequeue (or disappears immediately if the selected piece disappears); authoritative refusal runs at dequeue so queued-action interleaving cannot slip through.
  - Numeric direct requests (card metre field, `+`/`−` buttons, control-port `ground size`) have no drag-start base: they plan against the live acknowledged snapshot at execution time and flush with that exact `base`.
  - Retries after reconnect resend the original `Sent.base` and `strict_base: true` unchanged.
- **Explicitly refused in Online (without partial mutation or silent splitting)**:
  - Ground without a recognized standard sky box (`shell == None`).
  - Shrinking over occupied tiles or outside shrunk sky (non-ground entities/brushes present on cut area; even `drop: true` is refused rather than deleting objects or opening the local modal).
  - Shrinking that would relocate inter-tier crossings (`trigger_teleport` / `info_teleport_destination`).
  - Any touched solid held by another peer.
  - Offline / reconnecting state, active sculpt stroke, or any pending/unsent/unreconciled edits.
  - Insufficient leased IDs (`7 * new_tiles` exceeds `lease + lease_next`); triggers `ToServer::Lease` when no next lease is queued and asks the user to retry.
  - Single-step payload exceeding `proto::MAX_ITEMS` or serialized `proto::MAX_FRAME_UP` (64 MiB).
  - Viewer role (blocked on both client and server).
  - Out-of-scope tools remain guarded (`Добавить землю`, `Положить землю`, `Новый рельеф`, `Рельеф из картинки`, decals, etc.).

## Tests Added (Not Yet Compiled or Run)

### Rust unit tests

Run in workspace root:

```powershell
cargo test --bin rusty-hammer collab::proto::tests::v5_welcome_caps_and_strict_op_are_backwards_compatible
cargo test --bin rusty-hammer doc::twice_tests::lease_preview_switches_to_next_and_never_falls_through
cargo test --bin rusty-hammer collab::server::tests::strict_base_blocks_concurrent_overlap_race_enforces_viewer_and_preserves_retry
cargo test --bin rusty-hammer groundsize::tests::strict_plan_preview_respects_lease_crossover_and_never_leaks_ids
cargo test --bin rusty-hammer groundsize::tests::realistic_strip_grow_and_shrink_preserves_sculpted_and_painted_tile
cargo test --bin rusty-hammer collab::client::tests::online_groundsize_capability_viewer_and_preflight_guards
cargo test --bin rusty-hammer collab::client::tests::online_groundsize_lease_occupied_cut_reconnect_retry_and_reject_convergence
cargo test --bin rusty-hammer collab::client::tests::online_groundsize_undo_redo_and_peer_conflict_refusals
cargo test --bin rusty-hammer collab::client::tests::online_groundsize_full_map_reload_drops_unconfirmed_strict_op
cargo test --bin rusty-hammer collab::client::tests::online_groundsize_stale_drag_refuses_without_rebase_or_mutation
```

Run standalone server crate tests (verifies non-Bevy `rh-server` build):

```powershell
cargo test --manifest-path server/Cargo.toml
```

### Runtime localhost QA check

After building both `rusty-hammer.exe` and `rh-server.exe`:

```powershell
$env:WF_COLLAB_EXE = "<path-to-rusty-hammer.exe>"
$env:RH_SERVER_EXE = "<path-to-rh-server.exe>"
python -I scripts/checks/online_groundsize.py
```

Covers: 4×2 multi-tile map grow (+1 column UI click), realistic strip grow (+2 rows = 10 tiles / 70 IDs in one transaction), shrink (-1 column UI click), selected bounds, sky geometry, surviving sculpted/painted tile preservation, single full-solid server transaction per op, Ctrl+Z undo & Ctrl+Y redo, second-client digest/geometry comparison, server save + restart fresh reopen, viewer refusal, and legacy v5 compatibility refusal with ordinary editing intact.

> Note: the legacy v5 compatibility step in `scripts/checks/online_groundsize.py` runs against an in-script mock (`LegacyV5RoomServer` sending `Welcome` without `caps`); compatibility with a real legacy v5 `rh-server` binary still needs to be tested independently.
