# jackflip

One click on the tray icon flips Windows' audio output between your **speakers** and your
**headset**: all three default-device roles at once, so Discord, Teams and Zoom follow along
instead of staying on the old device.

- **Tiny and idle-silent.** ~300 KB exe, ~2 MB private memory, one thread, no timers or polling:
  it sleeps until Windows reports an audio change or you click.
- **Native look.** The tray glyph comes from Windows' own icon font (speaker / headphone),
  follows the taskbar's light/dark theme and stays sharp at any DPI.
- **Knows the difference.** Speaker and headset are picked automatically from what Windows says
  each output physically is (form factor), preferring the ones you already use. You can re-pin them.

## Use

| Action | What happens |
| --- | --- |
| Left-click the icon (or select it + Enter) | Flip speaker ⇄ headset |
| Right-click | Menu: every active output (click one to switch to it), **Speaker ▸** / **Headset ▸** to re-pin, *Keep roles together*, *Start with Windows*, *Exit* |
| `jackflip.exe --toggle` | Flips the running instance (bind it to a key with any hotkey tool) |
| Run it a second time | The running one says it's already in the tray |

Windows 11 puts new tray icons under the **^** overflow. Drag it onto the taskbar, or turn it on in
*Settings → Personalization → Taskbar → Other system tray icons*.

### Keep roles together (on by default)

Windows keeps three defaults: *Console* (most apps), *Multimedia* and *Communications* (Discord,
Teams, Zoom). The quick-settings picker and Win+Ctrl+V only change the first two, which is why
calls keep coming out of the old device. With this option on, jackflip makes the other two
follow Console, also when you switch from Windows' own picker. Turn it off if you deliberately
want calls on a different device.

### Start with Windows

On first run jackflip adds itself to your user's startup (`HKCU\…\Run`, no admin needed).
Toggle it from the menu. If you disable it in Task Manager's *Startup apps*, jackflip respects
that; turning it back on from jackflip's menu re-enables it. If you move the exe, the entry is
updated the next time you run it from the new place.

Settings live in `%APPDATA%\jackflip\config.ini`.

## Install

Download `jackflip.exe` from the latest release (or build it), put it somewhere permanent and run it.
To remove: right-click → turn off *Start with Windows* → *Exit*, then delete the exe and
`%APPDATA%\jackflip`.

## Build

```powershell
cargo build --release      # target\release\jackflip.exe
cargo test --lib           # rules (pure Rust, runs on any OS)
```

Rust 1.88+, MSVC toolchain. Dependencies: the `windows` crate (runtime) and `embed-resource` (build).

## How it works / limits

- Switching uses `IPolicyConfig::SetDefaultEndpoint`, the **undocumented** COM interface behind
  Windows' own Sound panel; there is no public API for setting the default device. It has been
  stable since Windows 7, but a future Windows build could break it. jackflip then shows an error
  balloon instead of crashing.
- It never switches to an output that is unplugged, disabled or absent; you get a short notice instead.
- Apps that open a *specific* device (not "Default") won't move. That's the app's choice.
- `docs/DESIGN.md`: decisions, budgets, edge cases. `docs/VERIFICATION.md`: what was measured and how.
- `tools/`: `recon` lists every audio endpoint with jack info; `probe`/`stress` measure jackflip
  from the outside (memory, handles, idle CPU cycles, registry).

## License

MIT
