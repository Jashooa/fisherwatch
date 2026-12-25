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
}

impl Actions for Session {
    fn tap(&mut self, key: KeyCode) -> Result<bool> {
        self.actions.push(Tap(key));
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
    let mut lure = LureTimer::default();
    let mut game = Session {
        stop_during: Some(config.post_lure_delay),
        ..Session::default()
    };
    run(&mut game, &config, &mut lure).unwrap();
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
    let completion = lure.completed_at.unwrap();
    let expiry = completion + config.lure_duration;
    assert!(!lure.due(expiry - Duration::from_nanos(1), config.lure_duration));
    assert!(lure.due(expiry, config.lure_duration));

    let mut restarted = Session {
        results: [Ok(ListenResult::Stopped)].into(),
        ..Session::default()
    };
    run(&mut restarted, &config, &mut lure).unwrap();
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
    let mut lure = LureTimer::default();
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
    assert!(lure.completed_at.unwrap() >= before + LURE_CAST_TIME);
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
    let mut lure = LureTimer::default();
    let mut game = Session {
        results: [Ok(ListenResult::Splash(-21.0)), Ok(ListenResult::Stopped)].into(),
        ..Session::default()
    };
    run(&mut game, &config, &mut lure).unwrap();
    assert!(lure.completed_at.is_none());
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
fn disconnect_ends_session_instead_of_triggering_a_recast() {
    let config = Config {
        lure_enabled: false,
        ..Config::default()
    };
    let mut game = Session {
        results: [Err(anyhow::anyhow!("stream lost"))].into(),
        ..Session::default()
    };
    let result = run(&mut game, &config, &mut LureTimer::default());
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
