# Level format

A level is one UTF-8 JSON file. The game's own levels live in `levels/campaign`;
the level editor writes the same format. The reference is
`crates/pf-core/src/level.rs`, and the parts are listed in
`crates/pf-core/src/part.rs`.

All lengths are metres and all angles degrees. `x` points right, `y` up, and
the lower left corner of the room is `0, 0`.

## Example

The ball rolls down the slope, and the player has to bridge the gap in front of
the basket.

```json
{
  "format": 1,
  "title": "Bridge",
  "author": "Pablo Medina",
  "objective": "Get the bowling ball into the basket.",
  "hint": "The plank fits right into the gap.",
  "translations": {
    "es": {
      "title": "Puente",
      "objective": "Lleva la bola de bolos a la canasta.",
      "hint": "La tabla cabe justo en el hueco."
    }
  },
  "room": { "width": 20, "height": 11.25, "theme": "workshop" },
  "machine": {
    "parts": [
      { "id": 1, "kind": "bowling_ball", "pos": [1.5, 7.47] },
      { "id": 2, "kind": "wood_plank", "pos": [3, 6.5], "angle": -15, "length": 4 },
      { "id": 3, "kind": "wood_plank", "pos": [6.5, 5.625] },
      { "id": 4, "kind": "wood_plank", "pos": [13.5, 5.125], "length": 5 },
      { "id": 5, "kind": "basket", "pos": [19.25, 0.55] }
    ]
  },
  "stock": [
    { "item": { "part": "wood_plank" }, "count": 1 }
  ],
  "goals": [
    { "type": "inside", "part": 1, "container": 5 }
  ],
  "solution": {
    "parts": [
      { "id": 101, "kind": "wood_plank", "pos": [9.5, 5.375] }
    ]
  }
}
```

## Level

| Field | Meaning |
| --- | --- |
| `format` | Always `1`. |
| `title`, `objective` | Shown to the player. At most 80 and 500 characters. |
| `author`, `hint` | Optional; at most 80 and 500 characters. |
| `translations` | Optional. `title`, `objective` and `hint` by language code. |
| `room` | Optional; see below. |
| `machine` | Parts and links that the player cannot change. |
| `stock` | What the player may add. |
| `goals` | At least one. The level is solved once all of them were met. |
| `solution` | Optional reference solution: what the player would add. Its size is also the par of the level. |

### Room

| Field | Default | Meaning |
| --- | --- | --- |
| `width`, `height` | `20`, `11.25` | From 6 x 4 to 80 x 45. Floor, walls and ceiling are solid. |
| `theme` | `workshop` | `workshop`, `loft`, `factory` or `night`. Only affects the looks. |
| `gravity` | `9.81` | Downward acceleration in m/s², from 0 to 30. |

### Parts

| Field | Default | Meaning |
| --- | --- | --- |
| `id` | | Unique number, across `machine` and `solution`. |
| `kind` | | Identifier from the catalogue, such as `steel_ball`. |
| `pos` | | Centre of the bounding box, `[x, y]`. |
| `angle` | `0` | Counter-clockwise rotation, for parts that can be rotated. |
| `flip` | `false` | Mirrored left to right, before the rotation. |
| `length` | default length | For planks, beams, brick walls, pipes and conveyors. |

Parts may touch but not overlap. Balls, balloons, crates, dominoes, buckets,
weights, dynamite, rockets and mice move freely; everything else stays where it
is, so it needs no support.

### Links

Ropes, belts and wires join the sockets of two parts:

```json
{ "kind": "wire", "a": { "part": 5 }, "b": { "part": 9 } }
{ "kind": "wire", "a": { "part": 9, "socket": 1 }, "b": { "part": 12 } }
{ "kind": "rope", "a": { "part": 6 }, "b": { "part": 101 }, "via": [{ "part": 2 }, { "part": 3 }] }
```

`socket` is the index in the catalogue and defaults to `0`. The ones that are
easily mixed up:

| Part | Sockets |
| --- | --- |
| `seesaw` | 0 left end, 1 right end (of the part before it is flipped) |
| `motor` | 0 shaft, 1 power in |
| `generator` | 0 shaft, 1 power out |
| `switch`, `button` | 0 power in, 1 power out |

* `rope`: between two rope sockets, one rope per socket. `via` lists the pulleys
  it runs over, in order. At most 12 m, including the way around the pulleys.
  Ropes start tight.
* `belt`: between two shafts, which then turn the same way. At most 6 m, and two
  belts per shaft.
* `wire`: from a power output (`a`) to a power input (`b`), at most 12 m. An
  output feeds any number of wires, an input takes one.

Links in `solution` may refer to parts of `machine`, but not the other way
around.

### Stock

A list of `{ "item": ..., "count": n }`, where `item` is `{ "part": "fan" }` or
`{ "link": "rope" }`. List every item once, and at least what the solution uses.

### Goals

Goals refer to parts of `machine`. A goal that was met stays met.

| `type` | Fields | Met when |
| --- | --- | --- |
| `inside` | `part`, `container` | The part stays in the basket or bucket for half a second. |
| `collect` | `kind`, `count`, `container` | That many parts of a kind are in there at once. |
| `activate` | `part` | The part does its thing: a lamp shines, a bell rings, a motor turns... |
| `destroy` | `part` | The part is gone: a popped balloon, a blown up wall, a burst rocket. |
| `reach` | `part`, `min`, `max` | The centre of the part enters the area between two corners. |

## Campaign index

`levels/campaign/index.json` lists the chapters in order. Levels are named by
file, without the extension:

```json
{
  "chapters": [
    {
      "id": "workshop",
      "title": "The Workshop",
      "translations": { "es": "El taller" },
      "theme": "workshop",
      "levels": ["01_mind_the_gap", "02_over_the_wall"]
    }
  ]
}
```

The number in front only keeps the files sorted. Progress is stored under the
rest of the name, so levels can be renumbered but should not be renamed.
