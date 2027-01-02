//! What the programs of this build use while nothing happens.

use std::path::Path;
use std::time::Duration;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tokio::time::{Instant, sleep};

use crate::Result;

const MIB: f64 = 1024.0 * 1024.0;

pub struct Usage {
    /// Private memory in MiB.
    pub service: f64,
    pub tv: f64,
    /// Percent of one core, for both together.
    pub processor: f64,
}

impl Usage {
    pub async fn measure(programs: &Path, time: Duration) -> Result<Self> {
        let programs = programs.canonicalize()?;
        let mut system = System::new()?;
        let before = used(&mut system, &programs, "media-core")?.1
            + used(&mut system, &programs, "media-center")?.1;
        let start = Instant::now();
        sleep(time).await;
        let (service, first) = used(&mut system, &programs, "media-core")?;
        let (tv, second) = used(&mut system, &programs, "media-center")?;
        let spent = (first + second).saturating_sub(before);
        Ok(Self {
            service,
            tv,
            processor: spent as f64 / start.elapsed().as_millis() as f64 * 100.0,
        })
    }
}

/// Private memory in MiB, and processor time in milliseconds.
fn used(system: &mut System, programs: &Path, name: &str) -> Result<(f64, u64)> {
    let what = ProcessRefreshKind::nothing()
        .with_memory()
        .with_cpu()
        .with_exe(UpdateKind::OnlyIfNotSet);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let found = system.processes().iter().find(|(_, process)| {
        // Threads are listed too.
        process.thread_kind().is_none()
            && process.exe().is_some_and(|exe| {
                exe.file_name().is_some_and(|file| file == name)
                    && exe
                        .parent()
                        .and_then(|folder| folder.canonicalize().ok())
                        .is_some_and(|folder| folder == programs)
            })
    });
    let (pid, process) = found.ok_or_else(|| format!("{name} has stopped"))?;
    let memory = private_memory(*pid)?;
    Ok((memory as f64 / MIB, process.accumulated_cpu_time()))
}

fn private_memory(pid: Pid) -> Result<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))?;
    let lines = text.lines().filter(|line| line.starts_with("Private_"));
    let sizes = lines.filter_map(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok());
    Ok(sizes.sum::<u64>() * 1024)
}
