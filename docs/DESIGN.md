# jackflip design

## Problem, as measured on the target PC (Windows 11 26H2, build 26300)

`tools/recon` read every endpoint through the MMDevice API before any code was written:

- Speaker and headset are **separate endpoints** on the Realtek codec: rear 3.5 mm jack →
  `Speakers (Realtek(R) Audio)` (form factor Speakers), front 3.5 mm jack →
  `Realtek HD Audio 2nd output` (form factor Headphones). Switching the default endpoint therefore works.
- The roles were **split**: Console + Multimedia on the front jack, Communications on the rear.
  Discord's "Default" follows Communications, so calls stayed on the speakers.
- 20 render endpoints exist, 6 active; the rest are `NOTPRESENT` leftovers (old GPU/driver HDMI
  outputs) or virtual (AudioRelay, DroidCam). Lists must use `DEVICE_STATE_ACTIVE`.
- Endpoint ids are not stable across reconnects: the controller headset now shows as
  `Headset Earphone (2- Wireless Controller)` with a new id; the old one is `NOTPRESENT`.
- The registry's `ProductName` says "Windows 10 Pro" on this Windows 11 machine. jackflip never
  reads it; nothing version-gated.

What already exists: Windows 11's Win+Ctrl+V output picker (changes Console + Multimedia only)
and SoundSwitch (hotkey/double-click cycling; changes only Multimedia by default). jackflip's
difference is behavioral: one click flips a fixed pair, all three roles move, and the split is
also healed when the switch came from Windows' own picker.

## Decisions

| Decision | Why |
| --- | --- |
| Rust + `windows` crate, raw Win32, no GUI framework, no async runtime | Smallest binary and memory; one thread |
| Hidden top-level window, not `HWND_MESSAGE` | Message-only windows get no broadcasts; `TaskbarCreated` and `WM_SETTINGCHANGE` are broadcasts |
| COM apartment: MTA on the UI thread | Core Audio calls never pump messages, so the window procedure is never re-entered mid-update |
| `IMMNotificationClient` → `PostMessage` only, coalesced by an atomic flag | Callbacks must be non-blocking; a burst of events becomes one refresh |
| Set all three roles on every switch | Communications apps follow |
| "Keep roles together" (default on): align Multimedia + Communications to Console after any change | Heals the split Windows' own picker leaves |
| Pair = endpoint ids; names stored only for messages | Ids are what Windows uses; names change |
| First run: auto-pick by form factor, preferring current defaults | Correct on the target PC without configuration (unit-tested with its real layout) |
| Tray glyph from Segoe Fluent Icons (fallback Segoe MDL2 Assets), drawn at runtime | Native look, theme- and DPI-aware, no image assets |
| `uID`-based tray icon, not `guidItem` | A GUID icon is bound to the exe path; moving the exe would break it |
| Startup via `HKCU\…\Run`; respect `StartupApproved` | No admin; Task Manager's switch keeps working |
| Config `%APPDATA%\jackflip\config.ini`, lenient parser, atomic write | A damaged file degrades to defaults |
| Balloons only for problems; success feedback = the icon changes | No extra popups |

`IPolicyConfig` vtable order was taken from two independent declarations (the
`com-policy-config` crate and EreTIk's `PolicyConfig.h` as used by Sunshine); both put
`SetDefaultEndpoint` 11th after `IUnknown`.

## Budgets

| Budget | Target |
| --- | --- |
| Exe size (release) | ≤ 400 KB (CI fails above) |
| Private memory, idle | ≤ 3 MB |
| CPU while idle | 0 cycles over 10 s (no timers, no polling) |
| Threads owned by jackflip | 1 (Core Audio adds its own pool threads) |
| Leaks | handles / GDI / USER / private flat across repeated 40-flip runs |

## Edge cases

| # | Trigger | Expected |
| --- | --- | --- |
| E1 | Click while on headset / speaker | Flip to the other, all 3 roles |
| E2 | Click while on another output (monitor, virtual) | Go to speaker; headset if speaker gone |
| E3 | Target unplugged / disabled / absent | No switch; balloon names the device |
| E4 | Only one of the pair pinned | Balloon asks to pick; empty slot auto-filled when a matching device appears |
| E5 | Default changed outside jackflip (Win+Ctrl+V, Settings) | Icon/tooltip follow; roles aligned if option on |
| E6 | Explorer restarts | Icon re-added on `TaskbarCreated` |
| E7 | Taskbar not ready at sign-in | `NIM_ADD` fails silently; `TaskbarCreated` adds it |
| E8 | Audio service not ready at sign-in / restarted | Retry with backoff (1 s → 60 s) / reconnect on first failed call |
| E9 | Theme light ⇄ dark, DPI or display change | Icon redrawn only if look changed |
| E10 | Sleep / resume | Refresh on `PBT_APMRESUMEAUTOMATIC` |
| E11 | Second launch | Existing instance shows "already running"; `--toggle` flips it |
| E12 | Exe moved | Run entry repointed on next start |
| E13 | Startup disabled in Task Manager | Not overridden; menu shows it off |
| E14 | Double-click / Enter sends two selects | Second one inside the double-click time is ignored |
| E15 | Device names with `&` | Escaped in the menu |
| E16 | Long names / emoji | Tooltip cut to 127 UTF-16 units without splitting a surrogate |
| E17 | Device hot-plugged while the menu is open | Menu acts on its own snapshot |
| E18 | Pinning the device that's in the other slot | Slots swap; never the same device twice |
| E19 | Damaged / missing config | Defaults; first run enables startup |
| E20 | `IPolicyConfig` call fails | Balloon with the error; no crash |
| E21 | No icon font | Plain dot glyph, never an invisible icon |
