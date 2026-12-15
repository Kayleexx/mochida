use jiff::{Timestamp, tz::TimeZone};
use std::time::Duration;

pub(super) type Frame = (i64, u64, bool);

pub(super) fn delay(current: u64, next: u64, speed: u32) -> Option<Duration> {
    let elapsed = next.checked_sub(current)?;
    if elapsed > 30 {
        return None;
    }
    Some(Duration::from_millis(
        (elapsed * 1000 / u64::from(speed.max(1))).max(100),
    ))
}

pub(super) fn local(t: u64, zone: &TimeZone) -> Option<jiff::Zoned> {
    let stamp = Timestamp::from_second(t.try_into().ok()?).ok()?;
    Some(stamp.to_zoned(zone.clone()))
}
pub(super) fn label(t: u64, now: u64, zone: &TimeZone) -> String {
    let Some(at) = local(t, zone) else {
        return "Time unavailable".into();
    };
    let today = local(now, zone).map(|z| z.date());
    let day = if today == Some(at.date()) {
        "Today".into()
    } else if today.and_then(|d| d.yesterday().ok()) == Some(at.date()) {
        "Yesterday".into()
    } else {
        at.date().to_string()
    };
    format!(
        "{} {:02}:{:02}:{:02}",
        day,
        at.hour(),
        at.minute(),
        at.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_intervals_and_discontinuities() {
        assert_eq!(delay(20, 25, 2), Some(Duration::from_millis(2500)));
        assert_eq!(delay(100, 103, 4), Some(Duration::from_millis(750)));
        assert_eq!(delay(5, 5, 1), Some(Duration::from_millis(100)));
        assert_eq!(delay(100, 50, 1), None);
        assert_eq!(delay(5, u64::MAX, 4), None);
    }
    #[test]
    fn local_day_across_dst() -> Result<(), jiff::Error> {
        let zone = TimeZone::get("America/New_York")?;
        let at = |s: &str| s.parse::<Timestamp>().map(|t| t.as_second() as u64);
        let now = at("2026-03-09T04:05:00Z")?;
        assert_eq!(label(now - 600, now, &zone), "Yesterday 23:55:00");
        assert_eq!(label(now, now, &zone), "Today 00:05:00");
        assert_eq!(
            label(at("2026-03-08T05:15:00Z")?, now, &zone),
            "Yesterday 00:15:00"
        );
        assert!(local(u64::MAX, &zone).is_none());
        Ok(())
    }
}
