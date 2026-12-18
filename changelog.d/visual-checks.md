- Add `eq-visual-check`, which draws a fixed list of offline scenes with the
  client's screenshot mode, compares each picture with an approved baseline and
  reports the scenes whose look changed, with diff pictures. Baselines change
  only through its `approve` step.
- A `--screenshot` of offline character selection waits for the character to
  stand in view and keeps the framed view instead of circling, so repeated
  captures match. The offline viewer logs where it starts as `Offline start`.
