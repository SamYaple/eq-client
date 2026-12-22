use super::*;

const PLAYING: EntryFacts = EntryFacts {
    unconscious: false,
    online: true,
    connected: true,
    dead: false,
    arrival_held: false,
    on_pad: false,
};

const QUIET: AutorunFacts = AutorunFacts {
    focused: true,
    toggled: false,
    stepped: false,
    posture_changed: false,
    may_latch: true,
};

const AT_THE_KEYS: KeysFacts = KeysFacts {
    native: true,
    script_walk: false,
    automatic: true,
    detached: false,
    stunned: false,
    granted: true,
};

const UPRIGHT: PostureFacts = PostureFacts {
    posture: Some(PostureState::Standing),
    seen: Some(PostureState::Standing),
    changes: 3,
    seen_changes: 3,
    holds_lying_still: true,
    moves_ducked: true,
};

const BY_HAND: SteeringFacts = SteeringFacts {
    focused: true,
    lying: false,
    first_person: false,
    script_faces: false,
    script_guides: false,
    script_turns: false,
    look_held: false,
    following: false,
    aim_interrupted: false,
    seated: false,
};

const LOOKING: MouseHeadingFacts = MouseHeadingFacts {
    snapshots: true,
    allowed: true,
    aim: Some(100.0),
    kept: None,
    player: Some(40.0),
};

#[test]
fn the_keys_are_the_players_or_a_scripts_walk() {
    assert_eq!(
        keys(AT_THE_KEYS),
        Keys {
            focused: true,
            melee: true
        }
    );
    let typing_while_a_script_walks = KeysFacts {
        native: false,
        script_walk: true,
        automatic: false,
        ..AT_THE_KEYS
    };
    assert_eq!(
        keys(typing_while_a_script_walks),
        Keys {
            focused: true,
            melee: false
        }
    );
}

#[test]
fn melee_positioning_runs_in_an_unfocused_window() {
    let unfocused = KeysFacts {
        native: false,
        ..AT_THE_KEYS
    };
    assert_eq!(
        keys(unfocused),
        Keys {
            focused: false,
            melee: true
        }
    );
}

#[test]
fn a_detached_camera_a_stun_or_no_ground_speed_takes_the_keys_from_everyone() {
    for facts in [
        KeysFacts {
            detached: true,
            ..AT_THE_KEYS
        },
        KeysFacts {
            stunned: true,
            ..AT_THE_KEYS
        },
        KeysFacts {
            granted: false,
            ..AT_THE_KEYS
        },
    ] {
        let all = KeysFacts {
            script_walk: true,
            ..facts
        };
        assert_eq!(
            keys(all),
            Keys {
                focused: false,
                melee: false
            }
        );
    }
}

#[test]
fn a_standing_or_unknown_posture_stands_and_keeps_the_latch() {
    for posture in [Some(PostureState::Standing), None] {
        let known = posture.is_some();
        let verdict = super::posture(PostureFacts {
            posture,
            seen: posture,
            ..UPRIGHT
        });
        assert_eq!(
            verdict,
            Posture {
                standing: true,
                lying: false,
                ducked: false,
                changed: false,
                may_latch: true
            },
            "known: {known}"
        );
    }
}

#[test]
fn a_bandage_holds_input_without_latching_autorun_or_claiming_a_loot_kneel() {
    let pose = |stance| {
        super::posture(PostureFacts {
            posture: Some(stance),
            ..UPRIGHT
        })
    };
    let kneeling = pose(PostureState::Bandaging);
    assert!(kneeling.lying && !kneeling.may_latch && !kneeling.standing);
    assert!(!pose(PostureState::Looting).lying);
    assert!(pose(PostureState::Standing).may_latch);
}

#[test]
fn lying_holds_still_only_where_the_program_holds_a_lying_player() {
    let lying = PostureFacts {
        posture: Some(PostureState::Lying),
        seen: Some(PostureState::Lying),
        ..UPRIGHT
    };
    let held = super::posture(lying);
    assert!(held.lying && held.may_latch && !held.standing);
    let free = super::posture(PostureFacts {
        holds_lying_still: false,
        ..lying
    });
    assert!(!free.lying && !free.may_latch && !free.standing);
}

#[test]
fn ducking_keeps_the_latch_only_where_the_program_moves_ducked() {
    let ducking = PostureFacts {
        posture: Some(PostureState::Ducking),
        seen: Some(PostureState::Ducking),
        ..UPRIGHT
    };
    let moved = super::posture(ducking);
    assert!(moved.ducked && moved.may_latch);
    let held = super::posture(PostureFacts {
        moves_ducked: false,
        ..ducking
    });
    assert!(!held.ducked && !held.may_latch);
    assert!(!super::posture(ducking).standing);
}

#[test]
fn sitting_neither_stands_nor_keeps_the_latch() {
    let verdict = super::posture(PostureFacts {
        posture: Some(PostureState::Sitting),
        seen: Some(PostureState::Sitting),
        ..UPRIGHT
    });
    assert_eq!(
        verdict,
        Posture {
            standing: false,
            lying: false,
            ducked: false,
            changed: false,
            may_latch: false
        }
    );
}

#[test]
fn a_counted_change_or_a_posture_lost_is_a_change() {
    // A sit and a stand between two frames leave the posture as it was.
    assert!(
        super::posture(PostureFacts {
            changes: 5,
            ..UPRIGHT
        })
        .changed
    );
    assert!(
        super::posture(PostureFacts {
            posture: None,
            ..UPRIGHT
        })
        .changed
    );
    // A posture first learned without a counted change is the one the
    // player entered with.
    assert!(
        !super::posture(PostureFacts {
            seen: None,
            ..UPRIGHT
        })
        .changed
    );
}

#[test]
fn the_mouse_steers_a_focused_player_nothing_else_steers() {
    assert_eq!(
        steering(BY_HAND),
        Steering {
            script_facing: false,
            script_guidance: false,
            script_turn: false,
            mouse: true
        }
    );
    for facts in [
        SteeringFacts {
            focused: false,
            ..BY_HAND
        },
        SteeringFacts {
            following: true,
            ..BY_HAND
        },
        SteeringFacts {
            aim_interrupted: true,
            ..BY_HAND
        },
    ] {
        assert!(!steering(facts).mouse);
    }
}

#[test]
fn a_scripts_facing_or_turn_keys_take_the_heading_from_the_mouse() {
    let facing = steering(SteeringFacts {
        script_faces: true,
        ..BY_HAND
    });
    assert!(facing.script_facing && !facing.mouse);
    let turning = steering(SteeringFacts {
        script_turns: true,
        ..BY_HAND
    });
    assert!(turning.script_turn && !turning.mouse);
    // The turn keys are a script's own even while the keys are not the
    // player's; its facing is not.
    let unfocused = steering(SteeringFacts {
        focused: false,
        script_faces: true,
        script_turns: true,
        ..BY_HAND
    });
    assert!(unfocused.script_turn && !unfocused.script_facing);
}

#[test]
fn a_held_look_takes_guidance_unless_the_script_also_faces() {
    let guided = SteeringFacts {
        script_guides: true,
        ..BY_HAND
    };
    assert!(steering(guided).script_guidance);
    let looking = SteeringFacts {
        look_held: true,
        ..guided
    };
    assert!(!steering(looking).script_guidance);
    assert!(
        steering(SteeringFacts {
            script_faces: true,
            ..looking
        })
        .script_guidance
    );
    assert!(
        !steering(SteeringFacts {
            focused: false,
            ..guided
        })
        .script_guidance
    );
}

#[test]
fn a_seated_player_is_turned_by_an_outright_facing_alone() {
    assert!(super::seat_holds_facing(true));
    assert!(!super::seat_holds_facing(false));
    // Neither the mouse nor a script's turn keys or guidance turn them.
    let seated = SteeringFacts {
        seated: true,
        script_guides: true,
        script_turns: true,
        ..BY_HAND
    };
    assert_eq!(
        steering(seated),
        Steering {
            script_facing: false,
            script_guidance: false,
            script_turn: false,
            mouse: false
        }
    );
    // A facing written outright still lands.
    assert!(
        steering(SteeringFacts {
            script_faces: true,
            ..seated
        })
        .script_facing
    );
}

#[test]
fn a_lying_player_is_turned_by_no_script_and_by_the_mouse_in_chase_views_only() {
    let lying = SteeringFacts {
        lying: true,
        script_faces: true,
        script_guides: true,
        script_turns: true,
        ..BY_HAND
    };
    assert_eq!(
        steering(lying),
        Steering {
            script_facing: false,
            script_guidance: false,
            script_turn: false,
            mouse: true
        }
    );
    assert!(
        !steering(SteeringFacts {
            first_person: true,
            ..lying
        })
        .mouse
    );
}

#[test]
fn an_arc_is_the_shortest_signed_turn() {
    assert!((arc(10.0, 30.0) - 20.0).abs() < f32::EPSILON);
    assert!((arc(30.0, 10.0) + 20.0).abs() < f32::EPSILON);
    assert!((arc(500.0, 10.0) - 22.0).abs() < f32::EPSILON);
    assert!((arc(10.0, 500.0) + 22.0).abs() < f32::EPSILON);
    assert!((arc(0.0, 256.0) + 256.0).abs() < f32::EPSILON);
}

#[test]
fn acquiring_a_look_turns_the_player_to_the_camera() {
    assert_eq!(mouse_heading(LOOKING), Some(100.0));
    // The kept heading, not the player's, is the baseline once there is one.
    assert_eq!(
        mouse_heading(MouseHeadingFacts {
            kept: Some(70.0),
            ..LOOKING
        }),
        Some(100.0)
    );
}

#[test]
fn an_aligned_view_keeps_the_exact_prior_heading() {
    let near = 100.0 + 256.0 * f32::EPSILON;
    assert_eq!(
        mouse_heading(MouseHeadingFacts {
            aim: Some(near),
            kept: Some(100.0),
            ..LOOKING
        }),
        Some(100.0)
    );
    assert_eq!(
        mouse_heading(MouseHeadingFacts {
            aim: Some(near),
            kept: None,
            player: Some(100.0),
            ..LOOKING
        }),
        Some(100.0)
    );
}

#[test]
fn the_kept_heading_stays_without_an_aim_and_goes_when_the_mouse_may_not_turn() {
    let kept = MouseHeadingFacts {
        aim: None,
        kept: Some(70.0),
        ..LOOKING
    };
    assert_eq!(mouse_heading(kept), Some(70.0));
    for facts in [
        MouseHeadingFacts {
            snapshots: false,
            ..kept
        },
        MouseHeadingFacts {
            allowed: false,
            ..kept
        },
        MouseHeadingFacts {
            allowed: false,
            ..LOOKING
        },
    ] {
        assert_eq!(mouse_heading(facts), None);
    }
}

#[test]
fn the_mouse_turn_adds_up_within_its_limit_and_clears_without_a_yaw() {
    let quarter = std::f32::consts::FRAC_PI_2;
    assert!((mouse_turn(0.0, Some(quarter), 200.0) - 128.0).abs() < 1e-3);
    assert!((mouse_turn(100.0, Some(quarter), 200.0) - 200.0).abs() < f32::EPSILON);
    assert!((mouse_turn(-100.0, Some(-quarter), 200.0) + 200.0).abs() < f32::EPSILON);
    assert!(mouse_turn(150.0, None, 200.0).abs() < f32::EPSILON);
}

#[test]
fn a_connected_living_player_off_a_pad_moves() {
    assert_eq!(entry(PLAYING), Entry::Open);
}

#[test]
fn unconsciousness_comes_before_every_other_gate() {
    for facts in [
        EntryFacts {
            unconscious: true,
            ..PLAYING
        },
        EntryFacts {
            unconscious: true,
            online: false,
            connected: false,
            dead: true,
            arrival_held: true,
            on_pad: true,
        },
    ] {
        assert_eq!(entry(facts), Entry::Unconscious);
    }
}

#[test]
fn each_missing_world_fact_withdraws_movement_even_on_a_pad() {
    for facts in [
        EntryFacts {
            online: false,
            ..PLAYING
        },
        EntryFacts {
            connected: false,
            ..PLAYING
        },
        EntryFacts {
            dead: true,
            ..PLAYING
        },
        EntryFacts {
            arrival_held: true,
            ..PLAYING
        },
    ] {
        assert_eq!(entry(facts), Entry::Withdrawn);
        assert_eq!(
            entry(EntryFacts {
                on_pad: true,
                ..facts
            }),
            Entry::Withdrawn
        );
    }
}

#[test]
fn a_pad_owns_the_frame_of_a_playing_character() {
    assert_eq!(
        entry(EntryFacts {
            on_pad: true,
            ..PLAYING
        }),
        Entry::Pad
    );
}

#[test]
fn the_key_toggles_the_latch_only_while_the_keys_are_the_players() {
    let pressed = AutorunFacts {
        toggled: true,
        ..QUIET
    };
    assert!(autorun(false, pressed));
    assert!(!autorun(true, pressed));
    let unfocused = AutorunFacts {
        focused: false,
        ..pressed
    };
    assert!(!autorun(false, unfocused));
    assert!(autorun(true, unfocused));
}

#[test]
fn forward_back_or_a_posture_change_clears_the_latch() {
    for facts in [
        AutorunFacts {
            stepped: true,
            ..QUIET
        },
        AutorunFacts {
            posture_changed: true,
            ..QUIET
        },
    ] {
        assert!(!autorun(true, facts));
    }
    assert!(autorun(true, QUIET));
    assert!(!autorun(false, QUIET));
}

#[test]
fn the_key_wins_over_a_step_or_a_posture_change_in_its_frame() {
    let facts = AutorunFacts {
        toggled: true,
        stepped: true,
        posture_changed: true,
        ..QUIET
    };
    assert!(autorun(false, facts));
    assert!(!autorun(true, facts));
}

#[test]
fn a_posture_that_cannot_keep_the_latch_drops_it_the_same_frame() {
    let sitting = AutorunFacts {
        may_latch: false,
        ..QUIET
    };
    assert!(!autorun(true, sitting));
    assert!(!autorun(
        false,
        AutorunFacts {
            toggled: true,
            ..sitting
        }
    ));
}

const WET: WaterFacts = WaterFacts {
    read: true,
    flying: false,
    offered: true,
    focused: true,
    stunned: false,
};

#[test]
fn a_flier_or_an_unread_or_unoffered_water_does_not_swim() {
    assert_eq!(
        water(WET),
        Water {
            enabled: true,
            keeps_shoreline: true
        }
    );
    for facts in [
        WaterFacts { read: false, ..WET },
        WaterFacts {
            flying: true,
            ..WET
        },
        WaterFacts {
            offered: false,
            ..WET
        },
    ] {
        assert_eq!(
            water(facts),
            Water {
                enabled: false,
                keeps_shoreline: false
            },
            "{facts:?}"
        );
    }
}

#[test]
fn a_wade_starts_over_without_the_keys_or_under_a_stun() {
    for facts in [
        WaterFacts {
            focused: false,
            ..WET
        },
        WaterFacts {
            stunned: true,
            ..WET
        },
    ] {
        assert_eq!(
            water(facts),
            Water {
                enabled: true,
                keeps_shoreline: false
            },
            "{facts:?}"
        );
    }
}

#[test]
fn a_follow_or_a_route_is_not_the_players_own_move_unless_already_in_lava() {
    assert!(own_moves(false, false, false));
    assert!(!own_moves(false, true, false));
    assert!(!own_moves(false, false, true));
    assert!(own_moves(true, true, true));
}

const LEAP: JumpFacts = JumpFacts {
    focused: true,
    pressed: true,
    flying: false,
    swimming: false,
    shoreline: false,
    stunned: false,
    lying: false,
    posture: Some(PostureState::Standing),
    only_standing_or_ducking: true,
    rooted: false,
    root_jumps: false,
    airborne: true,
    crouching: false,
    offered: true,
    too_soon: false,
    too_tired: false,
};

#[test]
fn a_free_press_jumps_and_each_hold_on_the_player_drops_it() {
    assert_eq!(jump(LEAP), Jump::Launch);
    for facts in [
        JumpFacts {
            focused: false,
            ..LEAP
        },
        JumpFacts {
            pressed: false,
            ..LEAP
        },
        JumpFacts {
            flying: true,
            ..LEAP
        },
        JumpFacts {
            swimming: true,
            ..LEAP
        },
        JumpFacts {
            shoreline: true,
            ..LEAP
        },
        JumpFacts {
            stunned: true,
            ..LEAP
        },
        JumpFacts {
            lying: true,
            ..LEAP
        },
        JumpFacts {
            airborne: false,
            ..LEAP
        },
        JumpFacts {
            crouching: true,
            ..LEAP
        },
        JumpFacts {
            offered: false,
            ..LEAP
        },
    ] {
        assert_eq!(jump(facts), Jump::None, "{facts:?}");
    }
}

#[test]
fn a_seated_player_or_a_looter_jumps_only_where_the_gate_is_not_the_can_move_flag() {
    for posture in [PostureState::Sitting, PostureState::Looting] {
        let seated = JumpFacts {
            posture: Some(posture),
            ..LEAP
        };
        assert_eq!(jump(seated), Jump::None, "{posture:?}");
        assert_eq!(
            jump(JumpFacts {
                only_standing_or_ducking: false,
                ..seated
            }),
            Jump::Launch,
            "{posture:?}"
        );
    }
    // Ducking passes the flag, and so does a posture the world has not
    // reported.
    for posture in [Some(PostureState::Ducking), None] {
        assert_eq!(jump(JumpFacts { posture, ..LEAP }), Jump::Launch);
    }
}

#[test]
fn a_rooted_player_jumps_only_where_the_program_lets_them() {
    let rooted = JumpFacts {
        rooted: true,
        ..LEAP
    };
    assert_eq!(jump(rooted), Jump::None);
    assert_eq!(
        jump(JumpFacts {
            root_jumps: true,
            ..rooted
        }),
        Jump::Launch
    );
}

#[test]
fn a_press_that_could_jump_is_dropped_too_soon_before_it_is_too_tired() {
    let soon = JumpFacts {
        too_soon: true,
        too_tired: true,
        ..LEAP
    };
    assert_eq!(jump(soon), Jump::TooSoon);
    assert_eq!(
        jump(JumpFacts {
            too_soon: false,
            ..soon
        }),
        Jump::TooTired
    );
    // A press the frame drops anyway says nothing of either.
    assert_eq!(
        jump(JumpFacts {
            swimming: true,
            ..soon
        }),
        Jump::None
    );
}

const KEYS_AT_REST: ManualFacts = ManualFacts {
    broke_hold: false,
    script_steers: false,
    script_orbit_keys: false,
    orbiting: false,
    focused: true,
    requested: false,
    stance_key: false,
    free_camera: true,
    look_held: false,
    aiming: false,
    mouse_turning: false,
    heading_off: false,
    released_turn: false,
    walk_pressed: false,
    script_faces: false,
};

const ON_THEIR_FEET: MeleeStateFacts = MeleeStateFacts {
    standing: true,
    stunned: false,
    flying: false,
    swimming: false,
    camping: false,
    casting: false,
    asked: false,
    jumping: false,
    crouching: false,
    riding: false,
    boating: false,
    airborne: false,
};

const IN_A_FIGHT: MeleeContextFacts = MeleeContextFacts {
    enabled: true,
    rooted: false,
    state: ON_THEIR_FEET,
};

const POSITIONING: MeleeSteeringFacts = MeleeSteeringFacts {
    on: true,
    manual: false,
    available: true,
    following: false,
    state: ON_THEIR_FEET,
    placement_blocked: false,
    refused: false,
};

const HELD_FORWARD: SurfaceKeysFacts = SurfaceKeysFacts {
    autorun: false,
    mouse_run: false,
    travel: true,
    jump: false,
    duck: false,
};

const AT_THE_SURFACE: SurfaceFacts = SurfaceFacts {
    water: true,
    focused: true,
    standing: true,
    input: true,
    stunned: false,
    placement_blocked: false,
    flying: false,
    travelling: true,
    following: false,
    script_routing: false,
    jumping: false,
    crouching: false,
    boating: false,
    riding: false,
    shoreline: false,
    water_jump_recent: false,
    hop_recent: false,
    normal_speed: true,
    walks_on_water: false,
};

#[test]
fn autorun_breaks_the_hold_for_anyone_and_a_step_only_with_the_keys() {
    assert!(!breaks_hold(false, true, false));
    assert!(breaks_hold(true, false, false));
    assert!(breaks_hold(false, true, true));
    assert!(!breaks_hold(false, false, true));
}

#[test]
fn keys_at_rest_are_not_by_hand_and_each_input_of_the_players_is() {
    assert!(!manual(KEYS_AT_REST));
    for facts in [
        ManualFacts {
            broke_hold: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            requested: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            released_turn: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            stance_key: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            walk_pressed: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            script_faces: true,
            ..KEYS_AT_REST
        },
    ] {
        assert!(manual(facts), "{facts:?}");
    }
}

#[test]
fn held_keys_and_a_running_turn_stay_positionings_while_it_holds_the_player() {
    let orbiting = ManualFacts {
        orbiting: true,
        ..KEYS_AT_REST
    };
    assert!(!manual(ManualFacts {
        requested: true,
        released_turn: true,
        ..orbiting
    }));
    // Jump, duck, walk and a script's facing are the player's even then.
    for facts in [
        ManualFacts {
            stance_key: true,
            ..orbiting
        },
        ManualFacts {
            walk_pressed: true,
            ..orbiting
        },
        ManualFacts {
            script_faces: true,
            ..orbiting
        },
    ] {
        assert!(manual(facts), "{facts:?}");
    }
}

#[test]
fn a_scripts_keys_are_by_hand_unless_they_are_positionings_own() {
    let script = ManualFacts {
        script_steers: true,
        focused: false,
        ..KEYS_AT_REST
    };
    assert!(manual(script));
    assert!(manual(ManualFacts {
        script_orbit_keys: true,
        ..script
    }));
    assert!(manual(ManualFacts {
        orbiting: true,
        ..script
    }));
    assert!(!manual(ManualFacts {
        orbiting: true,
        script_orbit_keys: true,
        ..script
    }));
}

#[test]
fn the_mouse_is_by_hand_only_where_the_camera_is_free() {
    for facts in [
        ManualFacts {
            look_held: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            aiming: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            mouse_turning: true,
            ..KEYS_AT_REST
        },
        ManualFacts {
            heading_off: true,
            ..KEYS_AT_REST
        },
    ] {
        assert!(manual(facts), "{facts:?}");
        assert!(
            !manual(ManualFacts {
                free_camera: false,
                ..facts
            }),
            "{facts:?}"
        );
    }
}

#[test]
fn without_the_keys_only_a_broken_hold_or_a_script_is_by_hand() {
    let away = ManualFacts {
        focused: false,
        requested: true,
        stance_key: true,
        look_held: true,
        aiming: true,
        mouse_turning: true,
        heading_off: true,
        released_turn: true,
        walk_pressed: true,
        script_faces: true,
        ..KEYS_AT_REST
    };
    assert!(!manual(away));
    assert!(manual(ManualFacts {
        broke_hold: true,
        ..away
    }));
    assert!(manual(ManualFacts {
        script_steers: true,
        ..away
    }));
}

#[test]
fn each_hold_on_the_player_holds_melee_positioning() {
    assert!(!melee_state_holds(ON_THEIR_FEET));
    assert!(!melee_context_holds(IN_A_FIGHT));
    for state in [
        MeleeStateFacts {
            standing: false,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            stunned: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            flying: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            swimming: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            camping: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            casting: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            asked: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            jumping: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            crouching: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            riding: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            boating: true,
            ..ON_THEIR_FEET
        },
        MeleeStateFacts {
            airborne: true,
            ..ON_THEIR_FEET
        },
    ] {
        assert!(melee_state_holds(state), "{state:?}");
        assert!(
            melee_context_holds(MeleeContextFacts {
                state,
                ..IN_A_FIGHT
            }),
            "{state:?}"
        );
    }
    assert!(melee_context_holds(MeleeContextFacts {
        enabled: false,
        ..IN_A_FIGHT
    }));
    assert!(melee_context_holds(MeleeContextFacts {
        rooted: true,
        ..IN_A_FIGHT
    }));
}

#[test]
fn positioning_steers_only_when_on_unowned_and_unheld() {
    let casting = MeleeStateFacts {
        casting: true,
        ..ON_THEIR_FEET
    };
    assert_eq!(melee_steering(POSITIONING), MeleeSteering::Steers);
    for facts in [
        MeleeSteeringFacts {
            state: casting,
            ..POSITIONING
        },
        MeleeSteeringFacts {
            placement_blocked: true,
            ..POSITIONING
        },
        MeleeSteeringFacts {
            refused: true,
            ..POSITIONING
        },
    ] {
        assert_eq!(melee_steering(facts), MeleeSteering::Held, "{facts:?}");
        // An owner of the input comes before what holds the player.
        for owned in [
            MeleeSteeringFacts {
                manual: true,
                ..facts
            },
            MeleeSteeringFacts {
                available: false,
                ..facts
            },
            MeleeSteeringFacts {
                following: true,
                ..facts
            },
        ] {
            assert_eq!(melee_steering(owned), MeleeSteering::Yields, "{owned:?}");
            assert_eq!(
                melee_steering(MeleeSteeringFacts { on: false, ..owned }),
                MeleeSteering::Off,
                "{owned:?}"
            );
        }
    }
}

#[test]
fn the_turn_keys_strafe_under_a_held_look_unless_the_camera_is_locked() {
    const AT_REST: TurnKeysFacts = TurnKeysFacts {
        focused: true,
        lying: false,
        camera_locked: false,
        look_held: false,
    };
    let turns = TurnKeys {
        read: true,
        turns: true,
    };
    let none = TurnKeys {
        read: false,
        turns: false,
    };
    let looking = TurnKeysFacts {
        look_held: true,
        ..AT_REST
    };
    assert_eq!(turn_keys(AT_REST), turns);
    assert_eq!(turn_keys(looking), none);
    assert_eq!(
        turn_keys(TurnKeysFacts {
            camera_locked: true,
            ..looking
        }),
        turns
    );
    assert_eq!(
        turn_keys(TurnKeysFacts {
            focused: false,
            camera_locked: true,
            ..AT_REST
        }),
        none
    );
    // A lying player's keys are read but turn nothing.
    assert_eq!(
        turn_keys(TurnKeysFacts {
            lying: true,
            ..AT_REST
        }),
        TurnKeys {
            read: true,
            turns: false,
        }
    );
}

#[test]
fn an_owner_of_the_input_comes_before_the_players_state() {
    let held = MeleeContextFacts {
        rooted: true,
        ..IN_A_FIGHT
    };
    assert_eq!(melee_turn(false, true, false, IN_A_FIGHT), MeleeTurn::Free);
    assert_eq!(melee_turn(false, true, false, held), MeleeTurn::Held);
    for (manual, available, following) in [
        (true, true, false),
        (false, false, false),
        (false, true, true),
    ] {
        for context in [IN_A_FIGHT, held] {
            assert_eq!(
                melee_turn(manual, available, following, context),
                MeleeTurn::Yields,
                "{manual} {available} {following} {context:?}"
            );
        }
    }
}

#[test]
fn a_cast_or_a_question_pauses_positionings_keys_only_while_it_holds_the_player() {
    assert!(orbit_input_paused(true, false, true));
    assert!(!orbit_input_paused(true, false, false));
    assert!(!orbit_input_paused(false, false, true));
    assert!(!orbit_input_paused(true, true, true));
}

#[test]
fn travel_without_jump_or_duck_is_input_the_surface_follows() {
    let none = SurfaceKeysFacts {
        travel: false,
        ..HELD_FORWARD
    };
    assert!(surface_input(HELD_FORWARD));
    assert!(!surface_input(none));
    assert!(surface_input(SurfaceKeysFacts {
        autorun: true,
        ..none
    }));
    assert!(surface_input(SurfaceKeysFacts {
        mouse_run: true,
        ..none
    }));
    assert!(!surface_input(SurfaceKeysFacts {
        jump: true,
        ..HELD_FORWARD
    }));
    assert!(!surface_input(SurfaceKeysFacts {
        duck: true,
        ..HELD_FORWARD
    }));
}

#[test]
fn a_run_of_surface_trials_pauses_on_each_missing_fact() {
    const RUNNING: SurfaceRunFacts = SurfaceRunFacts {
        water: true,
        focused: true,
        standing: true,
        stunned: false,
        input: true,
    };
    assert!(surface_continues(RUNNING));
    for facts in [
        SurfaceRunFacts {
            water: false,
            ..RUNNING
        },
        SurfaceRunFacts {
            focused: false,
            ..RUNNING
        },
        SurfaceRunFacts {
            standing: false,
            ..RUNNING
        },
        SurfaceRunFacts {
            stunned: true,
            ..RUNNING
        },
        SurfaceRunFacts {
            input: false,
            ..RUNNING
        },
    ] {
        assert!(!surface_continues(facts), "{facts:?}");
    }
}

#[test]
fn each_missing_fact_refuses_the_surface_trial() {
    assert!(surface_eligible(AT_THE_SURFACE));
    for facts in [
        SurfaceFacts {
            water: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            focused: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            standing: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            input: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            stunned: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            placement_blocked: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            flying: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            travelling: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            following: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            script_routing: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            jumping: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            crouching: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            boating: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            riding: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            shoreline: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            water_jump_recent: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            hop_recent: true,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            normal_speed: false,
            ..AT_THE_SURFACE
        },
        SurfaceFacts {
            walks_on_water: true,
            ..AT_THE_SURFACE
        },
    ] {
        assert!(!surface_eligible(facts), "{facts:?}");
    }
}

const ON_THE_GROUND: GroundFrameFacts = GroundFrameFacts {
    melee_waiting: false,
    timed: true,
    read: true,
    focused: true,
    standing: true,
    lying: false,
    flying: false,
    swimming: false,
    shoreline: false,
    stunned: false,
    straddling: false,
    following: false,
    script_routing: false,
    script_keys: false,
    script_faces: false,
    unreported: false,
    jumping: false,
    crouching: false,
    pad: false,
    riding: false,
    boating: false,
    airborne: false,
    normal_speed: true,
};

#[test]
fn each_missing_fact_keeps_the_frame_off_the_ground_frame() {
    assert!(ground_frame(ON_THE_GROUND));
    for facts in [
        GroundFrameFacts {
            melee_waiting: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            timed: false,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            read: false,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            focused: false,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            standing: false,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            lying: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            flying: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            swimming: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            shoreline: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            stunned: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            straddling: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            following: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            script_routing: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            script_keys: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            script_faces: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            unreported: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            jumping: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            crouching: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            pad: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            riding: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            boating: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            airborne: true,
            ..ON_THE_GROUND
        },
        GroundFrameFacts {
            normal_speed: false,
            ..ON_THE_GROUND
        },
    ] {
        assert!(!ground_frame(facts), "{facts:?}");
    }
}

const ON_FOOT: SampleStateFacts = SampleStateFacts {
    placement_blocked: false,
    flying: false,
    swimming: false,
    surface: false,
};

const HELD_IN_PLACE: SampleStateFacts = SampleStateFacts {
    placement_blocked: true,
    ..ON_FOOT
};

const IN_FLIGHT: SampleStateFacts = SampleStateFacts {
    flying: true,
    ..ON_FOOT
};

const IN_A_SWIM: SampleStateFacts = SampleStateFacts {
    swimming: true,
    ..ON_FOOT
};

const ON_THE_SURFACE: SampleStateFacts = SampleStateFacts {
    surface: true,
    ..ON_FOOT
};

const A_DRY_STEP: SampleFacts = SampleFacts {
    state: ON_FOOT,
    entering: false,
    shoreline: false,
    boat: false,
    lift: false,
};

const A_STROKE: SampleFacts = SampleFacts {
    state: IN_A_SWIM,
    ..A_DRY_STEP
};

const A_TURN_IN_PLACE: SentYawFacts = SentYawFacts {
    mouse_snapshot: false,
    mouse_aim: false,
    following: false,
    heading_snapshots: true,
    diagonal: false,
    in_place: true,
    turning: true,
};

const A_GROUND_STEP: PreviewFacts = PreviewFacts {
    sample: A_DRY_STEP,
    boating: false,
    riding: false,
    grounded: true,
    falling: false,
};

#[test]
fn a_follow_steps_until_a_key_ends_it_and_waits_out_a_stun() {
    assert_eq!(follow_turn(true, false, false), FollowTurn::Steps);
    assert_eq!(follow_turn(true, false, true), FollowTurn::Ends);
    assert_eq!(follow_turn(true, true, false), FollowTurn::Idle);
    assert_eq!(follow_turn(true, true, true), FollowTurn::Idle);
    assert_eq!(follow_turn(false, false, true), FollowTurn::Idle);
}

#[test]
fn headroom_is_tested_only_on_the_ordinary_path() {
    assert!(probes_headroom(false, false, false));
    assert!(!probes_headroom(true, false, false));
    assert!(!probes_headroom(false, true, false));
    assert!(!probes_headroom(false, false, true));
}

#[test]
fn the_mouse_and_an_unguided_follow_snap_the_heading() {
    assert!(!heading_snaps(false, false, false));
    assert!(heading_snaps(true, false, false));
    assert!(heading_snaps(true, false, true));
    assert!(heading_snaps(false, true, false));
    assert!(!heading_snaps(false, true, true));
    assert!(!heading_snaps(false, false, true));
}

#[test]
fn a_deck_is_looked_for_only_under_the_ordinary_path() {
    assert!(probes_carrier_floor(ON_FOOT));
    for state in [HELD_IN_PLACE, IN_FLIGHT, IN_A_SWIM, ON_THE_SURFACE] {
        assert!(!probes_carrier_floor(state), "{state:?}");
    }
}

#[test]
fn surface_motion_sends_its_own_vertical_speed_before_any_other_rule() {
    assert_eq!(vertical_speed(ON_FOOT, false), VerticalSpeed::Own);
    assert_eq!(vertical_speed(ON_FOOT, true), VerticalSpeed::Unsent);
    for state in [HELD_IN_PLACE, IN_FLIGHT, IN_A_SWIM] {
        assert_eq!(
            vertical_speed(state, false),
            VerticalSpeed::Unsent,
            "{state:?}"
        );
    }
    assert_eq!(
        vertical_speed(ON_THE_SURFACE, false),
        VerticalSpeed::Surface
    );
    assert_eq!(
        vertical_speed(
            SampleStateFacts {
                surface: true,
                ..IN_A_SWIM
            },
            true
        ),
        VerticalSpeed::Surface
    );
}

#[test]
fn anything_that_holds_carries_or_wets_the_player_ends_the_dry_pose() {
    assert!(dry_pose(A_DRY_STEP));
    for state in [HELD_IN_PLACE, IN_FLIGHT, IN_A_SWIM, ON_THE_SURFACE] {
        assert!(
            !dry_pose(SampleFacts {
                state,
                ..A_DRY_STEP
            }),
            "{state:?}"
        );
    }
    for facts in [
        SampleFacts {
            entering: true,
            ..A_DRY_STEP
        },
        SampleFacts {
            shoreline: true,
            ..A_DRY_STEP
        },
        SampleFacts {
            boat: true,
            ..A_DRY_STEP
        },
        SampleFacts {
            lift: true,
            ..A_DRY_STEP
        },
    ] {
        assert!(!dry_pose(facts), "{facts:?}");
    }
}

#[test]
fn a_stroke_that_stays_in_open_water_is_the_swims_own() {
    assert!(owned_swim(A_STROKE, true, true));
    assert!(!owned_swim(A_STROKE, false, true));
    assert!(!owned_swim(A_STROKE, true, false));
    for facts in [
        SampleFacts {
            state: SampleStateFacts {
                surface: true,
                ..IN_A_SWIM
            },
            ..A_STROKE
        },
        SampleFacts {
            state: SampleStateFacts {
                placement_blocked: true,
                ..IN_A_SWIM
            },
            ..A_STROKE
        },
        SampleFacts {
            entering: true,
            ..A_STROKE
        },
        SampleFacts {
            boat: true,
            ..A_STROKE
        },
        SampleFacts {
            lift: true,
            ..A_STROKE
        },
    ] {
        assert!(!owned_swim(facts, true, true), "{facts:?}");
    }
    // The stroke's mode decides, not the frame's swim or shoreline.
    assert!(owned_swim(
        SampleFacts {
            shoreline: true,
            ..A_DRY_STEP
        },
        true,
        true
    ));
}

#[test]
fn surface_motion_a_boat_and_an_owned_swim_budget_from_the_frames_clock() {
    assert!(!budgets_from_now(false, false, false));
    assert!(budgets_from_now(true, false, false));
    assert!(budgets_from_now(false, true, false));
    assert!(budgets_from_now(false, false, true));
}

#[test]
fn only_a_ducked_players_plain_move_asks_for_the_return_to_standing() {
    let ducked = ReturnFacts {
        flying: false,
        placement_blocked: false,
        jumped: false,
        refused: false,
        ducking: true,
    };
    assert!(automatic_return(ducked));
    for facts in [
        ReturnFacts {
            flying: true,
            ..ducked
        },
        ReturnFacts {
            placement_blocked: true,
            ..ducked
        },
        ReturnFacts {
            jumped: true,
            ..ducked
        },
        ReturnFacts {
            refused: true,
            ..ducked
        },
        ReturnFacts {
            ducking: false,
            ..ducked
        },
    ] {
        assert!(!automatic_return(facts), "{facts:?}");
    }
}

#[test]
fn water_ends_a_fall_outside_surface_motion_and_a_held_placement() {
    assert!(!water_ends_fall(ON_FOOT, false, false));
    assert!(water_ends_fall(ON_FOOT, true, false));
    assert!(water_ends_fall(ON_FOOT, false, true));
    assert!(water_ends_fall(IN_A_SWIM, false, false));
    assert!(!water_ends_fall(ON_THE_SURFACE, true, true));
    assert!(!water_ends_fall(HELD_IN_PLACE, true, true));
    assert!(!water_ends_fall(
        SampleStateFacts {
            placement_blocked: true,
            ..IN_A_SWIM
        },
        false,
        false
    ));
}

#[test]
fn an_entry_brings_velocity_in_and_a_stroke_out_of_the_water_carries_it_on() {
    assert_eq!(wet_carry(ON_FOOT, true, false, true), WetCarry::Enters);
    assert_eq!(
        wet_carry(HELD_IN_PLACE, true, false, true),
        WetCarry::Enters
    );
    assert_eq!(wet_carry(IN_A_SWIM, true, true, false), WetCarry::Enters);
    assert_eq!(wet_carry(IN_A_SWIM, false, true, false), WetCarry::Leaves);
    assert_eq!(wet_carry(IN_A_SWIM, false, true, true), WetCarry::Keeps);
    assert_eq!(wet_carry(IN_A_SWIM, false, false, false), WetCarry::Keeps);
    assert_eq!(wet_carry(ON_FOOT, false, true, false), WetCarry::Keeps);
    assert_eq!(
        wet_carry(
            SampleStateFacts {
                placement_blocked: true,
                ..IN_A_SWIM
            },
            false,
            true,
            false
        ),
        WetCarry::Keeps
    );
    for (entering, stroked, landing_wet) in [(true, false, true), (false, true, false)] {
        assert_eq!(
            wet_carry(
                SampleStateFacts {
                    surface: true,
                    ..IN_A_SWIM
                },
                entering,
                stroked,
                landing_wet
            ),
            WetCarry::Keeps
        );
    }
}

#[test]
fn the_mouse_owns_the_sent_yaw_before_a_follow_and_the_turn_keys() {
    assert_eq!(sent_yaw(A_TURN_IN_PLACE), SentYaw::KeyboardRate);
    assert_eq!(
        sent_yaw(SentYawFacts {
            mouse_snapshot: true,
            mouse_aim: true,
            following: true,
            ..A_TURN_IN_PLACE
        }),
        SentYaw::MouseSnapshot
    );
    assert_eq!(
        sent_yaw(SentYawFacts {
            mouse_aim: true,
            ..A_TURN_IN_PLACE
        }),
        SentYaw::MouseRate
    );
    assert_eq!(
        sent_yaw(SentYawFacts {
            following: true,
            ..A_TURN_IN_PLACE
        }),
        SentYaw::MouseRate
    );
    // A follow on a wire of paced headings is neither's.
    assert_eq!(
        sent_yaw(SentYawFacts {
            following: true,
            heading_snapshots: false,
            ..A_TURN_IN_PLACE
        }),
        SentYaw::Ordinary
    );
}

#[test]
fn the_turn_keys_own_only_a_turn_in_place() {
    for facts in [
        SentYawFacts {
            diagonal: true,
            ..A_TURN_IN_PLACE
        },
        SentYawFacts {
            in_place: false,
            ..A_TURN_IN_PLACE
        },
        SentYawFacts {
            turning: false,
            ..A_TURN_IN_PLACE
        },
    ] {
        assert_eq!(sent_yaw(facts), SentYaw::Ordinary, "{facts:?}");
    }
    assert_eq!(SentYaw::default(), SentYaw::Ordinary);
}

#[test]
fn a_sample_moves_by_travel_or_a_turn_the_mouse_does_not_hold() {
    assert!(!sample_moves(false, false, false));
    assert!(sample_moves(true, false, false));
    assert!(sample_moves(true, true, false));
    assert!(sample_moves(false, false, true));
    assert!(!sample_moves(false, true, true));
}

#[test]
fn only_an_ordinary_ground_move_is_drawn_before_its_answer() {
    assert!(previews(A_GROUND_STEP));
    for state in [HELD_IN_PLACE, IN_FLIGHT, IN_A_SWIM, ON_THE_SURFACE] {
        assert!(
            !previews(PreviewFacts {
                sample: SampleFacts {
                    state,
                    ..A_DRY_STEP
                },
                ..A_GROUND_STEP
            }),
            "{state:?}"
        );
    }
    for sample in [
        SampleFacts {
            entering: true,
            ..A_DRY_STEP
        },
        SampleFacts {
            boat: true,
            ..A_DRY_STEP
        },
        SampleFacts {
            lift: true,
            ..A_DRY_STEP
        },
    ] {
        assert!(
            !previews(PreviewFacts {
                sample,
                ..A_GROUND_STEP
            }),
            "{sample:?}"
        );
    }
    for facts in [
        PreviewFacts {
            boating: true,
            ..A_GROUND_STEP
        },
        PreviewFacts {
            riding: true,
            ..A_GROUND_STEP
        },
        PreviewFacts {
            grounded: false,
            ..A_GROUND_STEP
        },
    ] {
        assert!(!previews(facts), "{facts:?}");
    }
    // A fall is drawn at once like the rise before it, and is held back by
    // the same transport as a move on the ground.
    let a_fall = PreviewFacts {
        grounded: false,
        falling: true,
        ..A_GROUND_STEP
    };
    assert!(previews(a_fall));
    assert!(!previews(PreviewFacts {
        riding: true,
        ..a_fall
    }));
    assert!(!previews(PreviewFacts {
        sample: SampleFacts {
            state: ON_THE_SURFACE,
            ..A_DRY_STEP
        },
        ..a_fall
    }));
    // A shoreline's plan alone does not refuse it: its mode does.
    assert!(previews(PreviewFacts {
        sample: SampleFacts {
            shoreline: true,
            ..A_DRY_STEP
        },
        ..A_GROUND_STEP
    }));
}

#[test]
fn a_previewed_step_is_the_players_own_without_a_follow_or_a_route() {
    assert!(own_ground_step(true, false, false));
    assert!(!own_ground_step(false, false, false));
    assert!(!own_ground_step(true, true, false));
    assert!(!own_ground_step(true, false, true));
}

const A_RELEASED_STEP: ReleaseFacts = ReleaseFacts {
    drawn: true,
    own_step: true,
    focused: true,
    stunned: false,
    standing: true,
    flying: false,
    swimming: false,
    shoreline: false,
    following: false,
    melee_driving: false,
    script_routing: false,
    riding: false,
    boating: false,
    jumping: false,
    crouching: false,
    script_faces: false,
    mouse_turns: false,
    aim_acquired: false,
    airborne: false,
};

const A_SWIM_FRAME: SwimFrameFacts = SwimFrameFacts {
    read: true,
    focused: true,
    passive: false,
    tapped_between: false,
    at_line: false,
    jumping: false,
    crouching: false,
    supported: true,
    standing: true,
    swimming: true,
    flying: false,
    placement_blocked: false,
    pad: false,
    riding: false,
    boating: false,
    stunned: false,
    shoreline: false,
    straddling: false,
    following: false,
    script_routing: false,
    script_faces: false,
    jump_key: false,
    duck_key: false,
    water_jump: false,
    surface_hop: false,
    ground_frame: false,
    fly_option: false,
};

#[test]
fn each_missing_fact_keeps_the_display_from_catching_up_on_release() {
    assert!(release_safe(A_RELEASED_STEP));
    for facts in [
        ReleaseFacts {
            drawn: false,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            own_step: false,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            focused: false,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            stunned: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            standing: false,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            flying: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            swimming: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            shoreline: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            following: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            melee_driving: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            script_routing: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            riding: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            boating: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            jumping: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            crouching: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            script_faces: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            mouse_turns: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            aim_acquired: true,
            ..A_RELEASED_STEP
        },
        ReleaseFacts {
            airborne: true,
            ..A_RELEASED_STEP
        },
    ] {
        assert!(!release_safe(facts), "{facts:?}");
    }
}

#[test]
fn established_swim_frames_go_on_idle_without_the_keys() {
    let idle = PassiveSwimFacts {
        detached: false,
        stunned: false,
        granted: true,
        active: true,
        idle: true,
    };
    assert!(passive_swim(idle));
    for facts in [
        PassiveSwimFacts {
            detached: true,
            ..idle
        },
        PassiveSwimFacts {
            stunned: true,
            ..idle
        },
        PassiveSwimFacts {
            granted: false,
            ..idle
        },
        PassiveSwimFacts {
            active: false,
            ..idle
        },
        PassiveSwimFacts {
            idle: false,
            ..idle
        },
    ] {
        assert!(!passive_swim(facts), "{facts:?}");
    }
}

#[test]
fn the_swim_frames_run_at_the_keys_or_passive_without_them() {
    assert!(swim_frame(A_SWIM_FRAME));
    assert!(swim_frame(SwimFrameFacts {
        focused: false,
        passive: true,
        ..A_SWIM_FRAME
    }));
    assert!(!swim_frame(SwimFrameFacts {
        focused: false,
        ..A_SWIM_FRAME
    }));
}

#[test]
fn each_missing_fact_of_the_player_refuses_the_swim_frames() {
    for facts in [
        SwimFrameFacts {
            read: false,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            tapped_between: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            at_line: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            jumping: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            crouching: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            supported: false,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            standing: false,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            swimming: false,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            flying: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            placement_blocked: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            pad: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            riding: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            boating: true,
            ..A_SWIM_FRAME
        },
    ] {
        assert!(!swim_frame(facts), "{facts:?}");
    }
}

#[test]
fn each_other_claim_on_the_frame_refuses_the_swim_frames() {
    for facts in [
        SwimFrameFacts {
            stunned: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            shoreline: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            straddling: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            following: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            script_routing: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            script_faces: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            jump_key: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            duck_key: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            water_jump: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            surface_hop: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            ground_frame: true,
            ..A_SWIM_FRAME
        },
        SwimFrameFacts {
            fly_option: true,
            ..A_SWIM_FRAME
        },
    ] {
        assert!(!swim_frame(facts), "{facts:?}");
    }
}

#[test]
fn carriers_liquid_and_doors_serve_only_a_player_on_the_ordinary_path() {
    assert!(follows_carriers(false, false, false));
    assert!(!follows_carriers(true, false, false));
    assert!(!follows_carriers(false, true, false));
    assert!(!follows_carriers(false, false, true));
    assert!(walks_on_liquid(true, true, true));
    assert!(!walks_on_liquid(false, true, true));
    assert!(!walks_on_liquid(true, false, true));
    assert!(!walks_on_liquid(true, true, false));
    assert!(releases_doors(false, false));
    assert!(!releases_doors(true, false));
    assert!(!releases_doors(false, true));
}

const A_KEY_TURN: KeyTurnFacts = KeyTurnFacts {
    owner: TurnOwnerFacts {
        focused: true,
        stunned: false,
        placed: true,
        following: false,
        mouse_heads: false,
    },
    lying: false,
    melee_faces: false,
    script_faces: false,
    free: true,
};

#[test]
fn a_guide_and_the_keys_turn_only_a_player_whose_heading_is_free() {
    let owner = A_KEY_TURN.owner;
    assert!(follows_guidance(owner));
    assert!(owns_key_turn(A_KEY_TURN));
    for other in [
        TurnOwnerFacts {
            focused: false,
            ..owner
        },
        TurnOwnerFacts {
            stunned: true,
            ..owner
        },
        TurnOwnerFacts {
            placed: false,
            ..owner
        },
        TurnOwnerFacts {
            following: true,
            ..owner
        },
        TurnOwnerFacts {
            mouse_heads: true,
            ..owner
        },
    ] {
        assert!(!follows_guidance(other), "{other:?}");
        assert!(
            !owns_key_turn(KeyTurnFacts {
                owner: other,
                ..A_KEY_TURN
            }),
            "{other:?}"
        );
    }
    for facts in [
        KeyTurnFacts {
            lying: true,
            ..A_KEY_TURN
        },
        KeyTurnFacts {
            melee_faces: true,
            ..A_KEY_TURN
        },
        KeyTurnFacts {
            script_faces: true,
            ..A_KEY_TURN
        },
        KeyTurnFacts {
            free: false,
            ..A_KEY_TURN
        },
    ] {
        assert!(!owns_key_turn(facts), "{facts:?}");
    }
}

#[test]
fn liquid_contact_sorts_ordinary_ground_from_water() {
    use crate::movement::SwimDepth;
    assert!(ordinary_ground(LiquidContact::Unmarked));
    assert!(ordinary_ground(LiquidContact::Unknown));
    assert!(!ordinary_ground(LiquidContact::Wading));
    assert!(!ordinary_ground(LiquidContact::Lava));
    assert!(out_of_swim(LiquidContact::Unmarked));
    assert!(out_of_swim(LiquidContact::Wading));
    assert!(out_of_swim(LiquidContact::Lava));
    assert!(!out_of_swim(LiquidContact::Unknown));
    for depth in [SwimDepth::Surface, SwimDepth::Submerged] {
        assert!(!ordinary_ground(LiquidContact::Swimming(depth)));
        assert!(!out_of_swim(LiquidContact::Swimming(depth)));
    }
}

#[test]
fn the_display_catches_up_only_to_a_safe_idle_release_on_ordinary_ground() {
    let base = ReleasedFacts {
        safe: true,
        turning: false,
        idle: true,
        ordinary_ground: true,
    };
    assert!(released(base));
    for facts in [
        ReleasedFacts {
            safe: false,
            ..base
        },
        ReleasedFacts {
            turning: true,
            ..base
        },
        ReleasedFacts {
            idle: false,
            ..base
        },
        ReleasedFacts {
            ordinary_ground: false,
            ..base
        },
    ] {
        assert!(!released(facts), "{facts:?}");
    }
}

const AN_IDLE_FRAME: IdleFacts = IdleFacts {
    moves: false,
    turns: false,
    release_turns: false,
    moving: false,
    airborne: false,
    drifting: false,
    shoreline: false,
    jumping: false,
    facing_pending: false,
    key_facing_pending: false,
    mouse_turns: false,
    diagonal: false,
    follow_turning: false,
};

#[test]
fn anything_that_moves_or_turns_the_player_ends_the_idle_frame() {
    assert!(idles(AN_IDLE_FRAME));
    for facts in [
        IdleFacts {
            moves: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            turns: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            release_turns: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            moving: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            airborne: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            drifting: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            shoreline: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            jumping: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            facing_pending: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            key_facing_pending: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            mouse_turns: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            diagonal: true,
            ..AN_IDLE_FRAME
        },
        IdleFacts {
            follow_turning: true,
            ..AN_IDLE_FRAME
        },
    ] {
        assert!(!idles(facts), "{facts:?}");
    }
}

const A_DIAGONAL: DiagonalFacts = DiagonalFacts {
    drop_blocked: false,
    standing: true,
    moves_ducked: false,
    jump: false,
    airborne: false,
    swimming: false,
    shore: false,
    facing_pending: false,
    key_facing_behind: false,
    mouse_yaw: false,
    supported: true,
};

#[test]
fn a_diagonal_combines_on_settled_ground_standing_or_ducked_where_ducked_move() {
    assert!(combines_diagonal(A_DIAGONAL));
    assert!(combines_diagonal(DiagonalFacts {
        standing: false,
        moves_ducked: true,
        ..A_DIAGONAL
    }));
    for facts in [
        DiagonalFacts {
            drop_blocked: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            standing: false,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            jump: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            airborne: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            swimming: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            shore: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            facing_pending: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            key_facing_behind: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            mouse_yaw: true,
            ..A_DIAGONAL
        },
        DiagonalFacts {
            supported: false,
            ..A_DIAGONAL
        },
    ] {
        assert!(!combines_diagonal(facts), "{facts:?}");
    }
}

/// A flat floor at height `y`, forty units on a side.
fn floor(y: f32) -> CollisionWorld {
    CollisionWorld::new([
        [[-20.0, y, -20.0], [20.0, y, 20.0], [20.0, y, -20.0]],
        [[-20.0, y, -20.0], [-20.0, y, 20.0], [20.0, y, 20.0]],
    ])
    .unwrap()
}

/// A body that has just left the floor of `world` in a jump.
fn rising(world: &CollisionWorld) -> AirborneController {
    let mut body = AirborneController::default();
    body.step(
        world,
        Vec3::ZERO,
        crate::movement::PROVISIONAL_PHYSICS,
        crate::movement::MotionStep {
            horizontal: Vec3::ZERO,
            jump: true,
            seconds: 0.05,
            height: 6.0,
        },
    );
    assert!(body.velocity() > 0.0 && body.peak().is_some());
    body
}

const A_FALLING_BODY: AirborneFacts = AirborneFacts {
    placement_blocked: false,
    flying: false,
    swimming: false,
    sinking: false,
};

/// [`AirborneController::at_rest`] for a dry body on this world.
fn rests(world: &CollisionWorld, feet: Vec3) -> impl Fn(&AirborneController) -> bool {
    move |body| {
        body.at_rest(
            world,
            feet,
            crate::movement::PROVISIONAL_PHYSICS,
            6.0,
            false,
        )
    }
}

#[test]
fn feet_a_little_over_a_floor_are_not_at_rest() {
    let world = floor(0.0);
    let still = AirborneController::default();
    assert!(rests(&world, Vec3::ZERO)(&still));
    // Inside the program's on-ground test, which does not stop its gravity.
    assert!(!rests(&world, Vec3::new(0.0, 0.25, 0.0))(&still));
    assert!(!rests(&world, Vec3::new(0.0, 1.9, 0.0))(&still));
}

#[test]
fn a_body_at_rest_is_in_the_air_only_where_nothing_holds_it() {
    let world = floor(0.0);
    let resting = AirborneController::default();
    let high = Vec3::new(0.0, 5.0, 0.0);
    assert!(!airborne(
        A_FALLING_BODY,
        Some(&resting),
        rests(&world, Vec3::ZERO)
    ));
    assert!(airborne(
        A_FALLING_BODY,
        Some(&resting),
        rests(&world, high)
    ));
    // A body that does not fall here is never in the air.
    assert!(!airborne(A_FALLING_BODY, None, rests(&world, high)));
}

#[test]
fn a_moving_body_or_a_sinking_lift_is_in_the_air_over_any_floor() {
    let world = floor(0.0);
    let resting = AirborneController::default();
    assert!(airborne(
        A_FALLING_BODY,
        Some(&rising(&world)),
        rests(&world, Vec3::ZERO)
    ));
    assert!(airborne(
        AirborneFacts {
            sinking: true,
            ..A_FALLING_BODY
        },
        Some(&resting),
        rests(&world, Vec3::ZERO)
    ));
}

#[test]
fn a_body_at_rest_a_little_over_a_floor_steps_until_it_stands_on_it() {
    let world = floor(0.0);
    let near = Vec3::new(0.0, 0.28, 0.0);
    for mut body in [
        AirborneController::default(),
        AirborneController::placed(1.0),
    ] {
        assert!(airborne(A_FALLING_BODY, Some(&body), rests(&world, near)));
        let mut feet = near;
        // Frames shorter than a step: the first applies no gravity.
        for _ in 0..24 {
            feet = body.step(
                &world,
                feet,
                crate::movement::PROVISIONAL_PHYSICS,
                crate::movement::MotionStep {
                    horizontal: Vec3::ZERO,
                    jump: false,
                    seconds: 0.016,
                    height: 6.0,
                },
            );
        }
        assert!(feet.y.abs() < 1e-3, "feet {feet}");
        assert!(!airborne(A_FALLING_BODY, Some(&body), rests(&world, feet)));
    }
}

#[test]
fn a_held_flying_or_swimming_body_is_not_in_the_air() {
    let world = floor(0.0);
    let body = rising(&world);
    let high = Vec3::new(0.0, 5.0, 0.0);
    for facts in [
        AirborneFacts {
            placement_blocked: true,
            sinking: true,
            ..A_FALLING_BODY
        },
        AirborneFacts {
            flying: true,
            sinking: true,
            ..A_FALLING_BODY
        },
        AirborneFacts {
            swimming: true,
            sinking: true,
            ..A_FALLING_BODY
        },
    ] {
        assert!(
            !airborne(facts, Some(&body), rests(&world, high)),
            "{facts:?}"
        );
    }
}

const A_JUMP: LaunchFacts = LaunchFacts {
    jump: true,
    placement_blocked: false,
    flying: false,
    swimming: false,
    shoreline: false,
};

/// The physics and body height the launch tests jump with.
const JUMPER: (VerticalPhysics, f32) = (crate::movement::PROVISIONAL_PHYSICS, 6.0);

#[test]
fn a_jump_takes_off_from_a_floor_under_a_body_free_to_move() {
    let world = floor(0.0);
    let resting = AirborneController::default();
    assert!(launches(A_JUMP, Some(&resting), &world, Vec3::ZERO, JUMPER));
    for facts in [
        LaunchFacts {
            jump: false,
            ..A_JUMP
        },
        LaunchFacts {
            placement_blocked: true,
            ..A_JUMP
        },
        LaunchFacts {
            flying: true,
            ..A_JUMP
        },
        LaunchFacts {
            swimming: true,
            ..A_JUMP
        },
        LaunchFacts {
            shoreline: true,
            ..A_JUMP
        },
    ] {
        assert!(
            !launches(facts, Some(&resting), &world, Vec3::ZERO, JUMPER),
            "{facts:?}"
        );
    }
}

#[test]
fn no_jump_takes_off_in_the_air_or_from_a_body_that_does_not_fall() {
    let world = floor(0.0);
    let resting = AirborneController::default();
    let high = Vec3::new(0.0, 5.0, 0.0);
    assert!(!launches(A_JUMP, Some(&resting), &world, high, JUMPER));
    assert!(!launches(
        A_JUMP,
        Some(&rising(&world)),
        &world,
        Vec3::ZERO,
        JUMPER
    ));
    assert!(!launches(A_JUMP, None, &world, Vec3::ZERO, JUMPER));
}

/// A refused walking step by a standing player whose client tries the step
/// ducked first: the one case the trial decides.
const AT_A_LOW_BEAM: AutoDuckFacts = AutoDuckFacts {
    allowed: true,
    refused: true,
    jumped: false,
    moves: true,
    tests_step: true,
    ducking: false,
};

#[test]
fn the_ducked_trial_decides_a_refused_walking_step() {
    assert!(arms_auto_duck(AT_A_LOW_BEAM, || true));
    assert!(!arms_auto_duck(AT_A_LOW_BEAM, || false));
}

#[test]
fn the_duck_arms_without_the_trial_where_no_step_is_tried() {
    for facts in [
        AutoDuckFacts {
            jumped: true,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            moves: false,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            tests_step: false,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            ducking: true,
            ..AT_A_LOW_BEAM
        },
    ] {
        assert!(
            arms_auto_duck(facts, || unreachable!("the trial is not run")),
            "{facts:?}"
        );
    }
}

#[test]
fn nothing_arms_the_duck_when_it_is_off_or_the_step_was_not_refused() {
    for facts in [
        AutoDuckFacts {
            allowed: false,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            refused: false,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            allowed: false,
            jumped: true,
            ..AT_A_LOW_BEAM
        },
        AutoDuckFacts {
            refused: false,
            ducking: true,
            ..AT_A_LOW_BEAM
        },
    ] {
        assert!(
            !arms_auto_duck(facts, || unreachable!("the trial is not run")),
            "{facts:?}"
        );
    }
}

const A_SCRIPTS_STEP: ScriptDropFacts = ScriptDropFacts {
    flying: false,
    swimming: false,
    placement_blocked: false,
    moves: true,
    steers_in_air: false,
};

#[test]
fn a_scripts_step_on_the_ground_is_refused_for_the_reason_the_forecast_gives() {
    let resting = AirborneController::default();
    for body in [None, Some(&resting)] {
        assert_eq!(
            script_drop_refusal(A_SCRIPTS_STEP, body, Some(false), |_| Err("a long fall")),
            Some("a long fall")
        );
        assert_eq!(
            script_drop_refusal(A_SCRIPTS_STEP, body, Some(false), |_| Ok::<(), &str>(())),
            None
        );
    }
}

#[test]
fn the_forecast_is_given_the_scripts_own_policy() {
    for policy in [false, true] {
        let mut given = None;
        let refusal = script_drop_refusal(A_SCRIPTS_STEP, None, Some(policy), |allowed| {
            given = Some(allowed);
            Ok::<(), &str>(())
        });
        assert_eq!((refusal, given), (None, Some(policy)));
    }
}

#[test]
fn no_drop_is_forecast_where_no_script_steers_a_step_along_the_ground() {
    let never = |_| -> Result<(), &str> { unreachable!("the forecast is not run") };
    for facts in [
        ScriptDropFacts {
            flying: true,
            ..A_SCRIPTS_STEP
        },
        ScriptDropFacts {
            swimming: true,
            ..A_SCRIPTS_STEP
        },
        ScriptDropFacts {
            placement_blocked: true,
            ..A_SCRIPTS_STEP
        },
        ScriptDropFacts {
            moves: false,
            ..A_SCRIPTS_STEP
        },
    ] {
        assert_eq!(
            script_drop_refusal(facts, None, Some(false), never),
            None,
            "{facts:?}"
        );
    }
    // No script moves the player.
    assert_eq!(script_drop_refusal(A_SCRIPTS_STEP, None, None, never), None);
}

#[test]
fn a_body_in_the_air_is_forecast_only_where_the_physics_steer_there() {
    let world = floor(0.0);
    let body = rising(&world);
    assert_eq!(
        script_drop_refusal(
            A_SCRIPTS_STEP,
            Some(&body),
            Some(false),
            |_| -> Result<(), &str> { unreachable!("the forecast is not run") }
        ),
        None
    );
    assert_eq!(
        script_drop_refusal(
            ScriptDropFacts {
                steers_in_air: true,
                ..A_SCRIPTS_STEP
            },
            Some(&body),
            Some(false),
            |_| Err("a long fall")
        ),
        Some("a long fall")
    );
}
