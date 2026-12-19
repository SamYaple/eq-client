- Development: the session-wide state every part of the renderer reads (its
  stages, the viewer settings, the real clock, the generation table, the
  settings profile files, the installed client's string tables and spell
  names, the outbox, the event log, the options, and the online state: the
  world model with the character list and deletion) is now its own crate,
  `eq-client-state`, the first steps of splitting the renderer. Nothing
  changes in play.
