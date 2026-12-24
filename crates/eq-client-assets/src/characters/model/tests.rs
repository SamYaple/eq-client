use super::*;
use libeq::wld::parser::FrameTransform;

#[test]
fn animation_controller_uses_the_exact_authored_root_bone_name() {
    assert!(has_root_bone(["HEAD", "ROOT_BONE", "HAND"]));
    for names in [["ROOT"], ["root_bone"], ["HUMROOT_BONE_TRACK"], [""]] {
        assert!(!has_root_bone(names));
    }
}

#[test]
fn a_swing_takes_the_bones_the_program_s_two_controllers_name() {
    for (bone, older, newer) in [
        ("ABCNE_DAG", true, false),
        ("ABCBIR_DAG", true, false),
        ("ABCCH_DAG", true, false),
        ("ABCCHCHEST1_DAG", true, false),
        ("ABCCHCHEST_DAG", false, false),
        ("ABCPE_DAG", false, false),
        ("ABC_DAG", false, false),
        ("AB", false, false),
        ("NECK01", false, true),
        ("ARMR_WEAP", false, true),
        ("CHEST01", false, true),
        ("CHEST_CHEST01", false, false),
        ("ROOT_BONE", false, false),
    ] {
        assert_eq!(is_upper(bone, false), older, "{bone}");
        assert_eq!(is_upper(bone, true), newer, "{bone}");
    }
}

#[test]
fn models_without_movements_borrow_from_the_listed_model() {
    assert_eq!(animation_source("COM"), Some("DWM"));
    assert_eq!(animation_source("COF"), Some("DWF"));
    assert_eq!(animation_source("COK"), Some("DWM"));
    assert_eq!(animation_source("KOB"), Some("WER"));
    assert_eq!(animation_source("HUM"), Some("ELM"));
    assert_eq!(animation_source("FRF"), Some("FRM"));
    assert_eq!(animation_source("GNN"), None);
    assert_eq!(animation_source("CL"), None);
}

#[test]
fn every_donor_has_movements_of_its_own() {
    let models = (b'A'..=b'Z').flat_map(|a| {
        (b'A'..=b'Z').flat_map(move |b| {
            (b'0'..=b'Z').map(move |c| String::from_utf8(vec![a, b, c]).unwrap())
        })
    });
    let mut rows = 0;
    for model in models {
        if let Some(donor) = animation_source(&model) {
            rows += 1;
            assert_eq!(donor.len(), 3, "{model}");
            assert_ne!(donor, model);
            assert_eq!(animation_source(donor), None, "{model} -> {donor}");
        }
    }
    assert_eq!(rows, 100);
}

#[test]
fn own_tracks_win_and_borrowed_ones_fill_only_empty_bones() {
    let track = |angle: f32| AnimationTrack {
        frames: vec![LocalTransform {
            translation: Vec3::ZERO,
            rotation: Quat::from_rotation_z(angle),
            scale: 1.0,
        }],
        interval: 0.1,
    };
    let angle = |clips: &HashMap<String, Vec<Option<AnimationTrack>>>, bone: usize| {
        clips["L01"][bone]
            .as_ref()
            .map(|track| track.frames[0].rotation.to_axis_angle().1)
    };
    let mut clips = HashMap::new();
    // Inherited first, then the model's own: the own track replaces it.
    place_track(&mut clips, 3, "L01", 0, true, track(1.0));
    place_track(&mut clips, 3, "L01", 0, false, track(2.0));
    // Own first, then inherited: the own track stays.
    place_track(&mut clips, 3, "L01", 1, false, track(2.0));
    place_track(&mut clips, 3, "L01", 1, true, track(1.0));
    // A later archive's donor fills only the bone nothing holds.
    place_track(&mut clips, 3, "L01", 2, true, track(1.0));
    for (bone, expected) in [(0, 2.0), (1, 2.0), (2, 1.0)] {
        assert!((angle(&clips, bone).unwrap() - expected).abs() < 0.0001);
    }
}

#[test]
fn held_pose_keeps_final_frame_while_locomotion_still_loops() {
    let base = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let final_frame = LocalTransform {
        rotation: Quat::from_rotation_z(std::f32::consts::PI),
        ..base
    };
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: Vec::new(),
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None],
        base_pose: vec![base],
        clips: HashMap::from([(
            "P02".into(),
            vec![Some(AnimationTrack {
                frames: vec![base, final_frame],
                interval: 1.0,
            })],
        )]),
        skins: vec![Skin {
            influences: None,
            positions: vec![[1.0, 0.0, 0.0]],
            normals: vec![[1.0, 0.0, 0.0]],
            bones: vec![0],
        }],
        attachments: [Some(0), None, None],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    for time in [1.0, 1.5, 2.0, 10.0] {
        assert!((asset.pose_held("P02", time)[0].positions[0][0] + 1.0).abs() < 0.0001);
    }
    assert!((asset.pose("P02", 2.0)[0].positions[0][0] - 1.0).abs() < 0.0001);
    for time in [-1.0, f32::NAN] {
        assert!((asset.pose_held("P02", time)[0].positions[0][0] - 1.0).abs() < 0.0001);
    }
    assert!((asset.pose_held("missing", 10.0)[0].positions[0][0] - 1.0).abs() < 0.0001);
}

#[test]
fn a_clip_lasts_as_long_as_its_longest_track() {
    let still = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let track = |frames: usize, interval: f32| {
        Some(AnimationTrack {
            frames: vec![still; frames],
            interval,
        })
    };
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: Vec::new(),
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None, Some(0), Some(0)],
        base_pose: vec![still; 3],
        clips: HashMap::from([
            ("C05".into(), vec![track(4, 0.1), None, track(10, 0.08)]),
            ("L03".into(), vec![track(4, 0.1), None, track(11, 0.1)]),
            ("L04".into(), vec![track(14, 0.1), None, None]),
            ("L05".into(), vec![track(14, 0.1), None, None]),
            ("P02".into(), vec![track(1, 0.1), None, None]),
            ("P01".into(), vec![None, None, None]),
        ]),
        skins: Vec::new(),
        attachments: [None; 3],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    assert!((asset.clip_seconds("C05").unwrap() - 0.8).abs() < 0.0001);
    // The clips the program plays once end on their last frame, one
    // interval sooner than a loop of as many frames.
    assert!((asset.clip_seconds("L03").unwrap() - 1.0).abs() < 0.0001);
    assert!((asset.clip_seconds("L04").unwrap() - 1.3).abs() < 0.0001);
    assert!((asset.clip_seconds("L05").unwrap() - 1.4).abs() < 0.0001);
    assert!(asset.clip_seconds("P02").unwrap().abs() < 0.0001);
    for (code, once) in [
        ("L03", true),
        ("L04", true),
        ("L08", true),
        ("P02", true),
        ("P03", true),
        ("P04", true),
        ("P05", true),
        ("L01", false),
        ("L02", false),
        ("L05", false),
        ("L09", false),
        ("P01", false),
        ("P06", false),
        ("C03", false),
        ("D05", false),
        ("", false),
    ] {
        assert_eq!(plays_once(code), once, "{code}");
    }
    // A clip with no tracks, or none at all, has no length.
    assert_eq!(asset.clip_seconds("P01"), None);
    assert_eq!(asset.clip_seconds("C08"), None);
}

#[test]
fn a_clip_moves_the_body_only_with_a_track_below_the_root() {
    let still = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let track = || {
        Some(AnimationTrack {
            frames: vec![still; 2],
            interval: 0.1,
        })
    };
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: Vec::new(),
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None, Some(0), Some(1)],
        base_pose: vec![still; 3],
        clips: HashMap::from([
            // The root's track only, as a gnoll's walk.
            ("L01".into(), vec![track(), None, None]),
            ("L02".into(), vec![track(), None, track()]),
        ]),
        skins: Vec::new(),
        attachments: [None; 3],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    assert!(!asset.clip_moves_body("L01"));
    assert!(asset.clip_moves_body("L02"));
    assert!(!asset.clip_moves_body("L09"));
}

#[test]
fn fixed_point_translation_and_quaternion_have_independent_scales() {
    let frame = FrameTransform {
        rotate_denominator: 100,
        rotate_x_numerator: 0,
        rotate_y_numerator: 0,
        rotate_z_numerator: 100,
        shift_x_numerator: 512,
        shift_y_numerator: 0,
        shift_z_numerator: 0,
        shift_denominator: 128,
    };
    let point = LocalTransform::decode(&frame)
        .matrix()
        .transform_point3(Vec3::X);
    assert!((point - Vec3::new(2.0, 0.5, 0.0)).length() < 0.0001);
}

#[test]
fn attachment_points_are_found_by_bone_name_for_this_model() {
    let bones = [
        "HUMPE_TRACK",
        "HUMR_POINT_TRACK",
        "HUML_POINT_DAG",
        "HUMSHIELD_POINT_TRACK",
        "ELMR_POINT_TRACK",
    ];
    assert_eq!(
        attachment_bone(&bones, "HUM", Attachment::RightHand),
        Some(1)
    );
    assert_eq!(
        attachment_bone(&bones, "HUM", Attachment::LeftHand),
        Some(2)
    );
    assert_eq!(attachment_bone(&bones, "HUM", Attachment::Shield), Some(3));
    assert_eq!(
        attachment_bone(&bones, "ELM", Attachment::RightHand),
        Some(4)
    );
    assert_eq!(attachment_bone(&bones, "ELM", Attachment::Shield), None);
}

#[test]
fn attachments_come_in_the_poses_frame() {
    // A bone raised along WLD up (Z) holds its item up the renderer's Y.
    let base = LocalTransform {
        translation: Vec3::new(0.0, 0.0, 5.0),
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: Vec::new(),
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None],
        base_pose: vec![base],
        clips: HashMap::new(),
        skins: Vec::new(),
        attachments: [Some(0), None, None],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    let (_, attachments) = asset.pose_with_attachments("", 0.0, true, &[]);
    let hand = attachments[Attachment::RightHand.index()].unwrap();
    assert!((hand.transform_point3(Vec3::ZERO) - Vec3::new(0.0, 5.0, 0.0)).length() < 0.0001);
    assert!(attachments[Attachment::Shield.index()].is_none());
}

#[test]
fn the_top_is_the_drawn_heads_else_the_highest_drawn_point() {
    let at = |heights: &[f32]| Skin {
        influences: None,
        positions: heights.iter().map(|y| [0.0, *y, 0.0]).collect(),
        normals: vec![[0.0, 1.0, 0.0]; heights.len()],
        bones: vec![0; heights.len()],
    };
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: vec![Piece::Body(0), Piece::Head(0), Piece::Head(1)],
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None],
        base_pose: Vec::new(),
        clips: HashMap::new(),
        skins: vec![at(&[0.0, 6.0]), at(&[3.0, 4.5]), at(&[5.0])],
        attachments: [None; 3],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    let still = [Mat4::IDENTITY];
    // Arms raised over a lowered head: the name stays with the head.
    assert_eq!(asset.top(&still, &[true, true, false]), Some(4.5));
    // A helmed head drawn instead of the bare one.
    assert_eq!(asset.top(&still, &[true, false, true]), Some(5.0));
    // No head drawn: the top of what is.
    assert_eq!(asset.top(&still, &[true, false, false]), Some(6.0));
    assert_eq!(asset.top(&still, &[false, false, false]), None);
    // The joints place the points: a head lifted by 2.
    let lifted = [Mat4::from_translation(Vec3::Y * 2.0)];
    assert_eq!(asset.top(&lifted, &[true, true, false]), Some(6.5));
}

#[test]
fn a_model_stands_on_the_lowest_point_its_standing_clip_reaches() {
    // A foot hung a unit under a hip bone, which the standing clip
    // lowers by half a unit and back.
    let hip = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let lowered = LocalTransform {
        translation: Vec3::NEG_Z * 0.5,
        ..hip
    };
    // In the renderer's frame, where skins hold their vertices.
    let foot = [0.0, -1.0, 0.0];
    let model = |clips: HashMap<String, Vec<Option<AnimationTrack>>>| {
        let mut asset = CharacterAsset {
            name: "synthetic".into(),
            primitives: vec![ZonePrimitive {
                positions: vec![[0.0; 3]],
                normals: vec![[0.0, 1.0, 0.0]],
                texture_coordinates: Vec::new(),
                indices: Vec::new(),
                texture: None,
                material_mode: MaterialMode::Opaque,
                light: Vec::new(),
            }],
            textures: Vec::new(),
            materials: vec![None],
            pieces: vec![Piece::Body(0)],
            source: PathBuf::new(),
            graphics: None,
            origin: None,
            luclin: false,
            root_bone: false,
            upper: Vec::new(),
            catalog: HashMap::new(),
            parents: vec![None, Some(0)],
            base_pose: vec![hip, hip],
            clips,
            skins: vec![Skin {
                influences: None,
                positions: vec![foot],
                normals: vec![[0.0, 1.0, 0.0]],
                bones: vec![1],
            }],
            attachments: [None; 3],
            spell_points: [None; 10],
            cosmetics: [None; 2],
            head: None,
            collision_definition: None,
            eqg: None,
        };
        let pose = asset.pose("", 0.0);
        asset.primitives[0].positions = pose[0].positions.clone();
        asset
    };
    let standing = HashMap::from([(
        STANDING_CLIP.into(),
        vec![
            None,
            Some(AnimationTrack {
                frames: vec![hip, lowered],
                interval: 1.0,
            }),
        ],
    )]);
    let asset = model(standing);
    assert_eq!(asset.span().map(|(bottom, _)| bottom), Some(-1.0));
    let soles = asset.standing_bottom().unwrap();
    assert!((soles + 1.5).abs() < 1e-5, "{soles}");
    // Without a standing clip, the base pose's bottom.
    assert_eq!(model(HashMap::new()).standing_bottom(), Some(-1.0));
}

#[test]
fn joints_place_the_bind_vertices_where_wld_skinning_puts_them() {
    // One bone turned, scaled and moved in WLD space, as a track frame is.
    let bone = LocalTransform {
        translation: Vec3::new(1.0, -2.0, 3.0),
        rotation: Quat::from_rotation_z(0.7) * Quat::from_rotation_x(-0.4),
        scale: 1.5,
    };
    let libeq_position = [0.3, -1.2, 2.5];
    let libeq_normal = [0.0, 0.6, 0.8];
    let asset = CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: vec![Piece::Body(0)],
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None],
        base_pose: vec![bone],
        clips: HashMap::new(),
        skins: vec![Skin {
            influences: None,
            positions: vec![crate::render(libeq_position)],
            normals: vec![crate::render(libeq_normal)],
            bones: vec![0],
        }],
        attachments: [None; 3],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    };
    // Skinning in WLD space, then converting to the renderer's frame.
    let wld = bone.matrix();
    let expected_position =
        eq_client_axes::from_wld(wld.transform_point3(crate::wld(libeq_position)));
    let expected_normal =
        eq_client_axes::from_wld(wld.transform_vector3(crate::wld(libeq_normal)).normalize());
    let joints = asset.joints("", 0.0, true);
    assert_eq!(asset.bone_count(), 1);
    let skin = asset.skin(0).unwrap();
    let placed = joints[skin.bones[0]].transform_point3(Vec3::from_array(skin.positions[0]));
    assert!((placed - expected_position).length() < 1e-5);
    let pose = &asset.pose("", 0.0)[0];
    assert!((Vec3::from_array(pose.positions[0]) - expected_position).length() < 1e-5);
    assert!((Vec3::from_array(pose.normals[0]) - expected_normal).length() < 1e-5);
    // A joint is a turn, a uniform scale and a move, which a transform
    // holds as it is.
    let (scale, _, _) = joints[0].to_scale_rotation_translation();
    assert!((scale - Vec3::splat(1.5)).length() < 1e-5);
    assert!(asset.skin(1).is_none());
}

#[test]
fn mesh_names_say_which_body_or_head_they_are() {
    assert_eq!(Piece::of("HUM", "HUM_DMSPRITEDEF"), Piece::Body(0));
    assert_eq!(Piece::of("HUM", "HUM01_DMSPRITEDEF"), Piece::Body(1));
    assert_eq!(Piece::of("HUM", "HUMHE00_DMSPRITEDEF"), Piece::Head(0));
    assert_eq!(Piece::of("HUM", "HUMHE03_DMSPRITEDEF"), Piece::Head(3));
    for other in [
        "ELF_DMSPRITEDEF",
        "HUMHE3_DMSPRITEDEF",
        "HUMXX_DMSPRITEDEF",
        "HUM1A_DMSPRITEDEF",
        "HUM01",
    ] {
        assert_eq!(Piece::of("HUM", other), Piece::Fixed, "{other}");
    }
    assert!(Piece::Fixed.base() && Piece::Head(0).base() && !Piece::Body(1).base());
}

#[test]
fn child_inherits_parent_rotation_and_translation() {
    let local = [
        Mat4::from_translation(Vec3::X),
        Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
    ];
    let world = compose_hierarchy(&local, &[Some(1), None]);
    assert!((world[0].transform_point3(Vec3::ZERO) - Vec3::Y).length() < 0.0001);
}

/// A root bone that turns a quarter round its upright between the two
/// frames of clip `TURN`, with a child bone two units out along its side.
fn turning() -> CharacterAsset {
    let still = LocalTransform {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let out = LocalTransform {
        translation: Vec3::new(2.0, 0.0, 0.0),
        ..still
    };
    let turned = LocalTransform {
        rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        ..still
    };
    CharacterAsset {
        name: "synthetic".into(),
        primitives: Vec::new(),
        textures: Vec::new(),
        materials: Vec::new(),
        pieces: Vec::new(),
        source: PathBuf::new(),
        graphics: None,
        origin: None,
        luclin: false,
        root_bone: false,
        upper: Vec::new(),
        catalog: HashMap::new(),
        parents: vec![None, Some(0)],
        base_pose: vec![still, out],
        clips: HashMap::from([(
            "TURN".into(),
            vec![
                Some(AnimationTrack {
                    frames: vec![still, turned],
                    interval: 1.0,
                }),
                None,
            ],
        )]),
        skins: Vec::new(),
        attachments: [None; 3],
        spell_points: [None; 10],
        cosmetics: [None; 2],
        head: None,
        collision_definition: None,
        eqg: None,
    }
}

#[test]
fn a_pose_blends_toward_another_bone_by_bone_and_keeps_a_limbs_length() {
    let asset = turning();
    let from = asset.bone_pose("TURN", 0.0, false);
    let to = asset.bone_pose("TURN", 1.0, false);
    assert_ne!(from, to);
    // A clip's joints are its pose's, chained.
    assert_eq!(asset.joints_of(&to), asset.joints("TURN", 1.0, false));
    // None of the way, all of it, and a share that is no number.
    assert_eq!(from.toward(&to, 0.0), from);
    assert_eq!(from.toward(&to, -1.0), from);
    assert_eq!(from.toward(&to, f32::NAN), from);
    assert_eq!(from.toward(&to, 1.0), to);
    assert_eq!(from.toward(&to, 2.0), to);
    // Halfway the root has turned an eighth round, and the child is still
    // two units from it: blending the finished joints would pull it in.
    let end = |joints: &[Mat4]| joints[1].transform_point3(Vec3::ZERO);
    let half = end(&asset.joints_of(&from.toward(&to, 0.5)));
    let eighth = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4) * Vec3::new(2.0, 0.0, 0.0);
    assert!((half - eq_client_axes::from_wld(eighth)).length() < 1e-5);
    assert!((half.length() - 2.0).abs() < 1e-5);
    let straight = end(&asset.joints_of(&from)).lerp(end(&asset.joints_of(&to)), 0.5);
    assert!(straight.length() < 1.5);
    // A quarter of the way is a quarter of the turn.
    let quarter = end(&asset.joints_of(&from.toward(&to, 0.25)));
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_8) * Vec3::new(2.0, 0.0, 0.0);
    assert!((quarter - eq_client_axes::from_wld(turn)).length() < 1e-5);
}

#[test]
fn a_pose_of_another_skeleton_is_not_blended_or_chained() {
    let asset = turning();
    let pose = asset.bone_pose("TURN", 1.0, false);
    let mut other = turning();
    other.parents.push(Some(1));
    other.base_pose.push(other.base_pose[1]);
    let longer = other.bone_pose("", 0.0, false);
    // Nothing to blend with: the pose asked for comes back whole.
    assert_eq!(pose.toward(&longer, 0.5), longer);
    assert_eq!(longer.toward(&pose, 0.5), pose);
    // And a skeleton chains only its own poses, else its base pose.
    assert_eq!(asset.joints_of(&longer), asset.joints("", 0.0, false));
    assert_eq!(asset.joints_of(&pose), asset.joints("TURN", 1.0, false));
}

#[test]
fn spell_points_resolve_named_and_classic_tracks_without_replacing_missing_limbs() {
    let names = [
        "HUMROOT_TRACK",
        "HUMCH_TRACK",
        "humhehead_track",
        "HUMR_POINT_DAG",
        "SPELLPOINT_CHEST",
        "HUMSPELL_POINT_TRACK",
        "HUMBOFOOTL_TRACK",
        "SPELLPOINT_LEYE",
    ];
    let parents = [
        None,
        Some(0),
        Some(1),
        Some(0),
        Some(1),
        Some(0),
        Some(0),
        Some(2),
    ];
    assert_eq!(
        spell_points(&names, "HUM", &parents),
        [
            Some(0),
            Some(4),
            Some(2),
            Some(5),
            Some(3),
            Some(6),
            None,
            Some(7),
            None,
            Some(2)
        ]
    );
}

#[test]
fn chest_point_uses_authored_alias_priority_independent_of_bone_order() {
    // EQGraphicsDX9.dll 0x10046a41..0x10046bdd.
    let names = ["HUMROOT_TRACK", "HUMCH_TRACK", "HUMCHEST_POINT_TRACK"];
    let parents = [None, Some(0), Some(0)];
    assert_eq!(spell_points(&names, "HUM", &parents)[1], Some(2));
    assert_eq!(spell_points(&names[..2], "HUM", &parents[..2])[1], Some(1));
    assert_eq!(spell_points(&names[..1], "HUM", &parents[..1])[1], None);
    let names = ["HUMCH_TRACK", "HUMCHEST_POINT_TRACK", "SPELLPOINT_CHEST"];
    assert_eq!(spell_points(&names, "HUM", &parents)[1], Some(2));
}

// A real WLD with one bone, an authored material and a translated skin.
fn rig_world(tag: &str, shift: i16, method: u32) -> Vec<u8> {
    use crate::test_world::{
        Coordinates, OLD_FORMAT, WorldFile, material, palette, skinned_triangle,
    };
    let words = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    let mut w = WorldFile::new(OLD_FORMAT);
    let m = w.name("CLOTH_MDF");
    let m = w.fragment(0x30, material(m, method));
    let p = w.name("BODY_MP");
    let p = w.fragment(0x31, palette(p, m));
    let name = w.name(&format!("{tag}_DMSPRITEDEF"));
    let tri = w.fragment(
        0x36,
        skinned_triangle(
            name,
            p,
            &Coordinates::Old([(0, 0), (256, 0), (0, 256)]),
            1,
            &[(3, 0)],
        ),
    );
    let sprite = w.fragment(0x2d, words(&[0, tri.cast_unsigned(), 0]));
    let name = w.name("ROOT_TRACKDEF");
    let mut def = words(&[name.cast_unsigned(), 8, 1]);
    for v in [16384_i16, 0, 0, 0, shift, 0, 0, 256] {
        def.extend(v.to_le_bytes());
    }
    let def = w.fragment(0x12, def);
    let name = w.name(&format!("{tag}_TRACK"));
    let track = w.fragment(0x13, words(&[name.cast_unsigned(), def.cast_unsigned(), 0]));
    let bone = w.name("ROOT_BONE");
    let name = w.name(&format!("{tag}_HS_DEF"));
    w.fragment(
        0x10,
        words(&[
            name.cast_unsigned(),
            0x200,
            1,
            0,
            bone.cast_unsigned(),
            0,
            track.cast_unsigned(),
            0,
            0,
            1,
            sprite.cast_unsigned(),
            0,
        ]),
    );
    w.bytes()
}

fn pack_rig(tag: &str, shift: i16, method: u32) -> Vec<u8> {
    crate::test_world::archive(&[("global_chr.wld", rig_world(tag, shift, method))])
}

#[test]
fn damaged_character_worlds_never_expose_invalid_draws() {
    let root = crate::graphics_packs::tests::Installation::new();
    let path = root.0.join("global_chr.s3d");
    let original = rig_world("HUM", 0, 0x8000_0001);
    // The rig has no external textures. Reuse the same S3D for the archive
    // reader and vary just the parsed model, without thousands of file writes.
    std::fs::write(&path, pack_rig("HUM", 0, 0x8000_0001)).unwrap();
    let read = |bytes: &[u8]| {
        let world = Wld::from(WldDoc::parse(bytes).ok()?);
        let parsed = super::super::CharacterArchives::default();
        let entry = super::super::Parsed::default();
        *entry.lock().unwrap() = Some(Arc::new(world));
        parsed.archives.lock().unwrap().insert(path.clone(), entry);
        load_with_donors(&path, "HUM", &[], &parsed).ok()
    };
    let intact = read(&original).unwrap();
    assert_eq!(intact.primitives[0].indices.len(), 3);
    let mut damaged = original.clone();
    for (offset, &byte) in original.iter().enumerate() {
        if let Some(asset) = read(&original[..offset]) {
            check_draws(&asset, offset, None);
        }
        for replacement in [0, 255, byte ^ 1, byte ^ 128, byte.wrapping_add(1), 127] {
            if replacement != byte {
                damaged[offset] = replacement;
                if let Some(asset) = read(&damaged) {
                    check_draws(&asset, offset, Some(replacement));
                }
            }
        }
        damaged[offset] = byte;
    }
}

/// A WLD of movements alone: a track of so many frames for each name.
fn movements_world(tracks: &[(&str, u32)]) -> Vec<u8> {
    use crate::test_world::{OLD_FORMAT, WorldFile};
    let mut w = WorldFile::new(OLD_FORMAT);
    for (track, frames) in tracks {
        let mut def = [0, 8, *frames].map(u32::to_le_bytes).concat();
        for _ in 0..*frames {
            for v in [16384_i16, 0, 0, 0, 0, 0, 0, 256] {
                def.extend(v.to_le_bytes());
            }
        }
        let def = w.fragment(0x12, def);
        let name = w.name(track);
        w.fragment(
            0x13,
            [name.cast_unsigned(), def.cast_unsigned(), 0]
                .map(u32::to_le_bytes)
                .concat(),
        );
    }
    w.bytes()
}

/// The program looks each clip up by its name over all its archives, and the
/// first that has it gives it whole.
#[test]
fn a_model_takes_the_later_movements_it_lacks_from_their_own_archive() {
    let root = crate::graphics_packs::tests::Installation::new();
    let write = |stem: &str, world: Vec<u8>| {
        let packed = crate::test_world::archive(&[(&format!("{stem}.wld"), world)]);
        std::fs::write(root.0.join(format!("{stem}.s3d")), packed).unwrap();
    };
    write("global2_chr", movements_world(&[("P01ELM_TRACK", 2)]));
    write(
        "global3_chr",
        movements_world(&[("P01ELM_TRACK", 3), ("P08ELM_TRACK", 4)]),
    );
    write("global4_chr", movements_world(&[("O01ELM_TRACK", 5)]));
    // The clips' frames, a tenth of a second each. A human borrows from the
    // elf: its stance from the first archive that lends any, and what that
    // lacks from the later movements. The elf has those of its own, and a
    // gnoll none.
    for (model, stance, relaxed) in [
        ("HUM", Some(0.2), Some(0.4)),
        ("ELM", Some(0.3), Some(0.4)),
        ("GNN", None, None),
    ] {
        write("global_chr", rig_world(model, 0, 0x8000_0001));
        let parsed = super::super::CharacterArchives::default();
        let asset = super::super::load_global_character(&root.0, model, &parsed).unwrap();
        for (clip, seconds) in [("P01", stance), ("P08", relaxed), ("O01", None)] {
            assert_eq!(asset.clip_seconds(clip), seconds, "{model} {clip}");
        }
    }
}

fn check_draws(asset: &CharacterAsset, offset: usize, replacement: Option<u8>) {
    for part in &asset.primitives {
        let count = part.positions.len();
        assert_eq!(part.normals.len(), count);
        assert_eq!(part.texture_coordinates.len(), count);
        assert!(part.light.is_empty() || part.light.len() == count);
        assert!(part.texture.is_none_or(|i| i < asset.textures.len()));
        assert_eq!(part.indices.len() % 3, 0);
        assert!(
            part.indices.iter().all(|&i| (i as usize) < count),
            "invalid triangle at {offset}, {replacement:?}"
        );
        assert!(
            part.positions.iter().flatten().all(|p| p.is_finite()),
            "invalid position at {offset}, {replacement:?}"
        );
    }
    let _ = asset.pose("", 0.0);
    let _ = asset.pose_held("C01", 3.0);
}

#[test]
fn model_apply_reloads_the_winning_rig_and_material_then_restores_the_original() {
    use crate::{
        GraphicsPacks,
        characters::{CharacterArchives, load_installed_character_with_graphics},
    };
    let root = crate::graphics_packs::tests::Installation::new();
    let original = root.0.join("global_chr.s3d");
    std::fs::write(&original, pack_rig("HUM", 0, 0x8000_0001)).unwrap();
    root.put("a/global_chr.s3d", &pack_rig("HUM", 256, 0x8000_0013));
    root.put("b/global_chr.s3d", &pack_rig("HUM", 512, 0x8000_0017));
    root.put("other/global_chr.s3d", &pack_rig("ELM", 768, 0x8000_0001));
    let cache = CharacterArchives::default();
    let select = |names: &[&str]| {
        GraphicsPacks::open(
            &root.0,
            &names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        )
        .unwrap()
    };
    let stock = load_installed_character_with_graphics(&root.0, None, "HUM", &cache, &[]).unwrap();
    let a = stock.reloaded_graphics(&select(&["b", "a"])).unwrap();
    let b = a.reloaded_graphics(&select(&["a", "b", "other"])).unwrap();
    for (id, asset) in [("a", &a), ("b", &b)] {
        assert_eq!(
            asset.source(),
            root.0.join(format!("graphics/packs/{id}/global_chr.s3d"))
        );
        assert_eq!(asset.bone_count(), 1);
        assert_eq!(asset.installed_height(), stock.height());
    }
    assert_ne!(a.primitives[0].material_mode, b.primitives[0].material_mode);
    assert_ne!(a.joints("", 0., false), b.joints("", 0., false));
    root.put("b/global_chr.s3d", &pack_rig("HUM", 1024, 0x8000_0013));
    let updated = b.reloaded_graphics(&select(&["a", "b", "other"])).unwrap();
    assert_eq!(updated.source(), b.source());
    assert_ne!(updated.joints("", 0., false), b.joints("", 0., false));
    assert!(updated.has_model_overlay());
    let back = updated.reloaded_graphics(&select(&[])).unwrap();
    assert!(!back.has_model_overlay());
    assert_eq!(back.source(), original);
    assert_eq!(back.joints("", 0., false), stock.joints("", 0., false));
    let elf =
        load_installed_character_with_graphics(&root.0, None, "ELM", &cache, &["other".into()])
            .unwrap();
    assert!(elf.collision_definition().is_none());
    assert!(elf.pack_only());
    assert!(elf.reloaded_graphics(&select(&[])).is_err());
}

fn packed_character(root: &crate::graphics_packs::tests::Installation) -> CharacterAsset {
    use crate::{graphics_packs::tests::png, test_world::archive};
    let mut model = turning();
    model.source = root.0.join("global_chr.s3d");
    std::fs::write(
        &model.source,
        archive(&[("coat.bmp", png(2)), ("other.bmp", png(3))]),
    )
    .unwrap();
    model
        .textures
        .push(crate::decode_texture("face.bmp", &png(1), true).unwrap());
    for (name, member) in [("COAT", "coat.bmp"), ("OTHER", "other.bmp")] {
        model
            .catalog
            .insert(name.into(), (Some(member.into()), MaterialMode::Opaque));
    }
    root.put(
        "low/global_chr.s3d",
        &archive(&[
            ("global_chr.wld", vec![0]),
            ("face.bmp", png(4)),
            ("coat.bmp", png(5)),
        ]),
    );
    root.put("high/global_chr.s3d/coat.bmp", &png(6));
    root.put("high/qeynos_chr.s3d/face.bmp", &png(7));
    root.put("high/global_chr.s3d/unknown.bmp", &png(8));
    model
}

#[test]
fn changing_the_live_character_pack_starts_with_installed_pixels_and_a_fresh_outfit_reader() {
    use crate::{graphics_packs::tests::png, test_world::archive};
    let root = crate::graphics_packs::tests::Installation::new();
    let model = packed_character(&root);
    let write_stock = |red| {
        std::fs::write(
            model.source(),
            archive(&[
                ("face.bmp", png(red)),
                ("coat.bmp", png(2)),
                ("other.bmp", png(3)),
            ]),
        )
        .unwrap();
    };
    write_stock(1);
    let selection = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        crate::GraphicsPacks::open(&root.0, &ids).unwrap()
    };
    let old = model.clone().with_graphics(&selection(&["low"])).unwrap();
    let check = |asset: &CharacterAsset, base: u8, coat: u8| {
        assert_eq!(asset.source(), model.source());
        assert_eq!(asset.animation_codes(), model.animation_codes());
        assert_eq!(asset.joints("", 0.0, false), model.joints("", 0.0, false));
        assert_eq!(asset.textures[0].rgba8[0], base);
        assert_eq!(
            asset.material_texture("coat").unwrap().unwrap().0.rgba8[0],
            coat
        );
    };
    check(&old, 4, 5);
    let path = root.0.join("graphics/packs/low/global_chr.s3d");
    std::fs::rename(&path, path.with_file_name("previous.s3d")).unwrap();
    root.put(
        "low/global_chr.s3d",
        &archive(&[("face.bmp", png(9)), ("coat.bmp", png(10))]),
    );
    check(&old.reloaded_graphics(&selection(&["low"])).unwrap(), 9, 10);
    check(&old, 4, 5);
    let high = old.reloaded_graphics(&selection(&["high"])).unwrap();
    check(&high, 1, 6);
    let plain = old.reloaded_graphics(&selection(&[])).unwrap();
    check(&plain, 1, 2);
    // The installed archive itself may also have changed since loading.
    write_stock(11);
    check(&plain.reloaded_graphics(&selection(&[])).unwrap(), 11, 2);
    root.put("high/global_chr.s3d/face.bmp", b"bad");
    assert!(matches!(
        old.reloaded_graphics(&selection(&["high"])),
        Err(crate::LoadError::GraphicsPack(_))
    ));
    check(&old, 4, 5);
    root.put("high/global_chr.s3d/face.bmp", &png(12));
    let repaired = high.reloaded_graphics(&selection(&["high"])).unwrap();
    check(&repaired, 12, 6);
    std::fs::write(model.source(), archive(&[("coat.bmp", png(2))])).unwrap();
    assert!(repaired.reloaded_graphics(&selection(&[])).is_err());
    check(&old, 4, 5);
}

#[test]
fn character_packs_keep_the_chosen_archive_for_base_and_later_materials() {
    let root = crate::graphics_packs::tests::Installation::new();
    let model = packed_character(&root);
    let color = |asset: &CharacterAsset, name| {
        let (texture, mode) = asset.material_texture(name).unwrap().unwrap();
        assert_eq!(mode, MaterialMode::Opaque);
        texture.rgba8[0]
    };
    assert_eq!(color(&model, "coat"), 2);
    for (ids, base, coat) in [
        (vec![], 1, 2),
        (vec!["low".into(), "high".into()], 4, 6),
        (vec!["high".into(), "low".into()], 4, 5),
    ] {
        let packs = crate::GraphicsPacks::open(&root.0, &ids).unwrap();
        let loaded = model.clone().with_graphics(&packs).unwrap();
        assert_eq!(loaded.source(), model.source());
        assert_eq!(loaded.animation_codes(), model.animation_codes());
        assert_eq!(loaded.textures[0].rgba8[0], base);
        assert_eq!(color(&loaded.clone(), "coat"), coat);
        assert_eq!(color(&loaded, "other"), 3);
        assert!(loaded.material_texture("unknown").unwrap().is_none());
    }
}

#[test]
fn character_packs_report_a_broken_replacement_without_changing_models() {
    let root = crate::graphics_packs::tests::Installation::new();
    let model = packed_character(&root);
    root.put("broken/global_chr.s3d/coat.bmp", b"bad coat");
    let packs = crate::GraphicsPacks::open(&root.0, &["broken".into()]).unwrap();
    let loaded = model.clone().with_graphics(&packs).unwrap();
    assert!(matches!(
        loaded.material_texture("coat"),
        Err(LoadError::GraphicsPack(_))
    ));
    root.put("broken/global_chr.s3d/face.bmp", b"bad face");
    assert!(matches!(
        model.with_graphics(&packs),
        Err(LoadError::GraphicsPack(_))
    ));
}

#[test]
fn a_broken_outfit_overlay_keeps_the_installed_selected_material_and_other_overrides() {
    let root = crate::graphics_packs::tests::Installation::new();
    let model = packed_character(&root);
    root.put("high/global_chr.s3d/coat.bmp", b"bad coat");
    root.put(
        "high/global_chr.s3d/other.bmp",
        &crate::graphics_packs::tests::png(12),
    );
    let packs = crate::GraphicsPacks::open(&root.0, &["low".into(), "high".into()]).unwrap();
    let loaded = model.with_graphics(&packs).unwrap();
    let mut reports = 0;
    let (coat, mode) = loaded
        .outfit_texture("coat", |_| reports += 1)
        .unwrap()
        .unwrap();
    assert_eq!(reports, 1);
    assert_eq!(mode, MaterialMode::Opaque);
    assert_eq!(coat.rgba8[0], 2);
    assert_eq!(loaded.textures[0].rgba8[0], 4);
    let other = loaded
        .outfit_texture("other", |_| panic!("healthy overlay"))
        .unwrap()
        .unwrap();
    assert_eq!(other.0.rgba8[0], 12);
    assert!(
        loaded
            .outfit_texture("unknown", |_| panic!("missing material"))
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        loaded.material_texture("coat"),
        Err(LoadError::GraphicsPack(_))
    ));
}

#[test]
fn outfit_lookups_share_the_open_pack_until_the_model_is_reloaded() {
    use crate::{graphics_packs::tests::png, test_world::archive};
    let root = crate::graphics_packs::tests::Installation::new();
    let model = packed_character(&root);
    let load = || {
        let packs = crate::GraphicsPacks::open(&root.0, &["low".into()]).unwrap();
        model.clone().with_graphics(&packs).unwrap()
    };
    let coat = |asset: &CharacterAsset| asset.material_texture("coat").unwrap().unwrap().0.rgba8[0];
    let first = load();
    assert_eq!(first.textures[0].rgba8[0], 4);
    let copy = first.clone();
    let path = root.0.join("graphics/packs/low/global_chr.s3d");
    std::fs::rename(&path, path.with_file_name("previous.s3d")).unwrap();
    root.put(
        "low/global_chr.s3d",
        &archive(&[("face.bmp", png(9)), ("coat.bmp", png(10))]),
    );

    // The first outfit request is after the replacement, even on the clone.
    assert_eq!(coat(&copy), 5);
    let second = load();
    assert_eq!(second.textures[0].rgba8[0], 9);
    assert_eq!(coat(&second), 10);
    assert_eq!(coat(&first), 5);
}

#[test]
fn luclin_characters_keep_installed_base_and_outfit_textures() {
    let root = crate::graphics_packs::tests::Installation::new();
    let mut model = packed_character(&root);
    model.set_luclin(true);
    let packs = crate::GraphicsPacks::open(&root.0, &["low".into()]).unwrap();
    let loaded = model.with_graphics(&packs).unwrap();
    assert_eq!(loaded.textures[0].rgba8[0], 1);
    assert_eq!(
        loaded.material_texture("coat").unwrap().unwrap().0.rgba8[0],
        2
    );
}
