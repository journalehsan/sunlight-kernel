use sunlight_media::{
    generation::PlaybackGenerations,
    timing::{TimeBase, Timestamp},
    video_clock::{ClockError, Decision, State, VideoClock},
};
fn pts(index: i64) -> Timestamp {
    Timestamp::new(index, TimeBase::new(1, 24).unwrap())
}

#[test]
fn absolute_fractional_deadlines_across_days_and_loops() {
    for (scale, rate) in [(1001, 24000), (1001, 30000), (1, 25), (1, 24)] {
        let base = TimeBase::new(scale, rate).unwrap();
        let mut owner = PlaybackGenerations::new();
        let first = Timestamp::new(47, base);
        let mut clock = VideoClock::start(&owner.begin(), Some(first), 101).unwrap();
        let expected =
            |index: u64| 101 + (index * scale as u64 * 1_000_000_000).div_ceil(rate as u64);
        assert_eq!(
            clock.deadline(Timestamp::new(10_000_047, base)),
            Ok(expected(10_000_000))
        );
        for index in 1..=10000 {
            let end = expected(index * 7);
            assert!(!clock.finish(7, end - 1).unwrap());
            assert!(clock.finish(7, end).unwrap());
            clock.next_loop(&owner.begin()).unwrap();
            assert_eq!(clock.deadline(first), Ok(end));
        }
    }
}
#[test]
fn decoder_and_display_stalls_do_not_shift_targets() {
    let mut owner = PlaybackGenerations::new();
    let token = owner.begin();
    let clock = VideoClock::start(&token, Some(pts(0)), 0).unwrap();
    let decide = |index, now| clock.decide(&token, pts(index), now).unwrap();
    assert_eq!(decide(0, 0), Decision::Due);
    assert_eq!(decide(1, 41_000_000), Decision::Wait(666_667));
    assert_eq!(decide(1, 42_000_000), Decision::Late(333_333));
    for index in 1..4 {
        assert_eq!(decide(index, 170_000_000), Decision::Expired)
    }
    assert_eq!(decide(4, 170_000_000), Decision::Late(3_333_333));
    assert_eq!(clock.deadline(pts(120)), Ok(5_000_000_000));
}
#[test]
fn pause_step_resume_and_last_interval() {
    let mut owner = PlaybackGenerations::new();
    let token = owner.begin();
    let mut clock = VideoClock::start(&token, Some(pts(0)), 0).unwrap();
    clock.pause(5).unwrap();
    let long = 9_000_000_000_000;
    assert_eq!(clock.decide(&token, pts(1), long), Ok(Decision::Hold));
    clock.resume(long + 5).unwrap();
    assert_eq!(clock.deadline(pts(1)), Ok(long + 41_666_667));
    clock.pause(long + 10).unwrap();
    clock.step(pts(119)).unwrap();
    clock.resume(long + 100).unwrap();
    let end = long + 100 + (5_000_000_000 - 4_958_333_334);
    assert!(!clock.finish(120, end - 1).unwrap());
    assert!(clock.finish(120, end).unwrap());
    assert_eq!(clock.state(), State::Ended);
    assert!(clock.resume(long + 200).is_err());
}
#[test]
fn cancellation_during_wait_and_fresh_restart() {
    let mut owner = PlaybackGenerations::new();
    let old = owner.begin();
    let clock = VideoClock::start(&old, Some(pts(0)), 0).unwrap();
    assert_eq!(
        clock.decide(&old, pts(1), 0),
        Ok(Decision::Wait(41_666_667))
    );
    let token = owner.begin();
    assert_eq!(clock.decide(&old, pts(1), 1), Ok(Decision::Cancelled));
    let mut next = VideoClock::start(&token, Some(pts(0)), 90).unwrap();
    assert_eq!(next.decide(&old, pts(1), 90), Ok(Decision::Obsolete));
    assert!(!next.finish(1, 41_666_756).unwrap());
    assert!(next.finish(1, 41_666_757).unwrap());
    next.stop();
    assert_eq!(next.decide(&token, pts(0), 90), Ok(Decision::Cancelled));
}
#[test]
fn reject_missing_inconsistent_and_overflowing_time() {
    let mut owner = PlaybackGenerations::new();
    let token = owner.begin();
    assert!(VideoClock::start(&token, None, 0).is_err());
    assert!(TimeBase::new(0, 24).is_err());
    let clock = VideoClock::start(&token, Some(pts(0)), u64::MAX).unwrap();
    assert_eq!(clock.deadline(pts(1)), Err(ClockError::Overflow));
    assert_eq!(clock.deadline(pts(i64::MAX)), Err(ClockError::Overflow));
    assert_eq!(clock.deadline(pts(-1)), Err(ClockError::Timestamp));
    assert_eq!(
        clock.deadline(Timestamp::new(5, TimeBase::MILLIS)),
        Err(ClockError::Timestamp)
    );
}
