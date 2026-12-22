//! A record of what the skin toolkit gives every control of every window:
//! the gate for refactors that must not change what a window binds. It reads
//! an installation, so it is ignored by default and its record is never
//! checked in.
use super::*;
use std::fmt::Write as _;

/// One line per drawn piece: its depth, its skin id where it has one, and
/// its components' names in order.
fn piece(world: &World, entity: Entity, depth: usize, out: &mut String) {
    let mut names: Vec<String> = world
        .inspect_entity(entity)
        .map(|components| {
            components
                .map(|(_, component)| component.name().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let id = world
        .get::<SkinId>(entity)
        .map_or_else(String::new, |skin| format!(" #{}", skin.id));
    let shows = world
        .get::<Shows>(entity)
        .map_or_else(String::new, |shows| format!(" {shows:?}"));
    let needs = world
        .get::<crate::outbox::Needs>(entity)
        .map_or_else(String::new, |needs| format!(" {needs:?}"));
    let slider = world
        .get::<SkinSlider>(entity)
        .map_or_else(String::new, |slider| format!(" {:?}", slider.sets));
    let chooses = world
        .get::<DropDown>(entity)
        .map_or_else(String::new, |drop_down| {
            format!(" {:?}", drop_down.choosing())
        });
    let lists = world
        .get::<controls::ListRows>(entity)
        .map_or_else(String::new, |rows| format!(" {rows:?}"));
    let hidden = world
        .get::<Visibility>(entity)
        .is_some_and(|visibility| *visibility == Visibility::Hidden);
    let _ = writeln!(
        out,
        "{:depth$}{depth}{id}{shows}{needs}{slider}{chooses}{lists}{} [{}]",
        "",
        if hidden { " hidden" } else { "" },
        names.join(", "),
    );
    let Some(children) = world.get::<Children>(entity) else {
        return;
    };
    for child in children {
        piece(world, *child, depth + 1, out);
    }
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL; writes the record to EQ_SKIN_RECORD"]
fn records_what_every_control_of_every_window_is_given() {
    use bevy::ecs::system::RunSystemOnce as _;
    let directory = std::path::PathBuf::from(std::env::var_os("EQ_PROBE_INSTALL").unwrap());
    let target = std::path::PathBuf::from(std::env::var_os("EQ_SKIN_RECORD").unwrap());
    let skins = std::env::var("EQ_PROBE_SKIN").unwrap_or_else(|_| "default".into());
    let mut out = String::new();
    for skin in skins.split(',') {
        let mut app = crate::testing::app();
        app.world_mut()
            .resource_mut::<crate::ViewerSettings>()
            .0
            .eq_directory = Some(directory.clone());
        app.insert_resource(crate::skin::UiSkin(skin.into()));
        let ids: Vec<WindowId> = WindowId::ALL
            .into_iter()
            .chain(WindowId::bags())
            .chain([WindowId::ChatGroup(0)])
            .collect();
        for id in ids {
            let directory = directory.clone();
            let name = skin.to_owned();
            let root = app
                .world_mut()
                .run_system_once(
                    move |mut commands: Commands,
                          mut screens: Local<Screens>,
                          mut art: crate::sheets::Art| {
                        let screen = screens.get(&directory, &name, id)?.clone();
                        let mut root = commands.spawn(Node::default());
                        root.with_children(|window| {
                            let context = Context {
                                id,
                                paperdoll: None,
                                depth: 0,
                                tab_frame: screen.tab_frame.as_deref(),
                            };
                            tree::draw(window, &screen, &mut art, &context);
                        });
                        Some(root.id())
                    },
                )
                .unwrap();
            let _ = writeln!(out, "== {skin} {id:?}");
            match root {
                Some(root) => piece(app.world(), root, 0, &mut out),
                None => out.push_str("not defined\n"),
            }
        }
    }
    std::fs::write(target, out).unwrap();
}
