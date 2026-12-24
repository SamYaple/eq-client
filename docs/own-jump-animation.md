# Own-player animation

Titanium's per-frame picker at `0x4868ee` selects the own-player pose from
horizontal and vertical speed and the actor's unscaled jump strength. It
does not start a separate jump animation event. Pose codes map through
`0x488128`, `0x693310` and `0x8ffbc8` (static read 157).

In native units per 50 ms step:

| Motion | Rise | Intermediate | Fall |
| --- | --- | --- | --- |
| Either horizontal component has magnitude >= 0.001 | L03 at vertical speed >= strength | ordinary walk/run | L05 below -3.2 |
| Both horizontal components are below 0.001 | L04 at vertical speed >= half strength | P01 | L05 below -2.25 |

The comparisons use the unscaled actor strength, even when a reduced jump
factor lowers launch speed. The local controller uses units per second,
so native speeds are multiplied by 20. The apex and landing return to an
ordinary pose; a short arc need not reach the falling threshold.

Velocity snapshots travel with each drawn movement segment. Reading the
latest simulated endpoint instead can skip the brief L03 interval when a
sample covers 100 ms or more. Refusal, correction and lifecycle resets
discard those snapshots with the position they described. This adds no
minimum animation hold and changes no outgoing action. Death, held
postures, gestures, water and carrier presentation retain precedence.
Missing airborne clips use the existing standing fallback.

## Walking, running and backing up

[R] The two pickers (`0x44fa8f` for the older skeletons, `0x4868ee` for the
newer) never ask whether the spawn is the player's own, and neither reads the
strafe. In Titanium the player's own clip therefore follows the rule every
other player's does, in `character/remote.rs`:

- Forward input over the walk speed runs. Any other motion walks: strafing
  alone, backing up, and the slide after a release until the whole velocity is
  under 0.1 a step.
- An older skeleton plays at 1 + half its horizontal speed; a newer one at its
  speed over its scale, times 1.449 for the walk and 0.671 for the run.
- Backing up plays the walk in reverse, or the model's own backward walk where
  a newer skeleton has one.

Each drawn velocity snapshot says what the player held ahead or back. In
flight and in an ordinary wading step there is none, so the pace the player
chose stands in for it. EqMac and RoF2 keep the chosen pace at an even rate:
their pickers are unread.

## Remaining reads and observations

| Gap | Current evidence and next check |
| --- | --- |
| Own jump selector on EqMac | Titanium's rule is inferred for EqMac; read the own-player picker. |
| Own jump selector on RoF2 | Titanium's rule and unscaled strength are inferred for RoF2; read its picker and actor strength. |
| Remote running jump | The remote picker is unchanged and still treats horizontal reports as locomotion. The historical #680 observer result is separate from this own-player change; read and validate remote selection independently. |

The ground clips were compared with recordings of the original client (a human
on the older skeleton, 30 frames a second) for forward, back, both strafes and
both diagonals, at a run and at a walk. Every one plays the same clip the same
way round. The six measured in both clients (five at a run, and forward at a
walk) take the same time for a cycle to within 4 %. Held against a wall, both
run on the spot. The newer skeleton has not been compared.

The after-merge visual check is one standing and one running jump on each
of two races, plus a walk off a dry ledge. Code tests and installed clip
metadata do not establish that visual result or live server compatibility.

## Swings, casts and hits

These rules hold for every character, the player's own included. They follow
Titanium's two animation controllers. The older one (`eqgame.exe` `0x450c2f`)
plays every classic and Luclin model, so every playable race. The newer one
(`0x48960d`) plays only models with a bone named exactly `ROOT_BONE`.

- A humanoid that swings while it moves swings with its chest, arms and head
  alone, and its legs walk or run on. Standing still, it swings with its whole
  body. Which bones go with the swing is decided by their names (`0x44f6fa`,
  `0x486ecb`). Kicks and other moves take the whole body.
- Nothing cuts a swing short. The older controller keeps the last swing that
  came meanwhile, and plays it when the character next stands idle.
- A blow that does damage makes its target flinch, by the kind of damage
  (`0x4a56e3`). A spell's own clip needs a target on its feet. A miss does
  nothing, and neither does a hit on a corpse.
- A flinch takes the whole body, legs included, except with the newer
  controller on the move. It never cuts a swing.
- Each change fades over a tenth of a second. Only the newer controller takes
  longer into standing, 175 ms.

[I] The program also picks a motion for heat, cold, falls and the like; ours
gives none where the damage is 0, as for a blow.

## Standing between swings

For ten seconds after a swing a character stands ready whatever else it does,
and makes no idle move. That is ours (labelled departure `ready-after-swing`),
so that the stance lasts between swings; all else here is the original's.

The original has no fighting state and tells other players nothing about auto
attack. Its older controller has two stances, ready (`P01`) and relaxed (`P08`),
and picks one by the clip the character showed last (`0x45010d`). The same rule
holds for everyone drawn, the player's own character included.

- Ready follows a swing, a blow, a finished cast and a walk, and is how a
  character first stands. Relaxed follows a run, a jump, sitting, ducking,
  swimming, an emote and an idle move.
- The player who lets go of a run sees their own character end ready: forward
  input is 0 at once while the body slides on, so the slide walks (above).
  Others mostly see it go from the run to standing, relaxed, since the report
  of the stop usually comes after the slide.
- Every five seconds of standing still, a character may make an idle move
  (`O01`, or `O02` from the relaxed stance), with a chance of one in four; a pet's
  is one in a hundred. So a fighter stays ready for about 25 seconds on average
  after its last swing, and sometimes for a minute. Swings don't start the five
  seconds over.
- No one on the screen makes an idle move while the player's own auto attack is
  on, nor before the stance has shown its whole clip once.
- Moving, turning in place, sitting, ducking, a swing and a blow end an idle move
  at once. None starts during a turn.
- The idle moves of creatures of races 49, 158 and 196 play half as fast again.
- A model without `P08`, such as the older human woman's and the gnoll's, has the
  ready stance alone.

The relaxed stance, its idle move and most emotes are in `global3_chr.s3d`. The
program takes each clip from the first archive that has it (`EQGraphicsDX9.dll`
`0x1001ce00`).

Left out: the clip for turning in place (`P03`), after which the original stands
ready; the seated idle move (`O03`); the idle moves of the newer controller; and
that a walk with some vertical speed waits for the idle move's end
(`0x45001c`), sliding along in it. The offline previews make no idle moves, so
their pictures repeat.
