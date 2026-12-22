//! Consider, hail and melee auto-attack requests, plus Titanium-style combat text.
//!
//! The server decides every outcome; this module only sends explicit requests for
//! the current target and prints what the server reports.
use bevy::prelude::*;
use eq_client_core::chat::ChatCommand;
use eq_client_core::combat::CombatCommand;
use eq_client_core::{
    ClientCommand, OutboundChat, PostureState,
    combat::{ConColor, Damage, DamageOutcome, SPELL_DAMAGE_KIND},
    entities::display_name,
};

use super::hud::messages::Messages;

/// A toggle is resolved once by the combat owner, after earlier requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AttackChoice {
    Toggle,
    Set(bool),
}

/// Bare `/attack` toggles; malformed words never become a toggle.
fn attack_request(input: &str) -> Option<Result<AttackChoice, String>> {
    let mut words = input.strip_prefix('/')?.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("attack") {
        return None;
    }
    let Some(argument) = words.next() else {
        return Some(Ok(AttackChoice::Toggle));
    };
    Some(if words.next().is_some() {
        Err("Use /attack on or /attack off".into())
    } else if argument.eq_ignore_ascii_case("on") {
        Ok(AttackChoice::Set(true))
    } else if argument.eq_ignore_ascii_case("off") {
        Ok(AttackChoice::Set(false))
    } else {
        Err("Use /attack on or /attack off".into())
    })
}

/// Queue a typed, social or button request for the combat owner. Never mint
/// a new admission when that owner consumes it on a later frame.
pub(super) fn request(
    input: &str,
    chat: &mut super::chat::ChatState,
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
) -> Option<Result<(), String>> {
    // The argument-free native /consider uses the current target, or its
    // local 0x3307 line when there is none (eqgame.exe 0x466a73). Keep
    // the request ahead of native-key focus, as the typed attack forms are.
    if input.trim().eq_ignore_ascii_case("/consider")
        && crate::generations::dialect(world.generation()).plain_consider
    {
        return Some(request_stamp(world, outbox).map(|stamp| {
            chat.consider_asked.push((stamp, world.target().selected));
        }));
    }
    Some(attack_request(input)?.and_then(|choice| {
        let stamp = request_stamp(world, outbox)?;
        chat.attack_asked.push((stamp, choice));
        Ok(())
    }))
}

fn request_stamp(
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
) -> Result<crate::outbox::Stamp, String> {
    if outbox
        .script_world(world)
        .is_some_and(|expected| Some(expected.admission_id) != world.session_id())
    {
        return Err(crate::outbox::Refusal::Away.text().into());
    }
    outbox
        .stamp(world)
        .map_err(|reason| reason.text().to_owned())
}

/// Capture the current target and loadout for a single Actions, hotbar or
/// slash-command request. The session checks both again before sending.
pub(super) fn ranged_command(
    world: &eq_client_core::world::ClientWorld,
    stamp: crate::outbox::Stamp,
) -> Result<ClientCommand, String> {
    use eq_client_core::combat::ranged::{RangedAttack, RangedLoadout};
    let target = world
        .target_intent()
        .filter(|target| target.spawn_id.is_some())
        .ok_or("Select a ranged attack target first")?;
    let loadout = RangedLoadout::current(world.inventory())?;
    Ok(ClientCommand::Combat(stamp.on(CombatCommand::Ranged(
        RangedAttack { target, loadout },
    ))))
}

/// Local request state; nothing here claims the server accepted a request.
#[derive(Resource, Default)]
pub(super) struct CombatState {
    /// Whether this client last asked the server to auto-attack.
    pub auto_attack: bool,
    /// How far each hand is through its swing while auto attack is on with
    /// no one to swing at.
    idle: IdleSwings,
    /// The zone session auto attack was asked of.
    session_id: Option<u64>,
    /// Auto attack the client turned off on its own, as the player stopped
    /// standing or died, whose off has not left yet: the session follows
    /// only a toggle it was sent, so the off goes again until it leaves.
    off_unsent: bool,
    /// The unsent off says nothing when it leaves: the Feign Death press
    /// turns auto attack off without a line (read R19b 3; the 0x117 line of
    /// its second call is not modelled, recording checklist 6.455).
    off_quiet: bool,
    /// The last auto attack toggle that left for a session. The Titanium
    /// program's character tick (0x422198) sends `OP_AutoAttack` whenever
    /// its flag differs from the last value it sent (\[0x79db92\], which
    /// only the tick writes), so a zone change that turned the flag off
    /// sends the off on the first tick in play (read R49-32). Nothing else
    /// writes it, so it outlasts a camp and a new login in the same run.
    /// None until a toggle has left.
    last_sent: Option<bool>,
    /// The assist answers seen ([`eq_client_core::world::ClientWorld::assist_answer`]).
    seen_assists: u32,
    /// Explicit attack-on intent, independent of duplicate packet suppression.
    positioning_intent: u64,
    /// The spawn an assist answer named while Attack On Assist was on, and
    /// when: auto attack starts once the target is that spawn.
    assist_attack: Option<(u16, std::time::Instant)>,
}

/// How long an assist answer waits for its target to take before Attack
/// On Assist lets it go: the program starts the attack in the same step it
/// sets the target (0x45f40a, read R49-8 d), and the target system here
/// runs within a frame or two.
const ASSIST_ATTACK_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

impl CombatState {
    pub(super) const fn positioning_intent(&self) -> u64 {
        self.positioning_intent
    }
    /// Only an attack requested in this admission may drive positioning.
    pub(super) fn requested_in(&self, session: Option<u64>) -> bool {
        self.auto_attack && session.is_some() && self.session_id == session
    }

    /// Forgets the admission's requests, keeping only the tick's comparison.
    /// From the Titanium program (0x422198, read R49-32), only its character
    /// tick writes \[0x79db92\], so it outlasts a camp and a new login in the
    /// same run. A fresh client still starts with no toggle sent.
    pub(super) fn reset(&mut self) {
        *self = Self {
            last_sent: self.last_sent,
            ..Self::default()
        };
    }

    /// Arms Attack On Assist for a new assist answer that names a target,
    /// when the option is `on`: the answer that sets the target starts auto
    /// attack. The program's attack block \[0x92384c\] is unread; the attack
    /// press's own refusals stand in for it (checklist 6.490).
    fn follow_assists(
        &mut self,
        world: &eq_client_core::world::ClientWorld,
        on: bool,
        now: std::time::Instant,
    ) {
        let (answers, assisted) = world.assist_answer();
        if self.seen_assists != answers {
            self.seen_assists = answers;
            self.assist_attack = assisted.filter(|_| on).map(|id| (id, now));
        }
    }

    /// A new zone session starts with auto attack off. The Titanium
    /// program's zone change turns it off without a word or a send
    /// (0x4a7cd3 and 0x4a861d call 0x4a2f7a(0)), and its tick then sends
    /// the off, quietly, once the player is in play in the new zone, if the
    /// last value sent was on (read R49-32). `tick_sends` says the installed
    /// client's tick does that. The Mac-era and `RoF2` programs' ticks are
    /// unread, so they send nothing, as before (checklist 6.625).
    fn follow_session(&mut self, session_id: Option<u64>, tick_sends: bool) {
        if self.session_id != session_id {
            self.session_id = session_id;
            self.auto_attack = false;
            self.off_unsent = tick_sends && self.last_sent == Some(true);
            self.off_quiet = self.off_unsent;
            self.idle = IdleSwings::default();
        }
    }

    /// Turns auto attack off without a line, as the Titanium Feign Death
    /// press does. The off still goes to the session, which follows only a
    /// toggle it was sent; whatever the program's own sender does is unread
    /// (recording checklist 6.455).
    pub(super) fn end_quietly(&mut self) {
        if self.auto_attack {
            self.auto_attack = false;
            self.off_unsent = true;
            self.off_quiet = true;
        }
    }
}

/// How far the primary and secondary hands are through their swings, in
/// seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct IdleSwings([f32; 2]);

impl IdleSwings {
    /// Moves each hand `seconds` on through a swing of its delay, if it
    /// swings, and says how many swings came due: at most one a hand.
    fn advance(&mut self, seconds: f32, delays: [Option<f32>; 2]) -> usize {
        let mut due = 0;
        for (elapsed, delay) in self.0.iter_mut().zip(delays) {
            let Some(delay) = delay.filter(|delay| delay.is_finite() && *delay > 0.0) else {
                *elapsed = 0.0;
                continue;
            };
            *elapsed += seconds.max(0.0);
            if *elapsed >= delay {
                *elapsed = (*elapsed - delay) % delay;
                due += 1;
            }
        }
        due
    }
}

/// How long each hand's swing takes, in seconds: the primary's weapon's
/// delay, or the bare hand's with none; the secondary's weapon's, with no
/// swing there without one. An item's delay is in tenths of a second, as
/// the program's strike timer takes it; haste is not applied (recording
/// checklist 6.356).
fn swing_delays(
    inventory: &eq_client_core::inventory::Inventory,
    bare_hand_tenths: u32,
) -> [Option<f32>; 2] {
    use eq_client_core::inventory::InventorySlot;
    let delay = |slot: i32| {
        let item = inventory.items().get(&InventorySlot(slot))?;
        let stat = item
            .details
            .stats
            .iter()
            .find(|stat| stat.label == "Delay")?;
        u16::try_from(stat.value)
            .ok()
            .filter(|tenths| *tenths > 0)
            .map(|tenths| f32::from(tenths) / 10.0)
    };
    #[allow(clippy::cast_precision_loss)] // A few hundred at most.
    let bare = bare_hand_tenths as f32 / 10.0;
    [Some(delay(13).unwrap_or(bare)), delay(14)]
}

pub(super) fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// Whether the assist answer's target, armed under Attack On Assist, has
/// just taken, so the attack starts now: not on the player, not already
/// attacking. The arm ends when it takes or after [`ASSIST_ATTACK_WAIT`].
fn assisted_attack(
    combat: &mut CombatState,
    world: &eq_client_core::world::ClientWorld,
    own_id: u16,
    now: std::time::Instant,
) -> bool {
    let Some((id, since)) = combat.assist_attack else {
        return false;
    };
    if now.saturating_duration_since(since) > ASSIST_ATTACK_WAIT {
        combat.assist_attack = None;
        return false;
    }
    if world.target().selected != Some(id) {
        return false;
    }
    combat.assist_attack = None;
    !combat.auto_attack && id != own_id
}

/// Handles the configured consider, hail and auto-attack keys, as well as
/// the skin's melee attack button and a hotbutton bound to it, for the
/// current target.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn input(
    keys: super::keys::Keys,
    online: Res<super::online::OnlineState>,
    outbox: ResMut<crate::outbox::Outbox>,
    messages: Res<Messages>,
    mut combat: ResMut<CombatState>,
    mut chat: ResMut<super::chat::ChatState>,
    settings: Res<crate::ViewerSettings>,
    (attack_button, bar_clicks, bindings, options): (
        crate::clicks::Clicks<super::skinned::AttackButton>,
        crate::clicks::Clicks<super::hud::hotbar::Slot>,
        Res<super::hud::hotbar::Bindings>,
        Option<Res<crate::options::OptionsState>>,
    ),
    real: crate::real_clock::RealClock,
) {
    use super::keys::Act;
    let world = online.world();
    let requests = std::mem::take(&mut chat.attack_asked);
    let considerations = std::mem::take(&mut chat.consider_asked);
    combat.follow_session(
        world.session_id(),
        crate::generations::dialect(world.generation()).combat_ticks_read,
    );
    // AttackOnAssist, on a client that runs R46's forms (read R49-8 d).
    let on = options
        .as_ref()
        .is_some_and(|options| options.options.attack_on_assist)
        && settings.0.installed_client.runs_r46_forms();
    combat.follow_assists(world, on, real.now());
    let Some(player) = world.player() else {
        return;
    };
    let attack = |enabled| {
        move |stamp: crate::outbox::Stamp| {
            ClientCommand::Combat(stamp.on(CombatCommand::AutoAttack { enabled }))
        }
    };
    let spawn = online
        .world()
        .target()
        .selected
        .filter(|id| *id != player.spawn_id)
        .and_then(|id| world.spawn(id).map(|spawn| (id, &spawn.state)));
    let toggle = settings.0.installed_client.attack_toggle();
    let posture = world
        .posture(player.spawn_id)
        .filter(|posture| *posture != PostureState::Standing);
    // Titanium keeps attacking through a sit, a duck or a lie, the server
    // deciding the swings (read R19cd 3); its Feign Death press turns
    // auto attack off on its own ([`CombatState::end_quietly`]). The
    // Mac-era client's program is unread, so it keeps the earlier rule and
    // stops attacking when the player stops standing (checklist 6.455).
    // Received target death/despawn ends attack through the world's change
    // notification. Plain target changes have a separate native tick rule.
    let live = world.connected() && !world.is_dead();
    let posture_ends = world.generation().posture_ends_attack() && posture.is_some();
    if combat.auto_attack && (!live || posture_ends) {
        combat.auto_attack = false;
        combat.off_unsent = world.connected();
    }
    // A full queue to the session is the one refusal that passes: the off
    // goes again each frame until it leaves, so the session never stays
    // attacking while the host shows it off. Any other refusal means the
    // session cannot be attacking on this connection.
    // Only in play: the program's tick runs there (read R49-32).
    if combat.off_unsent && world.connected() {
        match outbox.try_post(world, attack(false)) {
            Ok(()) => {
                combat.off_unsent = false;
                combat.last_sent = Some(false);
                if !std::mem::take(&mut combat.off_quiet) {
                    chat.history.push(toggle_line(toggle, false, &messages));
                }
            }
            Err(crate::outbox::Refusal::Busy) => (),
            Err(_) => {
                combat.off_unsent = false;
                combat.off_quiet = false;
            }
        }
    }
    if assisted_attack(&mut combat, world, player.spawn_id, real.now())
        && live
        && posture.is_none()
        && outbox.post(world, attack(true)).is_ok()
    {
        combat.auto_attack = true;
        combat.last_sent = Some(true);
        combat.idle = IdleSwings::default();
        chat.history.push(toggle_line(toggle, true, &messages));
    }
    if live {
        for (stamp, choice) in requests {
            if Some(stamp.session_id) == world.session_id() {
                let enabled = match choice {
                    AttackChoice::Toggle => !combat.auto_attack,
                    AttackChoice::Set(enabled) => enabled,
                };
                set_attack(
                    enabled,
                    Some(stamp),
                    world,
                    &outbox,
                    &mut combat,
                    &mut chat,
                    &messages,
                    toggle,
                );
            }
        }
    }
    if live {
        for (stamp, target_id) in considerations {
            if Some(stamp.session_id) != world.session_id() {
                continue;
            }
            if let Some(target_id) = target_id {
                let _ = outbox.send(
                    world,
                    ClientCommand::Combat(stamp.on(CombatCommand::Consider {
                        own_id: player.spawn_id,
                        target_id,
                    })),
                );
            } else {
                // Each typed command gets its local answer; a selected target's
                // assessment remains the server reply's to supply.
                chat.history.push(super::chat::system_line(messages.said_or(
                    0x3307,
                    &[],
                    "Consider whom?",
                )));
            }
        }
    }
    if !live || !keys.has_keyboard() {
        return;
    }
    // The outbox shows why a request did not leave.
    if keys.pressed(Act::Consider) {
        match spawn {
            Some((target_id, _)) => {
                let _ = outbox.post(world, |stamp| {
                    ClientCommand::Combat(stamp.on(CombatCommand::Consider {
                        own_id: player.spawn_id,
                        target_id,
                    }))
                });
            }
            None => {
                if crate::generations::dialect(world.generation()).consider_whom_line {
                    // A fresh Consider press is its own local response, just
                    // like the typed command, not a repeated per-frame refusal.
                    chat.history.push(super::chat::system_line(messages.said_or(
                        13063,
                        &[],
                        "Consider whom?",
                    )));
                } else {
                    chat.refuse(messages.said(12240, &[]));
                }
            }
        }
    }
    if keys.pressed(Act::Hail) {
        let text = spawn.map_or_else(
            || "Hail".to_owned(),
            |(_, spawn)| format!("Hail, {}", display_name(&spawn.name)),
        );
        // A hail is a say, in the active window's tongue (read R49-4 (b)).
        let tongue = outbox.tongue(world);
        let _ = outbox.post(world, |stamp| {
            ClientCommand::Chat(stamp.on(ChatCommand::InAdmission {
                message: OutboundChat::Say(text),
                tongue,
            }))
        });
    }
    let bar_attack = super::hud::hotbar::requested(world, &keys, &bindings, &bar_clicks)
        == Some(super::hud::hotbar::Action::Attack);
    let pressed = keys.pressed(Act::Attack) || attack_button.iter().next().is_some() || bar_attack;
    if pressed {
        let enabled = !combat.auto_attack;
        set_attack(
            enabled,
            None,
            world,
            &outbox,
            &mut combat,
            &mut chat,
            &messages,
            toggle,
        );
    }
}

/// All manual attack actions use the same posture, self-target and outbox
/// checks. Repeating a desired state neither flips it nor repeats its packet.
#[allow(clippy::too_many_arguments)]
fn set_attack(
    enabled: bool,
    stamp: Option<crate::outbox::Stamp>,
    world: &eq_client_core::world::ClientWorld,
    outbox: &crate::outbox::Outbox,
    combat: &mut CombatState,
    chat: &mut super::chat::ChatState,
    messages: &Messages,
    toggle: eq_client_assets::ui::AttackToggle,
) {
    if enabled == combat.auto_attack {
        if enabled
            && combat.requested_in(world.session_id())
            && world.player().is_some_and(|player| {
                world
                    .posture(player.spawn_id)
                    .is_none_or(|posture| posture == PostureState::Standing)
                    && !(toggle.self_target.is_some()
                        && world.target().selected == Some(player.spawn_id))
            })
            && outbox.stamp(world).is_ok()
        {
            combat.positioning_intent = combat.positioning_intent.saturating_add(1);
        }
        return;
    }
    let Some(player) = world.player() else {
        return;
    };
    if enabled
        && let Some(posture) = world
            .posture(player.spawn_id)
            .filter(|posture| *posture != PostureState::Standing)
    {
        chat.refuse(messages.said(refusal(toggle, posture), &[]));
        return;
    }
    if enabled
        && world.target().selected == Some(player.spawn_id)
        && let Some(id) = toggle.self_target
    {
        chat.refuse(messages.said(id, &[]));
        return;
    }
    let Ok(stamp) = stamp.map_or_else(|| outbox.stamp(world), Ok) else {
        return;
    };
    if outbox
        .send(
            world,
            ClientCommand::Combat(stamp.on(CombatCommand::AutoAttack { enabled })),
        )
        .is_err()
    {
        return;
    }
    combat.auto_attack = enabled;
    if enabled {
        combat.positioning_intent = combat.positioning_intent.saturating_add(1);
    }
    combat.last_sent = Some(enabled);
    combat.idle = IdleSwings::default();
    chat.history.push(toggle_line(toggle, enabled, messages));
}

/// While auto attack is on with no one to swing at, says the installed
/// client's line each time a hand's swing comes due, as its program does,
/// and leaves auto attack on: with no target, or with the player as their
/// own. A swing at another target is the server's to answer; the lines the
/// program says for one out of reach, out of sight or not faced are unread
/// (recording checklist 6.357).
pub(super) fn idle_swings(
    time: Res<Time>,
    online: Res<super::online::OnlineState>,
    settings: Res<crate::ViewerSettings>,
    messages: Res<Messages>,
    mut combat: ResMut<CombatState>,
    mut chat: ResMut<super::chat::ChatState>,
) {
    let world = online.world();
    let idle = settings.0.installed_client.attack_toggle().idle;
    let line = idle
        .zip(world.player())
        .and_then(|(idle, player)| match world.target().selected {
            None => Some((idle, idle.no_target)),
            Some(id) if id == player.spawn_id => Some((idle, idle.self_target)),
            Some(_) => None,
        });
    let Some((idle, id)) = line.filter(|_| combat.auto_attack && world.connected()) else {
        combat.idle = IdleSwings::default();
        return;
    };
    let delays = swing_delays(world.inventory(), idle.bare_hand_tenths);
    for _ in 0..combat.idle.advance(time.delta_secs(), delays) {
        let mut said = super::chat::system_line(messages.said(id, &[]));
        said.message_type = Some(idle.line_type);
        chat.history.push(said);
    }
}

/// The installed client's refusal to turn auto attack on for a player in
/// this posture, which is not standing.
const fn refusal(toggle: eq_client_assets::ui::AttackToggle, posture: PostureState) -> u32 {
    if matches!(posture, PostureState::Frozen) {
        toggle.frozen
    } else {
        toggle.not_standing
    }
}

/// The line an installed client says as its key turns auto attack on or
/// off, in its colour.
fn toggle_line(
    toggle: eq_client_assets::ui::AttackToggle,
    enabled: bool,
    messages: &Messages,
) -> eq_client_core::chat::ChatLine {
    let id = if enabled { toggle.on } else { toggle.off };
    let mut line = super::chat::system_line(messages.said(id, &[]));
    line.message_type = Some(toggle.line_type);
    line
}

/// Colors the target name by the latest consider result.
pub(super) fn target_color(
    online: Res<super::online::OnlineState>,
    mut names: Query<&mut TextColor, With<super::target::TargetName>>,
) {
    let color = crate::theme::con(
        online
            .world()
            .target()
            .selected
            .and_then(|id| online.world().consider_color(id)),
    );
    for mut text in &mut names {
        if text.0 != color {
            text.0 = color;
        }
    }
}

/// The consider line: the target, its faction standing, and the level
/// assessment.
pub(super) fn consideration_text(
    messages: &Messages,
    name: &str,
    faction: u32,
    color: Option<ConColor>,
) -> super::chat::Said {
    use super::chat::Said;
    let standing = (1..=9)
        .contains(&faction)
        .then(|| messages.format(12211 + faction, &[]));
    // Titanium picks phrases by own level, level difference and a reply field
    // (0x49bbe8–0x49be16). Here each color has one representative summary.
    // Gray reuses green wording. See ARCHITECTURE.md for the native branches.
    let assessment = match color {
        Some(ConColor::Gray) => Some((12236, 6)),
        Some(ConColor::Green) => Some((12236, 2)),
        Some(ConColor::LightBlue) => Some((12232, 18)),
        Some(ConColor::Blue) => Some((12227, 4)),
        Some(ConColor::White) => Some((12229, 10)),
        Some(ConColor::Yellow) => Some((12231, 15)),
        Some(ConColor::Red) => Some((12225, 13)),
        None | Some(ConColor::Other(_)) => None,
    };
    let name = capitalized(name);
    match (standing, assessment) {
        (Some(standing), Some((id, kind))) => messages
            .said(12239, &[name, standing, messages.format(id, &[])])
            .typed(kind),
        (None, Some((id, kind))) => Said::own(format!(
            "{name} — faction standing unknown (code {faction}) — {}",
            messages.format(id, &[])
        ))
        .typed(kind),
        (Some(standing), None) => {
            Said::own(format!("{name} {standing} — level assessment unknown."))
        }
        (None, None) => Said::own(format!(
            "{name} — faction standing unknown (code {faction}) — level assessment unknown."
        )),
    }
}

/// Installed melee text for the participants, and for nearby Titanium bystanders.
pub(super) fn damage_text(
    messages: &Messages,
    generation: eq_client_core::GameDialect,
    own_id: u16,
    reflexive: Option<u32>,
    names: impl Fn(u16) -> String,
    damage: &Damage,
) -> Option<super::chat::Said> {
    let own_attack = damage.source_id == own_id;
    let own_defense = damage.target_id == own_id;
    let titanium = crate::generations::dialect(generation).damage_lines_read;
    if damage.kind == SPELL_DAMAGE_KIND {
        if titanium {
            return None;
        }
        return match damage.outcome {
            DamageOutcome::Hit(points) if !own_defense && damage.source_id == own_id => {
                Some(messages.said(
                    434,
                    &[capitalized(&names(damage.target_id)), points.to_string()],
                ))
            }
            _ => None,
        };
    }
    if !own_attack && !own_defense && (!titanium || damage.kind >= SPELL_DAMAGE_KIND) {
        return None;
    }
    let (base, third) = verbs(damage.kind);
    let attacker = if own_attack {
        messages.format(12185, &[])
    } else {
        capitalized(&names(damage.source_id))
    };
    let defender = if own_defense {
        // Titanium's own-source/own-target branch chooses the installed
        // reflexive word (0x4a590a-0x4a5937). Other dialects keep their
        // existing wording until their own program has been read.
        let word = if titanium && own_attack && damage.kind < SPELL_DAMAGE_KIND {
            12186
        } else {
            12187
        };
        messages.format(word, &[])
    } else if let Some(word) = reflexive {
        messages.format(word, &[])
    } else {
        names(damage.target_id)
    };
    let verb = if own_attack { base } else { third };
    let avoided = |first: u32, third: u32| {
        if own_defense {
            messages.format(first, &[messages.format(12187, &[])])
        } else {
            messages.format(third, std::slice::from_ref(&defender))
        }
    };
    let reason = match damage.outcome {
        DamageOutcome::Hit(points) => {
            let amount = messages.format(
                if points == 1 { 12161 } else { 12160 },
                &[points.to_string()],
            );
            return Some(messages.said(
                12162,
                &[attacker, messages.format(verb, &[]), defender, amount],
            ));
        }
        DamageOutcome::Miss => messages.format(if own_attack { 12156 } else { 12157 }, &[]),
        DamageOutcome::Block => avoided(12144, 12145),
        DamageOutcome::Parry => avoided(12146, 12147),
        DamageOutcome::Riposte => avoided(12148, 12149),
        DamageOutcome::Dodge => avoided(12150, 12151),
        DamageOutcome::Invulnerable => avoided(12152, 12153),
        DamageOutcome::Rune => {
            if own_defense {
                messages.format(12154, &[])
            } else {
                messages.format(12155, std::slice::from_ref(&defender))
            }
        }
        // A spell's landing and a lifetap come in spell records, which the
        // arm above takes; an unknown code has no line.
        DamageOutcome::Landed | DamageOutcome::Tapped(_) | DamageOutcome::Other(_) => return None,
    };
    Some(messages.said(
        if own_attack { 12158 } else { 12159 },
        &[attacker, messages.format(base, &[]), defender, reason],
    ))
}

/// The native main buffer for kind 231. Server numeric messages stay independent.
pub(super) fn spell_impact_text(
    line: &eq_client_core::world::SpellImpactLine,
    messages: Option<&Messages>,
) -> Option<super::chat::Said> {
    use eq_client_core::world::SpellImpactLine;
    let text = match line {
        SpellImpactLine::Other { target, text } => {
            if text.is_empty() {
                return None;
            }
            let target = display_name(target);
            format!("%T1{text}").replace("%T1", &target)
        }
        SpellImpactLine::Own {
            text,
            amount: Some(amount),
        } => messages?.formatted(
            if *amount == 1 { 12204 } else { 12203 },
            &[text.clone(), amount.to_string()],
        )?,
        SpellImpactLine::Own { text, amount: None } => {
            if text.is_empty() {
                return None;
            }
            text.clone()
        }
    };
    Some(super::chat::Said::official(capitalized(&text)))
}

/// First- and third-person verb string IDs for a Titanium skill number.
const fn verbs(skill: u8) -> (u32, u32) {
    match skill {
        0 | 2 => (12191, 12192),
        1 | 3 => (12179, 12180),
        8 => (12199, 12200),
        10 => (12201, 12202),
        26 | 30 | 38 => (12195, 12196),
        36 => (12193, 12194),
        21 | 23 | 52 => (12197, 12198),
        _ => (12183, 12184),
    }
}

#[cfg(test)]
mod spell_impact_tests;

#[cfg(test)]
mod tests;
