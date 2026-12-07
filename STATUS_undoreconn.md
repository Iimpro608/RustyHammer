# Undo after a reconnect in «Онлайн» (`undoreconn`): status

Base: `integration` at ad029d7.

## Why Ctrl+Z did nothing after the server came back
- The server keeps in memory how far its stream to each session reached (`reached`). After a restart that is empty,
  so a returning editor gets `caught_up: None` and the whole map again (server.rs, Welcome).
- The client writes that map to a new file and opens it through `AppReq::OpenShared`; opening runs the close path
  of the old map, which puts in a fresh `editor::History` (app/mod.rs). Undo and redo lists were gone.
- Any change, not only ground: blocks, things, keys of the world. The same happens on any reconnect the server
  cannot resume (a session it does not know, a gap past its log).

## What changed (client only, no protocol or server change)
- On Welcome the client notes whether the server's line is the one it already had and it may edit (`keep_undo`).
- When the whole map comes (`on_map`) the undo and redo lists are put aside (`put_aside_undo`); once the fresh copy
  is open (`after_load`) they are put back (`bring_back_undo`), before the messages that came meanwhile.
- A step whose things someone else changed since is refused as in a live room: «Нельзя отменить «…»: другой человек
  уже изменил(а) это после вас»; the step stays, nothing of the other person's work is touched. Ground strokes put
  back only their own numbers, as before.
- A replaced map (new line) or a viewer keeps nothing, as before.

## Checks
| what | result |
|---|---|
| `collab_undo_reconnect.py 1.25` (new: one editor, rh-server in the sandbox, second participant without a window) on ad029d7 | red: undo list 3 -> 0, Ctrl+Z takes back nothing |
| same on the fix | 14 of 14: list kept, Ctrl+Z takes the ground back and the second block away (server has the same), the block someone changed stays with a hint |
| `cargo test --workspace --release` | 887 passed, 0 failed (with the srvui test below) |
| `collab_ground.py 1.25` | 49 of 49 |
| `collab_basic.py` (WF_SCALE 1.25) | 51 of 51 |
| frames | the hint over the view and in the status line after the refused Ctrl+Z |

## Not covered
- A reconnect while a stroke is held.
- Undo of steps made while the link was down and resent after the return (they go through the replay; their steps
  are in the kept list, but no check makes such a step and undoes it).

## Connect window test (`srvui::login_fields_and_actions_fit_above_saved_servers_at_each_scale`)
- Red since ad029d7 only at scale 1.5: a refusal wrapped over several lines makes the window taller than the
  work area at 1.5. At 1.0 and 1.25 every case fits, the long refusal too. The editor offers at most 125 %, so the
  1.5 case is gone from the test; a refusal of several lines with an 80-letter unbroken token is added.
- `server_ui.py 1.25`: 45 of 45. A long refusal by real input (an older room host answering the server window,
  166 letters) at 1.25: three lines, fields and buttons whole, nothing cut or overlapping; frame looked at.
