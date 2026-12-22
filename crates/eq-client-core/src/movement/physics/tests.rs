use super::*;

/// The states that rule this physics out, in the order they are named.
fn ruling_out(physics: Physics) -> Vec<State> {
    State::ALL
        .iter()
        .copied()
        .filter(|state| States::default().with(*state, true).against(physics) == Some(*state))
        .collect()
}

#[test]
fn a_swim_frame_runs_unless_one_of_these_holds() {
    use State::*;
    assert_eq!(
        ruling_out(Physics::Swim),
        [
            Detached,
            Stunned,
            NoGrant,
            StunnedWalker,
            NotReady,
            PlacementHeld,
            NotStanding,
            Flying,
            FlyOption,
            Following,
            ScriptRoute,
            ScriptTurnsSwimmer,
            OnLift,
            OnBoat,
            PadPending,
            Jumping,
            Crouching,
            Dry,
            Shoreline,
            WaterJump,
            SurfaceHop,
            GroundFrame,
            AtZoneLine,
            SwimUnread,
            GrantUnapplied,
            TappedBetween,
            JumpHeld,
            DuckHeld,
            StrokeUnread
        ]
    );
}

#[test]
fn a_ground_frame_runs_unless_one_of_these_holds() {
    use State::*;
    assert_eq!(
        ruling_out(Physics::Ground),
        [
            Detached,
            Stunned,
            NoGrant,
            StunnedWalker,
            NotReady,
            NotStanding,
            Lying,
            Flying,
            Following,
            ScriptRoute,
            ScriptKeys,
            ScriptFaces,
            MeleeWaiting,
            OnLift,
            OnBoat,
            BoatPending,
            PadPending,
            Jumping,
            Crouching,
            Airborne,
            LandingUntold,
            Swimming,
            Shoreline,
            GroundUnread,
            OtherSpeed,
            GrantArriving,
            NotForward,
            Diagonal
        ]
    );
}

#[test]
fn a_surface_trial_runs_unless_one_of_these_holds() {
    use State::*;
    assert_eq!(
        ruling_out(Physics::Surface),
        [
            Detached,
            Stunned,
            NoGrant,
            PlacementHeld,
            NotStanding,
            Flying,
            Following,
            ScriptRoute,
            OnLift,
            OnBoat,
            Jumping,
            Crouching,
            WaterOff,
            WalksOnWater,
            Shoreline,
            WaterJumpRecent,
            HopRecent,
            OtherSpeed,
            SurfaceIdle,
            NotTravelling
        ]
    );
}

#[test]
fn a_run_of_surface_trials_goes_on_unless_one_of_these_holds() {
    use State::*;
    assert_eq!(
        ruling_out(Physics::SurfaceRun),
        [
            Detached,
            Stunned,
            NoGrant,
            StunnedWalker,
            NotStanding,
            WaterOff,
            SurfaceIdle
        ]
    );
}

#[test]
fn nothing_rules_the_ordinary_path_out() {
    assert_eq!(ruling_out(Physics::Ordinary), []);
}

#[test]
fn the_first_state_that_holds_is_the_one_named() {
    let states = States::default()
        .with(State::OnBoat, true)
        .with(State::Swimming, true)
        .with(State::NotStanding, false);
    assert_eq!(states.against(Physics::Ground), Some(State::OnBoat));
    assert_eq!(states.against(Physics::Swim), Some(State::OnBoat));
    assert_eq!(states.against(Physics::SurfaceRun), None);
}
