# input-repeater

Wrapper that repeats any held mouse or keyboard button at a fixed interval. It
grabs matching Linux evdev devices, mirrors them through a uinput virtual device,
and turns a held target button into rapid press/release cycles.

## Build

```sh
cargo build --release
```

Binary: `target/release/input-repeater`

## Usage

```sh
# Auto-repeat Mouse 4 every 10 ms while a game runs
input-repeater --button mouse4 --interval 10 -- /path/to/game

# Keyboard key, 20 ms period
input-repeater --button space --interval 20 -- /path/to/game

# Standalone (no wrapped command), stop with Ctrl+C
input-repeater --button mouse5

# Show devices that have the chosen button
input-repeater --button mouse4 --list
```

Defaults: `--button mouse4`, `--interval 10` ms, hold time = half the interval.

`--button` accepts:

- Mouse: `mouse1`..`mouse8`, `left`/`right`/`middle`, `side`/`back`, `extra`/`forward`
- Keyboard names: letters, digits, `space`, `enter`, `esc`, `tab`, `f1`..`f24`,
  modifiers (`shift`, `ctrl`, `alt`, `meta`), arrows (`arrow-left`), keypad (`kp0`), etc.
- Any numeric evdev key code, decimal or hex (`57`, `0x39`)

Everything after `--` is executed as the command (its arguments are passed
through untouched).

Other options:

- `--hold-ms <MS>` — how long each synthetic press stays down
- `--device <FILTER>` — limit to a device path, `eventN`, or name substring (repeatable)
- `--quiet` — suppress log lines

## Heroic Games Launcher (Rocket League)

Per-game Settings -> Advanced -> Wrapper command:

- Wrapper: `input-repeater` (or `/home/microgod/.local/bin/input-repeater` if `~/.local/bin` is not in `PATH`)
- Arguments: `--button mouse5 --interval 30 --`

![Heroic Games Launcher wrapper command](docs/heroic-wrapper.png)

The trailing `--` is required because Heroic appends the game command after the
wrapper arguments. Use any button/interval from the options above (defaults are
`--button mouse4 --interval 10`).

## In-game only

When wrapping a command, repeating is gated to the launched game's focused
window. On Hyprland the wrapper watches the compositor's active window; if the
active window is the game (or its gamescope/gamemode parent) the held button
repeats, otherwise the button is forwarded once like a normal press. Switching
focus while holding the button stops the repeats immediately.

Without Hyprland IPC (other compositors, no env vars), the wrapper cannot tell
what is focused and falls back to repeating globally. Standalone mode (no `--`
command) also repeats globally.

## Notes

- Needs read access to `/dev/input/event*` (usually the `input` group) and write
  access to `/dev/uinput`.
- `EVIOCGRAB` is exclusive: if another daemon has already grabbed a keyboard or
  mouse, that device is skipped with a log line. Any matching ungrabbed device
  (including a daemon's forwarding virtual device) is still used.
