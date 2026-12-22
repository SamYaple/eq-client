use super::*;
use eq_client_core::spell_tables::{Assignment, Context, Policy};

fn id(value: u16) -> SpellId {
    SpellId::new(value).unwrap()
}

fn definitions() -> Arc<Definitions> {
    let text = (1..=4)
        .map(|id| {
            let mut fields = vec!["0".to_owned(); 183];
            fields[0] = id.to_string();
            fields[1] = format!("Destination {id}");
            fields[8] = format!("Fade {id}");
            fields[14] = "2500".to_owned();
            fields[15] = if id == 4 {
                "0".to_owned()
            } else {
                (id * 10_000).to_string()
            };
            fields[19] = (id * 10).to_string();
            fields[83] = (id % 2).to_string();
            fields[144] = (id * 3).to_string();
            fields.join("^")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Definitions::parse(&text, &eq_client_assets::spells::Layout::TITANIUM).into()
}

fn provider() -> Provider {
    let mut provider = Provider::new(Binding::new(Policy::Project1999), definitions());
    fact(
        &mut provider,
        Fact::RunStarted {
            run_id: 7,
            attempt: 1,
        },
    );
    provider
}

fn fact(provider: &mut Provider, fact: Fact) {
    provider.receive(&provider.binding.envelope(fact));
}

fn table(provider: &mut Provider, stage: Stage, table: Table) {
    let event = Event::new(
        Context::new(provider.run_id.unwrap(), provider.revision + 1, stage),
        Update::Table(table),
    );
    fact(provider, Fact::Table(event));
}

fn register(provider: &mut Provider, ids: &[u16]) {
    table(
        provider,
        Stage::World,
        Table::Registration(ids.iter().copied().map(id).collect()),
    );
}

fn pending(provider: &mut Provider) {
    let run_id = provider.run_id.unwrap();
    fact(provider, Fact::ZonePending { run_id });
}

fn replay(provider: &mut Provider, zone: u64, pairs: &[(u16, u16)]) {
    table(
        provider,
        Stage::Zone { session_id: zone },
        Table::Replay(
            pairs
                .iter()
                .map(|(destination, source)| Assignment::new(id(*destination), id(*source)))
                .collect(),
        ),
    );
}

#[test]
fn network_requirement_controls_initial_readiness_and_unknown_run_failure() {
    for policy in [Policy::Installed, Policy::Project1999] {
        let binding = Binding::new(policy);
        let mut provider = Provider::new(binding, definitions());
        assert_eq!(provider.ready(), !policy.requires_server_tables());
        assert_eq!(provider.get(1).is_some(), !policy.requires_server_tables());
        let missing = binding.envelope(Fact::RunUnavailable { attempt: 1 });
        assert_eq!(provider.receive(&missing), policy.requires_server_tables());
        assert!(
            !provider.receive(&missing),
            "failure notification remains sticky"
        );
        if policy.requires_server_tables() {
            assert_eq!(
                provider.readiness(),
                &Readiness::Unavailable(Failure::RunIdentity)
            );
        } else {
            assert_eq!(provider.readiness(), &Readiness::Installed);
            assert_eq!(provider.attempt, 0);
            assert_eq!(provider.run_id, None);
        }
    }
}

#[test]
fn readiness_requires_registration_and_current_zone_replay_even_when_empty() {
    let mut provider = provider();
    assert_eq!(provider.readiness(), &Readiness::AwaitingRegistration);
    assert!(provider.get(1).is_none());
    assert_eq!(
        provider.text(1).unwrap().name.as_deref(),
        Some("Destination 1")
    );
    register(&mut provider, &[]);
    assert_eq!(provider.readiness(), &Readiness::AwaitingReplay);
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    assert_eq!(provider.readiness(), &Readiness::Ready { session_id: 11 });
    assert_eq!(provider.get(1).unwrap().mana, Some(10));
    pending(&mut provider);
    assert_eq!(provider.readiness(), &Readiness::AwaitingReplay);
    fact(
        &mut provider,
        Fact::ZoneEntered {
            run_id: 7,
            session_id: 12,
        },
    );
    assert!(!provider.ready());
    replay(&mut provider, 12, &[]);
    assert!(provider.ready());
}

#[test]
fn replay_uses_immutable_sources_in_order_and_preserves_destination_strings() {
    let mut provider = provider();
    register(&mut provider, &[1, 2, 1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(1, 2), (2, 1), (3, 1), (3, 2)]);
    assert_eq!(provider.snapshots.len(), 2);
    assert_eq!(provider.get(1).unwrap().mana, Some(20));
    assert_eq!(provider.get(2).unwrap().mana, Some(10));
    let destination = provider.get(3).unwrap();
    assert_eq!(destination.mana, Some(20));
    assert_eq!(destination.icon, Some(6));
    assert_eq!(destination.beneficial, Some(false));
    assert_eq!(destination.name.as_deref(), Some("Destination 3"));
    assert_eq!(destination.fades.as_deref(), Some("Fade 3"));
    assert_eq!(provider.base.get(3).unwrap().mana, Some(30));
    replay(&mut provider, 11, &[]);
    assert_eq!(provider.get(3).unwrap().mana, Some(20));
    replay(&mut provider, 11, &[(4, 1)]);
    assert_eq!(provider.get(3).unwrap().mana, Some(20));
}

#[test]
fn first_registration_snapshots_current_effective_values_and_never_refreshes() {
    let mut provider = provider();
    register(&mut provider, &[1, 4]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1), (1, 4)]);
    // First registration of 2 snapshots its CURRENT replayed value (10).
    // A duplicate 1 still refers to its original immutable snapshot (10).
    register(&mut provider, &[2, 1, 2]);
    replay(&mut provider, 11, &[(3, 2), (4, 1)]);
    assert_eq!(provider.get(3).unwrap().mana, Some(10));
    assert_eq!(provider.get(4).unwrap().mana, Some(10));
    assert_eq!(provider.get(1).unwrap().mana, Some(40));
}

#[test]
fn missing_suffix_rolls_back_registration_and_replay_whole_batches() {
    let mut provider = provider();
    register(&mut provider, &[1, 9]);
    assert!(provider.snapshots.is_empty());
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::SourceMissing(id(9)))
    );
    let mut provider = self::provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1), (9, 1)]);
    assert!(provider.effective.is_empty());
    assert!(provider.get(2).is_none());
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::DestinationMissing(id(9)))
    );
    let mut provider = self::provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1), (3, 4)]);
    assert!(provider.effective.is_empty());
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::SourceMissing(id(4)))
    );
}

#[test]
fn malformed_failure_is_sticky_across_later_empty_facts_and_successor_runs() {
    let mut provider = provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1)]);
    fact(
        &mut provider,
        Fact::Table(Event::new(
            Context::new(7, 3, Stage::Zone { session_id: 11 }),
            Update::Unavailable {
                kind: eq_network_game::spell_tables::Kind::Replay,
                reason: eq_network_game::spell_tables::Unavailable::Malformed(
                    eq_network_game::spell_tables::DecodeError::Length {
                        expected: 12,
                        actual: 10,
                    },
                ),
            },
        )),
    );
    register(&mut provider, &[]);
    replay(&mut provider, 11, &[]);
    fact(
        &mut provider,
        Fact::RunStarted {
            run_id: 8,
            attempt: 2,
        },
    );
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 12, &[]);
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::Network)
    );
    assert_eq!(provider.effective.get(&2).unwrap().mana, Some(10));
    assert!(provider.get(2).is_none());
}

#[test]
fn same_provider_reconnect_preserves_cache_but_requires_a_real_successor_start() {
    let mut provider = provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1)]);
    let old_start = provider.binding.envelope(Fact::RunStarted {
        run_id: 7,
        attempt: 1,
    });
    fact(
        &mut provider,
        Fact::RunStarted {
            run_id: 8,
            attempt: 2,
        },
    );
    provider.receive(&old_start);
    assert_eq!(provider.run_id, Some(8));
    assert_eq!(provider.revision, 0);
    assert_eq!(provider.snapshots.len(), 1);
    assert_eq!(provider.readiness(), &Readiness::AwaitingReplay);
    // An unannounced run cannot reset revision ordering or apply a table.
    fact(
        &mut provider,
        Fact::Table(Event::new(
            Context::new(9, 1, Stage::World),
            Update::Table(Table::Registration(vec![id(4)])),
        )),
    );
    assert_eq!(provider.run_id, Some(8));
    assert_eq!(provider.revision, 0);
    pending(&mut provider);
    replay(&mut provider, 12, &[(3, 1)]);
    assert_eq!(provider.get(3).unwrap().mana, Some(10));
    // Stale events/Connecting from the former run cannot undo current readiness.
    provider.receive(&old_start);
    fact(
        &mut provider,
        Fact::Table(Event::new(
            Context::new(7, 99, Stage::World),
            Update::Table(Table::Registration(vec![id(4)])),
        )),
    );
    assert_eq!(provider.readiness(), &Readiness::Ready { session_id: 12 });
    assert_eq!(provider.snapshots.len(), 1);
}

#[test]
fn provider_replacement_rejects_stale_connecting_and_table_envelopes() {
    let mut provider = provider();
    let base = provider.base.clone();
    let old = provider.binding;
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[(2, 1)]);
    assert_eq!(provider.get(2).unwrap().mana, Some(10));
    let sight = SightProvider::from_definitions(Binding::new(Policy::Installed), base.clone());
    assert_eq!(sight.0.lock().unwrap().get(2).unwrap().mana, Some(20));
    let replacement = Binding::new(Policy::Project1999);
    provider.bind(replacement);
    assert!(Arc::ptr_eq(&provider.base, &base));
    provider.receive(&old.envelope(Fact::RunStarted {
        run_id: 99,
        attempt: 99,
    }));
    provider.receive(&old.envelope(Fact::Table(Event::new(
        Context::new(7, 3, Stage::World),
        Update::Table(Table::Registration(vec![id(1)])),
    ))));
    assert!(provider.run_id.is_none());
    assert!(provider.snapshots.is_empty());
    assert!(provider.effective.is_empty());
    assert_eq!(provider.readiness(), &Readiness::AwaitingRegistration);
    fact(
        &mut provider,
        Fact::RunStarted {
            run_id: 8,
            attempt: 1,
        },
    );
    register(&mut provider, &[]);
    pending(&mut provider);
    replay(&mut provider, 12, &[]);
    assert_eq!(provider.get(2).unwrap().mana, Some(20));
    provider.bind(Binding::new(Policy::Installed));
    provider.receive(&replacement.envelope(Fact::RunStarted {
        run_id: 8,
        attempt: 2,
    }));
    assert_eq!(provider.readiness(), &Readiness::Installed);
    assert_eq!(provider.get(2).unwrap().mana, Some(20));
}

#[test]
fn ordering_and_zone_freshness_cannot_be_reset_by_table_context() {
    let mut provider = provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    // A duplicate is ignored, while a missing revision makes readiness unavailable.
    fact(
        &mut provider,
        Fact::Table(Event::new(
            Context::new(7, 2, Stage::World),
            Update::Table(Table::Registration(vec![id(2)])),
        )),
    );
    assert_eq!(provider.snapshots.len(), 1);
    fact(
        &mut provider,
        Fact::Table(Event::new(
            Context::new(7, 4, Stage::World),
            Update::Table(Table::Registration(vec![id(2)])),
        )),
    );
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::Order)
    );
    let mut provider = self::provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::Stage)
    );
}

#[test]
fn replay_before_any_registration_is_unavailable_even_if_it_is_empty() {
    let mut provider = provider();
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::RegistrationMissing)
    );
}

#[test]
fn unknown_run_identity_withdraws_ready_mechanics_without_clearing_snapshots() {
    let mut provider = provider();
    register(&mut provider, &[1]);
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    let binding = provider.binding;
    let missing = binding.envelope(Fact::RunUnavailable { attempt: 2 });
    assert!(provider.receive(&missing));
    assert!(!provider.receive(&missing));
    assert_eq!(provider.run_id, None);
    assert_eq!(provider.snapshots.len(), 1);
    assert_eq!(provider.get(1), None);
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::RunIdentity)
    );
    fact(
        &mut provider,
        Fact::RunStarted {
            run_id: 8,
            attempt: 3,
        },
    );
    assert_eq!(
        provider.readiness(),
        &Readiness::Unavailable(Failure::RunIdentity)
    );
}

#[test]
fn a_knight_special_waits_the_installed_recast() {
    use eq_client_core::vision::SightCatalog;
    let sight = SightProvider::from_definitions(Binding::new(Policy::Installed), definitions());
    assert_eq!(sight.recast(3), Some(std::time::Duration::from_secs(30)));
    // A recast of 0 and a spell the file lacks give none.
    assert_eq!(sight.recast(4), None);
    assert_eq!(sight.recast(99), None);
    // Before a P99 replay is ready, the installed file's recast still holds.
    let waiting = SightProvider::from_definitions(Binding::new(Policy::Project1999), definitions());
    assert_eq!(waiting.recast(1), Some(std::time::Duration::from_secs(10)));
}

#[test]
fn an_effect_total_counts_every_buff_as_the_programs_cache_does() {
    use eq_client_core::{
        Buff, SpellEffect,
        vision::{Application, SightCatalog},
    };
    // Spell 1 lasts 50 ticks and gives SPA 0xe7 twice (5, and 2 per
    // level) and SPA 0xc3 once; spell 2 gives SPA 0xe7 at once.
    let text = (1..=2)
        .map(|id| {
            let mut fields = vec!["0".to_owned(); 183];
            fields[0] = id.to_string();
            fields[16] = if id == 1 { "4" } else { "0" }.to_owned();
            for slot in 0..12 {
                fields[86 + slot] = "254".to_owned();
            }
            fields[86] = "231".to_owned();
            fields[20] = "5".to_owned();
            if id == 1 {
                fields[87] = "231".to_owned();
                fields[21] = "0".to_owned();
                fields[71] = "2".to_owned();
                fields[88] = "195".to_owned();
                fields[22] = "40".to_owned();
            }
            fields.join("^")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let definitions = Definitions::parse(&text, &eq_client_assets::spells::Layout::TITANIUM).into();
    let sight = SightProvider::from_definitions(Binding::new(Policy::Installed), definitions);
    let buff = |spell_id, effect_type, bard_modifier| Buff {
        spell_id,
        caster_level: 10,
        effect_type,
        bard_modifier,
        duration_ticks: 10,
        counters: 0,
        caster_id: 0,
    };
    let landing = |spell_id| SpellEffect {
        target_id: 7,
        caster_id: 7,
        caster_level: 10,
        // Left out: it counts only for a Bard, which this can't tell.
        instrument_modifier: 21,
        spell_id,
        spell_level: 1,
        effect_flag: 4,
        push: None,
    };
    let total = |buffs: &[Buff], landings: &[SpellEffect], spa| {
        let carried: Vec<_> = buffs
            .iter()
            .map(Application::Record)
            .chain(landings.iter().map(Application::Landing))
            .collect();
        sight.effect_total(&carried, spa)
    };
    assert_eq!(total(&[], &[], 0xe7), 0);
    assert_eq!(total(&[buff(1, 2, 10)], &[], 0xe7), 25);
    assert_eq!(total(&[], &[landing(1)], 0xe7), 25);
    assert_eq!(total(&[], &[landing(1)], 0x125), 0);
    // A landing of a spell that doesn't last adds nothing; a slot does.
    assert_eq!(total(&[], &[landing(2)], 0xe7), 0);
    assert_eq!(total(&[buff(2, 2, 10)], &[], 0xe7), 5);
    // A spell nobody knows adds nothing to the rest.
    assert_eq!(total(&[buff(99, 2, 10), buff(2, 2, 10)], &[], 0xe7), 5);
    // Two copies add up, except in the stun resist, which keeps the best.
    let twice = [buff(1, 2, 10), buff(1, 2, 10)];
    assert_eq!(total(&twice, &[], 0xe7), 50);
    assert_eq!(total(&twice, &[], 0xc3), 40);
    // A record of type 4 takes a sum away, and an instrument scales both.
    assert_eq!(total(&[buff(2, 4, 10)], &[], 0xe7), -5);
    assert_eq!(total(&[buff(1, 4, 20)], &[], 0xc3), 80);
}

#[test]
fn missing_buff_presentation_requires_a_ready_effective_provider() {
    let mut provider = provider();
    assert!(!provider.missing_buff_definition(71));
    register(&mut provider, &[]);
    assert!(!provider.missing_buff_definition(71));
    pending(&mut provider);
    replay(&mut provider, 11, &[]);
    assert!(provider.missing_buff_definition(71));
    assert!(!provider.missing_buff_definition(1));
    register(&mut provider, &[2]);
    replay(&mut provider, 11, &[(1, 2)]);
    assert!(!provider.missing_buff_definition(1));
    assert_eq!(provider.get(1).unwrap().icon, Some(6));
    assert_eq!(provider.get(1).unwrap().beneficial, Some(false));
    assert!(provider.get(71).is_none(), "display adds no definition");
    pending(&mut provider);
    assert!(!provider.missing_buff_definition(71));
    replay(&mut provider, 12, &[]);
    assert!(provider.missing_buff_definition(71));
    fact(&mut provider, Fact::RunUnavailable { attempt: 2 });
    assert!(!provider.missing_buff_definition(71));
}

#[test]
fn missing_buff_presentation_does_not_certify_empty_or_skipped_indexes() {
    for text in ["", "42^Known\nbad^Skipped"] {
        let definitions = Definitions::parse(text, &eq_client_assets::spells::Layout::TITANIUM);
        for policy in [Policy::Installed, Policy::Project1999] {
            let mut provider = Provider::new(Binding::new(policy), definitions.clone().into());
            if policy.requires_server_tables() {
                fact(
                    &mut provider,
                    Fact::RunStarted {
                        run_id: 7,
                        attempt: 1,
                    },
                );
                register(&mut provider, &[]);
                pending(&mut provider);
                replay(&mut provider, 11, &[]);
            }
            assert!(provider.ready());
            assert!(!provider.missing_buff_definition(71));
            assert!(provider.get(71).is_none());
        }
    }
    let definitions = Definitions::parse("71^Partial", &eq_client_assets::spells::Layout::TITANIUM);
    let provider = Provider::new(Binding::new(Policy::Installed), definitions.into());
    assert!(!provider.missing_buff_definition(71));
    assert_eq!(provider.get(71).unwrap().beneficial, None);
}
