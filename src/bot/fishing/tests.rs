use std::collections::VecDeque;

use super::*;

#[derive(Debug, PartialEq)]
enum Action {
    Tap(KeyCode),
    Wait(Duration),
    Listen,
}

use Action::*;

#[derive(Default)]
struct Session {
    actions: Vec<Action>,
    stop_during: Option<Duration>,
    results: VecDeque<Result<ListenResult>>,
    failed_key: Option<KeyCode>,
}

impl Actions for Session {
    fn tap(&mut self, key: KeyCode) -> Result<bool> {
        self.actions.push(Tap(key));
        anyhow::ensure!(self.failed_key != Some(key), "key failed");
        Ok(true)
    }

    fn wait(&mut self, duration: Duration) -> Result<bool> {
        self.actions.push(Wait(duration));
        Ok(self.stop_during != Some(duration))
    }

    fn listen(&mut self, _: Duration) -> Result<ListenResult> {
        self.actions.push(Listen);
        self.results.pop_front().expect("unexpected listen")
    }
}

#[test]
fn stop_after_rod_preserves_refresh_deadline_and_never_casts_early() {
    let config = Config {
        post_lure_delay: Duration::from_secs(3),
        ..Config::default()
    };
    let lure = SessionState::default();
    let mut game = Session {
        stop_during: Some(config.post_lure_delay),
        ..Session::default()
    };
    run(&mut game, &config, &lure).unwrap();
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.lure_key),
            Tap(config.fishing_rod_key),
            Wait(Duration::from_secs(5)),
            Wait(config.post_lure_delay),
        ]
    );
    let completion = lure.progress().lure_completed_at.unwrap();
    let expiry = completion + config.lure_duration;
    assert!(!lure.due(expiry - Duration::from_nanos(1), config.lure_duration));
    assert!(lure.due(expiry, config.lure_duration));

    let mut restarted = Session {
        results: [Ok(ListenResult::Stopped)].into(),
        ..Session::default()
    };
    run(&mut restarted, &config, &lure).unwrap();
    assert_eq!(
        restarted.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen
        ]
    );
}

#[test]
fn interrupted_lure_cast_skips_post_delay_and_remembers_pending_completion() {
    let config = Config::default();
    let mut game = Session {
        stop_during: Some(LURE_CAST_TIME),
        ..Session::default()
    };
    let lure = SessionState::default();
    let before = Instant::now();
    assert!(!lure.apply_if_due(&mut game, &config).unwrap());
    assert_eq!(
        game.actions,
        [
            Tap(config.lure_key),
            Tap(config.fishing_rod_key),
            Wait(LURE_CAST_TIME)
        ]
    );
    assert!(lure.progress().lure_completed_at.unwrap() >= before + LURE_CAST_TIME);
}

#[test]
fn disabled_lure_preserves_the_timer_and_fixed_delays_allow_a_catch() {
    let config = Config {
        lure_enabled: false,
        react_delay_min: Duration::ZERO,
        react_delay_max: Duration::ZERO,
        recast_delay_min: Duration::ZERO,
        recast_delay_max: Duration::ZERO,
        ..Config::default()
    };
    let lure = SessionState::default();
    let completion = Instant::now() - config.lure_duration;
    lure.progress().lure_completed_at = Some(completion);
    let mut game = Session {
        results: [Ok(ListenResult::Splash(-21.0)), Ok(ListenResult::Stopped)].into(),
        ..Session::default()
    };
    run(&mut game, &config, &lure).unwrap();
    assert_eq!(lure.progress().lure_completed_at, Some(completion));
    assert_eq!(lure.progress().casts, 2);
    assert_eq!(lure.progress().splashes, 1);
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen,
            Wait(Duration::ZERO),
            Tap(config.interact_key),
            Wait(Duration::ZERO),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen,
        ]
    );
}

#[test]
fn a_failed_rod_press_does_not_consume_the_lure_duration() {
    let config = Config {
        post_lure_delay: Duration::ZERO,
        ..Config::default()
    };
    let lure = SessionState::default();
    let mut game = Session {
        failed_key: Some(config.fishing_rod_key),
        ..Session::default()
    };
    assert!(run(&mut game, &config, &lure).is_err());
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.lure_key),
            Tap(config.fishing_rod_key)
        ]
    );
    assert!(lure.progress().lure_completed_at.is_none());

    let mut restarted = Session {
        results: [Ok(ListenResult::Stopped)].into(),
        ..Session::default()
    };
    run(&mut restarted, &config, &lure).unwrap();
    assert_eq!(
        restarted.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.lure_key),
            Tap(config.fishing_rod_key),
            Wait(LURE_CAST_TIME),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen
        ]
    );
}

#[test]
fn a_timeout_skips_interaction_and_recasts_only_after_the_delay() {
    let delay = Duration::from_millis(1200);
    let config = Config {
        lure_enabled: false,
        recast_delay_min: delay,
        recast_delay_max: delay,
        ..Config::default()
    };
    let mut game = Session {
        results: [
            Ok(ListenResult::Timeout { peak: -34.0 }),
            Ok(ListenResult::Stopped),
        ]
        .into(),
        ..Session::default()
    };
    let state = SessionState::default();
    run(&mut game, &config, &state).unwrap();
    assert_eq!(state.progress().timeouts, 1);
    assert_eq!(state.progress().splashes, 0);
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen,
            Wait(delay),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen
        ]
    );
}

#[test]
fn stop_during_reaction_never_sends_interact() {
    let reaction = Duration::from_millis(300);
    let config = Config {
        lure_enabled: false,
        react_delay_min: reaction,
        react_delay_max: reaction,
        ..Config::default()
    };
    let mut game = Session {
        stop_during: Some(reaction),
        results: [Ok(ListenResult::Splash(-12.0))].into(),
        ..Session::default()
    };
    let state = SessionState::default();
    run(&mut game, &config, &state).unwrap();
    assert_eq!(state.progress().splashes, 1);
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen,
            Wait(reaction)
        ]
    );
}

#[test]
fn only_successful_cast_taps_count_even_if_stopped_before_listening() {
    let config = Config {
        lure_enabled: false,
        ..Config::default()
    };
    let state = SessionState::default();
    let mut game = Session {
        failed_key: Some(config.cast_key),
        stop_during: Some(config.cast_delay),
        ..Session::default()
    };
    assert!(run(&mut game, &config, &state).is_err());
    assert_eq!(state.progress().casts, 0);
    game.failed_key = None;
    run(&mut game, &config, &state).unwrap();
    assert_eq!(state.progress().casts, 1);
    assert_eq!(state.progress().timeouts, 0);
}

#[test]
fn monitoring_preserves_stats_and_restarting_fishing_keeps_pending_lure() {
    use crate::bot::Mode;

    let state = SessionState::default();
    let mut progress = state.progress();
    let completion = Instant::now() + LURE_CAST_TIME;
    progress.lure_completed_at = Some(completion);
    progress.casts = 3;
    progress.splashes = 2;
    progress.timeouts = 1;
    progress.begin(Mode::Monitor);
    assert_eq!(
        (progress.casts, progress.splashes, progress.timeouts),
        (3, 2, 1)
    );
    progress.begin(Mode::Fishing);
    assert_eq!(
        (progress.casts, progress.splashes, progress.timeouts),
        (0, 0, 0)
    );
    assert_eq!(progress.lure_completed_at, Some(completion));
}

#[test]
fn disconnect_ends_session_instead_of_triggering_a_recast() {
    let config = Config {
        lure_enabled: false,
        ..Config::default()
    };
    let mut game = Session {
        results: [Err(anyhow::anyhow!("stream lost"))].into(),
        ..Session::default()
    };
    let state = SessionState::default();
    let result = run(&mut game, &config, &state);
    assert_eq!(state.progress().timeouts, 0);
    assert_eq!(result.unwrap_err().to_string(), "stream lost");
    assert_eq!(
        game.actions,
        [
            Wait(STARTUP_DELAY),
            Tap(config.cast_key),
            Wait(config.cast_delay),
            Listen
        ]
    );
}
