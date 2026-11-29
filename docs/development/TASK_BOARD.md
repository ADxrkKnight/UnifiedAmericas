# Vertex Task Board

No task board existed in the repository when the input-system work started; this file holds the
input items until the team's real board (if it lives elsewhere) takes them over.

Status: `todo` · `in progress` · `needs hardware check` (done in code, waiting on an in-game or
physical-controller test) · `done` (verified).

## Input system — branch `collaborator/input-system-overhaul`

Details, evidence and file lists: [INPUT_SYSTEM_HANDOFF.md](INPUT_SYSTEM_HANDOFF.md).

| # | Item | Status | Notes |
|---|---|---|---|
| IN-1 | Input latency investigation | in progress | Poll interval, poll cost, sample-to-title latency and queue depth are now measured; the per-preset / frame-cap / VSync comparison is still to run. |
| IN-2 | Input pipeline optimization | needs hardware check | Input poll thread at highest priority; rumble no longer polls XInput on the title thread; relay sends only on the title thread. |
| IN-3 | Duplicate input resolution | needs hardware check | Native relay no longer forwards the raw key for translated keys (duplication confirmed in the native baseline log). F1 overlay keys no longer reach the game. |
| IN-4 | False controller-disconnected prompt | needs hardware check | A/D steering ramp moved off its own thread onto the title's input thread. XUserFindForDevice calls are logged, in case the screen persists. |
| IN-5 | KBM/controller binding isolation | in progress | Keyboard binds (`native-keys.txt`, `keys.txt`) and pad input are separate files and paths; prompt-contract fallback makes "Press C" / "Press Space" do what the glyph says. Rebinding-persistence checks still to do. |
| IN-6 | Dynamic input-source detection | needs hardware check | Physical-only detection (scripted keys ignored), radial stick deadzone, mouse jitter gate, mouse kept with a controller plugged in. |
| IN-7 | Instantaneous glyph switching | todo | Device switch is immediate, but the Scaleform hook only swaps glyphs when the title next loads its icon movie. Forcing a reload is the open problem. |
| IN-8 | Controller layout identification | in progress | XInput → Xbox, DualSense HID → PlayStation, tracked per slot and for the active pad. PlayStation glyph drawing not done yet. |
| IN-9 | Input diagnostic tooling | in progress | `VICTORY_INPUT_DIAG`, `VICTORY_INPUT_DIAG_FILE`, `VICTORY_INPUT_TRACE`, F2 panel INPUT row. Launcher view not done yet. |
| IN-11 | Decide: should Ctrl keep pressing R3 in menus? | todo (decision) | Default `native-keys.txt` binds `Ctrl = … \| INPUT_MAP_MENU_RS, INPUT_GAME_MENU_RS, INPUT_FRONTEND_RS`, so in menus Ctrl does what C does. Kept for now (2026-11-29) until its effect elsewhere is known. If removed, change only the launcher's default template, not users' files. |
| IN-10 | Automated regression testing | in progress | Unit tests for gates, families, mouse with a controller connected, diagnostics. Relay translation needs the title's memory, so it is covered by in-game runs. |
