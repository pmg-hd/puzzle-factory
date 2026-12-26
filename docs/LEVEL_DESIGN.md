# Designing levels

The format is described in [LEVEL_FORMAT.md](LEVEL_FORMAT.md).

## Guidelines

* One idea per level. The first chapter introduces one mechanism at a time;
  later ones combine three to eight that the player already knows.
* Something should already happen when the untouched machine is started. It shows
  the player where the chain breaks.
* Prefer mechanisms that work every time: contact, belts, wires, ropes and light.
  A ball that has to hit something needs a target at least as wide as the ball,
  or a wall behind it.
* A player drops a part somewhere near the right place, not exactly there. The
  solution has to survive being moved by one grid step.
* Give what is needed, plus at most three decoys. A decoy should be a tempting
  wrong idea, such as a switch where a button is needed, not clutter.
* Look for the cheap way out: a ball dropped straight onto the bell, a candle
  held to the balloon. Either leave that part out or shape the goal so that it
  does not count.
* Let parts stand on something. Shelves, pulleys, hooks, outlets and gears look
  fine on the wall.
* Dynamite, cannons and rockets are treats. Use them where a big finish has been
  earned.

Useful numbers:

| What | Value |
| --- | --- |
| Conveyor on a motor or hamster wheel | 1.5 m/s to the right, the other way if flipped or behind a gear |
| Hamster wheel | runs 15 s after a bump |
| Toy mouse | 2 m/s for 10 s, does not climb steps |
| Fan | reaches 5 m, moves tennis balls, basketballs and balloons |
| Lamp | lights solar panels up to 4 m away, needs a magnifier within 2 m |
| Flashlight / behind a magnifier | 8 m / 4 m |
| Balloon | lifts a bucket with a tennis ball, but no steel ball |
| Fuses | 2 s for dynamite, 1 s for rockets and cannons |
| Blast | 2.5 m for dynamite, 1.2 m for rockets |
| Seesaw, bowling ball dropped from 4 m | throws a basketball about 3 m up and to the other side |
| Domino | reaches the next one up to 0.75 m further |
| Crate | slides on a steel beam at 15°, sticks to wood |
| Basketball | bounces out of a basket; use heavier balls or a crate for `inside` goals |

The grid is 0.25 m. The game aligns the horizontal centre and the lower edge of a
part with it, so shelves for the player's parts should have their upper side at a
multiple of 0.25 m.

## Checking a level

Run it without the game and draw what happens:

```sh
cargo run --release -p pf-core --example simulate -- levels/campaign/05_counterweight.json --svg out.svg
```

`--no-solution` shows what the player sees at first, `--track 3` prints the path
of a part, `--help` lists the rest.

The campaign is checked by a test:

```sh
cargo test -p pf-core --test campaign
PF_LEVELS=05,seesaw cargo test -p pf-core --test campaign every_level -- --nocapture
```

The second form checks only the levels whose file name contains one of the words
and lists the result of every attempt. For each level the test makes sure that

* it is valid and does not solve itself within 40 s;
* the solution works within 40 s, lies on the grid, and needs every one of its
  parts and links;
* every part of the solution may be moved by one grid step in at least half of
  the directions in which the game allows it;
* the texts exist in English and Spanish and are short enough for a phone.

It also compares `index.json` with the files and makes sure that every kind of
part and goal appears somewhere.
