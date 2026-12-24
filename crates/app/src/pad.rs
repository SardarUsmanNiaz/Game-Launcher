//! Controllers. Reads them only while the window is in front, and hardly at all when none is plugged in.

use crate::app;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::XboxController::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Up, Down, Left, Right, A, B, X, Y, L1, R1, Start, Select,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static THREAD: OnceLock<std::thread::Thread> = OnceLock::new();

pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::Relaxed);
    if on {
        if let Some(t) = THREAD.get() {
            t.unpark();
        }
    }
}

fn pressed(s: &XINPUT_GAMEPAD) -> Vec<Button> {
    use Button::*;
    const DEAD: i16 = 16000;
    let b = |m: u16| s.wButtons & m != 0;
    [
        (Up, b(XINPUT_GAMEPAD_DPAD_UP) || s.sThumbLY > DEAD), (Down, b(XINPUT_GAMEPAD_DPAD_DOWN) || s.sThumbLY < -DEAD),
        (Left, b(XINPUT_GAMEPAD_DPAD_LEFT) || s.sThumbLX < -DEAD), (Right, b(XINPUT_GAMEPAD_DPAD_RIGHT) || s.sThumbLX > DEAD),
        (A, b(XINPUT_GAMEPAD_A)), (B, b(XINPUT_GAMEPAD_B)), (X, b(XINPUT_GAMEPAD_X)), (Y, b(XINPUT_GAMEPAD_Y)),
        (L1, b(XINPUT_GAMEPAD_LEFT_SHOULDER)), (R1, b(XINPUT_GAMEPAD_RIGHT_SHOULDER)), (Start, b(XINPUT_GAMEPAD_START)), (Select, b(XINPUT_GAMEPAD_BACK)),
    ]
    .into_iter().filter(|x| x.1).map(|x| x.0).collect()
}

/// Turns held buttons into presses: once at first, then repeating for directions.
#[derive(Default)]
struct Repeat {
    held: Vec<(Button, Duration)>,
}

impl Repeat {
    fn step(&mut self, down: &[Button], t: Duration) -> Vec<Button> {
        self.held.retain(|h| down.contains(&h.0));
        let mut out = Vec::new();
        for b in down {
            match self.held.iter_mut().find(|h| h.0 == *b) {
                None => {
                    self.held.push((*b, t + Duration::from_millis(380)));
                    out.push(*b);
                }
                Some(h) if t >= h.1 && matches!(b, Button::Up | Button::Down | Button::Left | Button::Right) => {
                    h.1 = t + Duration::from_millis(95);
                    out.push(*b);
                }
                _ => {}
            }
        }
        out
    }
}

pub fn start() {
    std::thread::spawn(|| {
        let _ = THREAD.set(std::thread::current());
        let t0 = Instant::now();
        let mut repeat = Repeat::default();
        let mut slot = None;
        loop {
            if !ACTIVE.load(Ordering::Relaxed) {
                slot = None;
                std::thread::park();
                // Buttons still held from inside the game shouldn't do anything here.
                repeat.held = [Button::A, Button::B, Button::X, Button::Y, Button::Start].map(|b| (b, Duration::MAX)).to_vec();
                continue;
            }
            let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
            let found = match slot {
                Some(i) => unsafe { XInputGetState(i, &mut s) == 0 }.then_some(i),
                None => (0..4).find(|i| unsafe { XInputGetState(*i, &mut s) == 0 }),
            };
            slot = found;
            if found.is_none() {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            for b in repeat.step(&pressed(&s.Gamepad), t0.elapsed()) {
                app::post(move |a| a.pad(b));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_repeat_and_buttons_do_not() {
        let mut r = Repeat::default();
        let ms = Duration::from_millis;
        assert_eq!(r.step(&[Button::Down, Button::A], ms(0)), [Button::Down, Button::A]);
        assert!(r.step(&[Button::Down, Button::A], ms(100)).is_empty());
        assert_eq!(r.step(&[Button::Down, Button::A], ms(400)), [Button::Down]);
        assert!(r.step(&[], ms(420)).is_empty());
        assert_eq!(r.step(&[Button::A], ms(430)), [Button::A]);
    }
}
