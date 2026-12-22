use super::*;
use bevy::{
    app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin},
    camera::{ComputedCameraValues, RenderTargetInfo},
    ui::{ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras},
};

pub(super) struct Install(pub(super) std::path::PathBuf);

impl Install {
    pub(super) fn new(name: &str, defaults: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("eq-actions-apart-{name}-{}", std::process::id()));
        let skin = directory.join("uifiles/default");
        std::fs::create_dir_all(&skin).unwrap();
        for file in ["EQUI_Animations.xml", "EQUI_Templates.xml"] {
            std::fs::write(skin.join(file), "<XML/>").unwrap();
        }
        // Purpose-built controls; installed assets are read only by the opt-in test.
        std::fs::write(skin.join("EQUI_ActionsWindow.xml"), r#"<XML>
<Button item="Walk"><ScreenID>AMP_WalkButton</ScreenID><Location><X>19</X><Y>151</Y></Location><Size><CX>90</CX><CY>20</CY></Size></Button>
<Screen item="ActionsWindow"><Location><X>516</X><Y>292</Y></Location><Size><CX>124</CX><CY>187</CY></Size><Pieces>Walk</Pieces></Screen></XML>"#).unwrap();
        for (file, name, x, y, width, height) in [
            ("EQUI_GroupWindow.xml", "GroupWindow", 516, 78, 147, 204),
            ("EQUI_BuffWindow.xml", "BuffWindow", 415, 0, 104, 395),
            (
                "EQUI_ShortDurationBuffWindow.xml",
                "ShortDurationBuffWindow",
                415,
                395,
                104,
                160,
            ),
        ] {
            std::fs::write(skin.join(file), format!(
                "<XML><Screen item=\"{name}\"><Location><X>{x}</X><Y>{y}</Y></Location><Size><CX>{width}</CX><CY>{height}</CY></Size></Screen></XML>"
            )).unwrap();
        }
        std::fs::write(directory.join("defaults.ini"), defaults).unwrap();
        Self(directory)
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Scene {
    pub(super) app: App,
    pub(super) actions: Entity,
    pub(super) launcher: Entity,
    pub(super) neighbors: [Entity; 4],
    pub(super) screen: UVec2,
}

impl Scene {
    pub(super) fn new(
        directory: &std::path::Path,
        skin: &str,
        screen: UVec2,
        percent: u16,
        desktop: f32,
    ) -> Self {
        let mut app = configured(directory, skin, screen, percent, desktop);
        app.world_mut()
            .run_system_once(super::super::super::menu::spawn)
            .unwrap();
        let launcher = launcher(&mut app);
        app.world_mut()
            .entity_mut(launcher)
            .insert(InheritedVisibility::VISIBLE);
        let [actions, group, effects, songs] = app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                [
                    WindowId::ActionsWindow,
                    WindowId::Group,
                    WindowId::Effects,
                    WindowId::ShortEffects,
                ]
                .map(|id| {
                    let entity = frame(&mut commands, id, Node::default());
                    commands.entity(entity).insert(InheritedVisibility::VISIBLE);
                    entity
                })
            })
            .unwrap();
        let status = app
            .world_mut()
            .run_system_once(|mut commands: Commands| {
                let entity = frame(
                    &mut commands,
                    WindowId::Status,
                    Node {
                        width: px(180),
                        height: px(22),
                        ..default()
                    },
                );
                commands.entity(entity).insert(InheritedVisibility::VISIBLE);
                entity
            })
            .unwrap();
        app.add_systems(
            Update,
            (crate::skinned::apply, crate::skinned::tabs).chain(),
        )
        .add_systems(
            PostUpdate,
            layout::remember.before(bevy::ui::UiSystems::Layout),
        );
        measure(&mut app, screen, desktop);
        Self {
            app,
            actions,
            launcher,
            neighbors: [group, effects, songs, status],
            screen,
        }
    }

    pub(super) fn settle(&mut self) {
        for _ in 0..5 {
            self.app.update();
        }
    }

    pub(super) fn scale(&mut self, percent: u16) {
        self.app.world_mut().resource_mut::<UiScale>().0 = f32::from(percent) / 100.0;
        self.app
            .world_mut()
            .resource_mut::<crate::options::OptionsState>()
            .options
            .set_level(eq_client_core::options::Level::UiScale, percent);
        self.settle();
    }

    pub(super) fn enable(&mut self) {
        self.app
            .add_systems(PostUpdate, layout::constrain.after(ui_layout_system));
        self.settle();
    }

    pub(super) fn rect(&self, entity: Entity) -> Rect {
        let measured = self.app.world().get::<ComputedNode>(entity).unwrap();
        let transform = self.app.world().get::<UiGlobalTransform>(entity).unwrap();
        Rect::from_center_size(transform.translation, measured.size())
    }

    pub(super) fn edges(&self, entity: Entity) -> [Val; 4] {
        let node = self.app.world().get::<Node>(entity).unwrap();
        [node.left, node.top, node.right, node.bottom]
    }

    pub(super) fn clear(&mut self) {
        let actions = self.rect(self.actions);
        assert!(actions.size().min_element() > 0.0);
        assert!(actions.min.cmpge(Vec2::ZERO).all());
        assert!(actions.max.cmple(self.screen.as_vec2() + Vec2::ONE).all());
        assert!(!overlaps(actions, self.rect(self.launcher)));
        for entity in self.neighbors {
            let other = self.rect(entity);
            if other.size().min_element() > 0.0 {
                let id = self.app.world().get::<WindowId>(entity);
                assert!(
                    !overlaps(actions, other),
                    "{:?} Actions {actions:?}, {id:?} {other:?}",
                    self.screen
                );
            }
        }
        let button = self
            .app
            .world_mut()
            .query::<(Entity, &crate::skinned::SkinId)>()
            .iter(self.app.world())
            .find_map(|(entity, skin)| {
                (skin.window == WindowId::ActionsWindow && skin.id == "AMP_WalkButton")
                    .then_some(entity)
            })
            .expect("the visible first page has its real Walk control");
        let button = self.rect(button);
        assert!(button.size().min_element() > 0.0);
        assert!(button.min.cmpge(actions.min - Vec2::ONE).all());
        assert!(button.max.cmple(actions.max + Vec2::ONE).all());
        assert!(!overlaps(button, self.rect(self.launcher)));
    }
}

fn configured(
    directory: &std::path::Path,
    skin: &str,
    screen: UVec2,
    percent: u16,
    desktop: f32,
) -> App {
    let mut app = crate::testing::app();
    app.init_resource::<DragState>()
        .insert_resource(UiScale(f32::from(percent) / 100.0));
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(directory.into());
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = skin.into();
    app.world_mut()
        .resource_mut::<crate::options::OptionsState>()
        .options
        .set_level(eq_client_core::options::Level::UiScale, percent);
    let world = app.world_mut();
    world
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(world)
        .unwrap()
        .resolution =
        bevy::window::WindowResolution::new(screen.x, screen.y).with_scale_factor_override(desktop);
    app
}

fn launcher(app: &mut App) -> Entity {
    app.world_mut()
        .query::<(Entity, &crate::skinned::SkinId)>()
        .iter(app.world())
        .find_map(|(entity, skin)| {
            (skin.window == WindowId::Selector && skin.id == "EQButton").then_some(entity)
        })
        .unwrap()
}

fn measure(app: &mut App, screen: UVec2, desktop: f32) {
    app.add_plugins(TaskPoolPlugin::default())
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(
            PostUpdate,
        ))
        .add_plugins(HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(
            PostUpdate,
        ))
        .init_resource::<UiSurface>()
        .init_resource::<bevy::text::RemSize>()
        .init_resource::<bevy::text::TextPipeline>()
        .init_resource::<bevy::text::FontCx>()
        .init_resource::<bevy::text::ScaleCx>()
        .add_systems(
            PostUpdate,
            (
                propagate_ui_target_cameras,
                ui_layout_system.in_set(bevy::ui::UiSystems::Layout),
            )
                .chain(),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiTargetCamera>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiRenderTargetInfo>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        );
    app.world_mut().spawn((
        Camera2d,
        Camera {
            computed: ComputedCameraValues {
                target_info: Some(RenderTargetInfo {
                    physical_size: screen,
                    scale_factor: desktop,
                }),
                ..default()
            },
            ..default()
        },
    ));
}

pub(super) fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && a.max.x > b.min.x && a.min.y < b.max.y && a.max.y > b.min.y
}
