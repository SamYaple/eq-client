//! `--screenshot`: one picture once the view has settled, then the end.
use crate::camera::OrbitCamera;
use crate::motion::PlayerBody;
use crate::{loading, login, online, preview, select_preview};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Captured, Screenshot, save_to_disk};
use eq_client_state::ViewerSettings;
use eq_client_world::scene::{Player, SceneInfo};
use std::path::PathBuf;

/// The one picture `--screenshot` asked for, until it is taken.
#[derive(Resource)]
pub(crate) struct CaptureRequest {
    pub(crate) path: PathBuf,
    pub(crate) settle_timer: Timer,
}

#[allow(clippy::too_many_arguments)] // Bevy system parameters are value wrappers.
pub(crate) fn schedule_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    request: Option<ResMut<CaptureRequest>>,
    (online, front): (Res<online::OnlineState>, Res<login::FrontEnd>),
    loading: Option<Res<loading::Loading>>,
    login: crate::login_scene::Asked,
    (offline, opening): (
        Option<Res<preview::Switches>>,
        Option<Res<preview::Opening>>,
    ),
    selection: Res<select_preview::Preview>,
    audit: Option<Res<select_preview::AuditCaptures>>,
    scene: Res<SceneInfo>,
    players: Query<(&Transform, &PlayerBody), With<Player>>,
    cameras: Query<(&OrbitCamera, &Transform), Without<Player>>,
) {
    let covered = loading.is_some_and(|loading| loading.covered());
    let auditing = offline
        .as_ref()
        .is_some_and(|switches| switches.0.selection.is_some());
    // Character selection counts down from when its character stands in
    // view, not from launch, so the picture doesn't depend on load time.
    let selecting = auditing
        || offline
            .as_ref()
            .is_some_and(|switches| switches.0.character_select);
    if (selecting && !selection.showing()) || !screenshot_ready(&front, &online, covered) {
        return;
    }
    // The offline preview opens its windows once the others have their places.
    if opening.is_some_and(|opening| *opening != preview::Opening::Done) {
        return;
    }
    // A picture of the live login scene waits for it, or for the still picture
    // to be all there will be.
    if login.unsettled() {
        return;
    }
    let Some(mut request) = request else {
        return;
    };
    if !request.settle_timer.tick(time.delta()).just_finished() {
        return;
    }

    let path = request.path.clone();
    if let Some(offline) = offline
        .as_ref()
        .and_then(|switches| switches.0.selection.as_ref())
        && let Ok((player, body)) = players.single()
        && let Ok((camera, transform)) = cameras.single()
    {
        let orbit = audit.as_ref().map_or(offline.orbit, |audit| audit.orbit());
        let feet = player.translation - Vec3::Y * body.feet_offset;
        let metadata = format!(
            "zone={}\norbit_radians={orbit:.8}\nfeet={feet:.6}\ncamera={:.6}\nfocus={:.6}\nyaw={:.8}\npitch={:.8}\nradius={:.6}\n",
            scene.zone_name,
            transform.translation,
            camera.focus,
            camera.yaw,
            camera.pitch,
            camera.radius,
        );
        if let Err(error) = std::fs::write(path.with_extension("pose.txt"), metadata) {
            warn!("Selection capture pose metadata could not be saved: {error}");
        }
    }
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
    commands.remove_resource::<CaptureRequest>();
}

/// Whether a screenshot may count down: offline at once; online once a
/// login screen, the list of worlds or the character list has settled, or
/// once the player is in a zone with the loading screen lifted, as a
/// script's wait for the zone has it. The screen stays up while the zone's
/// scene loads, so the picture is the zone, not the cover.
pub(crate) fn screenshot_ready(
    front: &login::FrontEnd,
    online: &online::OnlineState,
    covered: bool,
) -> bool {
    !online.enabled || (front.settled(online) && !covered)
}

pub(crate) fn exit_after_screenshot(
    captured: RemovedComponents<Captured>,
    mut app_exit: MessageWriter<AppExit>,
    online: Res<online::OnlineState>,
    settings: Res<ViewerSettings>,
    audit: Option<Res<select_preview::AuditCaptures>>,
) {
    if online.world().ended() && settings.0.screenshot.is_some() {
        info!("The session ended before the screenshot, so the client is ending");
        app_exit.write(AppExit::error());
    }
    // Scripted screenshots keep the session running; only `--screenshot` is one-shot.
    if !captured.is_empty() && settings.0.screenshot.is_some() && audit.is_none() {
        info!("The screenshot is taken, so the client is ending");
        app_exit.write(AppExit::Success);
    }
}
