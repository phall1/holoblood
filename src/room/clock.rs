//! There is no global time basis in World. Honor known importer contracts,
//! keep short clocks relative, and disclose inferred calendar dates.
use super::World;
use crate::model::Entity;

#[derive(Clone, Copy)]
pub(super) enum Basis {
    Seconds,
    Unix,
    Inferred,
}

fn plausible_epoch(seconds: f64) -> bool {
    (100_000_000.0..253_402_300_800.).contains(&seconds)
}

fn imported_epoch(e: &Entity) -> bool {
    e.data["owner"] == "maritime/v1"
        || (e.source.starts_with("https://earthquake.usgs.gov/")
            && e.data["properties"]["time"].is_number()
            && e.data["properties"]["observed_at"].is_null())
}

impl Basis {
    pub(super) fn record(e: &Entity, t: f64) -> Self {
        let reference = if e.kind == "track" {
            e.data["samples"][0][0].as_f64().unwrap_or(t)
        } else {
            t
        };
        if imported_epoch(e) {
            Self::Unix
        } else if e.status != "simulated" && plausible_epoch(reference) {
            Self::Inferred
        } else {
            Self::Seconds
        }
    }

    pub(super) fn timeline(world: &World) -> Self {
        let mut basis = None;
        for e in world
            .entities
            .values()
            .filter(|e| e.kind == "track" && !e.hidden)
        {
            let Some(first) = e.data["samples"][0][0].as_f64() else {
                continue;
            };
            match Self::record(e, first) {
                Self::Seconds => return Self::Seconds,
                Self::Inferred => basis = Some(Self::Inferred),
                Self::Unix => {
                    basis.get_or_insert(Self::Unix);
                }
            }
        }
        basis.unwrap_or(if plausible_epoch(world.time) {
            Self::Inferred
        } else {
            Self::Seconds
        })
    }

    pub(super) fn help(self) -> &'static str {
        match self {
            Self::Seconds => "Session seconds",
            Self::Unix => "UTC from source timestamps",
            Self::Inferred => {
                "UTC inferred from timestamp magnitude; session has no explicit time basis"
            }
        }
    }

    fn calendar(self, seconds: f64) -> bool {
        !matches!(self, Self::Seconds) && (-62_135_596_800.0..253_402_300_800.).contains(&seconds)
    }

    pub(super) fn display(self, seconds: f64) -> String {
        if !self.calendar(seconds) {
            return format!("{seconds:.2} s");
        }
        let whole = seconds.floor() as i64;
        let (year, month, day) = date(whole.div_euclid(86_400));
        format!("{day:02} {month} {year}   {} UTC", time(whole))
    }

    pub(super) fn bound(self, seconds: f64, other: f64) -> String {
        if !self.calendar(seconds) {
            return format!("{seconds:.1} s");
        }
        let whole = seconds.floor() as i64;
        if whole.div_euclid(86_400) == (other.floor() as i64).div_euclid(86_400) {
            return time(whole);
        }
        let (_, month, day) = date(whole.div_euclid(86_400));
        format!("{day:02} {month}  {}", time(whole))
    }
}

fn time(s: i64) -> String {
    let s = s.rem_euclid(86400);
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

// Gregorian civil_from_days (Howard Hinnant). March starts the computational
// year, keeping leap days at the end of each year in the 400-year cycle.
fn date(days: i64) -> (i64, &'static str, i64) {
    let days = days + 719468;
    let cycle = days / 146097;
    let d = days % 146097;
    let year = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let ordinal = d - (365 * year + year / 4 - year / 100);
    let m = (5 * ordinal + 2) / 153;
    let day = ordinal - (153 * m + 2) / 5 + 1;
    let month = [
        "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb",
    ][m as usize];
    (cycle * 400 + year + i64::from(m >= 10), month, day)
}

#[test]
fn timestamp_basis_respects_importers_and_relative_tracks() {
    let mut world = World {
        time: 1704093009.,
        ..Default::default()
    };
    let mut track = Entity {
        kind: "track".into(),
        data: serde_json::json!({"samples":[[0,0,0,0],[1704093009,1,0,0]]}),
        ..Default::default()
    };
    assert!(matches!(Basis::record(&track, world.time), Basis::Seconds));
    world.entities.insert("relative".into(), track.clone());
    assert!(matches!(Basis::timeline(&world), Basis::Seconds));
    track.data["owner"] = "maritime/v1".into();
    world.entities.insert("relative".into(), track);
    assert_eq!(
        Basis::timeline(&world).display(0.),
        "01 Jan 1970   00:00:00 UTC"
    );
}

#[test]
fn separates_simulation_and_calendar_time() {
    assert_eq!(Basis::Seconds.display(-1.25), "-1.25 s");
    assert_eq!(Basis::Unix.display(-1.), "31 Dec 1969   23:59:59 UTC");
    assert_eq!(
        Basis::Unix.display(951_782_400.),
        "29 Feb 2000   00:00:00 UTC"
    );
    assert_eq!(
        Basis::Inferred.display(1704093009.476),
        "01 Jan 2024   07:10:09 UTC"
    );
    assert_eq!(Basis::Unix.bound(1704093009., 1704093010.), "07:10:09");
}
