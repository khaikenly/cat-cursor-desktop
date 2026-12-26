# Setting up, checking a change and making a release

Run the commands in the repository root.

- [Set up a computer](#set-up-a-computer)
- [Automatic checks](#automatic-checks)
- [The recordings](#the-recordings)
- [Try the real app](#try-the-real-app)
- [Make a release](#make-a-release)

## Set up a computer

1. Install Rust 1.88 or later with the `x86_64-pc-windows-msvc` toolchain, and Visual
   Studio Build Tools with **Desktop development with C++**. `README.md` has the links.
2. Run `cargo test`. The first run downloads the libraries; nothing else is needed.
3. Run `cargo run` to see the cat.

`dist` and `target` aren't in git, so a new computer has no built `.exe` until you
build one or download a release.

## Automatic checks

```powershell
rustfmt --check --edition 2024 src/main.rs
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` skips these because they draw, play sound or measure:

```powershell
cargo test --release -- --ignored picture                      # PNGs in target
cargo test --release -- --ignored --nocapture frame_cost       # about a minute, shows a cat
cargo test --release -- --ignored --nocapture time_per_frame
cargo test --release -- --ignored plays_on_this_computer       # needs an audio device
```

## The recordings

They pin how the cat moves and looks. Don't edit them; they can't be made again here.

| File in `tests` | What it holds | Allowed difference |
|---|---|---|
| `clips.json` | Every pose number at 13 moments per clip | 0.0002 |
| `drawing.json` | Every drawing command with its final coordinates | 0.02 per point; colours, point counts and command counts exact |
| `cat.json` | Random sessions of moving, clicking, scrolling, shaking, dragging and resizing: inputs, state changes, hits and sampled poses | State changes and hits on the same frame; positions 0.02, poses 0.01 |
| `yarn.json` | Pushes, bounces and carrying | 0.02 |

They cover the black and the orange cat. Check the other coats with pictures, and the
island with the simulations in `src/stage.rs`.

## Try the real app

Only one copy runs at a time, and the user's copy should stay as it is. Build a trial
from a copy of the source in a temporary folder:

1. Change the window class `CatNativeWindow` and the mutex `CatNativeSingleInstance` in
   the copied `src/main.rs`.
2. Start it with `APPDATA` set to a temporary folder holding its own
   `cat-native\settings.json`: another hotkey, sound off.
3. Control it by posting messages to its window, not by moving the user's mouse:
   `WM_HOTKEY` for the hotkey, `WM_CLOSE` to quit.
4. Check a screenshot, the window order, RAM, CPU and **exit code 0**.

Measure CPU with only one cat running and the other conditions equal. Give a range, and
name what differed.

Still untested: several monitors, a taskbar that hides or sits at another edge, and a
second PC. Say so rather than assume they work.

## Make a release

1. Raise `version` in `Cargo.toml`; the exe's properties take it from there.
2. Run all checks, then the commands under "Make a release file" in `README.md`. They
   build the C++ runtime in and keep local paths out of the exe.
3. Check the result: it starts, quits with code 0, contains no user name, and doesn't
   need `vcruntime140.dll`.
4. Name it `CatCursor-<version>-stable.exe`. Don't rename an old build to a new version;
   its properties would still show the old one.
5. **Start with Windows** stores the full path of the exe, so it has to be turned on
   again from the new file.

The cat, its movements and its sounds belong to the author of
[Cat cursor](https://cat-cursor-xi.vercel.app), and this repository has no licence yet.
Mention this before publishing.
