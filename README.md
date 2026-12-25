# fisherwatch 🐟

A World of Warcraft fishing bot for Linux, written in Rust. It listens
directly to WoW's audio output via PipeWire, detects the bobber splash sound
above a configurable dB threshold, and presses a key to catch the fish using a
uinput virtual keyboard — no screen capture or pixel scanning required.

---

## How it works

1. **Wait for playback.** fisherwatch looks for an audio playback stream whose
   PipeWire `application.name` contains **App name match**. It ignores recording
   and video streams. You can start it before launching the game.
2. **Check capture.** Once it finds a match, fisherwatch waits for usable audio
   from that stream. The game still plays through your usual speakers or headset.
   Focus the game during the five-second countdown before fishing starts.
3. **Fish.** When enabled and due, the lure is applied before casting. After
   each cast, fisherwatch ignores the cast sound for **Cast delay**, then listens
   for a splash. Only audio received while listening can trigger a catch.
4. **Catch or recast.** If the RMS level reaches the threshold, fisherwatch
   waits a random **React delay** and taps **Interact key**. On timeout it logs
   the peak level instead. In either case it waits **Recast delay** before the
   next cast.

**Stop** works while waiting for the game, during delays, and while listening.
If the selected stream disappears or capture fails, the session stops rather
than continuing to send keys. Check the log, restore playback and press **Start**.

---

## Requirements

### System

| Requirement | Notes |
|---|---|
| Linux | Desktop session with `/dev/uinput` access |
| PipeWire ≥ 0.3.65 | Must be the active audio server. The Rust bindings also require development headers from 0.3.65 or newer. |
| WirePlumber | The default PipeWire session manager on most distros |
| Rust ≥ 1.85 | Rust 2024 edition; use a current stable toolchain |
| Build tools | C compiler, libclang, pkg-config and PipeWire development headers |

Check the runtime and development versions:

```bash
pw-cli --version
pkg-config --modversion libpipewire-0.3
```

### Build dependencies

**Arch Linux**

```bash
sudo pacman -S pipewire wireplumber base-devel clang
```

**Fedora**

```bash
sudo dnf install pipewire-devel wireplumber gcc clang-libs pkgconf-pkg-config
```

**Ubuntu / Debian**

```bash
sudo apt install libpipewire-0.3-dev wireplumber build-essential libclang-dev pkg-config
```

### Runtime permissions — uinput

Run fisherwatch as your desktop user so it can reach your PipeWire session.
It needs access to `/dev/uinput` to create a virtual keyboard. Your desktop
session may already grant access through an ACL.

You can check the device node and its permissions with:

```bash
ls -l /dev/uinput
getfacl /dev/uinput  # optional, shows ACLs if present
```

If access is denied, ask your administrator for a rule limited to `uinput`.
Membership in the `input` group can also grant access to other devices,
including the physical keyboard. Do not run the GUI as root.

---

## Building

```bash
git clone https://github.com/Jashooa/fisherwatch
cd fisherwatch
cargo build --release
```

The compiled binary is at `target/release/fisherwatch`.

---

## Running

```bash
./target/release/fisherwatch
```

The app opens **stopped**. Choose **Monitor audio** to check playback without
sending any keys, or **Start** to fish. Press **Stop** to leave either mode.
Virtual key presses go to the focused window. Keep the game focused while
fishing and stop the bot before switching to a different application.

### Dashboard

- **Game audio** shows whether fisherwatch is searching for playback, receiving
  audio or has encountered an error. **Keyboard** checks access to `/dev/uinput`.
  **Ready** means the device can be opened; **Active** means the virtual keyboard
  was created for fishing. Monitoring does not require keyboard access.
- **Casts**, **Splashes** and **Timeouts** count successful casts, detected
  splashes and missed casts. They reset on **Start**, not when you stop or
  monitor audio. A detected splash does not confirm that the game awarded loot.
- **Lure refresh** shows when the next application is due. The countdown
  continues while stopped. Closing fisherwatch resets the timer and counters.
- **Activity** shows fishing stages, detections, warnings and errors in different
  colors. **Clear** removes log entries without resetting the session counts.
- Use the four-corner button to switch between the dashboard and compact mode.
  The pin requests **Always on top** in either view. Some Wayland compositors
  ignore this request.

---

## Configuration

Select **Keybinds**, **Audio**, **Timing** or **Lure** to edit a group of
settings. Click a key and press a letter, digit, function key (F1–F12) or
supported punctuation key without modifiers. Bindings use physical key
positions; numpad digits map to the number row. Press **Esc** to cancel.

Stop fishing before editing settings. While monitoring, you can adjust the
threshold but must stop before changing **App name match**. A blank name or
reversed delay range prevents starting and saving. Set both ends of a range
to the same value for a fixed delay.

Valid edits, compact mode, the pin and auto-scroll are saved automatically to
`$XDG_CONFIG_HOME/fisherwatch/settings.toml` (normally
`~/.config/fisherwatch/settings.toml`). A failed save is reported in
**Activity**. If a settings file is invalid, fisherwatch reports the path at
startup and leaves it untouched. Correct the file or move it aside to start
with defaults. If another window saves different settings, fisherwatch will
not overwrite them. Restart the older window to load the changes.

| Setting | Default | Description |
|---|---|---|
| **Cast key** | `1` | Key bound to your fishing macro in WoW |
| **Interact key** | `H` | Key bound to your interact / right-click macro |
| **Lure refresh** | Enabled | Whether to apply a lure automatically |
| **Lure key** | `2` | Key bound to your lure item |
| **Fishing rod key** | `3` | Key used after the lure key to apply the lure |
| **Lure duration** | `600 s` | Time between lure applications (10 minutes) |
| **Post-lure delay** | `1 s` | Additional wait after the lure cast finishes and before normal fishing resumes |
| **dB threshold** | `-24 dBFS` | Minimum RMS level for a splash. Lower = more sensitive |
| **Cast delay** | `2000 ms` | Time to wait after casting before listening starts (lets the cast sound fade) |
| **Listen timeout** | `25 000 ms` | How long to wait for a splash before recasting |
| **React delay** | `250 – 850 ms` | Random delay between detecting the splash and pressing the interact key |
| **Recast delay** | `2500 – 3000 ms` | Random delay between the end of one cycle and the next cast |
| **Detection cooldown** | `500 ms` | Minimum time between successive splash detections (prevents double-triggers) |
| **App name match** | `World of Warcraft` | Substring matched against PipeWire `application.name` to find WoW's audio node |

### Tuning the dB threshold

The threshold is the most important setting and needs to match your in-game
audio levels.

fisherwatch calculates RMS from per-channel power, so out-of-phase stereo
channels do not cancel each other as they could in a mono mix. Tune the
threshold against the logged dBFS values as usual.

1. Keep **Sound Effects** on and turn down music and ambience so the splash
   is louder than the background.
2. Choose **Monitor audio**. Watch the meter as you fish manually. Click
   **Peak** to reset the highest reading between measurements.
3. Click or drag the threshold marker on the meter, or edit **Threshold** under
   **Audio**. A `-27 dBFS` splash will not trigger a `-24 dBFS` threshold.
   Try `-28 dBFS` if the background is quieter than that.
4. Press **Stop**, then **Start** to fish with the new threshold. Raise it if
   background sounds cause false catches. If no audio frames arrive, check the
   playback stream rather than lowering the threshold.

### WoW setup

Bind your fishing/cast key to `1` and the built-in Interact With Target key to
`H` (set it in Key Bindings → Targeting → *Interact With Target*). These are
the fisherwatch defaults. When **Lure refresh** is enabled, bind your lure item
to `2` and the action that applies it using the fishing rod to `3`.

fisherwatch presses the lure key, then the rod key, waits five seconds for the
lure cast to complete, and then waits the configured **Post-lure delay** before
starting normal fishing. It does this at startup and after **Lure duration** has
elapsed. The timer is retained when you stop and restart the bot while
fisherwatch stays open; closing the application resets it. Disable **Lure
refresh** to skip all automatic lure keys and waits while retaining the timer.

### Alternative: Better Fishing addon

If you'd rather avoid tuning audio thresholds, you can use the Better Fishing
addon which automatically handles audio levels and can bind casting and
interact to a single key. See: [Better Fishing addon](https://addons.wago.io/addons/better-fishing)

### Finding the PipeWire node name

If the bot reports that it cannot find WoW's audio node, check what name
Proton/Wine registers it under:

```bash
pw-dump | grep -A 10 '"application.name"'
```

Look for an entry that looks like WoW (it might be `"wine"`, `"WoW"`,
`"wow-64.exe"`, or similar depending on your Wine/Proton version) and update
**App name match** accordingly. The match is case-insensitive and a substring,
so `"wow"` will match `"wow-64.exe"`.

---

## Architecture

- `src/main.rs` starts the GUI and manages the process-wide PipeWire lifetime.
- `src/gui.rs` and `src/gui/` display the dashboard, edit the configuration
  and show the bounded activity log from `src/logger.rs`.
- `src/settings.rs` loads, validates and saves settings.
- `src/bot.rs` owns one worker per session. `src/bot/fishing.rs` controls
  fishing and lure timing. `src/virtual_keyboard.rs` emits the key presses.
- `src/audio_listener.rs` dispatches PipeWire events on that worker during
  discovery, delays and listening. `src/audio_listener/capture.rs` handles
  stream callbacks and `src/audio_listener/signal.rs` measures audio levels.

---

## Dependencies

| Crate | Purpose |
|---|---|
| `eframe` / `egui` | Immediate-mode GUI |
| `pipewire` | PipeWire bindings (node discovery + audio capture) |
| `evdev` | uinput virtual keyboard |
| `crossbeam-channel` | Bounded channel for log messages |
| `anyhow` | Ergonomic error handling |
| `log` | Logging facade |
| `chrono` | Timestamp formatting in the log viewer |
| `rand` | Randomised timing delays |
| `serde` / `toml` | Configuration file format |
| `rustix` | Prevent simultaneous writes to the settings directory |

---

## Limitations & known issues

- **Linux only.** PipeWire and uinput are Linux-specific.
- **PipeWire only.** Systems using plain ALSA or PulseAudio (without
  PipeWire) are not supported.
- **No auto-loot or character movement.** fisherwatch only handles the
  cast-and-catch loop.
- **Anti-cheat.** Use at your own risk. This tool interacts with the OS audio
  and input subsystems only and does not touch WoW's memory, but any
  automation may violate the game's Terms of Service.

---

## License

MIT — see [`LICENSE`](LICENSE).
