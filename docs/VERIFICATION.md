# Verification — v0.1.0

Machine: Windows 11 26H2 (build 26300.9974), MSI B550M-A PRO (Realtek onboard), RTX 5060 Ti.
Binary under test on the PC: MinGW build of commit `e5811cc`, `jackflip.exe` 301 568 bytes,
SHA-256 `c6fc86b6cb95b9664a720ee977f70dda7f5b7e739fcecb4950bb093c5ceacbf5`,
installed at `E:\devtools\jackflip\v0.1.0\app\`. The next commit (`2097a33`) only rewrote one
byte→UTF-16 loop for a newer clippy lint. Release assets are the MSVC build CI makes from the tagged commit.

Oracles are independent of jackflip's code: Windows' MMDevice API as read by `tools/recon` and
`tools/probe` (separate C programs), Windows' process counters, the registry, and the
compiler/linters. Nothing below is jackflip reporting on itself.

## Automated

| Check | Result |
| --- | --- |
| `cargo test --lib` (18 tests: flip rules, unavailable targets, auto-pair on this PC's real layout, pin swap, role alignment, echo clicks, UTF-16 cut, config parsing incl. damaged files, startup flags, Run path matching) | pass |
| `cargo clippy -- -D warnings`, Windows target | pass |
| `cargo fmt --check` | pass |
| CI on clean `windows-latest`, Rust 1.100 (fmt, clippy, tests, MSVC build, size ≤ 400 KB) | pass — 18/18 tests, MSVC `jackflip.exe` 209 408 bytes (run #2) |

## Measured on the target PC

| # | What | How | Expected | Observed | |
| --- | --- | --- | --- | --- | --- |
| M1 | First-run auto-pair | `config.ini` after first start | speaker = rear Realtek, headset = front 2nd output | `bf487d69…` Speakers (Realtek), `68900d91…` 2nd output | ✅ |
| M2 | Roles healed at start (E5) | recon before / after | before: Comms on rear; after: all 3 on front | `DEFAULT FOR: Console Multimedia Communications` on 2nd output | ✅ |
| M3 | One flip moves all 3 roles (E1) | `stress.exe`, state after flip 1 | all 3 → Speakers | all 3 → `Speakers (Realtek(R) Audio)` | ✅ |
| M4 | 40 flips end where they began | `stress.exe` | all 3 on 2nd output | all 3 on 2nd output | ✅ |
| M5 | No leaks | two 40-flip runs | flat on the second run | run 1: private 1960→2336 KB, handles 198→211, threads 1→4 (Core Audio pool, one-time); run 2: 2336→2336 KB, 211→211, GDI 8→8, USER 7→7, threads 4→4 | ✅ |
| M6 | Idle CPU | `QueryProcessCycleTime` over 10 s, before and after stress | 0 | 0 cycles both times | ✅ |
| M7 | Private memory | `GetProcessMemoryInfo` | ≤ 3 MB | 1.9 MB fresh, 2.3 MB after 80 flips | ✅ |
| M8 | Exe size | file size | ≤ 400 KB | 294 KB (MinGW) | ✅ |
| M9 | Startup entry (first run) | registry | Run = quoted exe path, approved | `"E:\devtools\jackflip\v0.1.0\app\jackflip.exe"`, StartupApproved missing (= enabled) | ✅ |
| M10 | IPolicyConfig vtable on build 26300 | M2/M3 succeeded | default changes | changes observed | ✅ |

## Hands-on checklist (needs a person at the PC)

| # | Do | Expect | Result |
| --- | --- | --- | --- |
| H1 | Drag the icon out of the **^** overflow; look at it | Headphone glyph while on headset, speaker glyph on speakers; matches taskbar theme | |
| H2 | Left-click the icon | Sound moves to speakers, glyph changes, Discord follows | |
| H3 | Double-click the icon | Flips once, not twice | |
| H4 | Right-click | Menu lists active outputs, current one checked, pair marked *Speaker* / *Headset* | |
| H5 | Unplug the front headset, left-click while on speakers | Stays on speakers; notice "Headset not available" | |
| H6 | Win+Ctrl+V → pick another output | Icon follows; Discord follows too | |
| H7 | Task Manager → Restart *Windows Explorer* | Icon comes back | |
| H8 | Settings → Personalization → Colors → Light, then back | Glyph colour flips with the taskbar | |
| H9 | Run `jackflip.exe` again | "Already running" notice, still one process | |
| H10 | Sign out / in (or reboot) | jackflip starts, icon appears | |
| H11 | Task Manager → Startup apps → disable jackflip, then sign out / in | Doesn't start; menu shows *Start with Windows* off | |
