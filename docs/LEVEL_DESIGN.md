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
* A player drops a part somewhere near the right place, not exactly there. Leave
  room for that: a gap wider or deeper than the plank that crosses it, a landing
  that catches balls of any speed, a wall behind the target. The first chapter
  has to be hard to get wrong; later ones may ask for some care, but never for
  a single spot. The place in the solution should be in the middle of those
  that work.
* Give what is needed. Some levels, mostly after the first few, may add one or
  two spare parts, three at most: a tempting wrong idea, such as a switch where a
  button is needed, or the seed of another solution, but not clutter.
* Other solutions than the intended one are welcome if they take about as much
  thought and work, even if they leave some of the machinery unused. What a level
  must not have is a cheap way out: solving itself, or with one or two obvious
  moves, such as a wire straight from the outlet to the lamp or a ball dropped
  onto the bell. The later a level comes, the more effort its easiest solution
  has to take. Close cheap ways by design: distance, walls, sockets, what is in
  the parts bin, or the shape of the goal.
* Let parts stand on something. Shelves, pulleys, hooks, outlets and gears look
  fine on the wall.
* Dynamite, cannons and rockets are treats. Use them where a big finish has been
  earned.

Useful numbers:

| What | Value |
| --- | --- |
| Conveyor on a motor or hamster wheel | 1.5 m/s to the right, the other way if flipped or behind a gear |
| Hamster wheel | runs 15 s after a bump |
| Toy mouse | 2 m/s for 10 s, does not climb steps; topples a domino only if it hits the upper half, for example jumping from a shelf |
| Fan | reaches 5 m, moves tennis balls, basketballs and balloons |
| Lamp | lights solar panels up to 4 m away, needs a magnifier within 2 m |
| Flashlight / behind a magnifier | 8 m / 4 m, and again as far from each mirror |
| Lift on a motor or hamster wheel | rises at 0.75 m/s while its shaft turns clockwise, sinks at 0.3 m/s without a drive, carries up to four weights; stops below or on top of whatever is in the way |
| Unloading a lift | the load leaves over the mast at the top. Balls roll on by themselves; a crate needs a shelf at least 0.25 m lower, a button beside the mast or a slippery beam |
| Electromagnet | takes hold of a steel ball, weight, bucket or toy mouse that is within 2 m of the middle of its face and up to 60° to each side, however heavy and also through walls; only a punch or a blast knocks it off while there is power |
| Timer | gives power 4 s after a bump, for 8 s; bumps in between do nothing |
| Robot cat | sees a running mouse up to 5 m away, asleep only in front of it, and hears bells and explosions up to 5 m away; runs at 2.6 m/s behind a mouse and at 3 m/s for 3 s away from a noise |
| What the cat manages | pushes balls, crates and buckets but no weight, climbs a ramp but nothing steeper, no steps over 0.1 m; clears gaps of about half a metre; a caught mouse stands still |
| Balloon | lifts a bucket with a tennis ball, but no steel ball |
| Fuses | 2 s for dynamite, 1 s for rockets and cannons |
| Blast | 2.5 m for dynamite, 1.2 m for rockets |
| Seesaw, bowling ball dropped from 4 m | throws a basketball about 3 m up and to the other side |
| Domino | reaches the next one up to 0.75 m further |
| Crate | slides on a steel beam at 15°, sticks to wood unless it is fast |
| Basketball | bounces out of a basket; use heavier balls or a crate for `inside` goals |

The grid is 0.25 m. The game aligns the horizontal centre and the lower edge of a
part with it, so shelves for the player's parts should have their upper side at a
multiple of 0.25 m. It also helps the hand (`settle` in `pf_core::edit`):

* A part that does not fit where it is held goes to the closest place that does,
  up to 0.4 m away, or 0.5 m under a finger.
* Parts that stand are put on a surface below that is no further away than that.
  Balloons, tilted planks and what hangs on the wall or on a rope stay in the air.
* Planks close narrow gaps to the wall or plank beside them, and continue the
  upper side of another plank, whatever its angle is.
* Gears mesh, and pipes join their openings.

The editor helps less, up to 0.24 m, so that a gap of one grid step stays open.
Holding Shift while dragging leaves the part on the plain grid there, and the
arrow keys move it by single steps without any of this.

## Checking a level

Run it without the game and draw what happens:

```sh
cargo run --release -p pf-core --example simulate -- levels/campaign/counterweight.json --svg out.svg
```

`--no-solution` shows what the player sees at first, `--track 3` prints the path
of a part, `--help` lists the rest.

The campaign is checked by a test:

```sh
cargo test -p pf-core --test campaign
PF_LEVELS=8,punch cargo test -p pf-core --test campaign every_level -- --nocapture
```

The second form checks only the eighth level and those whose file name contains the
word, and lists the result of every attempt. For each level the test makes sure that

* it is valid and does not solve itself within 40 s;
* the solution works within 40 s, lies on the grid, and needs every one of its
  parts and links;
* every part of the solution may be dropped one grid step further to each side; from
  the third chapter on, one of the directions in which the game allows it may fail;
* every part works from many spots around its place: at least 15 that extend over
  1 m in the first chapter, and at least 9 that extend over 0.5 m in its last level,
  in the other chapters, and for pipes and gears, which the game joins by itself;
* links alone do not solve it if parts are meant to be needed, and neither does any
  of the cheap ways listed in `crates/pf-core/tests/data/shortcuts.json`;
* the solution needs all machinery of the level, that is, everything except planks,
  walls and other structure;
* the texts exist in English and Spanish and are short enough for a phone.

To see how much room each part has, let the test measure all spots within 2 m and
draw them, `@` being the place in the solution and `#` the others that work. In a
release build this takes a minute or two for the whole campaign.

```sh
PF_TOLERANCE=1 PF_LEVELS=5 cargo test --release -p pf-core --test campaign room -- --nocapture
```

The test also compares `index.json` with the files, wants at least five levels in
every chapter, and makes sure that every kind of part and goal appears somewhere.

## Finding shortcuts

The author of a level only sees the solution that he had in mind. The explorer
looks for the others:

```sh
cargo run --release -p pf-core --example explore -- levels/campaign --only 9,snip --out found
```

It builds what a player could build: parts from the bin, dropped with the help of
the game, at every angle, side and length that the game allows, and all links that
could be of use. First come links alone, all of them; then a single part everywhere
in the room; then variations of whatever set something new in motion or came
closer to the goal. Fewer items than in the solution are tried more often. It takes
a minute per level on four processors, more with `--time`. Longer runs find more,
and nothing found does not prove that there is nothing. `--tries N` instead of a
time gives the same result on every computer, `--seed` other results.

For every other idea it prints what is built, which machinery of the level is
bypassed, and how much of the places up to one grid step around work. There are

* `CHEAP WAY`: takes less than 70 % of the effort of the intended solution, measured
  as below, or is easier with at most half of the items. These have to be closed;
* `shortcut`: does with fewer items, for example a wire past the switch. Close it if
  it leaves out what the level is about;
* `other way`: a solution of its own, which is welcome;
* `fluke`: works in less than a quarter of the places around it. Nobody will find
  it by accident.

With `--out`, each of them becomes a level file with that solution. Look at it
before you change something:

```sh
cargo run --release -p pf-core --example simulate -- found/lights_on-0.json --svg out.svg
```

A cheap way that was closed belongs in `tests/data/shortcuts.json`, so that it stays
closed. The key is the file name of the level, `parts` and `links` are those of the
file found, and the campaign test tries them there and one step of the
grid beside it. If something in a level is there only to mislead, `decoration` lists
its ids.

The explorer also leaves out every part of the level in turn. `USELESS machinery`
are parts other than planks and walls that the solution works without. Something
that only holds back what would happen by itself, like the hook of a weight, counts
as needed. `Scenery without any purpose` holds nothing, stops nothing and is
touched by nothing.

## Measuring difficulty

The same run says how hard a level is, for a person and not for a computer. The
score is a sum:

| Term | Points | Why |
| --- | --- | --- |
| items | 0.5 per part, 0.4 per link to add | More to think of, and links have fewer choices |
| chain | 0.4 for each step after the first in the longest chain of cause and effect | The player has to follow it in the head. A row of dominoes is one step |
| mechanisms | 0.3 for each after the first | Ideas that have to be put together |
| new | 0.4 for each mechanism from the bin that no earlier level needed | It has to be learnt first |
| goals | 1 for each after the first, 2 at most | Something is easily forgotten |
| choice | 0.3 per spare item, 0.15 for each time the number of sensible ways to link the parts doubles | Wrong ideas to rule out |
| luck | 0.35 for each time the chance to solve it by trying is halved | The search itself |
| precision | up to 0.75 if less than half of the places 1 m around work | Right idea, wrong place |
| hidden | up to 0.5 for parts whose place the untouched machine does not show | Where to begin |

The chance is that of dropping each part of the solution, linked as it should be,
where somebody who looks at the machine might try it: on the way of things that
move, near machinery, at a rope, in front of a light. It is measured part by part
with the others in place and then multiplied; a further part of the same kind
counts half, because it follows the idea of the first one. The chain is found by
leaving out each part and looking at what no longer moves or moves at another time.

The weights are set so that the scores agree with what players said. The first
level has to be the easiest of all, around 2. A level around 3.5 in third place was
called too easy, and so were those that a wire or a fan solved, at 2 to 3.5. *Hamster
Power*, which was praised, has 7 to 8. Differences below 0.5 mean nothing.

The number that counts is `easiest`: the score of the easiest solution found, be it
the intended one or not. It should grow from level to level on the whole, with
breaks after hard ones and where something new comes in. The table at the end of
the output shows all terms, and below it the levels in the order of that number.
`--no-search` measures only the intended solutions, which takes a few seconds per
level. New mechanisms only count if the whole campaign is given, also with `--only`.

## The campaign

The order comes from the measurements above and from blind attempts, made without knowing
the solution and rated from 1 to 10. Difficulty is `as designed / easiest way found`; the
figure is given once if both are the same. New mechanisms are those that appear for the
first time, by hand or as a fixed part.

### The Workshop

| No. | Level | Idea | New | Difficulty |
| --- | --- | --- | --- | --- |
| 1 | Mind the Gap | A plank closes the gap under a rolling ball | wood_plank, basket | 1.9 |
| 2 | Over the Wall | Bounce the ball where it comes down | trampoline | 3.0 |
| 3 | Burning Rope | A flame lets the counterweight fall | candle, rope, weight, seesaw, bell | 4.6 |
| 4 | Fair Wind | Wind needs power | fan, wire, outlet, balloon, tacks | 4.7 |
| 5 | Belt Drive | One motor drives two conveyors | conveyor, belt, motor | 5.4 |
| 6 | Heave-Ho | The ball rolls the wrong way and has to be turned back | tilted planks | 4.4 / 3.8 |
| 7 | Glass Plumbing | Round two corners in glass | pipe_elbow, pipe | 5.3 |
| 8 | Counterweight | A rope alone does nothing, something has to push | rope over pulleys, bucket | 5.3 |
| 9 | Lights On | The switch belongs where the ball lands, within reach of both wires | switch, lamp | 8.1 |
| 10 | Direct Hit | One shot, two goals | cannon | 10.4 |

### The Loft

| No. | Level | Idea | New | Difficulty |
| --- | --- | --- | --- | --- |
| 11 | Domino Effect | The mouse needs a domino where it lands, and the row has holes | domino, toy_mouse | 7.8 / 7.2 |
| 12 | One-Two Punch | One punch triggers the next | boxing_glove | 8.0 |
| 13 | Hamster Power | Two goals from one wheel; the lamp only seems to be decoration | hamster_wheel, generator | 7.7 |
| 14 | Light Touch | Focused light pops the balloon that holds the bucket up | magnifier, flashlight | 8.9 / 7.9 |
| 15 | What Goes Down | One bucket falls and lifts the other one against the wheel | rope between two buckets | 7.7 / 7.2 |
| 16 | Wrong Way Round | Two gears turn the conveyor round | gears | 7.8 |
| 17 | Air Mail | A balloon lifts the bucket, wind carries it, tacks let it down | rope on a balloon | 8.0 |
| 18 | Solar Shift | Light becomes electricity | solar_panel | 8.3 |
| 19 | Snip! | Scissors drop the weight that has to stay on the button | scissors, button | 10.4 |

### The Factory

| No. | Level | Idea | New | Difficulty |
| --- | --- | --- | --- | --- |
| 20 | Assembly Line | Three conveyors, the middle one the other way |  | 7.2 |
| 21 | See-Through | A bridge for the ball that lets the light through |  | 7.9 |
| 22 | Full Shift | A long chain across the whole room |  | 9.3 / 8.6 |
| 23 | Going Up | The lift must not leave before the ball is on board | lift | 9.4 |
| 24 | Sorting Office | Wind tells light balls from heavy ones | goals that collect | 9.0 / 8.9 |
| 25 | Liftoff | A rocket that is tied up can pull | rocket | 8.5 |
| 26 | Let Go! | The shadow of a ball switches off the magnet | electromagnet | 10.1 |
| 27 | Blast Open | Whatever stands near the wall goes with it, unless it is steel | dynamite | 9.1 |
| 28 | Winds of Change | The best place for the windmill takes the wind from the balloon | windmill | 8.9 |
| 29 | Egg Timer | The magnet holds the ball until the bucket has arrived | timer | 10.2 |
| 30 | Fireworks | One blast lights the next |  | 8.4 |

### Night Shift

| No. | Level | Idea | New | Difficulty |
| --- | --- | --- | --- | --- |
| 31 | Night Light | Light becomes electricity and light again somewhere else |  | 8.5 |
| 32 | Slippery Slope | Two boards, and each belongs in one of the gaps only |  | 9.5 |
| 33 | Double Trouble | The outlet is too far away, so the wire needs a stop where a ball presses | ramp | 10.5 / 10.0 |
| 34 | Smoke and Mirrors | One beam around three corners, hot only where it has to be | mirror | 15.0 |
| 35 | Lean on Me | An empty bucket is light, a full one tips the seesaw |  | 11.4 |
| 36 | Cat and Mouse | A mouse lures the cat one way, a bell chases it back, and each time it pushes a ball | robot_cat | 11.6 / 10.1 |
| 37 | Grand Finale | One hot beam does two things, then the button takes over |  | 14.8 |

What the numbers do not show: *Direct Hit* scores high because blind trying hardly ever
solves it, but there is only one shelf where a cannon makes sense, and the blind attempt
rated it 2. That makes it a treat at the end of the first chapter. *Assembly Line* scores
low because most wirings work, but was rated 5. *Smoke and Mirrors* scores high because a
mirror has to be in the right place and at the right angle at once; a player who follows the
beam from the fixed mirror, which the game draws while building, finds both step by step.
The blind attempt rated it 5 and *Cat and Mouse* 7, so the cat comes later. *Going Up* was
rated 4, *Let Go!* and *Egg Timer* 5 each. *Let Go!* had a button as a spare part at first:
in the way of the basketball it switched the magnet off without any thought about shadows.
No spare part of that level may switch power.

A new order has to keep to a few rules:

* The first level of all is the easiest one. The curve rises gently, dips after a peak and
  at the start of a chapter, and the easiest level of a chapter is not easier than the
  middle of the chapter before. By the scores, two levels miss this: *Assembly Line* (7.2,
  the middle of the Loft is 7.9) stays where it is because of its rating, and *Night Light*
  (8.5) is a little below the middle of the Factory (8.9). Harder levels should take their places.
* A mechanism appears in a simple level before it is combined with others.
* No two levels in a row have the same idea.
* A chapter ends with a treat: something that flies, bursts or falls with a bang.
* The theme of the room is that of the chapter.

## The plan

Chapters are steps of complexity. In the long run each of them should have 25 to 30 levels,
100 to 120 together. Levels are added one by one; nothing in the game or the tests depends
on how many there are. A new level goes where its measured difficulty puts it, whatever its
theme was meant to be. File names stay as they are for ever, because progress is kept under
them.

| Chapter | About | Mechanisms | Items to add | Difficulty |
| --- | --- | --- | --- | --- |
| The Workshop | One idea at a time, hard to get wrong | Balls, planks, trampoline, rope, candle, fan, belts, first wires | 1 or 2, one spare part at most | 2 to 6, up to 8 near the end |
| The Loft | Chains of two or three known things, one new gadget per level | Gloves, dominoes, mouse, hamster, gears, light, scissors, balloons as lifts | 2 to 4 | 7 to 9 |
| The Factory | Long chains, two goals, parts that get in each other's way | Generators, windmill, sorting, rockets, dynamite, lift, electromagnet, timer | 3 to 6, some spare parts | 8 to 11 |
| Night Shift | Known parts used in an unexpected way; the obvious place is wrong | Everything, above all light, mirrors and the cat | 3 to 8, spare parts that tempt | 9 to 15 |

The first version of the campaign was finished with 94 of 96 stars. So the later chapters
may ask for clearly more thought: longer chains, a second goal that is easily missed, a
spare part that almost works. They should not ask for more precision, and not for more
items of the same kind.

What is missing most and should come first:

* **Night Shift** has only seven levels. It needs puzzles with two goals that compete for
  the same part, and chains where something has to happen late or in the right order.
* **Few spare parts late in the game.** An empty shelf of the right size also gives away
  where a part belongs. Longer shelves, two shelves for one part and spare parts help.
* **Goals**: only four levels ask to reach an area and one to collect things. Balloons,
  crates and buckets can reach an area too, and a bucket can collect.
* **Parts that appear only once**: trampoline, pipe elbow, cannon, scissors, windmill,
  ramp, large gear, lift, mirror, timer, robot cat. Twice only: electromagnet, toy mouse,
  domino, dynamite.
* **Parts that the player never gets in hand**: seesaw, crate, weight, hook, tacks, rocket,
  lamp, outlet, ramp. Placing a seesaw or a crate is a puzzle of its own.
* **Combinations never used**: scissors and a balloon on a rope, a trampoline under a crate,
  dominoes that press a switch, a cannon that shoots through a wall blown open before, a
  windmill that drives a generator, a magnet that pulls a hanging bucket out of the
  way, a lift that is stopped by something above it, a mirror for the light of a lamp behind
  a magnifier, a cat that sleeps on a button.
