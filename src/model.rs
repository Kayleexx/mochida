pub use crate::activity::{Activity, Category, Evidence, Severity};
use serde::{Deserialize, Serialize};
pub const SPECIES: [&str; 8] = [
    "Mochi", "Crabbie", "Shroomie", "Nekomata", "Dorami", "Mogura", "Ghost", "Mochida",
];
#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Id {
    pub pid: u32,
    pub start: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Proc {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<crate::identity::AppId>,
    pub id: Id,
    pub parent: u32,
    pub name: String,
    pub state: char,
    pub uid: Option<u32>,
    pub age: u64,
    pub threads: u32,
    pub rss: u64,
    pub cpu: Option<f32>,
    pub io: Option<u64>,
    pub gpu: Option<u64>,
    pub kind: u8,
    pub stale: bool,
    pub pss: Option<u64>,
}
impl Proc {
    pub fn display_name(&self) -> &str {
        self.app
            .as_ref()
            .filter(|a| a.service.as_ref() != Some(&a.label))
            .map_or(&self.name, |a| &a.label)
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sample {
    #[serde(skip)]
    pub observed_at: Option<std::time::Instant>,
    #[serde(skip)]
    pub unreadable_pids: Vec<u32>,
    #[serde(skip)]
    pub clock_break: bool,
    #[serde(default)]
    pub identity_incomplete: bool,
    #[serde(default)]
    pub enumeration_incomplete: bool,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "family_keys"
    )]
    pub uncertain_families: Vec<String>,
    #[serde(default)]
    pub system: crate::system::System,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watches: Vec<crate::watch::Alert>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<Device>,
    pub boot: String,
    pub time: u64,
    pub procs: Vec<Proc>,
    pub weather: String,
    pub reason: String,
    pub events: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity: Vec<Activity>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap: u64,
    pub degraded: bool,
    pub latency_us: u64,
}
fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn family_keys<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let mut keys = Vec::<String>::deserialize(d)?;
    keys.sort_unstable();
    keys.dedup();
    Ok(keys)
}

impl Sample {
    pub fn family_uncertain(&self, key: &str) -> bool {
        self.enumeration_incomplete
            || self
                .uncertain_families
                .binary_search_by(|k| k.as_str().cmp(key))
                .is_ok()
    }

    pub fn has_gap(&self) -> bool {
        self.gap != 0
            || self
                .activity
                .iter()
                .any(|a| matches!(a.evidence, Evidence::Discontinuity))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub index: u32,
    pub busy_percent: Option<u32>,
    pub used_bytes: Option<u64>,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    pub compute: Option<Vec<(Id, Option<u64>)>>,
    pub graphics: Option<Vec<(Id, Option<u64>)>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_round_trips_without_persisting_sample_clock() -> serde_json::Result<()> {
        let s = Sample {
            observed_at: Some(std::time::Instant::now()),
            identity_incomplete: true,
            uncertain_families: vec!["z".into(), "a".into(), "z".into()],
            ..Default::default()
        };
        let mut json = serde_json::to_value(&s)?;
        assert!(json.get("observed_at").is_none());
        let loaded: Sample = serde_json::from_value(json.clone())?;
        assert_eq!(loaded.uncertain_families, ["a", "z"]);
        assert!(loaded.family_uncertain("z"));
        assert!(!loaded.family_uncertain("other"));
        if let Some(map) = json.as_object_mut() {
            map.remove("uncertain_families");
            map.remove("enumeration_incomplete");
        }
        let mut legacy: Sample = serde_json::from_value(json)?;
        assert!(!legacy.family_uncertain("z"));
        legacy.enumeration_incomplete = true;
        assert!(legacy.family_uncertain("other"));
        Ok(())
    }
}
