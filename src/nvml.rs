use crate::{model::*, telemetry::parse_stat};
use nvml_wrapper::{Nvml, enums::device::UsedGpuMemory, struct_wrappers::device::ProcessInfo};
use std::{collections::HashMap, fs};

#[derive(Default)]
pub struct Provider {
    driver: Option<Nvml>,
    devices: Vec<Device>,
}
fn confirmed(records: Vec<ProcessInfo>, before: &HashMap<u32, Id>) -> Vec<(Id, Option<u64>)> {
    records
        .into_iter()
        .take(65536)
        .filter_map(|p| {
            let id = *before.get(&p.pid)?;
            let stat = fs::read(format!("/proc/{}/stat", p.pid)).ok()?;
            if parse_stat(&stat)?.id != id {
                return None;
            }
            let memory = match p.used_gpu_memory {
                UsedGpuMemory::Used(n) => Some(n),
                UsedGpuMemory::Unavailable => None,
            };
            Some((id, memory))
        })
        .collect()
}
impl Provider {
    pub fn sample(&mut self, due: bool, procs: &[Proc]) -> Vec<Device> {
        if !due {
            return self.devices.clone();
        }
        self.devices.clear();
        if self.driver.is_none() {
            self.driver = Nvml::init().ok()
        }
        let Some(driver) = self.driver.as_ref() else {
            return vec![];
        };
        let before = procs
            .iter()
            .filter(|p| !p.stale)
            .map(|p| (p.id.pid, p.id))
            .collect();
        for index in 0..driver.device_count().unwrap_or(0).min(64) {
            let Ok(d) = driver.device_by_index(index) else {
                continue;
            };
            self.devices.push(Device {
                index,
                busy_percent: d.utilization_rates().ok().map(|v| v.gpu),
                used_bytes: d.memory_info().ok().map(|v| v.used),
                compute: d
                    .running_compute_processes()
                    .ok()
                    .map(|v| confirmed(v, &before)),
                graphics: d
                    .running_graphics_processes()
                    .ok()
                    .map(|v| confirmed(v, &before)),
            });
        }
        self.devices.clone()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_old_identity() -> std::io::Result<()> {
        let p = parse_stat(&fs::read("/proc/self/stat")?).ok_or(std::io::ErrorKind::InvalidData)?;
        let records = || {
            vec![ProcessInfo {
                pid: p.id.pid,
                used_gpu_memory: UsedGpuMemory::Used(100),
                gpu_instance_id: None,
                compute_instance_id: None,
            }]
        };
        let mut ids = HashMap::from([(p.id.pid, p.id)]);
        assert_eq!(confirmed(records(), &ids), vec![(p.id, Some(100))]);
        ids.insert(
            p.id.pid,
            Id {
                start: p.id.start + 1,
                ..p.id
            },
        );
        assert!(confirmed(records(), &ids).is_empty());
        Ok(())
    }
}
