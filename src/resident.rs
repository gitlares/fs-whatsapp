//! Process lifetime. A visible window borrows the accounts only until it closes.
//! With no window, AppKit runs its menu and Dock events until a worker or a
//! deadline wakes it. No render context or poll timer is needed.
use fs_whats::{
    app::{App, Closed, Headless},
    backend::Waker,
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn fs_background_wait(seconds: f64) -> i32;
    fn fs_background_wake();
}

#[derive(Default)]
struct Alarm(Mutex<Option<Instant>>);

impl Alarm {
    fn schedule(&self, delay: Duration) {
        let Some(time) = Instant::now().checked_add(delay) else {
            return;
        };
        let mut alarm = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if alarm.is_none_or(|old| time < old) {
            *alarm = Some(time);
            drop(alarm);
            // SAFETY: the Swift signal is thread-safe and has no borrowed state.
            unsafe { fs_background_wake() };
        }
    }

    fn remaining(&self, now: Instant) -> Option<Duration> {
        let mut alarm = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let remaining = (*alarm)?.saturating_duration_since(now);
        if remaining.is_zero() {
            *alarm = None;
        }
        Some(remaining)
    }
}

fn wait_for_window(app: &mut App, waker: &Waker) -> bool {
    let alarm = Arc::new(Alarm::default());
    let worker = Arc::clone(&alarm);
    waker.attach(move |delay| worker.schedule(delay));
    loop {
        match app.headless_frame() {
            Headless::Quit => return false,
            Headless::Show => return true,
            Headless::Wait(requested) => {
                let wait = requested
                    .into_iter()
                    .chain(alarm.remaining(Instant::now()))
                    .min()
                    .unwrap_or(Duration::from_secs(30))
                    .clamp(Duration::from_millis(16), Duration::from_secs(30));
                // SAFETY: called on the process main thread between window loops.
                if unsafe { fs_background_wait(wait.as_secs_f64()) } != 0 {
                    return false;
                }
            }
        }
    }
}

pub fn run<E>(
    app: &mut App,
    waker: &Waker,
    start_hidden: bool,
    mut window: impl FnMut(&mut App) -> Result<(), E>,
) -> Result<(), E> {
    let mut hidden = start_hidden && app.try_start_hidden();
    if hidden {
        app.window_gone();
    }
    let result = loop {
        if hidden && !wait_for_window(app, waker) {
            break Ok(());
        }
        let result = window(app);
        // Release the last repaint callback even if initialization failed.
        waker.attach(|_| {});
        let next = app.closed();
        app.window_gone();
        if result.is_err() || next == Closed::Quit {
            break result;
        }
        hidden = next == Closed::Hide;
    };
    app.shutdown();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs_whats::{model::Action, paths::AppDirs, settings::Settings};

    #[test]
    fn closing_and_reopening_keeps_the_same_session() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(directory.path()), Settings::default());
        let mut windows = 0;
        run(&mut app, &Waker::default(), false, |app| {
            windows += 1;
            if windows == 1 {
                app.start_hidden();
                app.actions.push(Action::ShowWindow);
                app.composer = "fixture".into();
            } else {
                assert_eq!(app.composer, "fixture");
                assert_eq!(windows, 2);
            }
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(windows, 2);
    }
}
