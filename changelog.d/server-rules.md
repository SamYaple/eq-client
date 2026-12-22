- Every rule that differs between Project 1999, EQEmu, TAKP and Quarm now comes
  from eq-network's one list, for the server the character entered. Nothing in
  play changes.
  - **Breaking:** `ClientWorld::rules()` replaces the separate copies a host
    bound: `Session::classic_npc_consider`, `chat_link_expansion` and
    `inventory_move_rules`, `ClientWorld::consider_npcs_by_level` and
    `plan_inventory_as`, and `SpellCatalog::p99_gem_start`.
    `Casting::early_gem_press` replaces `Casting::p99_gem_start`.
