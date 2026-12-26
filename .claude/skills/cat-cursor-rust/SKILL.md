---
name: cat-cursor-rust
description: Work on Cat Cursor, the native Rust desktop cat for Windows in this repository. Use this skill for any change, question or bug here, such as adding or recolouring a cat, changing how it moves, plays or sleeps, the cat island, the yarn, sounds, the tray menu, hotkey or settings, and for stutter, CPU or RAM use, window order, taskbar and full-screen problems, tests, setting up a new computer, or building a release.
---

# Cat Cursor in Rust

Cat Cursor is a small cat that follows the mouse around the Windows desktop. It is
one `.exe` of about 1.7 MB: no installer, no extra runtime, no image files except the
icon. The cat is drawn by code at every screen refresh, so **smooth movement, low RAM
and low CPU** matter in every change.

Everything needed is in this repository. Paths are relative to its root, the folder
with `Cargo.toml`.

## Which file to read

| Task | Read |
|---|---|
| Understand the app, or add a cat, an island act or a setting | [references/architecture-and-features.md](references/architecture-and-features.md) |
| Fix stutter, CPU, window order, exit crashes or odd behaviour | [references/pitfalls.md](references/pitfalls.md) |
| Set up a computer, check a change, try the real app, or release | [references/testing-and-release.md](references/testing-and-release.md) |
| Use the app, or find which source file does what | `README.md` |

## Input required

- **What should change,** and what the user sees now.
- **For a new cat:** a photo or a description of the fur, stripes, patches and eyes.
- **For a movement problem:** what the cat was doing, its size, the screen's refresh
  rate and the Windows power plan.
- **For a window problem:** which app was in front, and whether there are several
  monitors.

## Questions to ask first

Look in the code and the README first. Ask only what they can't answer, in one batch:

1. Should the change apply while the cat follows the mouse, on the island, or both?
2. Does it need a menu item, or is one fixed behaviour enough?
3. For looks: which picture or description should it match?

## Method

1. **Find the place.** The table in `README.md` lists what each source file does.
2. **Read the matching reference file** above, for the steps and known traps.
3. **Change the smallest layer that can do it:** colours in `coat.rs`, island life in
   `pilot.rs`, the scene in `stage.rs`. Change `cat.rs` last, because recorded
   sessions pin its behaviour.
4. **Add a test** beside the code. Behaviour can be simulated for hours without a
   screen, so test whole sessions, small and large cats included.
5. **Run the checks:** rustfmt, clippy with warnings as errors, and all tests.
6. **Look at the result:** pictures of several poses, then a trial copy on the screen.
7. **Measure** RAM, CPU and the time between frames if drawing or timing changed.
8. **Update `README.md`** when the menu, the files or the behaviour changed.

## Hazards

- **Three coordinate systems.** Windows gives physical pixels. The page uses pixels
  divided by the display's scale. The cat's body uses its own units around its feet.
  `display.rs` converts the first two.
- **The floor is tilted.** x goes right and z towards the viewer; on the page,
  y = z × `SE`. Distances on the floor must be measured in x and z.
- **Seconds everywhere,** as `f64`. Use the `dt` that `render.rs` passes on. Reading
  the clock inside the scene breaks the simulations.
- **`f64` for logic,** `f32` only for the outline grid and pixels. The recordings
  compare thousands of frames, and rounding adds up.
- **Angles wrap.** −π and π are the same pose; wrap the difference before comparing.
- **One owner per piece of state.** The render thread owns the scene and needs no
  locks. Other threads send it messages.
- **The mouse hook must return at once,** or the user's mouse lags.
- **Settings outlive versions.** Keep the names in the JSON file, give every new field
  a default, and keep unknown keys.

## Output format

- **A finished change:** what the user will see, how it was checked with real numbers,
  and what wasn't tested.
- **A measurement:** a table of before and after, with the conditions.

```text
CHANGE NOTES
What changed: [seen by the user]
Files: [list]
Checked by: [tests, pictures, trial copy, exit code]
RAM / CPU / frames: [before and after, conditions]
Not tested: [list]
```

## Ground rules

- **The recordings in `tests/*.json` define the correct cat.** Tests and comments call
  it "the original". They can't be recorded again from this repository, so never edit
  them or loosen a tolerance to make a test pass.
- **Mark additions in `cat.rs`** with "Not in the original", and leave the recorded
  behaviour unchanged when they aren't used.
- **Leave the user's running copy,** settings and mouse alone. Use a trial copy, as
  described in the testing reference.
- **Say what wasn't tested** instead of assuming that it works.
- **Commit, push and publish only when asked.** Before the first commit on a computer,
  ask which email to use: GitHub credits commits by email, and a wrong one credits
  another account and becomes public.

## Self-check before answering

- Do rustfmt, clippy and all tests pass?
- Was the result looked at, not only tested?
- Do the smallest and the largest cat work, and all five coats?
- Did a real run end with exit code 0?
- Does the island still use about 0% CPU when a window covers it?
- Is `README.md` up to date?

## Common pitfalls

- **Lowering the frame rate to save CPU.** The user sees it at once. Draw every
  refresh, or stop completely when nothing can be seen.
- **Judging smoothness by average fps.** Look at the time between frames.
- **Using the whole monitor** instead of its work area, so that the cat walks into the
  taskbar.
- **Trusting "the window closed".** Every exit once crashed silently until the exit
  code was checked.
- **Fixing the code when the test is wrong.** Check the test first.

The causes and fixes are in [references/pitfalls.md](references/pitfalls.md).

## Example prompts

> Add a black and white cow cat with a white chest, and show me pictures of it
> walking, sitting and sleeping before you build a new version.

> The yarn stutters when it rolls. Find out why, fix it, and show the time between
> frames before and after.
