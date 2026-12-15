//! Countdown timers and the tray indicator: the timer engine, the indicator renderer, their
//! settings and the wake-up scheduling. Pure logic: no Win32, no files except font loading.
//! Lifted from the tray-timer application.

pub mod fonts;
pub mod indicator;
pub mod scheduler;
pub mod settings;
pub mod timer;

pub use settings::CountdownSettings;
