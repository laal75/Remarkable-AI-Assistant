# The reMarkable Paper Pro Move

The AI assistant and the task manager for the Paper Pro Move. The AI code is the same as
the Paper Pro's, built with the `move` feature; this folder has the build and install
scripts for the Move.

> **Not yet tried on a Move.** It is built and its page layout is tested on the PC, but
> nothing in it has run on a real Move. See [Still to check on a Move](#still-to-check-on-a-move).

## What is different on the Move

The Move's screen is about half as wide as the Paper Pro's (3.6 x 6.4 inches against
7.1 x 9.4). ghostwriter works on a page of its own units, which it scales to the screen:

| | Paper Pro | Paper Pro Move |
|---|---|---|
| Screen | 1620 x 2160 at 229 dpi | 954 x 1696 at 264 dpi |
| ghostwriter's page | 768 x 1024 | 395 x 698 |

A unit is the same real length on both, so on the Move:

- What it writes is the same size on the paper as on the Paper Pro, with the same line
  spacing and margins. Answers wrap sooner, because the page is narrower, and the page
  scrolls sooner, because it is shorter.
- The "room to write" left after marking is the same six or so lines.
- The model sees your handwriting at the same detail as on the Paper Pro. The prompts
  tell it the page is 395 x 698. They are the same files, with the size changed as they
  are loaded.
- Maps and portrait pages are laid out for the smaller page.

A Move build will not run on a Paper Pro, and a Paper Pro build will not run on a Move:
each stops at start with a message saying which build to use.

The task manager (`systop`) finds the batteries and temperature sensors by what they are,
not by the Paper Pro's names, so it works on either.

## Installing

Follow the main README's installation steps. The differences:

1. **What you need on the Move:** developer mode, SSH as root with a key, and xovi with
   AppLoad, as on the Paper Pro.
2. **Build:** in place of step 2, run

   ```sh
   move/build.sh
   ```

   It builds into `target/move`, apart from the Paper Pro build in `target/release`.
   (On an x86 PC it uses `cross`, as for the Paper Pro.)
3. **Put it on the Move:** in place of step 3, run

   ```sh
   move/install.sh <move-ip>
   ```

   It checks that the tablet is a Move, then copies the program, the prompts, the
   control script, the services and the task manager to `/home/root/ghostwriter`. If
   ghostwriter is already running, it is stopped for the copy and started again. The
   program it replaces is kept as `ghostwriter.prev`. Your settings file is never touched.
4. **The rest** (settings in `/home/root/.ghostwriter.toml`, `install-services.sh`, the
   AI button and the task manager in `qt-resource-rebuilder`, and restarting xochitl) is
   the same as steps 4 to 6 for the Paper Pro, with the Move's address.

To update later, run `move/build.sh` and `move/install.sh <move-ip>` again.

## Still to check on a Move

These were worked out from the Paper Pro and from the Move's published sizes. They are
the things to watch the first time it runs:

- **Pen and touch:** they are taken to be `/dev/input/event2` and `event3`, as on the
  Paper Pro, with the Move's ranges from upstream ghostwriter. If writing lands in the
  wrong place, `evtest` on the Move shows the right devices and ranges.
- **The AI button and the task manager entry.** These hook into xochitl's screens, and
  were made against the Paper Pro's xochitl. If the Move's screens differ, they may not
  show. Taking the `.qmd` file out of `qt-resource-rebuilder` and restarting xochitl puts
  it back as it was.
- **The AI panel** is 560 pixels wide. On the Move it covers most of the page's height
  (from about 240 pixels down), so it may want to be smaller there.
- **Swipes:** scrolling the page, turning it, and the new-page button are done with
  finger swipes at places worked out for the Move's page. If the page does not scroll or
  turn, the log says so ("The page did not scroll").
- **Colour:** the Paper Pro picks pen colours by tapping its pen palette. The Move's
  palette has not been measured, so on the Move ghostwriter draws in black only.
- **The drawn character sheet** (when the game master is asked to use an empty page as a
  character sheet) is laid out for the Paper Pro's page, so on the Move it is drawn at half
  size: readable when filled in by the game master, but its small boxes are too small to
  write in by hand. A sheet shaped for the Move is still to do.
- **The companion PDF** is made at the Paper Pro's shape. On the Move it shows smaller,
  with white space under it.

`journalctl -u ghostwriter -f` on the Move shows what it is doing.
