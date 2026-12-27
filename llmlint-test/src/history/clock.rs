//! Moments and ids, as a history writes them.

use std::time::{Duration, SystemTime};

use crate::documents::{SuiteId, Timestamp};
use crate::error::{Error, IoAction, Result};

/// `now` as a document gives a moment, to the second.
pub(crate) fn timestamp(now: SystemTime) -> Timestamp {
    let (y, mo, d, h, mi, s) = civil(since_epoch(now).as_secs());
    Timestamp::try_from(format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"))
        .expect("a civil time is a timestamp")
}

/// `days` days before `now`.
pub(crate) fn days_before(now: SystemTime, days: u64) -> Timestamp {
    let back = Duration::from_secs(days * 24 * 60 * 60);
    timestamp(now.checked_sub(back).unwrap_or(SystemTime::UNIX_EPOCH))
}

/// A new suite run's id: its start to the nanosecond, so that ids sort by time, and
/// 96 random bits, so that two machines never give one id to two suite runs.
pub(crate) fn new_id(started: SystemTime) -> Result<SuiteId> {
    let at = since_epoch(started);
    let (y, mo, d, h, mi, s) = civil(at.as_secs());
    let mut random = [0u8; 12];
    getrandom::fill(&mut random).map_err(|e| Error::Io {
        action: IoAction::Read,
        path: "the system's random numbers".into(),
        reason: e.to_string(),
    })?;
    let random: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(SuiteId::try_from(format!(
        "{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z-{:08x}-{random}",
        at.subsec_nanos()
    ))
    .expect("letters, digits and dashes are an id"))
}

fn since_epoch(now: SystemTime) -> Duration {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
}

/// Seconds since 1970 as a UTC (year, month, day, hour, minute, second): Howard
/// Hinnant's `civil_from_days`.
fn civil(secs: u64) -> (u64, u64, u64, u64, u64, u64) {
    let (days, rest) = (secs / 86_400 + 719_468, secs % 86_400);
    let (era, day_of_era) = (days / 146_097, days % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn a_moment_is_utc_and_ids_sort_by_it() {
        assert_eq!(timestamp(at(0)).as_str(), "1970-01-01T00:00:00Z");
        assert_eq!(
            timestamp(at(1_700_000_000)).as_str(),
            "2023-11-14T22:13:20Z"
        );
        assert_eq!(
            timestamp(at(1_709_164_800)).as_str(),
            "2024-02-29T00:00:00Z"
        );
        assert_eq!(
            days_before(at(1_700_000_000), 1).as_str(),
            "2023-11-13T22:13:20Z"
        );
        // 100 ns is the least that Windows tells apart.
        let ids = [
            new_id(at(10)).unwrap(),
            new_id(at(10) + Duration::from_nanos(100)).unwrap(),
            new_id(at(11)).unwrap(),
        ];
        assert!(ids.is_sorted(), "{ids:?}");
        assert_ne!(new_id(at(10)).unwrap(), new_id(at(10)).unwrap());
    }
}
