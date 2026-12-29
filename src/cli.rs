//! Command-line options.

use std::time::Duration;

use clap::Parser;

use crate::keys::parse_button;

#[derive(Parser, Debug)]
#[command(
    name = "input-repeater",
    version,
    about = "Repeat any mouse or keyboard button while it is held",
    after_help = "Everything after `--` is run as the game command, e.g. Heroic wrapper arguments:\n  --button mouse4 --interval 10 --"
)]
pub struct Args {
    /// Button to repeat: mouse1..mouse8, key names (a, space, f1, arrow-left, ...), or numeric evdev code
    #[arg(short, long, value_parser = parse_button, default_value = "mouse4", value_name = "BUTTON")]
    pub button: u16,

    /// Repeat period in milliseconds
    #[arg(short, long, default_value_t = 10.0, value_name = "MS")]
    pub interval: f64,

    /// How long each repeated press stays down in milliseconds (default: half the interval)
    #[arg(long = "hold-ms", value_name = "MS")]
    pub hold_ms: Option<f64>,

    /// Limit to devices matching a path (event2), basename, or name substring; may be repeated
    #[arg(short, long, value_name = "FILTER")]
    pub device: Vec<String>,

    /// List input devices that have the chosen button and exit
    #[arg(long)]
    pub list: bool,

    /// Suppress log messages
    #[arg(short, long)]
    pub quiet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub interval: Duration,
    pub hold: Duration,
}

impl Args {
    pub fn timing(&self) -> Result<Timing, String> {
        if !self.interval.is_finite() || self.interval <= 0.0 {
            return Err("--interval must be a positive number of milliseconds".into());
        }
        let hold_ms = match self.hold_ms {
            Some(value) => {
                if !value.is_finite() || value < 0.0 {
                    return Err(
                        "--hold-ms must be zero or a positive number of milliseconds".into(),
                    );
                }
                value.min(self.interval)
            }
            None => self.interval / 2.0,
        };

        let interval = ms_to_duration(self.interval, "--interval")?;
        let hold = ms_to_duration(hold_ms, "--hold-ms")?.min(interval);
        // A zero hold would produce press/release at the same instant; keep a tiny press.
        let hold = if hold.is_zero() {
            Duration::from_micros(500).min(interval)
        } else {
            hold
        };
        Ok(Timing { interval, hold })
    }
}

fn ms_to_duration(ms: f64, flag: &str) -> Result<Duration, String> {
    Duration::try_from_secs_f64(ms / 1000.0).map_err(|_| format!("{flag} is out of range"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(interval: f64, hold_ms: Option<f64>) -> Args {
        Args {
            button: 275,
            interval,
            hold_ms,
            device: Vec::new(),
            list: false,
            quiet: false,
        }
    }

    #[test]
    fn default_timing_is_10ms_with_5ms_hold() {
        let timing = args(10.0, None).timing().unwrap();
        assert_eq!(timing.interval, Duration::from_millis(10));
        assert_eq!(timing.hold, Duration::from_millis(5));
    }

    #[test]
    fn clamps_hold_to_interval_and_rejects_bad_values() {
        let timing = args(10.0, Some(50.0)).timing().unwrap();
        assert_eq!(timing.hold, Duration::from_millis(10));
        assert!(args(0.0, None).timing().is_err());
        assert!(args(-5.0, None).timing().is_err());
        assert!(args(f64::NAN, None).timing().is_err());
        assert!(args(10.0, Some(-1.0)).timing().is_err());
    }
}
