# Native KB/M Key Checklist

Every key in the default `native-keys.txt` (launcher built-in layout) and what it is bound to.
For each key, a press does the **first action the game has active right now** in that column
(on foot: vehicle actions are skipped; in a vehicle they are tried first; in menus the menu
column comes first). Mark what actually happens.

Result codes: `OK` · `WRONG: <what happened>` · `NOTHING` · `N/A` (could not reach that situation).

Things already known (2026-11-29 tests): E = horn in a vehicle (GTA V PC default, not H);
G shares D-pad Right with the character switcher; Q includes the bicycle front brake, which is
LT (reverse) in cars; Ctrl presses R3 in menus (IN-11). The radio carousel opens by *holding*
Left Arrow (D-pad Left); Left/Right Click step stations inside it.

| Key | On foot | In a vehicle | Menus | On foot result | Vehicle result | Menu result |
|---|---|---|---|---|---|---|
| `W` | Move Up Only, Parachute Pitch Up Only, Script Pad Up | Veh Accelerate, Veh Car Accelerate, Veh Boat Accelerate, Veh Fly Throttle Up, Veh Plane Throttle Up, Veh Pushbike Pedal Alt | Frontend Map Move Ud, Game Menu Stick Up, Game Menu Up, Frontend Up |  |  |  |
| `S` | Move Down Only, Parachute Pitch Down Only, Script Pad Down | Veh Brake, Veh Car Brake, Veh Boat Brake, Veh Fly Throttle Down, Veh Plane Throttle Down, Veh Pushbike Rear Brake | Frontend Map Move Ud, Game Menu Stick Down, Game Menu Down, Frontend Down |  |  |  |
| `A` | Move Left Only, Parachute Turn Left Only, Script Pad Left | Veh Car Turn Left Only, Veh Boat Turn Left Only, Veh Move Left Only, Veh Fly Roll Left Only, Veh Plane Roll Left Only | Frontend Map Move Lr, Game Menu Stick Left, Game Menu Left, Frontend Left |  |  |  |
| `D` | Move Right Only, Parachute Turn Right Only, Script Pad Right | Veh Car Turn Right Only, Veh Boat Turn Right Only, Veh Move Right Only, Veh Fly Roll Right Only, Veh Plane Roll Right Only | Frontend Map Move Lr, Game Menu Stick Right, Game Menu Right, Frontend Right |  |  |  |
| `Space` | Jump, Dive, Melee Block, Skip Cutscene | Veh Handbrake, Veh Jump | Map Menu Accept, Game Menu Accept, Frontend Accept |  |  |  |
| `Shift` | Sprint | Veh Car Boost, Veh Pushbike Sprint Alt | Map Menu Ls, Game Menu Ls, Frontend Ls |  |  |  |
| `Ctrl` | Duck, Script Rleft | Veh Duck | Map Menu Rs, Game Menu Rs, Frontend Rs |  |  |  |
| `LeftClick` | Attack, Melee Grapple, Skip Cutscene | Veh Car Attack, Veh Boat Attack, Veh Plane Attack, Veh Attack, Veh Passenger Attack | Map Menu Accept, Game Menu Accept, Frontend Accept |  |  |  |
| `RightClick` | Aim, Melee Strafe | Veh Car Aim, Veh Boat Aim, Veh Plane Aim, Veh Aim, Veh Passenger Aim | Map Menu Cancel, Game Menu Cancel, Frontend Cancel |  |  |  |
| `MiddleClick` | Phone, Map Poi | — | Map Poi, Game Menu Extra Option |  |  |  |
| `WheelUp` | Radial Menu Slot Nav Next, Sniper Zoom In Secondary | Veh Next Radio | Game Menu Up, Frontend Up |  |  |  |
| `WheelDown` | Radial Menu Slot Nav Prev, Sniper Zoom Out Secondary | Veh Next Radio | Game Menu Down, Frontend Down |  |  |  |
| `Mouse4` | Open Wheel Menu | Veh Select Next Weapon | Map Menu Cancel, Game Menu Cancel, Frontend Cancel |  |  |  |
| `Mouse5` | Cover | Veh Headlight | Map Menu Accept, Game Menu Accept, Frontend Accept |  |  |  |
| `Tab` | Open Wheel Menu | Veh Select Next Weapon | Map Menu Extra Option, Game Menu Extra Option, Frontend Y |  |  |  |
| `F` | Enter, Parachute Deploy, Parachute Detach | Veh Exit | Map Menu Option, Game Menu Option, Frontend X |  |  |  |
| `E` | Context, Talk, Weapon Special Two, Parachute Brake Right | Veh Horn, Veh Fly Vertical Flight Mode, Veh Grappling Hook | Game Menu Tab Right, Frontend Rb |  |  |  |
| `Q` | Cover, Cover Aim, Context Secondary, Parachute Brake Left | Veh Next Radio, Veh Pushbike Front Brake | Game Menu Tab Left, Frontend Lb |  |  |  |
| `R` | Reload, Melee Attack Light, Melee Attack | Veh Reload | Map Menu Option, Game Menu Option, Frontend X |  |  |  |
| `G` | Detonate, Quick Use Item | — | Game Menu Extra Option |  |  |  |
| `H` | Toggle Holster, Pickup | Veh Headlight, Veh Roof, Veh Shuffle | Game Menu Extra Option |  |  |  |
| `C` | Look Behind, Focus Cam Hold | — | Frontend Rs |  |  |  |
| `V` | Frontend Select, Map | — | Frontend Select |  |  |  |
| `M` | Map, Frontend Select | — | Map Menu Cancel, Game Menu Cancel, Frontend Cancel |  |  |  |
| `Z` | Reveal Hud, Select Radar Mode | — | Game Menu Option |  |  |  |
| `X` | Switch Shoulder, Parachute Smoke | Veh Duck, Veh Drop Projectile | Frontend X |  |  |  |
| `B` | Toggle Weapon Scope, Switch Firing Mode | — | Frontend Y |  |  |  |
| `T` | Switch Character, Show Switch Character | — | — |  |  |  |
| `Esc` | Frontend Pause | — | Map Menu Cancel, Game Menu Cancel, Frontend Cancel |  |  |  |
| `P` | Frontend Pause | — | Frontend Pause |  |  |  |
| `Enter` | Skip Cutscene | — | Map Menu Accept, Game Menu Accept, Frontend Accept |  |  |  |
| `Backspace` | — | — | Map Menu Cancel, Game Menu Cancel, Frontend Cancel |  |  |  |
| `ArrowUp` | Phone | — | Game Menu Up, Frontend Up |  |  |  |
| `ArrowDown` | Reveal Hud | — | Game Menu Down, Frontend Down |  |  |  |
| `ArrowLeft` | Player Menu | — | Game Menu Left, Frontend Left |  |  |  |
| `ArrowRight` | Context | — | Game Menu Right, Frontend Right |  |  |  |
| `PageUp` | Scripted Fly Zup | — | Frontend Rt |  |  |  |
| `PageDown` | Scripted Fly Zdown | — | Frontend Lt |  |  |  |
| `Delete` | — | — | Frontend Delete |  |  |  |
| `CapsLock` | Special Ability | Veh Pushbike Sprint Alt | Frontend Select |  |  |  |
| `Comma` | — | Veh Next Radio | — |  |  |  |
| `Period` | — | Veh Next Radio | — |  |  |  |
| `LeftBracket` | Sniper Zoom Out Secondary, Sniper Zoom Out Only | — | — |  |  |  |
| `RightBracket` | Sniper Zoom In Secondary, Sniper Zoom In Only | — | — |  |  |  |
| `F9` | Drop Weapon | — | — |  |  |  |
| `F10` | Drop Ammo | — | — |  |  |  |
| `Numpad4` | — | Veh Fly Roll Left Only, Veh Plane Roll Left Only | — |  |  |  |
| `Numpad5` | — | Veh Fly Pitch Down Only, Veh Plane Pitch Down Only | — |  |  |  |
| `Numpad6` | — | Veh Fly Roll Right Only, Veh Plane Roll Right Only | — |  |  |  |
| `Numpad7` | — | Veh Fly Select Target Left | — |  |  |  |
| `Numpad8` | — | Veh Fly Pitch Up Only, Veh Plane Pitch Up Only | — |  |  |  |
| `Numpad9` | — | Veh Fly Select Target Right | — |  |  |  |

Mouse look, mouse in menus (D-pad steps), map cursor and the radial wheels are mouse motion, not
keys; note anything odd about them here:

- Mouse look:
- Menus with the mouse:
- Map:
- Weapon / item wheel:
