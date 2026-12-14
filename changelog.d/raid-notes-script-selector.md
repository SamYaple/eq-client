- Add `raid_row notes N` to explicitly select a member on the visible Raid Notes
  page through ordinary script pointer input, scrolling and target checks.
  - **Breaking Rust API:** exhaustive `ClickTarget` hosts must handle
    `RaidNotesRow` and rebuild against the same client revision. The unreleased
    path workspace keeps its shared version; independent distribution requires
    a new compatible version line. Existing grouped and ungrouped selectors
    and their Rust tuple variant remain unchanged.
