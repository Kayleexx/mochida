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
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sample {
    pub boot: String,
    pub time: u64,
    pub procs: Vec<Proc>,
    pub weather: String,
    pub reason: String,
    pub events: Vec<String>,
    pub degraded: bool,
    pub latency_us: u64,
}
