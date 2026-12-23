//! Preserve the typed parts of a notice while they still exist, before
//! formatting can merge names, numbers and links into a single sentence.
use eq_client_core::{
    chat::{NPC_EMOTE, NPC_SAY, NPC_SHOUT, RichText},
    combat::DamageOutcome,
    world::{ChannelLine, Notice, Party, SpellImpactFilter, SpellImpactLine},
};
use serde_json::{Value, json};

pub(super) fn category(notice: &Notice) -> Option<&'static str> {
    use Notice as N;
    Some(match notice {
        N::ServerString { id, .. } => return string_category(*id),
        N::Channel(ChannelLine::Message { .. }) => "channels",
        N::Damage {
            damage,
            own_id,
            own_pet,
            ..
        } => {
            if damage.source_id == *own_id || damage.target_id == *own_id {
                "combat"
            } else if *own_pet {
                "pet_combat"
            } else {
                "nearby_combat"
            }
        }
        N::OtherHazard { .. } => "nearby_combat",
        N::Stun(_) | N::EnvironmentalDamage { .. } | N::CombatRefused(_) => "combat",
        N::Slain { .. } => "deaths",
        N::SpellImpact {
            line: SpellImpactLine::Own { .. },
            ..
        }
        | N::SpellImpact {
            filter: SpellImpactFilter::Own | SpellImpactFilter::OwnBard,
            ..
        }
        | N::SongStopped { .. }
        | N::SongStopUnconfirmed { .. }
        | N::CastRefused { .. }
        | N::CastInterrupted { .. }
        | N::BuffCancellation(_) => "casting",
        N::OtherCastBegan(_) | N::OtherCastInterrupted { .. } | N::SpellImpact { .. } => {
            "other_casting"
        }
        N::SkillUp { .. }
        | N::LanguageSkillUp { .. }
        | N::LanguagePracticed { .. }
        | N::SkillPracticed { .. } => "skills",
        N::LootCoins(_) | N::LootRefused(_) | N::ItemRefused => "loot",
        N::MerchantSold { .. }
        | N::TradeItemOffered { .. }
        | N::TradeRefused(_)
        | N::ShopRefused
        | N::GiveRefused(_) => "trade",
        N::QuestReward { .. } | N::Reward(_) => "rewards",
        N::Roll(_) => "rolls",
        _ => return None,
    })
}

fn message(text: &RichText) -> Value {
    let mut result = json!({"text": text.text});
    if !text.item_links.is_empty() {
        result["item_links"] = json!(text.item_links);
    }
    result
}

// The substitution slots in eqstr_us.txt are the data source. Never split
// an English sentence, or infer an item ID from a name or adjacent link.
fn string_category(id: u32) -> Option<&'static str> {
    Some(match id {
        NPC_SAY | NPC_SHOUT | NPC_EMOTE => "npc",
        466 | 467 => "loot",
        469..=472 => "faction",
        419 | 9068 => "healing",
        434 | 9072 | 9073 | 12481 => "combat",
        12107 | 12108 | 12113..=12115 => "deaths",
        12205 => "casting",
        12206 => "other_casting",
        _ => return None,
    })
}

fn formatted(id: u32, arguments: &[RichText]) -> Value {
    let mut row = match (id, arguments) {
        (NPC_SAY | NPC_SHOUT | NPC_EMOTE, [speaker, words, ..]) => {
            let event = match id {
                NPC_SAY => "npc_say",
                NPC_SHOUT => "npc_shout",
                _ => "npc_emote",
            };
            json!({"event": event, "sender": speaker.text, "speech": message(words)})
        }
        (466, [who, item, ..]) => loot(Some(&who.text), item),
        (467, [item, ..]) => loot(None, item),
        (469..=472, [faction, ..]) => {
            let change = match id {
                469 => "at_minimum",
                470 => "decreased",
                471 => "at_maximum",
                _ => "increased",
            };
            json!({"event": "faction", "faction": faction.text, "change": change})
        }
        (419, [healer, amount, ..]) => {
            json!({"event": "heal", "healer": healer.text, "self_target": true, "amount": number(amount)})
        }
        (9068, [target, amount, ..]) => {
            json!({"event": "heal", "self_heal_source": true, "target": target.text, "amount": number(amount)})
        }
        (434, [target, amount, ..]) => {
            json!({"event": "non_melee_damage", "target": target.text, "amount": number(amount)})
        }
        (9072, [target, amount, spell, ..]) => {
            json!({"event": "spell_damage", "target": target.text, "amount": number(amount), "spell": spell.text})
        }
        (9073, [attacker, target, amount, ..]) => {
            json!({"event": "non_melee_damage", "attacker": attacker.text, "target": target.text, "amount": number(amount)})
        }
        (12481, [amount, ..]) => {
            json!({"event": "non_melee_damage", "self_target": true, "amount": number(amount)})
        }
        (12107, [killer, ..]) => death(&Party::Player, &Party::Named(killer.text.clone())),
        (12108, _) => death(&Party::Player, &Party::Unseen),
        (12113, [victim, ..]) => death(&Party::Named(victim.text.clone()), &Party::Player),
        (12114, [victim, killer, ..]) => death(
            &Party::Named(victim.text.clone()),
            &Party::Named(killer.text.clone()),
        ),
        (12115, [victim, ..]) => death(&Party::Named(victim.text.clone()), &Party::Unseen),
        (12205, [spell, ..]) => {
            json!({"event": "cast_begin", "self_cast": true, "spell": spell.text})
        }
        (12206, [caster, ..]) => json!({"event": "cast_begin", "caster": caster.text}),
        _ => json!({"event": "server_string"}),
    };
    row["string_id"] = id.into();
    row["arguments"] = Value::Array(arguments.iter().map(message).collect());
    row
}

fn number(argument: &RichText) -> Option<u32> {
    argument.text.parse().ok()
}

fn loot(looter: Option<&str>, item: &RichText) -> Value {
    let mut row = json!({"event": "loot_item", "looter": looter, "self_loot": looter.is_none(), "item_name": item.text});
    if let [link] = item.item_links.as_slice()
        && link.text == item.text
        && link.text_start == 0
        && link.text_end == item.text.len()
        && !matches!(link.item_id, 0 | 0xfffff)
    {
        row["item_id"] = link.item_id.into();
    }
    row
}

fn death(victim: &Party, killer: &Party) -> Value {
    json!({"event": "death", "victim": party(victim), "killer": party(killer)})
}

fn party(who: &Party) -> Value {
    match who {
        Party::Player => json!({"player": true}),
        Party::Named(name) => json!({"name": name}),
        Party::Unseen => Value::Null,
    }
}

fn outcome(damage: DamageOutcome) -> Value {
    use DamageOutcome as D;
    match damage {
        D::Hit(amount) => json!({"outcome": "hit", "amount": amount}),
        D::Tapped(amount) => json!({"outcome": "tapped", "amount": amount}),
        D::Other(code) => json!({"outcome": "other", "code": code}),
        D::Miss => json!({"outcome": "miss"}),
        D::Block => json!({"outcome": "block"}),
        D::Parry => json!({"outcome": "parry"}),
        D::Riposte => json!({"outcome": "riposte"}),
        D::Dodge => json!({"outcome": "dodge"}),
        D::Invulnerable => json!({"outcome": "invulnerable"}),
        D::Rune => json!({"outcome": "rune"}),
        D::Landed => json!({"outcome": "landed"}),
    }
}

fn coins(amount: eq_client_core::Coins) -> Value {
    json!({"platinum": amount.platinum, "gold": amount.gold, "silver": amount.silver, "copper": amount.copper})
}

pub(super) fn fields(notice: &Notice) -> Value {
    use Notice as N;
    match notice {
        N::ServerString { id, arguments, .. } => formatted(*id, arguments),
        N::ProgramLine {
            string_id,
            arguments,
            ..
        } => json!({"event": "program_line",
            "string_id": string_id, "arguments": arguments.iter().map(|text| json!({"text": text})).collect::<Vec<_>>() }),
        N::Channel(ChannelLine::Message {
            channel,
            slot,
            sender,
            text,
        }) => {
            let mut row = message(text);
            row["event"] = "channel_message".into();
            row["chat_channel"] = channel.as_str().into();
            row["slot"] = json!(slot);
            row["sender"] = sender.as_str().into();
            row
        }
        N::Damage {
            damage,
            source,
            target,
            own_id,
            own_pet,
            ..
        } => {
            let mut row = outcome(damage.outcome);
            row["event"] = "damage".into();
            row["attacker"] = json!(source);
            row["target"] = json!(target);
            row["source_id"] = damage.source_id.into();
            row["target_id"] = damage.target_id.into();
            row["own_id"] = (*own_id).into();
            row["own_pet"] = (*own_pet).into();
            row["damage_kind"] = damage.kind.into();
            row["spell_id"] = json!(damage.spell_id);
            row
        }
        N::Slain { victim, killer } => death(victim, killer),
        N::OtherHazard { kind, target, .. } => {
            json!({"event": "hazard", "target": target, "kind": kind})
        }
        N::EnvironmentalDamage { reported, .. } => {
            json!({"event": "environmental_damage", "reported": reported})
        }
        _ => other_fields(notice),
    }
}

fn other_fields(notice: &Notice) -> Value {
    use Notice as N;
    match notice {
        N::OtherCastBegan(begin) => {
            json!({"event": "cast_begin", "caster": begin.caster, "spell": begin.gm_spell})
        }
        N::OtherCastInterrupted {
            caster, string_id, ..
        } => json!({"event": "cast_interrupt", "caster": caster, "string_id": string_id}),
        N::CastInterrupted { string_id, .. } => {
            json!({"event": "cast_interrupt", "string_id": string_id})
        }
        N::CastRefused {
            spell_id,
            string_id,
            ..
        } => json!({"event": "cast_refused", "spell_id": spell_id, "string_id": string_id}),
        N::SongStopped {
            spell_id,
            string_id,
        } => json!({"event": "song_stop", "spell_id": spell_id, "string_id": string_id}),
        N::SpellImpact { line, .. } => match line {
            SpellImpactLine::Other { target, .. } => {
                json!({"event": "spell_impact", "target": target})
            }
            SpellImpactLine::Own { amount, .. } => {
                json!({"event": "spell_impact", "self_target": true, "amount": amount})
            }
        },
        N::SkillUp { skill, value } => {
            json!({"event": "skill_up", "skill_id": skill, "value": value})
        }
        N::LanguageSkillUp {
            language, value, ..
        } => json!({"event": "language_skill_up", "language": language, "value": value}),
        N::LootCoins(amount) => json!({"event": "loot_coins", "coins": coins(*amount)}),
        N::QuestReward {
            coins: amount,
            giver,
        } => json!({"event": "quest_reward", "giver": giver, "coins": coins(*amount)}),
        N::Reward(amount) => json!({"event": "reward", "coins": coins(*amount)}),
        N::MerchantSold {
            merchant,
            item,
            price,
            ..
        } => {
            json!({"event": "merchant_sale", "merchant": merchant, "item_name": item, "quoted_price": price})
        }
        N::TradeItemOffered { partner, item } => {
            json!({"event": "trade_offer", "partner": partner, "item_name": item})
        }
        N::ManualMealSubmitted { name, .. } => {
            json!({"event": "meal_submitted", "item_name": name})
        }
        N::Roll(roll) => {
            json!({"event": "roll", "roller": roll.name, "low": roll.low, "high": roll.high, "result": roll.result})
        }
        _ => json!({}),
    }
}
