//! Opt-in observations at the public network callback. Successful receipts are
//! decoded events; rejected application records arrive separately as gap counts.
use eq_client_core::{
    WorldEvent,
    effects::{Effect, LEVEL_APPEARANCE_OPCODE, SPELL_EFFECT_OPCODE},
};
use eq_network::client::{Gap, GapStage, ServerProtocol};

pub(super) fn decoded(protocol: ServerProtocol, event: &WorldEvent) {
    if !crate::logins::speaks_titanium(protocol) {
        return;
    }
    let (opcode, effect) = match event {
        WorldEvent::Effect(effect @ Effect::Nimbus { .. }) => (SPELL_EFFECT_OPCODE, effect),
        WorldEvent::Effect(effect @ Effect::Particles { .. }) => (LEVEL_APPEARANCE_OPCODE, effect),
        _ => return,
    };
    tracing::debug!(target: "eq_spawn_effect", phase = "decoded", opcode, ?effect);
}

pub(super) fn gap(gap: &Gap) {
    if !crate::generations::dialect(gap.dialect).traces_effect_gaps {
        return;
    }
    if gap.stage == GapStage::Zone
        && matches!(gap.opcode, SPELL_EFFECT_OPCODE | LEVEL_APPEARANCE_OPCODE)
    {
        tracing::debug!(target: "eq_spawn_effect", phase = "network_gap", opcode = gap.opcode, count = gap.count, min_bytes = gap.min_length, max_bytes = gap.max_length, kind = %gap.kind.key());
    }
}
