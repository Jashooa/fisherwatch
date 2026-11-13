# fisherwatch 🐟

A World of Warcraft fishing bot for Linux, written in Rust. It listens
directly to WoW's audio output via PipeWire, detects the bobber splash sound
above a configurable dB threshold, and presses a key to catch the fish using a
uinput virtual keyboard — no screen capture or pixel scanning required.

---

## How it works

```
┌─────────────────────────────────────────────────────────────────┐
│  PipeWire graph                                                 │
│  ┌──────────────┐   audio samples   ┌──────────────────────┐   │
│  │ World of     │ ─────────────────▶│ fisherwatch capture  │   │
│  │ Warcraft     │  (tapped, WoW     │ stream (Phase 2)     │   │
│  │ output node  │   still plays)    └──────────┬───────────┘   │
│  └──────────────┘                              │ AudioEvent     │
└───────────────────────────────────────────────-│───────────────┘
                                                 ▼
                              ┌──────────────────────────────┐
                              │  Bot thread                  │
                              │  RMS dB > threshold?         │
                              │  → tap interact key via      │
                              │    uinput virtual keyboard   │
                              └──────────────────────────────┘
```

1. **Node discovery (Phase 1)** — fisherwatch connects to the PipeWire daemon
   and watches the graph registry for a node whose `application.name` property
   contains the configured match string (default: `"World of Warcraft"`). It
   waits indefinitely for the node to appear, so you can start fisherwatch
   before launching the game.

2. **Audio capture (Phase 2)** — once the node is found, a PipeWire capture
   stream is created with `TARGET_OBJECT` pointing at WoW's output node. The
   audio is *tapped*: WoW continues playing through your speakers/headset
   normally while fisherwatch receives a copy of the raw F32LE samples.

3. **Splash detection** — the process callback runs on PipeWire's real-time
   thread. It computes RMS from the average per-channel signal power and reports
   the level in dBFS, avoiding phase cancellation between stereo channels. A
   `SplashDetected` event is sent over a lock-free crossbeam channel when the
   level exceeds the threshold; a cooldown prevents double-triggers.

4. **Key press** — the bot thread receives the event, waits a randomised
   human-like reaction delay, then taps the configured interact key via a
   `uinput` virtual keyboard device.

---

## Features

- **Zero manual audio routing** — no `pw-loopback`, virtual sinks, or ALSA
  config needed. fisherwatch finds WoW's PipeWire node automatically.
- **Isolated detection** — only WoW's audio is analysed, so Discord, music, or
  system sounds cannot trigger false positives.
- **Human-like timing** — key presses use a randomised hold duration and a
  configurable randomised reaction delay range.
- **Lure refresh** — applies the lure at startup and refreshes it after the
  configured duration without interrupting fishing.
- **Interruptible** — Stop responds within ~500 ms even during a 25-second
  listen window.
- **egui GUI** — live timestamped log viewer, collapsible settings panel,
  Start/Stop button. All settings are locked while the bot is running.

---

## Requirements

### System

| Requirement | Notes |
|---|---|
| Linux | Tested on Arch / Fedora / Ubuntu 22.04+ |
| PipeWire ≥ 0.3.44 | Must be the active audio server (`pactl info \| grep PipeWire`) |
| WirePlumber | The default PipeWire session manager on most distros |
| Rust ≥ 1.80 | Earlier versions may work but are untested |
| `libpipewire-0.3-dev` | Needed at **build** time only |

Check your PipeWire version:

```bash
pw-cli --version
```

### Build dependencies

**Arch Linux**

```bash
sudo pacman -S pipewire pipewire-jack wireplumber base-devel
```

**Fedora**

```bash
sudo dnf install pipewire-devel wireplumber
```

**Ubuntu / Debian**

```bash
sudo apt install libpipewire-0.3-dev wireplumber
```

### Runtime permissions — uinput

fisherwatch creates a `uinput` virtual keyboard device. On many systems
access to uinput requires either root or membership of the `input` group.
However, some systems grant access via ACLs (for example, seat/device ACLs
managed by systemd-logind or the session manager), so you may already be able
to use uinput without adding yourself to the group or using sudo — if
fisherwatch runs for you without elevation, no further action is needed.

You can check the device node and its permissions with:

```bash
ls -l /dev/uinput
getfacl /dev/uinput  # optional, shows ACLs if present
```

If you do need to grant access, one common approach is to add your user to the
`input` group:

```bash
# Add yourself to the input group (log out and back in afterwards)
sudo usermod -aG input "$USER"
```

Alternatively, create a udev rule so the device node is writable by the
`input` group without any session restart:

```bash
echo 'KERNEL=="uinput", GROUP="input", MODE="0660"' \
  | sudo tee /etc/udev/rules.d/99-uinput.rules
sudo udevadm control --reload && sudo udevadm trigger
```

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
# or, if you haven't added yourself to the input group yet:
sudo ./target/release/fisherwatch
```

The GUI window opens immediately. The bot does **not** start automatically —
press **▶ Start** when you're ready.

---

## Configuration

All settings are exposed in the **⚙ Settings** collapsible panel in the GUI.
They are locked (greyed out) while the bot is running and take effect the
next time you press Start.

| Setting | Default | Description |
|---|---|---|
| **Cast key** | `1` | Key bound to your fishing macro in WoW |
| **Interact key** | `H` | Key bound to your interact / right-click macro |
| **Lure refresh** | Enabled | Whether to apply a lure automatically |
| **Lure key** | `2` | Key bound to your lure item |
| **Fishing rod key** | `3` | Key used after the lure key to apply the lure |
| **Lure duration** | `600 s` | Time between lure applications (10 minutes) |
| **Post-lure delay** | `1 s` | Additional wait after the lure cast finishes and before normal fishing resumes |
| **dB threshold** | `-24 dB` | RMS level in dBFS above which a splash is detected. Lower = more sensitive |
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

1. Set **all other in-game sounds to 0** (Music, Ambience, Sound Effects)
   except **Sound Effects** — or at minimum make sure the splash is the
   loudest sound that occurs at the bobber.
2. Start the bot and watch the log. Look for lines like:
   ```
   [12:34:07] Splash detected! (-14.3 dB after 8.2s)
   ```
3. Lower the threshold if the bot misses splashes; raise it if ambient sounds
   trigger false positives.

A good starting point is `-24 dB`. The threshold should sit comfortably
*between* your loudest ambient noise level and the quietest splash you hear.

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

```
src/
├── main.rs             # Entry point: init PipeWire, logger, launch GUI
├── gui.rs              # egui application (FisherWatchApp)
├── config.rs           # Config struct with defaults
├── config_editor.rs    # GUI-friendly mirror of Config (primitive types for widgets)
├── keys.rs             # KeyCode list + label helpers for the key combo-boxes
├── bot.rs              # BotHandle + fishing loop (cast → listen → catch)
├── audio_listener.rs   # PipeWire node discovery + F32LE capture stream
├── virtual_keyboard.rs # uinput virtual keyboard via evdev
└── logger.rs           # log::Log impl that forwards to the GUI channel
```

### Thread model

```
Main thread         GUI event loop (eframe)
                    drains log_rx every 100 ms
                    Start → BotHandle::spawn()
                    Stop  → BotHandle::stop() (sets AtomicBool)
                    Close → Drop impl: stop() + join()

Bot thread          cast → listen → catch loop
                    interruptible sleeps (checks flag every 100 ms)
                    interruptible listen (polls in 500 ms chunks)
                    Checks the lure timer at the start of each fishing cycle
                    App-owned lure timer survives bot stop/start
                    drops AudioListener on exit

PipeWire thread     Phase 1: registry watch — finds WoW node
                    Phase 2: capture stream — RT process callback
                              → try_send on crossbeam channel
                    Quits when AudioListener is dropped (via quit channel)
```

---

## Dependencies

| Crate | Purpose |
|---|---|
| `eframe` / `egui` | Immediate-mode GUI |
| `pipewire` | PipeWire bindings (node discovery + audio capture) |
| `evdev` | uinput virtual keyboard |
| `crossbeam-channel` | Lock-free channels between threads |
| `anyhow` | Ergonomic error handling |
| `log` | Logging facade |
| `chrono` | Timestamp formatting in the log viewer |
| `rand` | Randomised timing delays |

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
