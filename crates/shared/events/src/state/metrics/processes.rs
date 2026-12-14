//! The top processes a sampler pass lists while a module watches them, as scripts see them in
//! `signals.metrics.processes`.
use super::readings::{CpuUsage, MemoryBytes};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// One process: its id, name, CPU load and resident memory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pid: u32,
    name: String,
    cpu: CpuUsage,
    memory_bytes: MemoryBytes,
}

impl ProcessInfo {
    /// A process with the load and resident memory a sampler pass read for it.
    #[must_use]
    pub fn new(pid: u32, name: impl Into<String>, (cpu, memory_bytes): (f32, u64)) -> Self {
        Self {
            pid,
            name: name.into(),
            cpu: CpuUsage::new(cpu),
            memory_bytes: MemoryBytes::new(memory_bytes),
        }
    }

    /// The process id.
    #[must_use]
    pub const fn pid(&self) -> u32 {
        self.pid
    }

    /// The process name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The CPU load, as a percentage of one core.
    #[must_use]
    pub const fn cpu(&self) -> &CpuUsage {
        &self.cpu
    }

    /// The resident memory.
    #[must_use]
    pub const fn memory_bytes(&self) -> MemoryBytes {
        self.memory_bytes
    }
}

/// The busiest processes twice over, so a script can switch the sort without a new sample.
#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessLists {
    by_cpu: Vec<ProcessInfo>,
    by_memory: Vec<ProcessInfo>,
}

impl ProcessLists {
    /// The `limit` processes of `all` using the most CPU, and the `limit` holding the most
    /// memory; ties keep the order of `all`, and a NaN load sorts last.
    #[must_use]
    pub fn top(all: Vec<ProcessInfo>, limit: usize) -> Self {
        let mut by_cpu = all.clone();
        by_cpu.sort_by(|left, right| {
            let (left, right) = (finite(left), finite(right));
            right.total_cmp(&left)
        });
        let mut by_memory = all;
        by_memory.sort_by_key(|process| Reverse(process.memory_bytes.value()));
        by_cpu.truncate(limit);
        by_memory.truncate(limit);
        Self { by_cpu, by_memory }
    }

    /// The processes using the most CPU, busiest first.
    #[must_use]
    pub fn by_cpu(&self) -> &[ProcessInfo] {
        &self.by_cpu
    }

    /// The processes holding the most memory, largest first.
    #[must_use]
    pub fn by_memory(&self) -> &[ProcessInfo] {
        &self.by_memory
    }
}

/// The load of `process`, or negative infinity when it is not a number.
const fn finite(process: &ProcessInfo) -> f32 {
    let load = process.cpu.value();
    if load.is_nan() {
        f32::NEG_INFINITY
    } else {
        load
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<ProcessInfo> {
        vec![
            ProcessInfo::new(1, "init", (0.5, 4_000)),
            ProcessInfo::new(2, "browser", (40.0, 900_000)),
            ProcessInfo::new(3, "editor", (12.0, 300_000)),
            ProcessInfo::new(4, "daemon", (12.0, 50_000)),
            ProcessInfo::new(5, "bogus", (f32::NAN, 1)),
        ]
    }

    fn pids(list: &[ProcessInfo]) -> Vec<u32> {
        list.iter().map(ProcessInfo::pid).collect()
    }

    #[test]
    fn test_top_sorts_each_list_by_its_own_key() {
        let lists = ProcessLists::top(sample(), 10);
        assert_eq!(pids(lists.by_cpu()), [2, 3, 4, 1, 5]);
        assert_eq!(pids(lists.by_memory()), [2, 3, 4, 1, 5]);
        let swapped = vec![
            ProcessInfo::new(1, "big", (1.0, 900)),
            ProcessInfo::new(2, "busy", (90.0, 10)),
        ];
        let lists = ProcessLists::top(swapped, 10);
        assert_eq!(pids(lists.by_cpu()), [2, 1]);
        assert_eq!(pids(lists.by_memory()), [1, 2]);
    }

    #[test]
    fn test_top_keeps_only_the_limit_of_each_list() {
        let lists = ProcessLists::top(sample(), 2);
        assert_eq!(pids(lists.by_cpu()), [2, 3]);
        assert_eq!(pids(lists.by_memory()), [2, 3]);
        assert_eq!(ProcessLists::top(sample(), 0).by_cpu(), []);
    }

    #[test]
    fn test_serializes_the_fields_scripts_read() {
        let lists = ProcessLists::top(vec![ProcessInfo::new(7, "x", (1.5, 2048))], 1);
        let json = serde_json::to_value(lists).unwrap();
        assert_eq!(
            json["by_cpu"][0],
            serde_json::json!({ "pid": 7, "name": "x", "cpu": 1.5, "memory_bytes": 2048 })
        );
    }
}
