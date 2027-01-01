//! Where the time of a start goes. With `CIMLENS_TIMING` set, every step of starting up writes
//! a line with the moment it was done, in milliseconds since 1970, so that a run can be laid
//! beside the moment it was asked for. Without it nothing is written.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("CIMLENS_TIMING").is_some())
}

fn write(step: &str, at: f64) {
    eprintln!("[start] {at:.1} {step}");
}

/// The step `step` is done now.
pub fn mark(step: &str) {
    if on() {
        write(step, SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0));
    }
}

/// Steps of a window, which knows when they were: its page asked for, its script run, its first picture drawn.
#[tauri::command]
pub fn startup_marks(marks: Vec<(String, f64)>) {
    if on() {
        marks.iter().for_each(|(step, at)| write(step, *at));
    }
}
