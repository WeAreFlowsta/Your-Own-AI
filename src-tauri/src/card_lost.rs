//! The engine lost the graphics card: the driver hung, was reset, or was
//! replaced under it by an update. The engine keeps running after that and
//! answers every request with "Compute error" until it is started again
//! (seen 2027-01-01). So it is stopped the moment it says so, and the reply
//! that failed is asked again of a fresh one, once. When that one loses the
//! card too, the person is told in plain words instead.

use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ONCE: &str = "Your graphics card stopped answering, and the AI engine stopped with it. Ask again: the engine starts fresh.";
/// What a load ends with when the card goes away during it, the first time.
pub const DURING_LOAD: &str = "MODEL_CARD_LOST";
pub const AGAIN: &str = "Your graphics card stopped answering again. Restarting the computer usually puts that right, above all after an update of its driver.";

/// Losses this far apart are two separate events.
const TOGETHER: Duration = Duration::from_secs(10 * 60);
/// A reply that failed this soon after a loss failed because of it.
const JUST_NOW: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    Once,
    Again,
}

impl Lost {
    /// What the person reads when the reply is not simply asked again.
    pub fn words(self) -> &'static str {
        match self {
            Lost::Once => ONCE,
            Lost::Again => AGAIN,
        }
    }
}

/// Engines that lost the card, each once.
static SEEN: Mutex<Vec<(u32, Instant)>> = Mutex::new(Vec::new());

/// Is this line of the engine's output the card going away?
pub fn says_so(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("device lost") || l.contains("errordevicelost")
}

/// Keeps it; false when this engine had said it already.
pub fn note(pid: u32) -> bool {
    let Ok(mut seen) = SEEN.lock() else { return false };
    if seen.iter().any(|(p, _)| *p == pid) {
        return false;
    }
    seen.push((pid, Instant::now()));
    true
}

fn judge(seen: &[(u32, Instant)], now: Instant) -> Option<Lost> {
    let (_, last) = seen.last()?;
    if now.duration_since(*last) > JUST_NOW {
        return None;
    }
    let near = seen.iter().filter(|(_, t)| now.duration_since(*t) <= TOGETHER).count();
    Some(if near > 1 { Lost::Again } else { Lost::Once })
}

/// For the app's own test: the losses so far were long ago.
pub fn forget() {
    if let Ok(mut seen) = SEEN.lock() {
        seen.clear();
    }
}

/// Did this engine lose the card, and is it the second in a short time?
pub fn by(pid: u32) -> Option<Lost> {
    let seen = SEEN.lock().ok()?;
    seen.last().filter(|(p, _)| *p == pid)?;
    judge(&seen, Instant::now())
}

/// Why a reply of the engine just failed, when this is why. The engine's own
/// line can arrive a moment after the failed reply.
pub async fn after_failure() -> Option<Lost> {
    for _ in 0..5 {
        let now = SEEN.lock().ok().and_then(|s| judge(&s, Instant::now()));
        if now.is_some() {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_own_lines_are_known() {
        assert!(says_so("6.08.049.052 E ggml_vulkan: device lost on Vulkan0"));
        assert!(says_so("vk::Queue::submit: ErrorDeviceLost"));
        for other in ["ggml_vulkan: ErrorOutOfDeviceMemory", "srv decode: Compute error. off = 0", "ggml_vulkan: Found 1 Vulkan devices:"] {
            assert!(!says_so(other), "{other}");
        }
    }

    #[test]
    fn once_is_tried_again_and_twice_in_a_short_time_is_said() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert_eq!(judge(&[], at(0)), None);
        assert_eq!(judge(&[(1, at(0))], at(2)), Some(Lost::Once));
        assert_eq!(judge(&[(1, at(0))], at(60)), None, "a later failure has another cause");
        assert_eq!(judge(&[(1, at(0)), (2, at(90))], at(91)), Some(Lost::Again));
        assert_eq!(judge(&[(1, at(0)), (2, at(3600))], at(3601)), Some(Lost::Once), "an hour apart");
    }
}
