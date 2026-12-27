# How the app is built, and how to add to it

- [What the app does](#what-the-app-does)
- [Threads](#threads)
- [How a frame is made](#how-a-frame-is-made)
- [Design](#design)
- [Add a cat](#add-a-cat)
- [Add something the cat does on the island](#add-something-the-cat-does-on-the-island)
- [Add a setting](#add-a-setting)

## What the app does

| Part | Behaviour | Source |
|---|---|---|
| The cat | Walks and runs after the mouse, swats on clicks, rolls when scrolling, gets dizzy or purrs when the mouse is shaken, meows, naps | `src/cat.rs`, `src/clips.rs`, `src/shake.rs` |
| Coats | Black, orange striped, brown tabby, grey tabby, calico | `src/coat.rs`, `src/patches.rs` |
| Yarn | Rolls, bounces and drags its thread; the cat pushes and carries it | `src/yarn.rs` |
| Files | The cat holds a file dragged on the desktop or in File Explorer | `src/probe.rs`, `src/stage.rs` |
| Island | A place in a corner of the desktop where the cat lives by itself, with day and night | `src/island.rs`, `src/daylight.rs`, `src/pilot.rs`, `src/desktop.rs` |
| Sound | Meows, purring, sleeping, pats and rolling, each cat with its own pitch | `src/sound.rs` |
| Volume keys | The cat meows and a toy volume pill shows | `src/volume.rs` |
| Games | The cat hides while a game or a full-screen app is in front | `src/games.rs` |
| App | Tray icon and menu, hotkey, starting with Windows, one copy at a time | `src/main.rs`, `src/tray.rs`, `src/recorder.rs`, `src/autostart.rs` |

The hotkey sends the cat to its island and back; if the cat is hidden, it shows the
cat first. Clicking the tray icon hides or shows the cat. Settings are in
`%APPDATA%\cat-native\settings.json`.

## Threads

| Thread | Work |
|---|---|
| Main (`src/main.rs`) | Hidden window: tray icon, menu, hotkey, hotkey recorder, 1 s check for games |
| Render (`src/render.rs`) | Owns the `Stage`; one frame per screen refresh |
| Yarn painter (`src/painter.rs`) | Paints the yarn while the cat is painted |
| Mouse hooks (`src/mouse.rs`) | Exist only while the cat follows the mouse; they only queue events |
| Clicks, probe, menu watch | Slow questions to Explorer, away from the hooks |
| Sound (`src/sound.rs`) | XAudio2; sleeps when quiet |

They talk through channels. `render::Msg` lists everything the render thread can be
told.

## How a frame is made

1. `DwmFlush` waits for the screen refresh. `dt` is the time from one refresh to the
   next, not from one loop to the next.
2. `Stage::update` moves the cat, the yarn and the effects. On the island, `Pilot`
   first says where its virtual mouse goes.
3. `clips.rs` gives a pose, `rig.rs` turns it into joints, and `shape.rs` traces the
   outline. The result is a list of drawing commands (`Ops`), which tests can check
   without a screen.
4. `draw.rs` paints the commands and `window.rs` hands the picture to Windows.

## Design

- **Small layered windows, not one big overlay.** Each part of the picture has its own
  click-through window, so Windows blends only the areas with something in them.
- **The island needs no new cat.** `src/pilot.rs` plays a virtual mouse and
  `src/cat.rs` follows it as usual. Prefer this to new states in `cat.rs`.
- **The island is painted once** and again only when it changes.
- **On the desktop:** `src/desktop.rs` keeps the island directly above the desktop
  window and below every app. It looks again every 0.25 s, and at once when another
  window becomes the active one (`Msg::Front`), because "Show desktop"
  changes the order. On its way to the island, the cat still runs above the apps.
- **Nothing hooks the mouse** while the cat is hidden, paused or on its island.

## Add a cat

1. `src/coat.rs`: a colour table, a `Fur` variant and its arm in `coat()`. For stripes
   set `stripe`. For patches list egg shapes on the head, back or tail.
2. `src/sound.rs`: the pitch in `voice()`.
3. `src/tray.rs`: the menu entry, and the expected list in its test.
4. `src/draw.rs`: add it to the `picture` test, run that and look at
   `target/picture-<name>.png`. It shows one pose, so draw sitting, rolling and
   sleeping ones too; that is where patches go wrong.
5. `README.md`: the menu table.

An older version doesn't know the new cat, can't read the settings file and falls back
to **all** defaults. Tell people who might go back.

## Add something the cat does on the island

1. `src/pilot.rs`: a new `Act`, its weight in `ACTS`, and its steps in `plan`. Use
   existing `Do` commands where possible.
2. `src/island.rs`: draw anything new. Get target positions from `for_paws`, which
   keeps the whole body on the grass, not only the paws.
3. `src/stage.rs`: extend `lives_on_the_island_without_leaving_it`, which plays two
   simulated hours for each of six combinations of corner, cat size and island size.

The acts now are strolling, hunting the yarn, carrying it, sitting, sleeping on the
cushion, tricks, eating, and scratching the board, mostly right after a nap. An act never comes
three times in a row, and the cat gets sleepier the more it plays. A paw that hits the
board sends `Event::Scratch` instead of `Event::Hit`: bits of card fly instead of rings.

**Feeding.** `Msg::Feed` calls `Stage::feed`: kibbles fall into the bowl and
`Pilot::call` drops whatever the cat was doing, even a nap. `Stage` counts the bites;
`Island::food` is only how full the bowl looks, in 8 steps, so the island is painted
again just when that changes. `clips::eat` is laid over the standing pose, like the meow,
so the recorded clips stay as they are. Without food the cat sits down and meows. The
cat eats from `Island::at_bowl`, beside the bowl: its feet stay on the grass and only
the head is over the food. Elsewhere the pilot goes round the bowl (`walks_clear`,
`beside_yarn`, `round_things`), and a test keeps the feet out of it 97% of the time. The
yarn rolls away from the bowl (`Yarn::leave_things`). A new island has a full bowl.

**Day and night.** `Daylight::now` turns the local time into a `Light`: `dusk` and
`dark`, both from 0 to 1. It's part of `Island`, so the island is painted again only
while it changes, about once a minute from 5 to 7 and from 17 to 19. `Stage::set_light`
sets the goal and `Stage` fades to it. `shine` in `island.rs` recolours the finished
drawing, and leaves what's near the lantern bright. Give a new thing on the island its
daytime colours and draw it before `shine`. The cat and the yarn keep their colours, so
that a black cat stays easy to see. `Pilot::choose` weighs naps and play by the light.
Nothing on the island may flicker or twinkle: that would paint it every frame.

**Beds.** `settings.bed` is a cushion or a cardboard house, both drawn as part of the
island. The cat is on a layer above the island, so while `Stage::indoors` is true,
`hide_behind_house` takes away what the walls and the roof hide: one `Op` with `erase`,
the whole house with the door left out. That needs no extra window and no change in the
order of the windows, so prefer it for anything else the cat goes behind. The op goes in
at `Shaper::above`, so speech and "zzz" stay on top. For a nap the pilot walks to
`before_house`, in to `in_house`, back to `bed` and turns to `IN_HOUSE_YAW`; after it,
`plan` leads out through the door first. `Island::things` lists what the cat walks round
and the yarn bounces off. The space behind the house belongs to it, because the yarn's
layer isn't cut.

## Add a setting

1. `src/settings.rs`: a field with a default, a camelCase name through
   `#[serde(rename)]`, and a range check in `cleaned()`.
2. `src/tray.rs`: a `Command`, a menu entry and the test list.
3. `src/main.rs`: handle it in `run`; tell the render or sound thread if needed.
4. `README.md`: the menu table.
