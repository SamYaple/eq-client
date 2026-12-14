use crate::{
    hud::{HudState, Stat},
    online::OnlineState,
};
use bevy::{prelude::*, time::common_conditions::on_real_timer, window::PrimaryWindow};
use eq_client_core::world::ClientWorld;
use std::time::Duration;

const DEFAULT_TITLE: &str = "Marginal Advantage: %c (%s)";

#[derive(Resource)]
struct Template(String);

pub(super) fn install(app: &mut App, window: &mut Window, template: Option<&str>) {
    let template = template.unwrap_or(DEFAULT_TITLE);
    window.title = render(template, None, None);
    app.insert_resource(Template(template.to_owned()))
        .add_systems(
            Update,
            refresh
                .after(crate::resources::update)
                .run_if(on_real_timer(Duration::from_secs(1))),
        );
}

fn refresh(
    template: Res<Template>,
    online: Res<OnlineState>,
    hud: Res<HudState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if let Ok(mut window) = windows.single_mut() {
        let title = render(&template.0, Some(online.world()), hud.resource_estimate);
        if window.title != title {
            window.title = title;
        }
    }
}

fn render(template: &str, world: Option<&ClientWorld>, estimate: Option<(u32, u32)>) -> String {
    let player = world.and_then(ClientWorld::player);
    let mut title = String::with_capacity(template.len());
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            title.push(c);
            continue;
        }
        let value = match chars.next() {
            Some('c') => player.map(|p| p.name.clone()),
            Some('s') => world.and_then(ClientWorld::world_name).map(str::to_owned),
            Some(token @ ('z' | 'Z')) => world.filter(|w| w.session_id().is_some()).map(|w| {
                if token == 'Z' {
                    w.zone_long_name()
                } else {
                    w.zone()
                }
                .to_owned()
            }),
            Some('l') => player.map(|p| p.level.to_string()),
            Some('k') => player
                .and_then(|p| p.class)
                .and_then(eq_client_core::classes::class_name)
                .map(str::to_owned),
            Some('x') => world
                .and_then(|w| w.vitals().experience_ratio())
                .map(|r| format!("{:.2}%", r.clamp(0.0, 1.0) * 100.0)),
            Some('h') => world
                .and_then(ClientWorld::hit_points)
                .map(|(hp, max)| format!("{hp}/{max}")),
            Some('m') => world.and_then(|w| Stat::Mana.text(w, estimate)),
            Some('t') => world.map(crate::skinned::target_name),
            Some('%') | None => {
                title.push('%');
                continue;
            }
            Some(other) => {
                title.push('%');
                title.push(other);
                continue;
            }
        };
        title.push_str(value.as_deref().filter(|s| !s.is_empty()).unwrap_or("None"));
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_before_login_and_literal_text() {
        assert_eq!(
            render(DEFAULT_TITLE, None, None),
            "Marginal Advantage: None (None)"
        );
        assert_eq!(render("é %% %q %l %", None, None), "é % %q None %");
    }

    #[test]
    fn title_distinguishes_short_and_full_zone_names_after_entry() {
        use crate::online::testing;
        let mut online = OnlineState::new(true);
        assert_eq!(render("%z | %Z", Some(online.world()), None), "None | None");
        testing::admit(&mut online, 1, testing::player(9));
        assert_eq!(
            render("%z | %Z", Some(online.world()), None),
            "qeytoqrg | The Qeynos Hills"
        );
    }

    #[test]
    fn title_refresh_shows_one_xp_percent_and_the_hud_mana_capacity() {
        use crate::online::testing;
        let mut app = crate::testing::app();
        app.insert_resource(Template("XP %x | Mana %m".into()))
            .add_systems(Update, refresh);
        let title = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            world
                .query_filtered::<&Window, With<PrimaryWindow>>()
                .single(world)
                .unwrap()
                .title
                .clone()
        };
        assert_eq!(title(&mut app), "XP None | Mana None");
        let mut online = OnlineState::new(true);
        let mut player = testing::player(9);
        player.mana = 37;
        testing::admit(&mut online, 1, player);
        testing::news(&mut online, [eq_client_core::WorldEvent::Experience(165)]);
        app.insert_resource(online);
        assert_eq!(title(&mut app), "XP 50.00% | Mana 37 / ?");
        app.world_mut().resource_mut::<HudState>().resource_estimate = Some((100, 200));
        assert_eq!(title(&mut app), "XP 50.00% | Mana 37 / ~100");
        app.world_mut().resource_mut::<HudState>().resource_estimate = None;
        assert_eq!(title(&mut app), "XP 50.00% | Mana 37 / ?");
    }

    #[test]
    fn title_uses_current_character_and_preserves_percent_in_names() {
        use crate::online::testing;
        let mut online = OnlineState::new(true);
        let mut player = testing::player(9);
        player.name = "Hero%s".into();
        player.class = Some(1);
        player.level = 23;
        testing::admit(&mut online, 1, player);
        assert_eq!(
            render("%c | %l %k", Some(online.world()), None),
            "Hero%s | 23 Warrior"
        );
    }
}
