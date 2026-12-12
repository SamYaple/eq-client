use super::*;
use libeq::wld::parser::{FragmentParser, HierarchicalSpriteDef};
fn hierarchy(flags: u32, radius: Option<f32>, reference: u32) -> HierarchicalSpriteDef {
    let mut bytes = Vec::new();
    for value in [0_u32, flags, 0, reference] {
        bytes.extend(value.to_le_bytes());
    }
    if flags & 1 != 0 {
        bytes.extend([0; 12]);
    }
    if let Some(radius) = radius {
        bytes.extend(radius.to_le_bytes());
    }
    HierarchicalSpriteDef::parse(&bytes).unwrap().1
}
fn ordinary() -> LiftState {
    LiftState {
        posture: 0x64,
        actor: Some(0),
        spawn: Some(0),
    }
}
#[test]
fn selected_hierarchy_supplies_radius_and_missing_authored_field_uses_loader_default() {
    let selected = hierarchy(2, Some(7.0), 0);
    let radius = DefinitionRadius::of(&selected).unwrap();
    assert!((radius.unscaled() - 7.0).abs() < f32::EPSILON);
    assert!((radius.scaled(0.5, 2.0).unwrap() - 7.0).abs() < f32::EPSILON);
    assert!(
        (DefinitionRadius::of(&hierarchy(0, None, 0))
            .unwrap()
            .unscaled()
            - 1.0)
            .abs()
            < f32::EPSILON
    );
    assert!(DefinitionRadius::of(&hierarchy(2, Some(f32::NAN), 0)).is_none());
}
#[test]
fn unresolved_collision_volume_does_not_borrow_an_authored_or_visible_radius() {
    assert!(DefinitionRadius::of(&hierarchy(2, Some(7.0), 8)).is_none());
    assert!(
        (DefinitionRadius::of(&hierarchy(0x2_0002, Some(7.0), 8))
            .unwrap()
            .unscaled()
            - 7.0)
            .abs()
            < f32::EPSILON
    );
}
#[test]
fn instance_scale_changes_width_and_another_selected_definition_is_independent() {
    let first = DefinitionRadius::of(&hierarchy(2, Some(3.0), 0)).unwrap();
    let second = DefinitionRadius::of(&hierarchy(2, Some(5.0), 0)).unwrap();
    assert!((first.scaled(1.0, 0.5).unwrap() - 1.5).abs() < f32::EPSILON);
    assert!((first.scaled(1.0, 2.0).unwrap() - 6.0).abs() < f32::EPSILON);
    assert!((second.scaled(1.0, 0.5).unwrap() - 2.5).abs() < f32::EPSILON);
    assert!(first.scaled(f32::NAN, 1.0).is_none());
    assert!(first.scaled(1.0, -1.0).is_none());
}
#[test]
fn ordinary_lift_uses_only_the_named_tall_races_and_the_real_radius_bound() {
    for race in [2, 9, 10] {
        assert!(
            (SweepSphere::titanium(race, 12.0, 1.0, ordinary())
                .unwrap()
                .lift
                - 6.0)
                .abs()
                < f32::EPSILON
        );
    }
    for race in [1, 8, 11] {
        assert!(
            (SweepSphere::titanium(race, 12.0, 1.0, ordinary())
                .unwrap()
                .lift
                - 1.9)
                .abs()
                < 1e-6
        );
    }
    let large = SweepSphere::titanium(1, 3.75, 8.0, ordinary()).unwrap();
    assert!((large.lift - 8.0).abs() < f32::EPSILON);
    assert!((large.bottom(3.75) - 3.75).abs() < f32::EPSILON);
}
#[test]
fn opaque_states_remain_unknown_but_each_verified_zero_lift_condition_is_independent() {
    let unknown = LiftState {
        posture: 0x64,
        actor: None,
        spawn: None,
    };
    assert!(SweepSphere::titanium(1, 3.75, 2.0, unknown).is_none());
    for state in [
        LiftState {
            posture: 0x6f,
            ..unknown
        },
        LiftState {
            posture: 0x78,
            ..unknown
        },
        LiftState {
            actor: Some(5),
            ..unknown
        },
        LiftState {
            spawn: Some(1),
            ..unknown
        },
    ] {
        assert!(
            SweepSphere::titanium(1, 3.75, 2.0, state)
                .unwrap()
                .lift
                .abs()
                < f32::EPSILON
        );
    }
    assert!(SweepSphere::titanium(1, 0.0, 2.0, ordinary()).is_none());
}
#[test]
fn walk_fall_and_jump_raise_both_endpoints_and_lower_the_accepted_origin_identically() {
    let sphere = SweepSphere::titanium(10, 9.0, 3.0, ordinary()).unwrap();
    let start = Vec3::new(10.0, 20.0, 30.0);
    for delta in [Vec3::X, Vec3::new(1.0, -2.0, 0.0), Vec3::new(1.0, 2.0, 0.0)] {
        let end = start + delta;
        let (raised_start, raised_end) = sphere.endpoints(start, end);
        assert_eq!(raised_start, start + Vec3::Y * 4.5);
        assert_eq!(raised_end, end + Vec3::Y * 4.5);
        assert_eq!(sphere.origin(raised_end), end);
    }
}

#[test]
#[ignore = "reads only the explicitly selected local WLD archive and model"]
fn selected_installed_character_carries_its_own_hierarchy_radius() {
    let archive =
        std::env::var_os("EQ_PROBE_MODEL_ARCHIVE").expect("explicit EQ_PROBE_MODEL_ARCHIVE");
    let model = std::env::var("EQ_PROBE_MODEL_CODE").expect("explicit EQ_PROBE_MODEL_CODE");
    let asset = crate::characters::load_character(std::path::Path::new(&archive), &model).unwrap();
    let definition = asset
        .collision_definition()
        .expect("readable selected hierarchy");
    assert!(definition.unscaled().is_finite() && definition.unscaled() > 0.0);
    assert_eq!(asset.clone().collision_definition(), Some(definition));
}

#[test]
fn collision_factor_belongs_to_the_explicit_native_model_key_and_missing_is_one() {
    let text = "[First]\nCOFactor=0.5\n[SECOND]\nCOFactor=2\n";
    assert_eq!(collision_factor(text, "first"), Some(0.5));
    assert_eq!(collision_factor(text, "second"), Some(2.0));
    assert_eq!(collision_factor(text, "absent"), Some(1.0));
    assert_eq!(
        collision_factor("\u{feff}[First]\nCOFactor=0.5 ; selected", "First"),
        Some(0.5)
    );
    assert_eq!(collision_factor("", "First"), Some(1.0));
    assert!(collision_factor(text, "").is_none());
    assert!(collision_factor("[First]\nCOFactor=NaN", "First").is_none());
    assert!(collision_factor("[First]\nCOFactor=-1", "First").is_none());
    assert!(collision_factor("[First\nCOFactor=0.1", "First").is_none());
}

#[test]
fn complete_selected_parameters_scale_width_and_origin_together_without_unknown_defaults() {
    let definition = DefinitionRadius::of(&hierarchy(2, Some(3.0), 0));
    let parameters =
        ModelParameters::read(definition, "[Chosen]\nCOFactor=0.5\nROffset=4", "Chosen").unwrap();
    let zone = Some(crate::scale::ZoneScale::default());
    let grown = parameters.titanium_player(1, 0, 1, 10.0, zone).unwrap();
    let shrunk = parameters.titanium_player(1, 0, 1, 5.0, zone).unwrap();
    assert_eq!(
        grown,
        ScaledBody {
            radius: 1.9,
            origin_height: 8.0
        }
    );
    assert_eq!(
        shrunk,
        ScaledBody {
            radius: 0.95,
            origin_height: 4.0
        }
    );
    let different = ModelParameters::read(
        DefinitionRadius::of(&hierarchy(2, Some(5.0), 0)),
        "",
        "Other",
    )
    .unwrap();
    assert!(
        (different
            .titanium_player(1, 0, 1, 5.0, zone)
            .unwrap()
            .radius
            - 1.484_375)
            .abs()
            < f32::EPSILON
    );
    assert!(parameters.titanium_player(1, 0, 1, 6.0, None).is_none());
    assert!(parameters.titanium_player(403, 0, 1, 6.0, zone).is_none());
    assert!(parameters.titanium_player(1, 2, 1, 6.0, zone).is_none());
    assert!(
        parameters
            .titanium_player(1, 0, 1, f32::NAN, zone)
            .is_none()
    );
    assert!(ModelParameters::read(None, "", "Chosen").is_none());
    assert!(ModelParameters::read(definition, "[Chosen]\nROffset=NaN", "Chosen").is_none());
}

#[test]
fn classic_zone_reduction_and_effective_default_size_use_the_same_instance_scale() {
    let parameters = ModelParameters::read(
        DefinitionRadius::of(&hierarchy(2, Some(3.0), 0)),
        "",
        "Chosen",
    )
    .unwrap();
    let reduced = Some(crate::scale::ZoneScale {
        classic_reduced: true,
    });
    let body = parameters.titanium_player(1, 0, 1, 6.5, reduced).unwrap();
    assert!((body.radius - 3.125 * 0.5 * 0.95).abs() < 0.00001);
    assert!((body.origin_height - 3.125).abs() < 0.00001);
    let ordinary = Some(crate::scale::ZoneScale::default());
    assert_eq!(
        parameters.titanium_player(1, 0, 1, 0.0, ordinary),
        parameters.titanium_player(1, 0, 1, 6.0, ordinary)
    );
}

#[test]
fn player_mode_two_bypasses_definition_radius_and_rejects_unverified_class_modes() {
    let first = ModelParameters::read(
        DefinitionRadius::of(&hierarchy(2, Some(3.0), 0)),
        "",
        "Chosen",
    )
    .unwrap();
    let other = ModelParameters::read(
        DefinitionRadius::of(&hierarchy(2, Some(30.0), 0)),
        "",
        "Chosen",
    )
    .unwrap();
    let zone = Some(crate::scale::ZoneScale::default());
    assert_eq!(
        first.titanium_player(1, 0, 1, 5.0, zone),
        other.titanium_player(1, 0, 1, 5.0, zone)
    );
    assert!(first.titanium_player(1, 0, 65, 5.0, zone).is_none());
    assert!(first.titanium_player(1, 0, 0, 5.0, zone).is_none());
    let scaled = first.titanium_player(1, 0, 1, 10.0, zone).unwrap();
    assert!((scaled.radius - 6.25 * 0.5 * 0.95).abs() < 0.00001);
    assert!((scaled.radius - 30.0 * 2.0).abs() > 10.0);
}

#[test]
fn player_override_does_not_turn_a_finite_metadata_overflow_into_geometry() {
    let parameters = ModelParameters::read(
        DefinitionRadius::of(&hierarchy(2, Some(3.0), 0)),
        "[Chosen]\nCOFactor=3e38\nROffset=4",
        "Chosen",
    )
    .unwrap();
    assert!(
        parameters
            .titanium_player(1, 0, 1, 10.0, Some(crate::scale::ZoneScale::default()))
            .is_none()
    );
}
