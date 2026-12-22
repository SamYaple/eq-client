- Show the Quest Journal in the skin's own window, on Alt+Q as in the Titanium
  program: the tasks and quests you hold with their steps, time left and
  rewards, and the quests you have finished. Remove asks before it drops a
  task. Only a local EQEmu server takes these requests for now.
  - Tell a task's finished step, success or failure in chat and over the scene.
  - Walking away from the NPC now declines its offer, as closing the window
    does.
  - Let scripts read the offered tasks and the journal (`task_offer.count`,
    `task_offer1.id`, `journal1.title` and the rest) and click their rows
    (`click("task_offer", 1)`, `journal`, `journal_done`).
