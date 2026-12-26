# What went wrong, why, and what is normal

- [Normal values](#normal-values)
- [Smooth movement](#smooth-movement)
- [Windows](#windows)
- [Behaviour](#behaviour)
- [Ways of working](#ways-of-working)

## Normal values

Measured on one PC (i5-12400F, 2560×1440 at 75 Hz, Power saver plan). CPU is a
percentage of **one core**.

| | Following the mouse | On the island | Hidden, or island covered |
|---|---|---|---|
| Private RAM | about 3 MB | about 5 MB | not measured |
| CPU | 47–58% | 47–60% | about 0% |

CPU varies between runs with the processor clock and what the cat does. RAM is steady.
The black cat is the cheapest to draw; stripes and patches cost a little more.

## Smooth movement

- **The sleeping cat jerked.** The frame rate had been lowered to 20 to save CPU, and
  the user noticed at once. Draw every refresh, or draw nothing.
- **The yarn stuttered.** One frame in six was late: painting the cat and the yarn in
  turn didn't fit in 13 ms under the Power saver plan. Painting both at once and
  measuring `dt` from refresh to refresh fixed it.
- **Calico patches were slow and jagged.** Skipping hidden shapes and using a coarser
  grid brought the speed close to the striped cat's.
- **To save CPU, stop completely** when nothing can be seen. The island pauses when one
  window covers all of it. Two windows that cover it together don't count.

## Windows

- **The cat walked into the taskbar.** Use the monitor's work area, not its full size,
  so that the cat stands on the taskbar's edge.
- **Every exit crashed silently** (`0xC0000409`). A thread was joined while
  thread-local data was destroyed. Release the hooks in `WM_DESTROY`, and always check
  the exit code.
- **Hooks must return at once.** Asking Explorer what is under the mouse can be slow,
  so that happens on another thread.
- **Programs without version information** show their file name in Task Manager.
  `app.rc` supplies "Cat Cursor".
- **Menus open above the cat** a little after the click, so the cat's windows are
  checked three times within a second and raised if another window is above them.
- **Needless reordering of windows.** Every click used to raise all windows three times,
  and hidden yarn still changed their order when the cat walked past it. This is the
  likely cause of a cat that flickered over YouTube in Chrome, where Windows can show the
  video on a hardware layer of its own. That flicker can't be seen in a screenshot, so
  count the `SetWindowPos` calls and ask the user to look. Only reorder windows when
  `desktop::is_above` says something is above the cat.
- **The island vanished after Win+D.** "Show desktop" puts the desktop above it and makes
  the desktop the active window. Windows then ignores `HWND_TOP` from other programs, so
  the island stayed below. Making a window `HWND_TOPMOST` and then `HWND_NOTOPMOST` does
  put it back. A foreground event starts this at once, so it's hidden for 1 to 3 frames.
  Test it with the desktop active; posting command 407 to `Shell_TrayWnd` toggles it.

## Behaviour

- **The cat and yarn touched the island's edge,** and large cats couldn't reach the
  yarn. The limits must depend on the cat's size. Test the smallest and the largest.
- **The falling yarn's thread lay on the floor** apart from the ball. Hiding it until the
  ball was low wasn't enough, because the ball also bounces. On the island the thread now
  hangs from the ball. Look at the frames in between, not only at the start and end.

## Ways of working

- **A test can be the bug.** "Covered" seemed broken because the test's own window was
  5 px too short.
- **A script that edits several files** should find every match first and write only if
  all are found. Otherwise a failure leaves half an edit.
