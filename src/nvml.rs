use crate::{model::*, telemetry::parse_stat};
use nvml_wrapper::{Nvml, enums::device::UsedGpuMemory, struct_wrappers::device::ProcessInfo};
use std::{collections::HashMap, fs, path::Path};

#[derive(Default)]
pub struct Provider {
    driver: Option<Nvml>,
    devices: Vec<Device>,
}

fn host_namespace(root: &Path) -> bool {
    const PID_NS_INIT_INO: u64 = 0xefff_fffc;
    fs::read_link(root.join("self/ns/pid"))
        .is_ok_and(|target| target == Path::new(&format!("pid:[{PID_NS_INIT_INO}]")))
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
        if !due && self.devices.is_empty() {
            return vec![];
        }
        let before: HashMap<_, _> = procs
            .iter()
            .filter(|p| !p.stale)
            .map(|p| (p.id.pid, p.id))
            .collect();
        if !due {
            for device in &mut self.devices {
                for contexts in [&mut device.compute, &mut device.graphics]
                    .into_iter()
                    .flatten()
                {
                    contexts.retain(|(id, _)| before.get(&id.pid) == Some(id));
                }
            }
            return self.devices.clone();
        }
        self.devices.clear();
        if self.driver.is_none() {
            self.driver = Nvml::init().ok()
        }
        let Some(driver) = self.driver.as_ref() else {
            return vec![];
        };
        let host = host_namespace(Path::new("/proc"));
        for index in 0..driver.device_count().unwrap_or(0).min(64) {
            let Ok(d) = driver.device_by_index(index) else {
                continue;
            };
            let memory = d
                .memory_info()
                .ok()
                .filter(|v| v.total > 0 && v.used <= v.total);
            self.devices.push(Device {
                index,
                busy_percent: d
                    .utilization_rates()
                    .ok()
                    .map(|v| v.gpu)
                    .filter(|&v| v <= 100),
                used_bytes: memory.as_ref().map(|v| v.used),
                total_bytes: memory.map(|v| v.total),
                compute: host
                    .then(|| d.running_compute_processes().ok())
                    .flatten()
                    .map(|v| confirmed(v, &before)),
                graphics: host
                    .then(|| d.running_graphics_processes().ok())
                    .flatten()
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
    fn unknown_or_nested_namespace_disables_contexts() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        assert!(!host_namespace(root));
        fs::create_dir_all(root.join("self/ns"))?;
        let path = root.join("self/ns/pid");
        std::os::unix::fs::symlink("pid:[4026533000]", &path)?;
        assert!(!host_namespace(root));
        fs::remove_file(&path)?;
        std::os::unix::fs::symlink("pid:[4026531836]", &path)?;
        assert!(host_namespace(root));
        Ok(())
    }

    #[test]
    fn held_contexts_do_not_outlive_visibility() {
        let old = Id { pid: 12, start: 1 };
        let other = Id { pid: 13, start: 2 };
        let mut provider = Provider {
            devices: vec![Device {
                index: 0,
                busy_percent: None,
                used_bytes: None,
                total_bytes: None,
                compute: Some(vec![(old, Some(128)), (other, None)]),
                graphics: None,
            }],
            ..Provider::default()
        };
        let mut rows = [
            Proc {
                id: Id { start: 2, ..old },
                ..Proc::default()
            },
            Proc {
                id: other,
                ..Proc::default()
            },
        ];
        assert_eq!(
            provider.sample(false, &rows)[0].compute,
            Some(vec![(other, None)])
        );
        rows[1].stale = true;
        assert_eq!(provider.sample(false, &rows)[0].compute, Some(vec![]));
        rows[1].stale = false;
        assert_eq!(provider.sample(false, &rows)[0].compute, Some(vec![]));
    }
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
