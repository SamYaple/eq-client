//! Every window a first login shows, from its official first-run place.
use super::*;

const OPEN: [WindowId; 9] = [
    WindowId::Player,
    WindowId::Target,
    WindowId::Group,
    WindowId::Spells,
    WindowId::Actions,
    WindowId::Chat,
    WindowId::Compass,
    WindowId::Effects,
    WindowId::ActionsWindow,
];

/// The windows of a first login that still cover another, once settled.
fn covered_at(directory: &std::path::Path, skin: &str, screen: UVec2) -> Vec<String> {
    let mut scene = Scene::new(directory, skin, screen, 100, 1.0);
    // Neither short effects nor the client's own Status panel show yet.
    let [group, effects, songs, status] = scene.neighbors;
    for closed in [songs, status] {
        scene.app.world_mut().despawn(closed);
    }
    let windows = OPEN.map(|id| {
        let entity = match id {
            WindowId::Group => group,
            WindowId::Effects => effects,
            WindowId::ActionsWindow => scene.actions,
            _ => protected::add(&mut scene, id),
        };
        (id, entity)
    });
    scene.settle();
    for (id, entity) in windows {
        let drawn = scene.app.world().get::<crate::skinned::Drawn>(entity);
        assert!(drawn.is_some(), "{skin} {screen:?} {id:?} is not drawn");
    }
    scene.enable();
    // One window moves at a time, once the last move is measured.
    for _ in 0..4 {
        scene.settle();
    }
    let mut places: Vec<_> = windows
        .iter()
        .map(|&(id, entity)| (format!("{id:?}"), scene.rect(entity)))
        .collect();
    places.push(("EQ button".into(), scene.rect(scene.launcher)));
    let settled = places.clone();
    scene.settle();
    for ((id, entity), (_, place)) in windows.iter().zip(&settled) {
        assert_eq!(scene.rect(*entity), *place, "{skin} {screen:?} {id:?}");
    }
    let mut covered = Vec::new();
    for (index, (id, place)) in places.iter().enumerate() {
        assert!(place.size().min_element() > 0., "{skin} {screen:?} {id}");
        for (other, theirs) in &places[index + 1..] {
            if overlaps(*place, *theirs) {
                covered.push(format!(
                    "{skin} {screen:?}: {id} {place:?} and {other} {theirs:?}"
                ));
            }
        }
    }
    covered
}

/// The same at common screen sizes.
fn covered(directory: &std::path::Path, skin: &str) -> Vec<String> {
    [
        (800, 600),
        (1000, 900),
        (1024, 768),
        (1280, 720),
        (1280, 960),
        (1600, 900),
        (1920, 1080),
    ]
    .into_iter()
    .flat_map(|(width, height)| covered_at(directory, skin, UVec2::new(width, height)))
    .collect()
}

/// The windows the inventory opens with that cover it although the screen has
/// room for both, each opened together with it.
fn inventory_covered(directory: &std::path::Path, skin: &str) -> Vec<String> {
    let mut covered = Vec::new();
    for (width, height) in [(1024, 768), (1280, 720), (1600, 900), (1920, 1080)] {
        let mut scene = Scene::new(directory, skin, UVec2::new(width, height), 100, 1.0);
        scene.enable();
        for id in [
            WindowId::Merchant,
            WindowId::Bank,
            WindowId::Give,
            WindowId::Trade,
            WindowId::Loot,
        ] {
            let windows = [id, WindowId::Inventory].map(|id| protected::add(&mut scene, id));
            for _ in 0..2 {
                scene.settle();
            }
            let [other, inventory] = windows.map(|window| scene.rect(window));
            println!("{skin} {width}x{height} {id:?} {other:?} Inventory {inventory:?}");
            let both = other.size() + inventory.size() + Vec2::ONE;
            let fits = both.cmple(UVec2::new(width, height).as_vec2()).any();
            if !(other.size().min_element() > 0.0 && inventory.size().min_element() > 0.0)
                || fits && overlaps(other, inventory)
            {
                covered.push(format!(
                    "{skin} {width}x{height}: {id:?} {other:?} and Inventory {inventory:?}"
                ));
            }
            for window in windows {
                scene.app.world_mut().despawn(window);
            }
            scene.settle();
        }
    }
    covered
}

/// The installed skins.
pub(super) fn check(directory: &std::path::Path) {
    let found = ["default", "velious"].map(|skin| {
        let mut found = covered(directory, skin);
        found.extend(inventory_covered(directory, skin));
        found
    });
    assert!(found.concat().is_empty(), "{}", found.concat().join("\n"));
}

/// A window's file, its screen, and where the skins place it on the screen of
/// 640 by 480 they were made for.
const PLACED: [(&str, &str, [i32; 2]); 9] = [
    ("EQUI_PlayerWindow.xml", "PlayerWindow", [516, 0]),
    ("EQUI_TargetWindow.xml", "TargetWindow", [516, 242]),
    ("EQUI_GroupWindow.xml", "GroupWindow", [516, 78]),
    ("EQUI_ActionsWindow.xml", "ActionsWindow", [516, 292]),
    ("EQUI_HotButtonWnd.xml", "HotButtonWnd", [0, 230]),
    ("EQUI_CastSpellWnd.xml", "CastSpellWnd", [0, 25]),
    ("EQUI_ChatWindow.xml", "ChatWindow", [95, 280]),
    ("EQUI_CompassWnd.xml", "CompassWindow", [0, 24]),
    ("EQUI_BuffWindow.xml", "BuffWindow", [415, 0]),
];

/// Two numbers for each of [`PLACED`]: a size or a place.
type Each = [[i32; 2]; 9];

/// The sizes of three skins' windows as drawn, and where the last opens, which
/// is not the same in all of them.
const SIZES: [(&str, Each, [i32; 2]); 3] = [
    (
        "tall-group",
        [
            [147, 92],
            [147, 50],
            [147, 204],
            [124, 187],
            [96, 260],
            [48, 290],
            [421, 200],
            [98, 24],
            [133, 395],
        ],
        [415, 0],
    ),
    (
        "small-group",
        [
            [130, 88],
            [144, 50],
            [144, 150],
            [124, 187],
            [96, 260],
            [54, 267],
            [421, 200],
            [106, 32],
            [145, 395],
        ],
        [415, 0],
    ),
    (
        "wide-windows",
        [
            [270, 65],
            [270, 65],
            [256, 215],
            [144, 175],
            [215, 215],
            [130, 215],
            [421, 200],
            [106, 32],
            [200, 375],
        ],
        [415, 395],
    ),
];

/// A screen's size, and places on it.
type OnScreen = ((u32, u32), Each);

/// First-run places of some installations. On most of these screens they put
/// the group window in the corner, over the player or target window.
const CORNER: [OnScreen; 4] = [
    (
        (800, 600),
        [
            [676, 0],
            [674, 382],
            [672, 432],
            [549, 411],
            [0, 310],
            [0, 35],
            [88, 363],
            [-2, 2],
            [673, 145],
        ],
    ),
    (
        (1024, 768),
        [
            [898, 527],
            [898, 476],
            [899, 602],
            [897, 289],
            [0, 478],
            [2, 203],
            [91, 521],
            [443, 2],
            [771, 560],
        ],
    ),
    (
        (1280, 720),
        [
            [1154, 479],
            [1155, 429],
            [1155, 554],
            [94, 525],
            [0, 430],
            [3, 2],
            [363, 494],
            [571, 2],
            [1155, 260],
        ],
    ),
    (
        (1600, 900),
        [
            [1474, 659],
            [1475, 609],
            [1475, 734],
            [-1, 461],
            [0, 610],
            [3, 2],
            [500, 652],
            [731, 2],
            [1476, 393],
        ],
    ),
];

/// A skin of these sizes, and first-run places for some screens.
fn install(name: &str, sizes: Each, effects: [i32; 2], places: &[OnScreen]) -> Install {
    let section = |(index, (_, name, _)): (usize, (&str, &str, [i32; 2]))| {
        let name = if name == "ChatWindow" {
            "MainChat"
        } else {
            name
        };
        let places = places.iter().map(|&((width, height), places)| {
            let [x, y] = places[index];
            format!("XPos{width}x{height}={x}\nYPos{width}x{height}={y}\n")
        });
        // A place for a screen no test uses still makes a section.
        format!("[{name}]\nXPos2560x1600=0\n{}", places.collect::<String>())
    };
    let defaults: String = PLACED.into_iter().enumerate().map(section).collect();
    let install = Install::new(name, &defaults);
    for ((file, screen, place), [width, height]) in PLACED.into_iter().zip(sizes) {
        let [x, y] = if screen == "BuffWindow" {
            effects
        } else {
            place
        };
        std::fs::write(install.0.join("uifiles/default").join(file), format!(
            "<XML><Screen item=\"{screen}\"><Location><X>{x}</X><Y>{y}</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Screen></XML>"
        )).unwrap();
    }
    install
}

#[test]
fn no_window_of_a_first_login_covers_another() {
    let mut found = Vec::new();
    for (name, sizes, effects) in SIZES {
        for places in [&[][..], &CORNER] {
            let install = install(&format!("{name}-{}", places.len()), sizes, effects, places);
            found.extend(
                covered(&install.0, "default")
                    .into_iter()
                    .map(|pair| format!("{name}, {} screens placed, {pair}", places.len())),
            );
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// No pair is left out: each window opens over each other one and over the EQ
/// button, with room around them.
#[test]
fn every_two_windows_of_a_first_login_leave_each_other() {
    const SCREEN: (u32, u32) = (1920, 1080);
    const APART: Each = [
        [100, 0],
        [500, 0],
        [900, 0],
        [1300, 0],
        [0, 500],
        [300, 500],
        [500, 600],
        [1000, 500],
        [1200, 500],
    ];
    // The player window and the first hotbar never move.
    let fixed = |index| matches!(index, 0 | 4);
    let button = (APART.len(), [1870, 1030]);
    let mut found = Vec::new();
    for (name, sizes, effects) in SIZES {
        for (under, place) in APART.into_iter().enumerate().chain([button]) {
            for over in 0..APART.len().min(under) {
                if fixed(over) && (fixed(under) || under == button.0) {
                    continue;
                }
                let mut places = APART;
                places[over] = place;
                let install = install(
                    &format!("{name}-{over}-{under}"),
                    sizes,
                    effects,
                    &[(SCREEN, places)],
                );
                found.extend(covered_at(&install.0, "default", SCREEN.into()));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The windows of a first login that still move after they had time to settle:
/// opened at this scale, then after a change to 100% and after one back. With
/// `placed` the player dragged each into the far corner.
fn restless(directory: &std::path::Path, screen: UVec2, percent: u16, placed: bool) -> Vec<String> {
    let mut scene = Scene::new(directory, "default", screen, percent, 1.0);
    let [group, effects, _, status] = scene.neighbors;
    scene.app.world_mut().despawn(status);
    let mut windows = vec![group, effects, scene.actions];
    for id in OPEN {
        if !matches!(
            id,
            WindowId::Group | WindowId::Effects | WindowId::ActionsWindow
        ) {
            windows.push(protected::add(&mut scene, id));
        }
    }
    scene.settle();
    if placed {
        let far = screen.as_vec2() - 90.5;
        for &window in &windows {
            let mut window = scene.app.world_mut().entity_mut(window);
            let mut node = window.get_mut::<Node>().unwrap();
            (node.left, node.right) = (px(far.x), Val::Auto);
            (node.top, node.bottom) = (px(far.y), Val::Auto);
            window.get_mut::<Frame>().unwrap().placed = true;
        }
    }
    scene.enable();
    let standing = |scene: &Scene| -> Vec<_> {
        let edges = |&window| scene.edges(window);
        windows.iter().map(edges).collect()
    };
    let mut found = Vec::new();
    for scale in [percent, 100, percent] {
        scene.scale(scale);
        for _ in 0..5 {
            scene.settle();
        }
        let settled = standing(&scene);
        for _ in 0..4 {
            scene.app.update();
            let now = standing(&scene);
            for (index, &window) in windows.iter().enumerate() {
                let id = scene.app.world().get::<WindowId>(window).unwrap();
                let line = format!("{screen:?} {percent}% at {scale}%, placed {placed}: {id:?}");
                if now[index] != settled[index] && !found.contains(&line) {
                    found.push(line);
                }
            }
        }
    }
    found
}

/// Where the windows of a login stand after these changes of the scale.
fn places_after(directory: &std::path::Path, screen: UVec2, scales: &[u16]) -> Vec<Rect> {
    let mut scene = Scene::new(directory, "default", screen, scales[0], 1.0);
    let [group, effects, songs, status] = scene.neighbors;
    for closed in [songs, status] {
        scene.app.world_mut().despawn(closed);
    }
    let windows = OPEN.map(|id| match id {
        WindowId::Group => group,
        WindowId::Effects => effects,
        WindowId::ActionsWindow => scene.actions,
        _ => protected::add(&mut scene, id),
    });
    scene.settle();
    scene.enable();
    for _ in 0..5 {
        scene.settle();
    }
    for &scale in &scales[1..] {
        scene.scale(scale);
        for _ in 0..5 {
            scene.settle();
        }
    }
    windows.map(|window| scene.rect(window)).to_vec()
}

/// However the player came to a scale, untouched windows stand where a login
/// at that scale puts them.
#[test]
fn a_changed_scale_gives_the_places_of_a_login_at_that_scale() {
    let mut found = Vec::new();
    for (name, sizes, effects) in SIZES {
        let install = install(&format!("{name}-scales"), sizes, effects, &CORNER);
        for screen in [(1264, 720), (1920, 1080), (2560, 1600)] {
            for scales in [&[100, 120][..], &[140, 100], &[100, 140, 100, 120]] {
                let last = &scales[scales.len() - 1..];
                let login = places_after(&install.0, screen.into(), last);
                let changed = places_after(&install.0, screen.into(), scales);
                for ((id, login), changed) in OPEN.iter().zip(login).zip(changed) {
                    if login != changed {
                        found.push(format!(
                            "{name} {screen:?} {scales:?} {id:?}: {changed:?}, login {login:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "{} {}", found.len(), found.join("\n"));
}

/// A window drawn a pixel larger or smaller for where it stands is not a
/// reason to move it again.
#[test]
fn every_window_comes_to_rest_at_every_scale() {
    const SCREENS: [(u32, u32); 6] = [
        (1280, 720),
        (1600, 900),
        (1920, 1080),
        (2560, 1440),
        (2560, 1600),
        (3840, 2160),
    ];
    let installs = SIZES
        .map(|(name, sizes, effects)| install(&format!("{name}-rest"), sizes, effects, &CORNER));
    // A skin for each case is enough: all three take turns at every scale.
    let mut cases = Vec::new();
    for (index, screen) in SCREENS.into_iter().enumerate() {
        for (step, percent) in (50..=200).step_by(5).enumerate() {
            let skin = (index + step) % SIZES.len();
            cases.extend([false, true].map(|placed| (skin, screen, percent, placed)));
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let found = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    while let Some(&(skin, screen, percent, placed)) =
                        cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        for window in restless(&installs[skin].0, screen.into(), percent, placed) {
                            found.push(format!("{} {window}", SIZES[skin].0));
                        }
                    }
                    found
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(found.is_empty(), "{} {}", found.len(), found.join("\n"));
}
