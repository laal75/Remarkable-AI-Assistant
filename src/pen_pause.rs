//! Trigger on a pause in writing.
//!
//! The pen device is watched (read only, not grabbed, so xochitl still gets every event),
//! and a trigger is sent once the pen has been lifted for a while after writing.
//!
//! Ghostwriter draws by writing events into that same pen device, so what it draws would
//! look like writing too. `PenActivity` keeps track of when ghostwriter is busy and when it
//! is drawing, so that its own strokes neither trigger it again nor count as interruptions.

use anyhow::{Context, Result};
use evdev::raw_stream::RawDevice;
use evdev::EventType;
use log::{debug, info};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::mpsc;
use tokio::time::sleep;

use crate::cancellation::GhostwriterCancellation;
use crate::coordinator::TriggerEvent;
use crate::device::DeviceModel;
use crate::touch::pen_tool_selected;

const BTN_TOOL_RUBBER: u16 = 321;
const BTN_TOUCH: u16 = 330;
const SYN_DROPPED: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
/// A stroke keeps at most this many points for telling whether it is a mark
const MOST_STROKE_POINTS: usize = 5000;

/// Events this soon after ghostwriter stops drawing may still be its own, read late
const OWN_EVENT_MARGIN: Duration = Duration::from_millis(300);

/// What ghostwriter is doing, shared between the main loop, the drawing tool and the pen watcher.
#[derive(Debug)]
pub struct PenActivity {
    /// Between a trigger and the end of its processing
    busy: AtomicBool,
    /// The pen was put down by someone else while busy and not drawing
    interrupted: AtomicBool,
    /// Set at each trigger, for the watcher to forget the writing that led to it
    forget_writing: AtomicBool,
    /// When ghostwriter's current or last drawing began and ended (None while drawing)
    drawing: Mutex<(Option<SystemTime>, Option<SystemTime>)>,
    /// The writer's pen is on the screen now
    writing: AtomicBool,
    /// When the writer last lifted their pen
    last_lifted: Mutex<Option<Instant>>,
}

impl Default for PenActivity {
    fn default() -> Self {
        Self {
            busy: AtomicBool::new(false),
            interrupted: AtomicBool::new(false),
            forget_writing: AtomicBool::new(false),
            drawing: Mutex::new((None, None)),
            writing: AtomicBool::new(false),
            last_lifted: Mutex::new(None),
        }
    }
}

impl PenActivity {
    /// A trigger has been received and its processing is starting.
    pub fn begin(&self) {
        self.interrupted.store(false, Ordering::SeqCst);
        self.forget_writing.store(true, Ordering::SeqCst);
        self.busy.store(true, Ordering::SeqCst);
    }

    /// Processing has finished.
    pub fn end(&self) {
        self.busy.store(false, Ordering::SeqCst);
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Whether someone started writing again since this processing began
    pub fn interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }

    /// Wait for the writer, who started writing again while the answer was worked out, to stop:
    /// their pen off the screen for `quiet` (and `pen_near` saying it has moved away), for at most
    /// `at_most`. Whether they stopped; if so, the answer may be written after all.
    pub fn wait_for_writer(&self, quiet: Duration, at_most: Duration, pen_near: impl Fn() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < at_most {
            let lifted = *self.last_lifted.lock().unwrap();
            let still = !self.writing.load(Ordering::SeqCst) && lifted.is_none_or(|at| at.elapsed() >= quiet) && !pen_near();
            if still {
                self.interrupted.store(false, Ordering::SeqCst);
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    }

    /// Ghostwriter is about to draw with the pen.
    pub fn start_drawing(&self) {
        *self.drawing.lock().unwrap() = (Some(SystemTime::now()), None);
    }

    /// Ghostwriter has finished drawing with the pen.
    pub fn stop_drawing(&self) {
        let mut drawing = self.drawing.lock().unwrap();
        drawing.1 = Some(SystemTime::now());
    }

    /// Whether a pen event with this timestamp was ghostwriter's own drawing.
    fn is_own(&self, timestamp: SystemTime) -> bool {
        match *self.drawing.lock().unwrap() {
            (Some(_), None) => true,
            (Some(start), Some(end)) => timestamp >= start && timestamp <= end + OWN_EVENT_MARGIN,
            _ => false,
        }
    }
}

/// Decides when writing has paused: some writing, then the pen up for `pause`.
#[derive(Debug)]
pub struct PauseDetector {
    pause: Duration,
    /// The pen has written since the last trigger
    wrote: bool,
    touching: bool,
    lifted_at: Option<Instant>,
}

impl PauseDetector {
    pub fn new(pause: Duration) -> Self {
        Self {
            pause,
            wrote: false,
            touching: false,
            lifted_at: None,
        }
    }

    pub fn pen_down(&mut self) {
        self.wrote = true;
        self.touching = true;
    }

    pub fn pen_up(&mut self, now: Instant) {
        self.touching = false;
        self.lifted_at = Some(now);
    }

    /// Whether it is time to trigger
    pub fn due(&self, now: Instant) -> bool {
        self.wrote && !self.touching && self.lifted_at.is_some_and(|lifted| now.duration_since(lifted) >= self.pause)
    }

    /// Forget the writing so far: it has been sent, or is about to be.
    pub fn forget(&mut self) {
        self.wrote = false;
    }
}

/// A touch of the eraser this short is a tap
const TAP_AT_MOST: Duration = Duration::from_millis(400);
/// Two taps this close together are a double tap
const DOUBLE_TAP_WITHIN: Duration = Duration::from_millis(900);

/// Spots two quick taps of the Marker's eraser end.
#[derive(Debug, Default)]
pub struct EraserTaps {
    down_at: Option<Instant>,
    last_tap: Option<Instant>,
}

impl EraserTaps {
    pub fn down(&mut self, now: Instant) {
        self.down_at = Some(now);
    }

    /// The eraser has been lifted: whether that finished a double tap.
    pub fn up(&mut self, now: Instant) -> bool {
        let Some(down_at) = self.down_at.take() else {
            return false;
        };
        if now.duration_since(down_at) > TAP_AT_MOST {
            // Erasing, not tapping
            self.last_tap = None;
            return false;
        }
        match self.last_tap {
            Some(last_tap) if now.duration_since(last_tap) <= DOUBLE_TAP_WITHIN => {
                self.last_tap = None;
                true
            }
            _ => {
                self.last_tap = Some(now);
                false
            }
        }
    }
}

/// Watch the pen and send a trigger whenever writing pauses for `pause`, if there is one,
/// and, if `summon_with_eraser`, a summons whenever the eraser end taps twice.
pub async fn pen_pause_task(
    device_model: DeviceModel,
    pause: Option<Duration>,
    summon_with_eraser: bool,
    activity: Arc<PenActivity>,
    trigger_tx: mpsc::Sender<TriggerEvent>,
    cancellation: Arc<GhostwriterCancellation>,
) -> Result<()> {
    let pen_device_path = device_model.pen_device_path();
    match pause {
        Some(pause) => info!("Pen pause trigger: watching {} for a pause of {:?}", pen_device_path, pause),
        None => info!("Pen pause trigger: watching {} for the eraser only, not for pauses", pen_device_path),
    }
    // A raw stream, not evdev's synchronised one: while ghostwriter draws it sends tens of
    // thousands of events a second through this same device, more than this reader keeps
    // up with, and the synchronised stream's catching up after the kernel drops some
    // (SYN_DROPPED) spun forever at full speed without passing on another event. Events
    // lost here only matter as far as the pen's state goes, which is reset when it happens.
    let mut events = RawDevice::open(pen_device_path)
        .with_context(|| format!("Failed to open pen device {pen_device_path}"))?
        .into_event_stream()?;
    let mut detector = PauseDetector::new(pause.unwrap_or_default());
    // The eraser end of the Marker is near the screen
    let mut rubber = false;
    // The stroke under way is not writing: the eraser end, or a tool other than a pen
    let mut not_writing = false;
    // The stroke under way is the eraser end's
    let mut erasing = false;
    let mut eraser_taps = EraserTaps::default();
    // Where the pen is, in digitizer units, and the points of the stroke being written, on
    // the page, for spotting circles and underlines
    let mut pen_at = (0, 0);
    let mut stroke: Option<Vec<(f32, f32)>> = None;

    loop {
        if cancellation.should_cancel_main() {
            info!("Pen pause trigger: cancelled");
            return Ok(());
        }

        tokio::select! {
            event = events.next_event() => {
                let event = event?;
                if event.event_type() == EventType::SYNCHRONIZATION && event.code() == SYN_DROPPED {
                    // Events were lost (most likely while ghostwriter drew): start afresh. The
                    // pen says again where it is the next time it moves.
                    debug!("Pen pause trigger: pen events were dropped; resetting");
                    rubber = false;
                    not_writing = false;
                    erasing = false;
                    eraser_taps = EraserTaps::default();
                    stroke = None;
                    continue;
                }
                if event.event_type() == EventType::ABSOLUTE && event.code() == ABS_X {
                    pen_at.0 = event.value();
                }
                if event.event_type() == EventType::ABSOLUTE && event.code() == ABS_Y {
                    pen_at.1 = event.value();
                }
                if event.event_type() == EventType::SYNCHRONIZATION && event.code() == SYN_REPORT {
                    if let Some(points) = stroke.as_mut().filter(|points| points.len() < MOST_STROKE_POINTS) {
                        points.push(device_model.pen_input_to_virtual(pen_at));
                    }
                }
                if event.event_type() == EventType::KEY && event.code() == BTN_TOOL_RUBBER {
                    rubber = event.value() != 0;
                }
                if event.event_type() == EventType::KEY && event.code() == BTN_TOUCH {
                    if activity.is_own(event.timestamp()) {
                        continue;
                    }
                    if activity.forget_writing.swap(false, Ordering::SeqCst) {
                        detector.forget();
                    }
                    // Erasing, selecting or typing is not writing, and asks for nothing,
                    // except two quick taps of the eraser, which ask for a reply at once
                    if event.value() == 1 {
                        erasing = rubber;
                        not_writing = rubber || !pen_tool_selected();
                        if erasing {
                            eraser_taps.down(Instant::now());
                        }
                    }
                    if not_writing {
                        if event.value() == 0 {
                            not_writing = false;
                            if erasing && eraser_taps.up(Instant::now()) && summon_with_eraser && !activity.is_busy() {
                                info!("Pen pause trigger: the eraser tapped twice, asking for a reply");
                                detector.forget();
                                if trigger_tx.send(TriggerEvent::Summon).await.is_err() {
                                    return Ok(());
                                }
                            }
                            erasing = false;
                        }
                        debug!("Pen pause trigger: ignoring a stroke that is not writing");
                        continue;
                    }
                    if event.value() == 1 {
                        stroke = Some(vec![device_model.pen_input_to_virtual(pen_at)]);
                        activity.writing.store(true, Ordering::SeqCst);
                        detector.pen_down();
                        if activity.is_busy() && !activity.interrupted.swap(true, Ordering::SeqCst) {
                            info!("Pen pause trigger: writing again while the last pause is being answered");
                        }
                    } else {
                        activity.writing.store(false, Ordering::SeqCst);
                        *activity.last_lifted.lock().unwrap() = Some(Instant::now());
                        detector.pen_up(Instant::now());
                        if let Some(points) = stroke.take() {
                            crate::marks::stroke_finished(&points);
                        }
                    }
                }
            }
            _ = sleep(Duration::from_millis(250)) => {}
        }

        if activity.forget_writing.swap(false, Ordering::SeqCst) {
            detector.forget();
        }
        if pause.is_some() && !activity.is_busy() && detector.due(Instant::now()) {
            debug!("Pen pause trigger: writing paused");
            detector.forget();
            if trigger_tx.send(TriggerEvent::UserTouch).await.is_err() {
                info!("Pen pause trigger: trigger receiver dropped, exiting");
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_waits_for_the_writer_to_stop() {
        let activity = PenActivity::default();
        activity.begin();
        activity.interrupted.store(true, Ordering::SeqCst);
        // Still writing (the pen on the screen): not stopped within the time allowed
        activity.writing.store(true, Ordering::SeqCst);
        assert!(!activity.wait_for_writer(Duration::from_millis(10), Duration::from_millis(300), || false));
        assert!(activity.interrupted());
        // Lifted, and away from the screen a moment later: stopped
        activity.writing.store(false, Ordering::SeqCst);
        *activity.last_lifted.lock().unwrap() = Some(Instant::now());
        assert!(activity.wait_for_writer(Duration::from_millis(100), Duration::from_secs(2), || false));
        assert!(!activity.interrupted());
        // The pen hovering near the screen: not stopped yet
        activity.interrupted.store(true, Ordering::SeqCst);
        assert!(!activity.wait_for_writer(Duration::from_millis(10), Duration::from_millis(300), || true));
    }

    const PAUSE: Duration = Duration::from_secs(4);

    #[test]
    fn triggers_after_writing_then_a_pause() {
        let start = Instant::now();
        let mut detector = PauseDetector::new(PAUSE);

        detector.pen_down();
        detector.pen_up(start);

        assert!(!detector.due(start + Duration::from_secs(3)));
        assert!(detector.due(start + PAUSE));
    }

    #[test]
    fn does_not_trigger_without_writing_or_while_writing() {
        let start = Instant::now();
        let mut detector = PauseDetector::new(PAUSE);
        assert!(!detector.due(start + Duration::from_secs(60)));

        detector.pen_down();
        assert!(!detector.due(start + Duration::from_secs(60)));
    }

    #[test]
    fn writing_again_restarts_the_pause() {
        let start = Instant::now();
        let mut detector = PauseDetector::new(PAUSE);

        detector.pen_down();
        detector.pen_up(start);
        detector.pen_down();
        detector.pen_up(start + Duration::from_secs(3));

        assert!(!detector.due(start + PAUSE));
        assert!(detector.due(start + Duration::from_secs(7)));
    }

    #[test]
    fn triggers_once_per_pause() {
        let start = Instant::now();
        let mut detector = PauseDetector::new(PAUSE);

        detector.pen_down();
        detector.pen_up(start);
        detector.forget();

        assert!(!detector.due(start + Duration::from_secs(60)));
    }

    #[test]
    fn two_quick_taps_of_the_eraser_are_a_double_tap() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut taps = EraserTaps::default();

        taps.down(at(0));
        assert!(!taps.up(at(100)));
        taps.down(at(300));
        assert!(taps.up(at(400)));

        // And then a third tap starts afresh
        taps.down(at(600));
        assert!(!taps.up(at(700)));
    }

    #[test]
    fn erasing_or_slow_taps_are_not_a_double_tap() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut taps = EraserTaps::default();

        // A tap, then a long rub of the eraser
        taps.down(at(0));
        assert!(!taps.up(at(100)));
        taps.down(at(200));
        assert!(!taps.up(at(1500)));

        // Two taps too far apart
        taps.down(at(2000));
        assert!(!taps.up(at(2100)));
        taps.down(at(3200));
        assert!(!taps.up(at(3300)));
    }

    #[test]
    fn ghostwriters_own_strokes_are_recognised() {
        let activity = PenActivity::default();
        let before = SystemTime::now();
        assert!(!activity.is_own(before));

        activity.start_drawing();
        assert!(activity.is_own(SystemTime::now()));

        activity.stop_drawing();
        let after_drawing = SystemTime::now();
        assert!(activity.is_own(after_drawing));
        assert!(!activity.is_own(before));
        assert!(!activity.is_own(after_drawing + Duration::from_secs(1)));
    }
}
