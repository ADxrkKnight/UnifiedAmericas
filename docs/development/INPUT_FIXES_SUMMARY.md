# Input Fixes — Round 1 Summary

Branch: `collaborator/input-system-overhaul` · Date: 2026-11-29 · Tested on: AMD RX 6700 XT,
Native GTA VI Keyboard & Mouse **on**, keyboard + mouse (with and without a wired Xbox 360 pad).

Full detail (root causes, evidence, measurements, file list): [INPUT_SYSTEM_HANDOFF.md](INPUT_SYSTEM_HANDOFF.md).
Open items: [TASK_BOARD.md](TASK_BOARD.md). Next step, the key-by-key sweep: [KEY_CHECKLIST.md](KEY_CHECKLIST.md).

## What was fixed

| Problem players saw | Cause | Fix | Checked in game |
|---|---|---|---|
| Mouse not captured / mouse did nothing | Any plugged-in controller (even idle) switched the mouse off | Mouse stays available with a controller connected; both feed the same pad | ✔ |
| One key press did two things | Native mode sent every key as a pad button **and** as a raw keyboard key | Raw key withheld when the key was translated (thousands of duplicates blocked per session) | ✔ (logs) |
| A/D → "Controller Disconnected" | Vehicle steering was written into the game's input buffer from a separate thread every 16 ms | All input sent on the game's own input thread | ✔ one driving session, no screen |
| Stuck at the Auto Care shop / Space prompts did nothing | Scripted scenes were treated as menus, and keys whose action wasn't "active" were dropped | Scenes detected separately; a key presses the pad button its on-screen prompt shows | ✔ shop usable |
| "Hold Right Click to interact" did nothing | Same as above, plus vehicle actions chosen on foot | Prompt-button fallback in play; vehicle actions skipped on foot | needs recheck |
| H opened the character switcher, Q did nothing in the weapon switcher | The game reports some vehicle actions active on foot | Keys resolve by situation (on foot / vehicle / menu) | needs recheck |
| Scroll opened the phone | Scroll fell back to sniper zoom's button, which is also the phone button | Scroll only acts through actions the game has active | ✔ |
| Menu prompts showed MB4 / Q / Ctrl | Prompt glyphs used on-foot bindings everywhere | Separate glyph sets for menus (Q/E tabs, Backspace back) and vehicles (Right/Left Click on the radio) | needs recheck |
| Typing in the F1 Controls overlay also hit the game | Focus check accepted any window of the game process | Overlay input stays in the overlay | needs recheck |
| Prompts flickered between keyboard and controller | Held keys/buttons counted as new input every poll | Only new presses switch the active device; stick drift and mouse jitter ignored | unit tests |

## New tools

- **F2 panel INPUT row** — active device and input latency.
- `VICTORY_INPUT_DIAG=1` — input health line every 2 s in the log (polling, latency, duplicates
  blocked, errors, device switches); `VICTORY_INPUT_DIAG_FILE=<path>` writes it as JSON.
- `VICTORY_INPUT_TRACE=1` — the path of each input event through the pipeline.

## What the numbers say

Vertex samples input every ~8.5 ms with ≤0.3 ms cost. Most input delay players feel is the
game's own frame rate (it reads input once per frame: 5–25 FPS on the test GPU), not Vertex.

## Still open

- Some keys still do unexpected things — the key-by-key sweep is next.
- Default-binding decisions: Ctrl = R3 in menus, Q includes the bicycle brake (reverses cars),
  G = detonate shares the character-switcher button, E = horn rather than H.
- Radio: the game only has "hold D-pad Left" (Left Arrow) for the station carousel; no
  scroll-to-change-station yet.
- Glyphs switch on the next prompt screen, not instantly; PlayStation glyphs not drawn yet.
- Latency comparison across presets / frame caps / VSync not run yet.
