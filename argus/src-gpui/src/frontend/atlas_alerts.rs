use std::time::{Duration, Instant};
use crate::frontend::appearance::Setting;

pub const ENABLED: &str = "atlasAlerts.enabled";
pub static CPU: Setting = Setting { key: "atlasAlerts.cpu", range: 1..=100, default: 85 };
pub static MEMORY: Setting = Setting { key: "atlasAlerts.memory", range: 1..=100, default: 85 };
pub static TEMPERATURE: Setting = Setting { key: "atlasAlerts.temperature", range: 30..=110, default: 90 };
pub static PROCESS_CPU: Setting = Setting { key: "atlasAlerts.processCpu", range: 1..=100, default: 60 };
pub static PROCESS_MEMORY: Setting = Setting { key: "atlasAlerts.processMemory", range: 1..=100, default: 30 };
const HOLD: Duration = Duration::from_secs(30);
const COOLDOWN: Duration = Duration::from_secs(300);
const MAX_GAP: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Threshold {
    since: Option<Instant>,
    last: Option<Instant>,
    sent: Option<Instant>,
    identity: Option<(u32, i64)>,
}

impl Threshold {
    fn sample(&mut self, now: Instant, value: Option<f32>, limit: f32, identity: Option<(u32, i64)>) -> bool {
        let continuous = self.identity == identity && self.last.is_some_and(|last| now.duration_since(last) <= MAX_GAP);
        if !continuous { self.since = None; }
        self.identity = identity;
        self.last = Some(now);
        if !value.is_some_and(|value| value.is_finite() && value >= limit) {
            self.since = None;
            return false;
        }
        let first = *self.since.get_or_insert(now);
        if now.duration_since(first) >= HOLD && self.sent.is_none_or(|previous| now.duration_since(previous) >= COOLDOWN) {
            self.sent = Some(now);
            return true;
        }
        false
    }
}

#[derive(Default)]
pub struct Alerts {
    thresholds: [Threshold; 5],
    sequence: u64,
}

impl Alerts {
    pub fn evaluate(&mut self, snapshot: &argus_core::Snapshot, prefs: &super::prefs::Prefs, now: Instant) -> Vec<String> {
        if prefs.get::<String>(ENABLED, "off".into()) != "on" {
            self.thresholds = Default::default();
            return Vec::new();
        }
        if snapshot.seq != 0 && snapshot.seq == self.sequence { return Vec::new(); }
        self.sequence = snapshot.seq;
        let system = &snapshot.system;
        let memory = (system.mem_total > 0).then(|| system.mem_used as f32 * 100. / system.mem_total as f32);
        let cpu_temp = snapshot.hardware.cpu_sensors.as_ref().and_then(|s| s.package_celsius);
        let temperature = cpu_temp.into_iter().chain(snapshot.hardware.gpus.iter().filter_map(|g|g.temperature)).filter(|v|v.is_finite()).max_by(f32::total_cmp);
        let active = snapshot.processes.iter().filter(|p| p.pid != 0 && p.create_time.is_known() && !p.stale && !p.sample_reused && !p.counters_pending);
        let top_cpu = active.clone().max_by(|a,b|a.cpu.total_cmp(&b.cpu));
        let top_memory = active.max_by_key(|p|p.private_ws);
        let mut notices=Vec::new();
        let samples=[
            (Some(system.cpu),CPU.load(prefs) as f32,None,"CPU del equipo".to_string(),"%"),
            (memory,MEMORY.load(prefs) as f32,None,"Memoria del equipo".into(),"%"),
            (temperature,TEMPERATURE.load(prefs) as f32,None,"Temperatura CPU/GPU".into(),"°C"),
            (top_cpu.map(|p|p.cpu),PROCESS_CPU.load(prefs) as f32,top_cpu.map(|p|(p.pid,p.create_time.0)),top_cpu.map(|p|format!("{} · CPU",p.name)).unwrap_or_default(),"%"),
            (top_memory.and_then(|p|(system.mem_total>0).then(||p.private_ws as f32*100./system.mem_total as f32)),PROCESS_MEMORY.load(prefs) as f32,top_memory.map(|p|(p.pid,p.create_time.0)),top_memory.map(|p|format!("{} · RAM",p.name)).unwrap_or_default(),"%"),
        ];
        for (i,(value,limit,identity,name,unit)) in samples.into_iter().enumerate() {
            if self.thresholds[i].sample(now,value,limit,identity) {
                if let Some(value)=value {notices.push(format!("{name}: {value:.1}{unit} (límite {limit:.0}{unit})"));}
            }
        }
        notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sustained_alert_restarts_after_gap_and_cools_down() {
        let start=Instant::now();
        let mut threshold=Threshold::default();
        for second in [0,10,20] { assert!(!threshold.sample(start+Duration::from_secs(second),Some(90.),85.,Some((42, 1)))); }
        assert!(threshold.sample(start+Duration::from_secs(30),Some(90.),85.,Some((42, 1))));
        assert!(!threshold.sample(start+Duration::from_secs(40),Some(90.),85.,Some((42, 1))));
        assert!(!threshold.sample(start+Duration::from_secs(400),Some(90.),85.,Some((42, 1))));
        assert!(!threshold.sample(start+Duration::from_secs(410),Some(90.),85.,Some((43, 1))));
    }
}
