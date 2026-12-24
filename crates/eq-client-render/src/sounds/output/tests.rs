use super::*;
use std::{
    cell::{Cell, RefCell},
    sync::Once,
};

/// Asks for the PC's devices on a thread that stays. On Windows the audio
/// library makes one list of them for the whole program, and Windows unloads
/// what the list calls once the thread that made it has ended. The next thread
/// to ask then crashes. The client asks on its main thread, a test on a thread
/// that ends with it.
pub(super) fn keep_the_devices() {
    static KEPT: Once = Once::new();
    KEPT.call_once(|| {
        let (asked, answer) = channel();
        std::thread::spawn(move || {
            usual_rate();
            asked.send(()).unwrap();
            loop {
                std::thread::park();
            }
        });
        answer.recv().unwrap();
    });
}

/// A PC whose devices a test plugs in, pulls out and listens to.
#[derive(Default)]
struct Desk {
    default: Cell<Option<u8>>,
    /// Whether a device refuses to open.
    broken: Cell<bool>,
    /// Whether a device is lost as soon as it opens.
    flaky: Cell<bool>,
    opened: RefCell<Vec<u8>>,
}

struct Speaker {
    tap: Tap,
    lost: Arc<AtomicBool>,
}

impl Devices for &Desk {
    type Id = u8;
    type Stream = Speaker;

    fn default_id(&self) -> Option<u8> {
        self.default.get()
    }

    fn open(
        &self,
        tap: impl Fn() -> Tap,
        lost: &Arc<AtomicBool>,
    ) -> Result<Speaker, DeviceSinkError> {
        self.opened.borrow_mut().extend(self.default.get());
        if self.broken.get() {
            return Err(DeviceSinkError::NoDevice);
        }
        lost.store(self.flaky.get(), Ordering::Relaxed);
        Ok(Speaker {
            tap: tap(),
            lost: Arc::clone(lost),
        })
    }
}

/// Counts its frames: the left sample is the frame, the right its negative.
struct Count(u16);

impl Iterator for Count {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let frame = f32::from(self.0 / 2 + 1);
        let sample = if self.0.is_multiple_of(2) {
            frame
        } else {
            -frame
        };
        self.0 = self.0.wrapping_add(1);
        Some(sample)
    }
}

impl Source for Count {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        STEREO
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(1000).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// A keeper whose mixer plays 1000 frames a second, all of them counted.
fn keeper(desk: &Desk) -> (Keeper<&Desk>, Instant) {
    let (mixer, sound) = mixer(STEREO, NonZero::new(1000).unwrap());
    mixer.add(Count(0));
    let start = Instant::now();
    (Keeper::new(desk, sound, start), start)
}

fn heard(keeper: &mut Keeper<&Desk>, samples: usize) -> Vec<Sample> {
    let speaker = keeper.stream.as_mut().expect("a device is open");
    speaker.tap.by_ref().take(samples).collect()
}

/// The first frames after the keeper opened something, as whole numbers.
#[track_caller]
fn assert_heard(keeper: &mut Keeper<&Desk>, samples: usize, expected: &[f32]) {
    let heard = heard(keeper, samples);
    assert_eq!(heard.len(), expected.len());
    assert!(
        heard
            .iter()
            .zip(expected)
            .all(|(heard, expected)| (heard - expected).abs() < 0.01),
        "{heard:?} is not {expected:?}"
    );
}

#[test]
fn a_lost_device_gives_way_to_the_new_default_and_sounds_go_on() {
    let desk = Desk::default();
    desk.default.set(Some(1));
    let (mut keeper, start) = keeper(&desk);
    keeper.step(start);
    // The device stops after a left sample, and the headset is still the
    // default when that is noticed.
    assert_heard(&mut keeper, 3, &[1.0, -1.0, 2.0]);
    let gone = start + Duration::from_millis(100);
    keeper.step(gone);
    desk.broken.set(true);
    let speaker = keeper.stream.as_ref().unwrap();
    speaker.lost.store(true, Ordering::Relaxed);
    keeper.step(gone + TICK);
    assert!(keeper.stream.is_none());
    // The monitor's speakers become the default a second later.
    desk.default.set(Some(2));
    desk.broken.set(false);
    let mut now = gone + TICK;
    while keeper.stream.is_none() {
        now += TICK;
        assert!(now < gone + LOOK + TICK * 2, "no device was opened");
        keeper.step(now);
    }
    assert_eq!(*desk.opened.borrow(), [1, 2]);
    // The sound is where it would have been, left on the left.
    let silent = (now - gone).as_millis();
    let next = f32::from(u16::try_from(silent).unwrap() + 3 - 50);
    assert_heard(&mut keeper, 2, &[next, -next]);
}

#[test]
fn a_new_default_takes_over_from_a_device_that_still_plays() {
    let desk = Desk::default();
    desk.default.set(Some(1));
    let (mut keeper, start) = keeper(&desk);
    keeper.step(start);
    assert_heard(&mut keeper, 2, &[1.0, -1.0]);
    keeper.step(start + LOOK);
    assert_eq!(*desk.opened.borrow(), [1], "the same default stays open");
    desk.default.set(Some(2));
    keeper.step(start + LOOK * 2);
    assert_eq!(*desk.opened.borrow(), [1, 2]);
    assert_heard(&mut keeper, 2, &[2.0, -2.0]);
    // With no default at all, what still plays goes on.
    desk.default.set(None);
    keeper.step(start + LOOK * 3);
    assert_heard(&mut keeper, 2, &[3.0, -3.0]);
}

/// Steps through five minutes and counts the devices opened.
fn five_minutes(desk: &Desk) -> usize {
    let (mut keeper, start) = keeper(desk);
    let mut now = start;
    while now < start + Duration::from_secs(300) {
        keeper.step(now);
        now += TICK;
    }
    desk.opened.borrow().len()
}

#[test]
fn a_device_that_does_not_open_or_stay_is_tried_calmly() {
    let broken = Desk::default();
    broken.default.set(Some(1));
    broken.broken.set(true);
    // After 0, 4, 12, 28 and 60 seconds, then every 60.
    assert_eq!(five_minutes(&broken), 8);
    let flaky = Desk::default();
    flaky.default.set(Some(1));
    flaky.flaky.set(true);
    assert_eq!(five_minutes(&flaky), 8);
    assert_eq!(five_minutes(&Desk::default()), 0, "there is none to try");
}

#[test]
fn a_lost_device_opens_the_new_default_at_once_and_only_once() {
    let desk = Desk::default();
    desk.default.set(Some(1));
    let (mut keeper, start) = keeper(&desk);
    let lose = |keeper: &Keeper<&Desk>| {
        let speaker = keeper.stream.as_ref().unwrap();
        speaker.lost.store(true, Ordering::Relaxed);
    };
    keeper.step(start);
    // Lost between two looks at the default.
    let gone = start + LOOK * 8 + TICK;
    keeper.step(start + LOOK * 8);
    lose(&keeper);
    desk.default.set(Some(2));
    keeper.step(gone);
    assert_eq!(*desk.opened.borrow(), [1, 2]);
    // The same device lost and back, as when its driver starts again.
    let again = gone + LOOK * 8 + TICK;
    keeper.step(gone + LOOK * 8);
    lose(&keeper);
    for tick in 0..200 {
        keeper.step(again + TICK * tick);
    }
    assert_eq!(*desk.opened.borrow(), [1, 2, 2]);
}

#[test]
fn a_new_default_ends_the_wait_for_a_device_that_does_not_open() {
    let desk = Desk::default();
    desk.default.set(Some(1));
    desk.broken.set(true);
    let (mut keeper, start) = keeper(&desk);
    for second in 0..60 {
        keeper.step(start + Duration::from_secs(second));
    }
    desk.default.set(Some(2));
    desk.broken.set(false);
    keeper.step(start + Duration::from_secs(60));
    assert!(keeper.stream.is_some());
}

#[test]
fn a_device_hears_silence_while_nothing_plays() {
    let desk = Desk::default();
    desk.default.set(Some(1));
    let (mixer, sound) = mixer(STEREO, NonZero::new(1000).unwrap());
    let start = Instant::now();
    let mut keeper = Keeper::new(&desk, sound, start);
    keeper.step(start);
    assert_heard(&mut keeper, 3, &[0.0; 3]);
    mixer.add(Count(0));
    assert_heard(&mut keeper, 3, &[0.0, 1.0, -1.0]);
}
