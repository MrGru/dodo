//! The CPU-percent computation, kept out of the service so it can be tested
//! without a daemon.
//!
//! Docker (and the Podman compatibility API) report cumulative CPU counters, so
//! a percentage is a *delta* between two samples, not a single reading. The
//! engine's own non-streaming stats call leaves the "previous" counters zeroed
//! on Podman, so [`services`](crate::services) takes two frames from the
//! streaming stats endpoint and hands both to [`cpu_percent`]. That keeps this
//! correct regardless of whether the daemon populates its own `precpu` block.
//!
//! The memory figure comes off the later of those same two frames
//! ([`memory_in_use`]), so the CPU / Mem column costs no extra engine call.

use std::collections::HashMap;

/// One container's live resource reading: the CPU percent and the memory in
/// use, measured together from one pair of stats frames. Either can be absent
/// on its own — an engine that omits the memory block still yields a CPU
/// percent.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Usage {
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<u64>,
}

/// The memory a container is using, the way `docker stats` reports it: the
/// cgroup's raw usage minus the page cache it could drop on demand. That cache
/// is `inactive_file` on cgroup v2 and `total_inactive_file` on cgroup v1; with
/// neither present the raw usage is the answer. `None` when the engine reports
/// no usage at all (a container that is not running).
pub fn memory_in_use(usage: Option<u64>, stats: Option<&HashMap<String, u64>>) -> Option<u64> {
    let usage = usage?;
    let cache = stats
        .and_then(|stats| {
            stats
                .get("inactive_file")
                .or_else(|| stats.get("total_inactive_file"))
        })
        .copied()
        .unwrap_or(0);
    Some(usage.saturating_sub(cache))
}

/// One CPU stats sample: the container's cumulative CPU time and the host's
/// cumulative CPU time, both in the engine's arbitrary units, plus how many
/// cores were online for that sample.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CpuSample {
    /// `cpu_stats.cpu_usage.total_usage`.
    pub container_usage: u64,
    /// `cpu_stats.system_cpu_usage`.
    pub system_usage: u64,
    /// `cpu_stats.online_cpus`, defaulted to 1 by the caller when the engine
    /// omits it.
    pub online_cpus: u64,
}

/// The busy-percent of one container between two samples, using Docker's own
/// formula: the container's share of the host CPU delta, scaled by the core
/// count. `later` must be the more recent sample.
///
/// Returns `None` when the host counter did not advance between the samples
/// (division would be undefined) — the caller shows that as "no reading" rather
/// than a misleading `0.0`. The result is clamped to `0.0..=100*cores` and can
/// legitimately exceed 100 on a multi-core container.
pub fn cpu_percent(earlier: CpuSample, later: CpuSample) -> Option<f64> {
    let cpu_delta = later.container_usage.checked_sub(earlier.container_usage)? as f64;
    let system_delta = later.system_usage.checked_sub(earlier.system_usage)? as f64;
    if system_delta <= 0.0 {
        return None;
    }
    let cores = later.online_cpus.max(1) as f64;
    let percent = (cpu_delta / system_delta) * cores * 100.0;
    Some(percent.clamp(0.0, cores * 100.0))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{CpuSample, cpu_percent, memory_in_use};

    #[test]
    fn memory_in_use_drops_the_reclaimable_page_cache() {
        let v2 = HashMap::from([("inactive_file".to_string(), 40)]);
        assert_eq!(memory_in_use(Some(100), Some(&v2)), Some(60));
        let v1 = HashMap::from([("total_inactive_file".to_string(), 30)]);
        assert_eq!(memory_in_use(Some(100), Some(&v1)), Some(70));
        // No cache figure: the raw usage. No usage: no reading.
        assert_eq!(memory_in_use(Some(100), None), Some(100));
        assert_eq!(memory_in_use(None, Some(&v2)), None);
        // A cache larger than the usage never underflows.
        assert_eq!(memory_in_use(Some(10), Some(&v2)), Some(0));
    }

    fn sample(container: u64, system: u64, cpus: u64) -> CpuSample {
        CpuSample {
            container_usage: container,
            system_usage: system,
            online_cpus: cpus,
        }
    }

    #[test]
    fn half_of_one_core_reads_fifty_percent() {
        // Container advanced 50 units while the host advanced 100, on 1 core.
        let earlier = sample(100, 1_000, 1);
        let later = sample(150, 1_100, 1);
        assert_eq!(cpu_percent(earlier, later), Some(50.0));
    }

    #[test]
    fn core_count_scales_the_result() {
        // Same 50/100 share, but on 4 cores → 200%.
        let earlier = sample(0, 0, 4);
        let later = sample(50, 100, 4);
        assert_eq!(cpu_percent(earlier, later), Some(200.0));
    }

    #[test]
    fn a_stalled_host_counter_is_no_reading() {
        let earlier = sample(100, 1_000, 1);
        let later = sample(150, 1_000, 1);
        assert_eq!(cpu_percent(earlier, later), None);
    }

    #[test]
    fn counters_going_backwards_do_not_panic() {
        let earlier = sample(200, 2_000, 1);
        let later = sample(100, 1_000, 1);
        assert_eq!(cpu_percent(earlier, later), None);
    }

    #[test]
    fn an_idle_container_reads_zero() {
        let earlier = sample(500, 1_000, 2);
        let later = sample(500, 1_200, 2);
        assert_eq!(cpu_percent(earlier, later), Some(0.0));
    }
}
