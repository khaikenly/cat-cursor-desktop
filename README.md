# Cat Cursor

A little cat that follows your mouse around the Windows desktop. It walks and runs after the pointer, swats when you click, plays with a ball of yarn, holds the files you drag, and falls asleep when you leave the mouse alone.

It is written in Rust: a single `.exe` of about 1.7 MB that needs no installer and no extra runtime, and it uses only a few megabytes of memory.

## Install

You need 64-bit Windows 10 (version 1703 or later) or Windows 11. The app has been tested on Windows 11.

1. Get `CatCursor-<version>-stable.exe` from the [latest release](https://github.com/khaikenly/cat-cursor-desktop/releases/latest), or [build it yourself](#build-from-source).
2. Move it to a folder where it can stay, for example `%LOCALAPPDATA%\Programs\Cat Cursor`.
3. Double-click it. The cat appears, and a cat icon shows up next to the clock. If you don't see the icon, look behind the **^** arrow.

The file isn't signed, so Windows SmartScreen may warn you the first time. If you trust where you got it, choose **More info → Run anyway**.

To start the cat when you sign in, right-click the icon and turn on **Start with Windows**. If you move the `.exe` later, turn this on again from the new place.

### Update

Choose **Quit** in the icon's menu, then run the new version. Your settings are kept. Only one copy runs at a time, so if the old one is still open, starting the new one just shows the old cat.

### Uninstall

1. Turn off **Start with Windows** if it's on, then choose **Quit**.
2. Delete the `.exe`.
3. Delete the folder `%APPDATA%\cat-native` to remove your settings too.

## Use

Click the icon to show or hide the cat. Right-click it for the menu:

| Menu item | What it does |
| --- | --- |
| Black cat / Orange striped cat / Brown tabby cat / Grey tabby cat / Calico cat | Chooses the cat |
| Sound | Turns meows, purring and other sounds on or off |
| Show yarn | Shows a ball of yarn that the cat can push and carry |
| Bigger / Smaller / Reset size | Sizes from 40% to 300% |
| Cat island | Sends the cat to its island, or back to the mouse |
| Feed the cat | Fills the bowl on the island and calls the cat to it |
| Island corner and size | Chooses the corner of the screen for the island and makes it bigger or smaller |
| Day and night | Makes day and night on the island follow the clock, or keeps it always day or always night |
| Holidays | Decorates the island for holidays by the date, for one you choose, or not at all |
| Cat bed | Chooses where the cat sleeps on the island: on a cushion or in a cardboard house |
| Show cat | Shows or hides the cat |
| Pause in games and full-screen apps | Hides the cat and its island while one is in front, so they take nothing from the game, and gives the hotkey back to it |
| Set island hotkey… | Records a key combination that sends the cat to its island and back |
| Start with Windows | Opens the app when you sign in |
| Quit | Closes the app |

Things to try:

- **Click**, **scroll** or **shake the mouse** and watch the cat react.
- **Stroke the cat:** move the mouse slowly onto its body, then to and fro. It closes its eyes, purrs and shows hearts, even in its sleep. This works on the island too.
- **Drag the yarn** and let go to make it roll.
- **Drag a file** on the desktop or in File Explorer, and the cat holds it.
- **Press the volume keys** to make the cat meow. The volume pill at the left edge is a toy; Windows changes the real volume as usual.

### The island

Press the hotkey, or choose **Cat island** in the menu, and the cat runs to a small island in a corner of the desktop. There it lives on its own: it strolls, hunts and carries the yarn, sits, naps on its cushion or in a cardboard house, sharpens its claws on the scratching board, eats from its bowl, stalks the butterfly and sometimes rolls about. What it does next is random, and the more it plays, the sooner it gets sleepy. Press the hotkey again to call it back to the mouse. If you quit the app or turn off the computer while the cat is on its island, it goes back there the next time.

A full bowl lasts for about four meals. When it's empty, the cat sits down in front of it and meows. Choose **Feed the cat** in the menu to fill it.

By day a butterfly flies about and rests on the flowers. The cat sneaks up to it and pounces, but the butterfly always gets away in time. At night there are fireflies instead. They stay away if animations are turned off in Windows.

The island has day and night. By your computer's clock, the sun rises from 5 to 7 and sets from 17 to 19, and at night a lantern lights up in the tree. The cat plays most around sunrise and sunset, and sleeps more at night. Choose **Day and night** in the menu if you want it to stay the same.

The island dresses up for holidays: New Year (29 December to 2 January), Tết (from a week before to its seventh day), Halloween (25 to 31 October) and Christmas (18 to 26 December). In the night of the new year and of Tết there are fireworks from 19:00 to 2:00, most of them right after midnight. To see a holiday at any time, choose it under **Holidays** in the menu; New Year and Tết then have fireworks every night.

The island lies on the desktop, so your other windows cover it. While one hides it completely, the cat rests and uses almost no processor time. The island grows with the cat's size and always has yarn, even when **Show yarn** is off.

The cat never gets in the way of your clicks: they go to whatever is underneath.

### Settings

Settings are saved in `%APPDATA%\cat-native\settings.json`. To go back to the defaults, quit the app and delete that file.

### Privacy

While the cat follows the mouse, the app watches the mouse and the three volume keys (up, down and mute) everywhere in Windows. It ignores all other keys, and it never connects to the internet. While the cat is hidden, paused or on its island, it watches neither.

## Build from source

You need:

- [Rust](https://rustup.rs) 1.88 or later with the default `x86_64-pc-windows-msvc` toolchain
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload, which includes the Windows SDK

Then, in the folder with `Cargo.toml`:

```powershell
cargo build --release
.\target\release\cat-native.exe
```

If the build can't replace `cat-native.exe`, the app is still running. Quit it first.

For development, `cargo run` builds and starts a debug version. Its **Start with Windows** item is disabled on purpose.

### Make a release file

Paths from your computer, including your user name, normally end up inside the `.exe`. These PowerShell commands leave them out and put the finished file in `dist`:

```powershell
$version = (Select-String '^version = "(.+)"' Cargo.toml).Matches[0].Groups[1].Value
$env:RUSTFLAGS = "-C target-feature=+crt-static --remap-path-prefix $HOME=~"
cargo build --release
Remove-Item Env:RUSTFLAGS
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\cat-native.exe "dist\CatCursor-$version-stable.exe"
```

To release a new version, change `version` in `Cargo.toml` first. The version shown in the file's properties comes from there.

`+crt-static` builds the Visual C++ runtime into the app, so it also runs on computers that don't have it. Normal builds get this from `.cargo/config.toml`, but `RUSTFLAGS` replaces that setting, so the command repeats it.

### Test

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
```

The tests compare the cat's movement, animations and drawing with data recorded from the original (`tests/*.json`). A few more are skipped by default because they use the speakers, draw on the screen or only measure speed. For example, this shows a cat for about a minute and prints how much processor time it takes:

```powershell
cargo test --release -- --ignored --nocapture frame_cost
```

### Where things are

| Files in `src` | What they do |
| --- | --- |
| `main.rs`, `tray.rs`, `recorder.rs`, `settings.rs` | The app: icon, menu, hotkey window and settings |
| `mouse.rs`, `probe.rs`, `games.rs` | What happens in Windows: mouse, files, menus and full-screen apps |
| `stage.rs`, `cat.rs`, `yarn.rs`, `clips.rs` | How the cat and the yarn behave and move |
| `petting.rs` | Notices when the mouse strokes the cat |
| `island.rs`, `daylight.rs`, `butterfly.rs`, `holiday.rs`, `decor.rs`, `fireworks.rs`, `pilot.rs` | The island, its day and night, the butterfly and the fireflies, its holidays, and what the cat decides to do there |
| `rig.rs`, `shape.rs`, `coat.rs`, `patches.rs`, `face.rs`, `effects.rs` | What the cat looks like |
| `render.rs`, `painter.rs`, `draw.rs`, `window.rs`, `desktop.rs` | Drawing each frame on the screen |
| `sound.rs` | Sounds |

## Troubleshooting

- **The cat isn't there.** Click the icon to show it. If the menu says *Paused while … is in front*, the cat comes back when you leave that app, or you can turn off **Pause in games and full-screen apps**.
- **The hotkey doesn't work.** If the menu says it's *taken by another app*, record a different one.
- **Movement isn't smooth.** Check the Windows power plan. **Power saver** slows the processor down; try **Balanced**.
- **It uses processor time.** The cat is redrawn at every screen refresh. Hide it when you don't need it, and it uses almost none.

## Authors

- **Cat Cursor for Windows:** [khaikenly](https://github.com/khaikenly)
- **The original cat, its animations and its sounds:** [Cat cursor](https://cat-cursor-xi.vercel.app) by [@bitan_builds](https://x.com/bitan_builds)
