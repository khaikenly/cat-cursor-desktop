# How the app is built, and how to add to it

- [What the app does](#what-the-app-does)
- [Threads](#threads)
- [How a frame is made](#how-a-frame-is-made)
- [Design](#design)
- [Petting](#petting)
- [Add a cat](#add-a-cat)
- [Add something the cat does on the island](#add-something-the-cat-does-on-the-island)
- [Add a setting](#add-a-setting)

## What the app does

| Part | Behaviour | Source |
|---|---|---|
| The cat | Walks and runs after the mouse, swats on clicks, rolls when scrolling, gets dizzy or purrs when the mouse is shaken, meows, naps | `src/cat.rs`, `src/clips.rs`, `src/shake.rs` |
| Coats | Black, orange striped, brown tabby, grey tabby, calico | `src/coat.rs`, `src/patches.rs` |
| Petting | Moving the mouse to and fro on the cat makes it purr with hearts, on the island too | `src/petting.rs` |
| Yarn | Rolls, bounces and drags its thread; the cat pushes and carries it | `src/yarn.rs` |
| Files | The cat holds a file dragged on the desktop or in File Explorer | `src/probe.rs`, `src/stage.rs` |
| Island | A place in a corner of the desktop where the cat lives by itself, with day and night, a butterfly and fireflies | `src/island.rs`, `src/daylight.rs`, `src/butterfly.rs`, `src/pilot.rs`, `src/desktop.rs` |
| Holidays | The island is decorated for New Year, Tết, Halloween and Christmas, with fireworks on new year's nights | `src/holiday.rs`, `src/decor.rs`, `src/fireworks.rs` |
| Sound | Meows, purring, sleeping, pats and rolling, each cat with its own pitch | `src/sound.rs` |
| Volume keys | The cat meows and a toy volume pill shows | `src/volume.rs` |
| Games | The cat hides while a game or a full-screen app is in front; its layers are gone, nothing is drawn, nothing hooks the mouse, and the hotkey is released (`App::yield_hotkey`), as games use the same keys | `src/games.rs` |
| App | Tray icon and menu, hotkey, starting with Windows, one copy at a time | `src/main.rs`, `src/tray.rs`, `src/recorder.rs`, `src/autostart.rs` |

The hotkey sends the cat to its island and back; if the cat is hidden, it shows the
cat first. Clicking the tray icon hides or shows the cat. Settings are in
`%APPDATA%\cat-native\settings.json`. `Settings::on_island` is the only record of where
the cat lives; it's saved at once, so `App::start` can bring the island back even after
the computer was cut off. A hidden cat isn't saved: it shows again at the next start.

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
- **Nothing hooks the mouse** while the cat is hidden, paused or on its island. To feel
  a hand there, `Renderer::feel_hand` asks for the pointer each frame it draws, and
  only when the desktop is what the mouse touches at that point.

## Petting

The cat runs to the mouse, so the mouse could never reach its body. When the cat rests
and the mouse moves slowly from its paws towards its body, `Petting` takes it for a hand:
`Stage` stops passing the mouse on to `Cat`, which stays where it is. One pass across, a
fast mouse or one that rests on the cat ends that, and the cat follows as usual. To and
fro, it becomes `State::Petted`. The pose is laid over whatever the cat does, so a
sleeping cat isn't woken. While touched, it neither turns nor lies down, or it would slip
away from under the hand. On the island the pilot pauses and then goes on.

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
cushion, tricks, eating, stalking the butterfly, and scratching the board, mostly right after a nap. An act never comes
three times in a row, and the cat gets sleepier the more it plays. A paw that hits the
board sends `Event::Scratch` instead of `Event::Hit`: bits of card fly instead of rings.

**Feeding.** `Msg::Feed` calls `Stage::feed`: kibbles fall into the bowl and
`Pilot::call` drops whatever the cat was doing, even a nap. `Stage` counts the bites;
`Island::food` is only how full the bowl looks, in 8 steps, so the island is painted
again just when that changes. `clips::eat` is laid over the standing pose, like the meow,
so the recorded clips stay as they are. Without food the cat sits down and meows. The
cat eats from `Island::at_bowl`, beside the bowl: its feet stay on the grass and only
the head is over the food. Elsewhere the pilot goes round the bowl (`walks_clear`,
`beside`, `round_things`), and a test keeps the feet out of it 97% of the time. The
yarn rolls away from the bowl (`Yarn::leave_things`). A new island has a full bowl.

**Day and night.** `Daylight::now` turns the local time into a `Light`: `dusk` and
`dark`, both from 0 to 1. It's part of `Island`, so the island is painted again only
while it changes, about once a minute from 5 to 7 and from 17 to 19. `Stage::set_light`
sets the goal and `Stage` fades to it. `shine` in `island.rs` recolours the finished
drawing, and leaves what's near the lantern bright. Give a new thing on the island its
daytime colours and draw it before `shine`. The cat and the yarn keep their colours, so
that a black cat stays easy to see. `Pilot::choose` weighs naps and play by the light.
Nothing in the island's own drawing may flicker or twinkle: that would paint all of it
every frame. What moves gets a small layer, like the butterfly.

**Butterfly and fireflies.** `Butterfly` flies between random places and rests on
`Island::flowers`, the ones nothing stands on. By night the same thing is drawn as three
fireflies, so the cat treats both alike. It's painted every frame, on its own small layer
in front of the cat, or among the marks when it's behind the cat, so no window changes
its place. `Act::Stalk` can only be chosen while it rests where `stalk_from` finds a way
that keeps the cat's feet out of the bowl and the house. Until the cat jumps
(`Pilot::is_stalking`) the butterfly waits; `Do::Press` startles it, and it's always up
before the paws land. It also flies off when the cat walks by. With reduced motion there
is none.

**Holidays.** `Holidays::now` turns the local date into a `Party`: the holiday and how
many fireworks there are. The dates of Tết are a table up to 2060, worked out for the
time in Vietnam; extend it rather than using the Chinese new year, which is sometimes a
day later. `Island::holiday` is part of the island, so it's painted once. In `decor.rs`,
`draw_ground`, `draw_crown` and `draw_foot` run before `shine` and get dark at night;
`draw_glow` runs after it, for what shines by itself. What sticks out from the island
belongs in `outlines` too, or it has no white rim. Things stand at the tree's foot,
where the cat's paws don't reach. The fireworks have a layer of their own, the lowest
one, so they are behind the island; it's only used while there are some, and only when
it's dark.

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
