# Input System Handoff — `collaborator/input-system-overhaul`

Status: **first round handed off for review** (2026-11-29). Sections 1-2 are the root-cause
report written before the changes; sections 3-8 are what landed, how it was measured and tested,
and what is left. In-game checks still pending are listed in section 6.

Tags used below:

- **[confirmed]**: read in the code *and* backed by a run or a test.
- **[code]**: read in the code; the mechanism is certain, but its in-game effect has not been
  reproduced on this machine yet.
- **[hypothesis]**: plausible, not proven. Instrumented so the next run can settle it.

---

## 1. How input travels today (baseline `2022b71`)

```
                         ┌──────────── poll thread, sleep(8 ms), normal priority ────────────┐
Physical keyboard ──GetAsyncKeyState(0x08..0xFE)──┐                                           │
Physical mouse ──Raw Input (msg-only window, 4 ms mouse thread)──┐                            │
XInput slots 0-3 / DualSense HID ──────────────┐  │              │                            │
Scripted keys (VICTORY_KEYS, KEYS_FILE, AUTO_A)┼──┼──────────────┼──> gameinput::State::poll ─┘
                                               │  │              │        │
                                               ▼  ▼              ▼        ▼
                        GameInput readings (victory-hle/src/modules/gameinput.rs)
                        device 4 = stand-in pad (one pad; keys.txt + mouse + every host pad)
                        device 5 = keyboard (every held key; native: + mouse buttons F13-F17, wheel)
                                               │
                         title, once per frame: GetCurrentReading(0x40000) + (0x10) → GetKeyState
                                               │
                       ┌───────────────────────┴──────────────────────────┐
              legacy (native_controls = false)                 native (native_controls = true)
              stand-in pad = keys.txt binds                    RAGE keyboard device broadcasts key events;
              keyboard device: no subscriber                   keyboard_events::relay translates each key
                                                               into the active INPUT_* action's *pad* source
                                                               and ALSO forwards the raw keyboard event
                                                               into the same title buffer
```

Evidence run (`baseline-legacy`, 180 s, `VICTORY_INPUT_CALLERS=1`, existing `built/victory.exe`):
the title reads both devices every frame through **specific** kinds only
(`GetCurrentReading kind=0x40000` and `kind=0x10`, then `GetKeyState`/`GetGamepadState`).
It never asks for a combined kind, which rules out a "newest reading of the wrong device" mix-up.

APIs in use: `GetAsyncKeyState` (keyboard, F1 overlay, Win-key guard), Raw Input `WM_INPUT`
(mouse motion), XInput 1.4 (pads), HID (DualSense, `dualsense.rs`), a `WH_KEYBOARD_LL` hook in the
**launcher** process only (`Win+Alt+V`), and the title's own RAGE event buffer (native relay).
There is no DirectInput, no Windows.Gaming.Input and no `SendInput` injection into the title.

## 2. Root causes

### 2.1 Duplicated keyboard + controller input

1. **[code] The native relay delivers every key twice.**
   `crates/victory-loader/src/keyboard_events.rs` → `relay()` calls `translate()`, which sends the
   key as the active action's *pad* source (`source << 8 | PAD_INDEX`), and then unconditionally
   calls the title's handler with the **original keyboard event** too. Any keyboard source the
   title binds natively (the title keeps source-state records for keyboard codes; see
   `has_record`) fires a second logical action from the same physical press.
2. **[code] Synthetic input counted as the player's.** `VICTORY_AUTO_A`, `VICTORY_KEYS`,
   `VICTORY_KEYS_FILE` and `VICTORY_NATIVE_KEYS_FILE` keys are merged into the same key list as
   physical keys, so they switch the active device and prompts the same way.
3. **[code] The F1 Controls overlay leaks into the game.** `gameinput::host::focused()` accepts
   any foreground window of *our process*. The overlay is one, so every key typed into it (Esc to
   close it, a key captured for rebinding) is also delivered to the title.

### 2.2 False "controller disconnected" screen during KB/M play

- **[code]** With `VICTORY_ONE_PAD` (the default) the stand-in pad (device 4) is never
  disconnected, and no connection callback can fire for it. The screen therefore does not come
  from our GameInput device state in the default configuration.
- **[hypothesis]** The title asks the XUser *device* provider which user owns an input device
  (`xuser.rs::find_for_device`, slot `0x18`). We answer `USER_NOT_FOUND` for **every** device, so
  from the title's point of view the player's pad is never paired with the signed-in user.
  On a console with one signed-in user, every controller is paired with that user.
- **[hypothesis]** In native mode, vehicle steering (A/D) is the one path that sends pad events
  from a **non-title thread** (`watch_menus` → `send_pad_event` for the steering ramp, every
  16 ms). This is the only input that reaches the title asynchronously.
- Both are instrumented now (see §4) so the next in-car run settles them.

### 2.3 "Press C for 2D View" closes the menu instead

- **[code]** In native mode `C = INPUT_LOOK_BEHIND, INPUT_FOCUS_CAM_HOLD | INPUT_FRONTEND_RS`.
  In a menu the relay only sends an action the title currently marks **active**. When the map's
  2D toggle listens to the R3 *button* rather than `INPUT_FRONTEND_RS` being active, nothing is
  translated, and the **raw keyboard C** still reaches the title (2.1.1), where the title's own
  keyboard handling acts on it.
- **[code]** The prompt shows `C` because the glyph resolver maps R3 to the key bound to
  `INPUT_LOOK_BEHIND`/`INPUT_FRONTEND_RS`. So the prompt and the dispatched action disagree.

### 2.4 Latency that changes with performance modes

- **[code]** Every input thread (GameInput poll, mouse thread, menu watch) runs at **normal**
  thread priority inside an above-normal process whose graphics/worker threads (`VICTORY_THIN_THREADS=10`,
  `LAND_THREADS`, pipeline workers…) are busy. Presets change how much of that work exists, so
  the 8 ms poll can be starved under load. The timer resolution is already 1 ms
  (`runtime::use_console_timers`), so the sleep itself is not the problem.
- **[code]** `set_rumble`, called on the **title's thread**, locks the poll's `source` mutex and
  calls `source.pad(slot)`, which re-polls XInput/HID and advances the press latches. A title frame
  can stall behind a slow XInput poll.
- **[code]** Nothing measured poll intervals, event-to-consumption latency or queue depth, so
  "feels slower" could not be checked.

### 2.5 Glyph switching

- **[code]** `victory-core::pad` tracks only KB/M vs Gamepad. Any mouse jitter (1 count) flips it
  to KB/M, and every controller is treated as Xbox.
- **[code]** `prompts/hook.rs::serve` swaps the icon movie **when the title loads it**. A device
  switch shows on the next prompt movie load, not on screens already loaded. This is a structural
  limit of the Scaleform hook, not a timing bug.


### 2.6 Found during the in-game tests (2026-11-29)

- **[confirmed] Mouse dead with a controller plugged in.** `gameinput.rs` gave the mouse thread
  `wanted = no pad connected`. With an idle Xbox 360 pad on USB, the mouse was never captured:
  no look, and in native mode no clicks (they reach the title as F13-F17 from the same `Mouse`).
- **[confirmed] Duplicated key events.** Native baseline: every key went to the title's buffer as
  a pad source *and* as a raw keyboard event, both accepted (`took=true`).
- **[confirmed] Keys did nothing at prompts.** "Hold Right Click to interact" — right click
  arrived and was dropped (`not translated`): no action in Right Click's list was active there.
- **[confirmed] Vehicle actions picked on foot.** The title reports some `INPUT_VEH_*` actions
  active on foot: H sent `INPUT_VEH_HEADLIGHT` (D-pad Right = character switcher), Q sent
  `INPUT_VEH_PUSHBIKE_FRONT_BRAKE` (LT) in the weapon switcher.
- **[confirmed] Glyphs from the wrong context.** Prompt glyphs were drawn from on-foot bindings
  only: menus showed MB4/Q for LB/RB (Back / previous tab in menus) and Ctrl for Exit; the radio
  carousel showed MB4/Q where Right/Left Click press LB/RB in a vehicle.
- **[confirmed] Device-switch storm.** Holding a key while holding LT flipped the active device
  twice per poll (1,241 switches in ~10 s): held input counted as new input every poll.
- **[confirmed] Scroll wheel.** The wheel fell back to `INPUT_SNIPER_ZOOM_IN_SECONDARY` (D-pad Up,
  the phone button) on foot; in a car to `INPUT_VEH_NEXT_RADIO` as a D-pad Left *tap*, which this
  title only acts on when held (the radio carousel).

## 3. What landed (commits on this branch)

| Commit | Change |
|---|---|
| `34f096f` | This root-cause report. |
| `9aaaf99` | `victory-core::input_diag` (lock-free counters, periodic summary, JSON dump, path trace); `pad::PadFamily`, radial stick / trigger thresholds, `MouseGate`. |
| `95c2b27` | Native relay: raw keyboard event withheld for translated keys; steering ramp and context re-translation sent from the title's input thread; scenes told from menus; prompt contract in menus/scenes; device noting moved out of the relay. |
| `72a3f6a` | Mouse kept with a controller connected (one-pad mode); F1 overlay focus leak closed; physical-only device detection with controller family; input poll thread at highest priority; rumble no longer polls on the title thread; diagnostics wiring; F2 panel INPUT row. |
| `8368242` | Prompt contract in play too; latency stat ignores >1 s gaps; task board. |
| `1156013` | Contract follows the situation (no vehicle actions on foot). |
| `31b20e7` | Scroll notches never open the phone or arm the radio wheel. |
| `8806fe7` | Menu glyph set (Q/E tabs, Backspace back; a gameplay key kept where it also works in menus). |
| `ef067a0` | Only *new* input switches the active device. |
| (this round) | Situation-aware action resolution (vehicle actions skipped on foot, first in a vehicle); contract only presses the button whose glyph shows the key; vehicle glyph set; scroll never takes the contract; key checklist. |

### Files modified

- `crates/victory-core/src/input_diag.rs` (new), `pad.rs`, `lib.rs`, `Cargo.toml`
- `crates/victory-loader/src/keyboard_events.rs`
- `crates/victory-hle/src/modules/gameinput.rs`, `gameinput/menu.rs`, `gameinput/mouse.rs`, `xuser.rs`
- `crates/victory-game/src/prompts/bindings.rs`, `prompts/hook.rs`
- `crates/victory-gpu/src/host/panel.rs`
- `docs/development/INPUT_SYSTEM_HANDOFF.md`, `TASK_BOARD.md`, `KEY_CHECKLIST.md`

### Architecture after the change

- **One physical press → one logical action.** The relay sends a translated key only as a pad
  source; the raw keyboard event reaches the title only for keys it did not translate
  (`VICTORY_KEYBOARD_RAW=always` restores the old double delivery for research).
- **One writer thread.** Everything sent to the title's input buffer is sent on the title's own
  input thread (relay callback, or `title_input_tick` from its per-frame GameInput keyboard read).
- **Contexts.** `play` / `vehicle` / `menu` (play off + a menu accept action active) / `map` /
  `wheel` / `scene` (play off, no menu): keys resolve by situation, the mouse keeps the camera in
  scenes, prompt glyphs are drawn per context (gameplay, vehicle, menu sets).
- **Prompt contract.** When none of a key's listed actions is active, the key presses the pad
  button whose on-screen glyph is *that key* (Right Click → LT at an interaction; C → R3 on the
  map; Space → A in scenes). Scroll notches never use it.
- **Device ownership.** Physical keys, mouse, XInput and HID pads are noted separately; scripted
  input (`VICTORY_KEYS*`, `VICTORY_AUTO_A`) never switches devices; only new input switches.

### Input APIs

Unchanged set: `GetAsyncKeyState` (keyboard), Raw Input (mouse motion), XInput 1.4 and HID
(DualSense) for pads, the title's RAGE event buffer for the native relay, `SetThreadPriority`
for the input poll thread. No injection (`SendInput`) into the title.

## 4. Diagnostics

| Switch | Effect |
|---|---|
| `VICTORY_INPUT_DIAG=1` | Every 2 s an `input diagnostics:` log line: active device, controller family, context, poll interval/cost/late polls, title frame time, sample-to-title latency (pad, keys), queue depth, relay outcomes (actions / prompt contract / raw / duplicates blocked), dispatch time, errors handed to the title, device switches, synthetic keys, ignored mouse jitter, XUserFindForDevice calls. |
| `VICTORY_INPUT_DIAG_FILE=<path>` | The same counters as JSON, rewritten every 2 s (atomic rename). |
| `VICTORY_INPUT_TRACE=1` | Per-event path lines (`physical keyboard → GetAsyncKeyState → GameInput keyboard reading`, `keyboard → relay → pad source (raw key withheld)`, …), budget 4096 lines; uncaps the relay's per-key log. |
| `VICTORY_INPUT_PRIORITY=normal` | Leaves input threads at normal priority (A/B comparison). |
| F2 panel | New **INPUT** row: active device (`KBM` / `XBOX` / `PS`) and mean sample-to-title latency. |

Counters are relaxed atomics, always on (a few ns per event); the summary, file and trace only
run when switched on.

## 5. Measurements

All on the dev machine (AMD RX 6700 XT, launcher "High Quality" preset, 1080p, native KB/M on).
"Sample-to-title" = from Vertex's host sample to the title taking that reading. The title reads
input once per frame, so this is dominated by the title's frame time.

| Run | Title frame (mean) | Poll interval (mean / max) | Pad / keys sample-to-title | Late polls | Duplicates blocked | Errors to title |
|---|---|---|---|---|---|---|
| Native baseline (`2022b71`) | — (not measured) | — | — | — | 0 (every key doubled) | — |
| Test 1 | 40.8 ms | 8.6 / 9.7 ms | 47.2 / 61.0 ms | 1 | 129 | 0 |
| Test 2 | 89.6 ms | 8.5 / 9.5 ms | 77.6 / 39.0 ms | 1 | 111 | 0 |
| Test 3 (driving) | 181.0 ms | 8.5 / 9.8 ms | 108.7 / 82.9 ms | 3 | 1,845 | 0 |
| Test 4 | 41.8 ms | 8.4 / 9.1 ms | 41.2 / 26.3 ms | 3 | 516 | 0 |

Reading: Vertex's sampling is punctual (8.4–8.6 ms against an 8 ms target, poll cost ≤0.3 ms,
1–3 late polls per session) and adds at most one poll interval. The rest is the title reading
input once a frame at 5–25 FPS on this GPU. A per-preset / frame-cap / VSync comparison has
**not** been run yet (IN-1); the counters above make it a matter of repeating a run per setting.

## 6. Tests

- Unit tests (all passing): `victory-core` 25, `victory-hle` gameinput 47, `victory-loader`
  keyboard_events 9, `victory-game` prompts 12. New ones cover drift/jitter gates, controller
  family, only-new-input switching, mouse with a controller connected, pad-per-device mouse rule,
  contract ordering by situation, scroll notches, menu and vehicle glyph sets, glyph-filtered
  contract, diagnostics JSON.
- In-game runs (native KB/M on, 5 sessions): mouse capture with a controller plugged in ✔,
  WASD/look ✔, A/D driving with ~100 steering events over 20 vehicle transitions with no
  controller-disconnected screen ✔, Auto Care menu usable (previously stuck) ✔, radio carousel
  (hold Left Arrow, Left/Right Click step stations) ✔.

### Hardware tested

AMD RX 6700 XT; wired Xbox 360 controller (XInput, VID 045E PID 028E) for part of the runs; mouse
with two side buttons. No PlayStation controller, no second controller.

### Verified vs needs hardware validation

| Fix | Status |
|---|---|
| Duplicate key events (native) | **Verified** in logs (counter of blocked duplicates, raw forwards only for unbound keys). |
| Mouse with a controller connected | **Verified** in-game. |
| A/D controller-disconnected screen | **Verified once** (one driving session, no screen). Needs longer play to call it fixed. |
| Right Click at interaction prompts | Fix in latest build; **needs in-game check**. |
| H / Q on foot, Q in weapon switcher | Fix in latest build; **needs in-game check** (key sweep). |
| Menu and vehicle glyphs | Fix in latest build; **needs in-game check** (first-open timing caveat). |
| Device switching (new input only) | Unit-tested; **needs controller + KB/M check**. |
| PlayStation family detection | Code path only; **needs a DualSense**. |
| F1 overlay focus leak | Code fix; **needs in-game check**. |

## 7. Known limitations

- Glyphs change only when the title loads its prompt icon movie, so a device switch shows on the
  next screen that loads prompts, not on one already on screen.
- PlayStation glyphs are not drawn: the family is detected and reported, prompts still use
  keyboard caps or the title's Xbox icons.
- The radio has no quick "next station": the title only offers the held D-pad Left carousel;
  scroll does not change stations (a PC-style macro was offered, not built).
- Default-binding choices left for a decision: Ctrl presses R3 in menus (IN-11), Q includes the
  bicycle front brake (reverses cars), G = detonate shares D-pad Right with the character
  switcher, E = horn (not H).
- `VICTORY_ONE_PAD=0` (pad per device) still refuses the mouse while a controller is connected,
  by design of that mode.
- The legacy stand-in pad path (`native_controls = false`) got the shared fixes (mouse with a
  controller, overlay leak, device detection, diagnostics) but its keys.txt layouts are unchanged.

## 8. Remaining tasks

See `TASK_BOARD.md`. In short: the key-by-key sweep (`KEY_CHECKLIST.md`), the preset / frame-cap /
VSync latency comparison, forcing a prompt-movie reload for instant glyph switching, PlayStation
glyphs, a launcher view for the diagnostics JSON, and the default-binding decisions above.
