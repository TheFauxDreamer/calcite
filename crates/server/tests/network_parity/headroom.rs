use std::collections::VecDeque;
use std::fs;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MEMORY_INFO: &str = "/proc/meminfo";
pub const AVAILABLE_MEMORY: &str = "MemAvailable:";
pub const TOTAL_MEMORY: &str = "MemTotal:";
const CPU_STAT: &str = "/proc/stat";
const CPU_FIELDS: usize = 8;
const IDLE_FIELD: usize = 3;
const WAITING_FIELD: usize = 4;
const WINDOW: Duration = Duration::from_secs(1);
const IDLE_FLOOR: f64 = 0.30;
const FREE_MEMORY_KIB: u64 = 2 * 1024 * 1024;
const PACE: Duration = Duration::from_millis(250);
pub const MOST_LOAD: usize = 36;

pub fn memory_kib(key: &str) -> Option<u64> {
    let Ok(info) = fs::read_to_string(MEMORY_INFO) else {
        return mac_memory_kib(key);
    };
    info.lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
}

/// The same on macOS, which has no `/proc`: free memory counts what the system gives back when asked.
fn mac_memory_kib(key: &str) -> Option<u64> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let output = |program: &str, args: &[&str]| Command::new(program).args(args).output().ok().and_then(|output| String::from_utf8(output.stdout).ok());
    if key == TOTAL_MEMORY {
        return output("/usr/sbin/sysctl", &["-n", "hw.memsize"])?.trim().parse::<u64>().ok().map(|bytes| bytes / 1024);
    }
    let pages = output("/usr/bin/vm_stat", &[])?;
    let size: u64 = pages.lines().next()?.split_whitespace().find_map(|word| word.parse().ok())?;
    let count = |name: &str| pages.lines().find_map(|line| line.strip_prefix(name)).and_then(|rest| rest.trim().trim_end_matches('.').parse::<u64>().ok()).unwrap_or(0);
    Some(["Pages free:", "Pages inactive:", "Pages speculative:", "Pages purgeable:"].into_iter().map(count).sum::<u64>() * size / 1024)
}

#[derive(Clone, Copy)]
struct Cpu {
    idle: u64,
    total: u64,
}

fn cpu() -> Option<Cpu> {
    let stat = fs::read_to_string(CPU_STAT).ok()?;
    let fields: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).take(CPU_FIELDS).filter_map(|field| field.parse().ok()).collect();
    (fields.len() == CPU_FIELDS).then(|| Cpu { idle: fields[IDLE_FIELD] + fields[WAITING_FIELD], total: fields.iter().sum() })
}

struct State {
    samples: VecDeque<(Instant, Cpu)>,
    next: Instant,
    in_flight: usize,
    most: usize,
}

impl State {
    fn idle(&self) -> f64 {
        let (Some((_, first)), Some((_, last))) = (self.samples.front(), self.samples.back()) else {
            return 0.0;
        };
        let total = last.total.saturating_sub(first.total);
        if total == 0 {
            return 0.0;
        }
        last.idle.saturating_sub(first.idle) as f64 / total as f64
    }
}

pub struct Headroom {
    always: usize,
    state: Mutex<State>,
}

impl Headroom {
    pub fn measured(always: usize) -> Option<Headroom> {
        let first = cpu()?;
        let now = Instant::now();
        Some(Headroom { always, state: Mutex::new(State { samples: VecDeque::from([(now, first)]), next: now, in_flight: 0, most: 0 }) })
    }

    pub fn sample(&self) {
        let Some(cpu) = cpu() else {
            return;
        };
        let now = Instant::now();
        let mut state = self.state.lock().expect("no admission panicked");
        state.samples.push_back((now, cpu));
        while state.samples.len() > 2 && now.duration_since(state.samples[1].0) >= WINDOW {
            state.samples.pop_front();
        }
    }

    pub fn admit(&self, load: usize) -> bool {
        let now = Instant::now();
        let mut state = self.state.lock().expect("no admission panicked");
        let wanted = state.in_flight + load;
        let spare = || wanted <= MOST_LOAD && now >= state.next && state.idle() >= IDLE_FLOOR && memory_kib(AVAILABLE_MEMORY).is_none_or(|kib| kib >= FREE_MEMORY_KIB);
        if state.in_flight > 0 && wanted > self.always && !spare() {
            return false;
        }
        state.in_flight = wanted;
        state.most = state.most.max(wanted);
        state.next = now + PACE * u32::try_from(load).unwrap_or(u32::MAX);
        true
    }

    pub fn release(&self, load: usize) {
        self.state.lock().expect("no admission panicked").in_flight -= load;
    }

    pub fn most(&self) -> usize {
        self.state.lock().expect("no admission panicked").most
    }
}
