# Departures from the original client

[Documentation index](README.md)

Known ways this client differs from the original with no setting for it. The
source marks each place with "labelled departure" and the name below, as the
other pages here do, and a test keeps the lists the same. What a player can switch is in
[Settings](settings.md) instead.

- **Permissive**: can show or allow something the original would not.
- **Stricter**: withholds something the original does.
- **Cosmetic**: changes only looks, words or where a choice is kept.

| Name | Kind | What differs |
| --- | --- | --- |
| `camera-through-no-hit` | Permissive | The camera passes through placed models the player walks through; the original's camera stops at them |
| `skill-reply-limit` | Permissive | A beg or pick pocket the server never answers holds spells and items for 10 seconds at most; the original holds them until the answer |
| `group-join-limit` | Permissive | An accepted group invitation the server never answers holds others back for 10 seconds at most; no limit was found in the original, which seems to refuse them until the server reports a change in the group |
| `chat-keeps-autorun` | Permissive | Opening the chat line with a turn key held keeps autorun going under the turn; in the original the turn takes its place |
| `area-spell-names-caster` | Permissive | An area spell of a rare kind (target types 32, 33, 36, 37 and 42) cast with nothing targeted names the player, as EQEmu centres most of these on the caster but refuses them with no target; the original names none, and there they fail |
| `zone-entry-ground` | Permissive | A player who enters a zone under the ground rises to it if there is no floor below inside the zone and no ceiling in the way. The original's floor search looks down. Its result at the Commonlands crossing still needs a comparison in play. |
| `no-jam-under-doors` | Permissive | Where a door or a hung platform leaves the body no room to rise to a floor over its feet, it goes on over the floor at its feet; by the read the original jams it between the two |
| `slides-on-in-corners` | Permissive | A step that meets a second face goes on along both, so a body pushed into a corner still jumps and falls; the original ends the step at the second face |
| `strafe-through-turns` | Permissive | A sidestep goes on at its own speed while a key or the mouse turns the player who runs or backs up; the original drops it until the turn ends |
| `unread-resist-left-out` | Stricter | Lava and cold damage is worked out without a resist change the client cannot read: more damage than the original's where that is a bonus, less where it is a penalty; each time is counted in the gap log |
| `server-resource-maxima` | Permissive | The maximum mana and endurance are worked out as EQEmu does for Titanium, up to 14 points under the program's own sum at high attributes, so that a full bar reads as full |
| `rune-absorbs-unmodelled` | Stricter | Cold damage is reported without taking rune absorbs off; the server applies its own |
| `report-words-sent` | Permissive | `/bugreport` and `/feedback` with words send them at once; the original opens the window and ignores the words |
| `target-name-skips` | Stricter | `/target` by name skips spawns that cannot be targeted |
| `no-machine-details` | Stricter | A bug report never names the machine's processor, video card or driver, and a chat line says so |
| `one-report-question` | Stricter | A second Send while a bug report's question is up does nothing |
| `bandolier-unknown-set` | Stricter | `/bandolier delete` and `activate` refuse a name that no set has; the original takes it for the first set, and deletes that |
| `bandolier-needs-name` | Stricter | `/bandolier add` without a name shows the usage line; the original saves a set it then shows as empty |
| `bandolier-no-menu` | Stricter | The Bandolier window's list has no right-click menu, whose four entries its buttons repeat, and a click on an item's picture does nothing |
| `aa-points-spent` | Cosmetic | "Points Spent" in the Alternate Advancement window shows the points spent; the original prints the character's level there |
| `card-list-names-driver` | Cosmetic | The card list in the Advanced Display window gives the graphics library and the driver's version; the original gives the versions of the card's vertex and pixel shaders, which today's libraries do not report |
| `chat-link-down-said` | Cosmetic | A chat channel command says so when there is no chat server link; the original drops it silently |
| `destroyed-coins-shown` | Cosmetic | After one kind of coin on the cursor is destroyed, the other kinds stay shown, as the server still holds them |
| `environment-hp-once` | Cosmetic | An environmental damage record does not take the amount off the shown HP a second time |
| `floor-in-steps` | Cosmetic | Where a zone is lit by its own baked light, stepping from dark ground to bright changes the least light around the player in steps; the original eases it over a second or two |
| `fog-dark-at-night` | Cosmetic | In a hall or a pool of slime whose fog the dark dims to nothing, the fog is black; the original's step that turns black into light grey may apply there |
| `group-leader-mark` | Cosmetic | An asterisk marks the group leader's name in **Group**, or in **Player** when you lead |
| `last-character-by-world` | Cosmetic | Character selection starts on the character last played with that login profile on that world; the original keeps one place in the list for all servers and accounts |
| `lost-report-kept` | Cosmetic | A bug report lost with its connection keeps its words, and no line says it was sent |
| `model-keys-each-zone` | Cosmetic | The choice of newer player models is read again at each zone, not only at start-up |
| `initial-interface-scale` | Cosmetic | With no saved options, the interface starts larger in tall, wide windows after desktop scaling. The original has no interface scale setting. |
| `model-keys-past-mask` | Cosmetic | A set choice of newer player models holds on every server, whatever expansions it offers |
| `music-sound-font` | Cosmetic | Zone music plays on a sound font the player names |
| `official-ini-unwritten` | Cosmetic | The original client's `eqclient.ini` is never written |
| `one-chat-font-size` | Cosmetic | One font size for the whole chat, kept per character |
| `options-resizes` | Cosmetic | The Options window can be resized where the skin allows it; the original's has one fixed size |
| `rain-through-doors` | Cosmetic | Rain does not stop on doors |
| `server-skill-values` | Cosmetic | The skills behind AC and ATK are the server's values; the original holds them to its own caps, so on a server that allows more its ATK is lower |
| `water-sides-meet` | Cosmetic | A water or lava surface seen from below lies at the height it has from above; some zones, such as Erud's Crossing, draw the two up to a unit apart, and between them no water shows |
| `steady-sun-colour` | Cosmetic | In a zone without a sky, the sun and ambient colours follow the hour by the zone's own installed sky; the original keeps those of the last zone that had a sky, or black after login |
| `ready-after-swing` | Cosmetic | A character stays in the fighting stance for at least ten seconds after a swing; in the original an idle move or a run can relax it sooner, even between two swings |
| `report-without-window` | Cosmetic | Bug reports and feedback say so in chat where the skin has no window for them |
| `track-options-per-character` | Cosmetic | The Track window's sort and filters are kept per character |
