//! Rules that give programs a priority or efficiency mode as they start: the
//! engine checks every new process instance against the rules once, and every
//! running one again whenever the rules change.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[cfg(windows)]
use crate::actions;
use crate::actions::{ActionError, CpuSets, Priority};
use crate::identity::ProcessBirthMs;
#[cfg(windows)]
use crate::process::ProcessRow;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRule {
    pub id: String,
    /// Executable file name, matched case-insensitively (`chrome.exe`).
    pub name: String,
    pub enabled: bool,
    pub priority: Option<Priority>,
    /// `Some(true)` turns efficiency mode on, `Some(false)` off.
    pub efficiency: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_sets: Option<CpuSets>,
}

/// What a rule has done since Argus started (or since it was last edited).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuleStats {
    pub applied: u32,
    /// Processes it could not change without administrator rights.
    pub denied: u32,
    /// Transport or other unexpected errors; never silently replayed.
    pub failed: u32,
}

#[derive(Default)]
pub struct RuleEngine {
    rules: Vec<ProcessRule>,
    /// Active rule (index into `rules`) by lowercase executable name.
    by_name: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
    path_names: HashSet<String>,
    /// Process instances already checked.
    seen: HashSet<(u32, ProcessBirthMs)>,
    scratch_seen: HashSet<(u32, ProcessBirthMs)>,
    stats: HashMap<String, RuleStats>,
    /// Check every process on the next call, not just new ones.
    recheck: bool,
}

impl RuleEngine {
    pub fn set_rules(&mut self, rules: Vec<ProcessRule>) {
        self.by_name.clear();
        self.by_path.clear();
        self.path_names.clear();
        for (i, r) in rules.iter().enumerate() {
            if r.enabled && (r.priority.is_some() || r.efficiency.is_some() || r.cpu_sets.is_some()) {
                // The first rule for a name wins.
                let name = r.name.trim().trim_matches('"').replace('/', "\\").to_lowercase();
                if name.contains('\\') {
                    if let Some(basename) = name.rsplit('\\').next() { self.path_names.insert(basename.to_owned()); }
                    self.by_path.entry(name).or_insert(i);
                } else {
                    self.by_name.entry(name).or_insert(i);
                }
            }
        }
        // An edited rule starts counting again.
        let old: HashMap<&str, &ProcessRule> =
            self.rules.iter().map(|r| (r.id.as_str(), r)).collect();
        self.stats.retain(|id, _| {
            rules.iter().any(|r| {
                &r.id == id
                    && old.get(id.as_str()).is_some_and(|o| {
                        o.name == r.name
                            && o.enabled == r.enabled
                            && o.priority == r.priority
                            && o.efficiency == r.efficiency
                            && o.cpu_sets == r.cpu_sets
                    })
            })
        });
        self.rules = rules;
        self.recheck = true;
    }

    /// Applies the rules to processes that started since the last call (to all
    /// of them right after the rules changed).
    #[cfg(windows)]
    pub fn apply(&mut self, processes: &[ProcessRow]) {
        self.apply_with(
            processes
                .iter()
                .map(|p| (p.pid, p.create_time, p.name.as_ref(), p.path.as_deref())),
            apply_rule,
        );
    }

    /// The host can execute matched rules outside the sampling thread and
    /// route them through a privileged service without changing matching.
    pub fn apply_with<'a>(
        &mut self,
        processes: impl IntoIterator<Item = (u32, ProcessBirthMs, &'a str, Option<&'a str>)>,
        mut execute: impl FnMut(&ProcessRule, u32, ProcessBirthMs) -> Result<(), ActionError>,
    ) {
        if self.by_name.is_empty() && self.by_path.is_empty() {
            // Nothing to do; adding a rule rechecks everything anyway.
            self.seen.clear();
            if self.seen.capacity() > 64 {
                self.seen.shrink_to_fit();
            }
            self.scratch_seen.clear();
            if self.scratch_seen.capacity() > 64 {
                self.scratch_seen.shrink_to_fit();
            }
            self.recheck = false;
            return;
        }
        let processes = processes.into_iter();
        self.scratch_seen.clear();
        self.scratch_seen.reserve(processes.size_hint().0);
        let mut name = String::new();
        for (pid, created, process_name, process_path) in processes {
            let key = (pid, created);
            self.scratch_seen.insert(key);
            if !self.recheck && self.seen.contains(&key) {
                continue;
            }
            name.clear();
            if process_name.is_ascii() {
                name.push_str(process_name);
                name.make_ascii_lowercase();
            } else {
                // Match the full-string mapping used for stored rules, including
                // context-sensitive letters such as Greek final sigma.
                name = process_name.to_lowercase();
            }
            let matching_path = process_path.and_then(|path| self.by_path.get(&path.replace('/', "\\").to_lowercase()));
            if process_path.is_none() && self.path_names.contains(&name) {
                self.scratch_seen.remove(&key);
                continue;
            }
            let Some(&i) = matching_path.or_else(|| self.by_name.get(&name)) else {
                continue;
            };
            let rule = &self.rules[i];
            let result = execute(rule, pid, created);
            let stats = self.stats.entry(rule.id.clone()).or_default();
            match result {
                Ok(()) => stats.applied += 1,
                Err(ActionError::AccessDenied) => stats.denied += 1,
                Err(ActionError::NotFound) => {}
                Err(_) => stats.failed += 1,
            }
        }
        std::mem::swap(&mut self.seen, &mut self.scratch_seen);
        self.scratch_seen.clear();
        let reserve = self.seen.len() + 32;
        if self.seen.capacity() > reserve * 2 {
            self.seen.shrink_to(reserve);
        }
        if self.scratch_seen.capacity() > reserve * 2 {
            self.scratch_seen.shrink_to(reserve);
        }
        self.recheck = false;
    }

    pub fn stats(&self) -> HashMap<String, RuleStats> {
        self.stats.clone()
    }

    /// A different executor (service started/stopped/restarted) starts a fresh
    /// accounting period and retries processes denied under the old rights.
    pub fn reset_executor(&mut self) {
        self.stats.clear();
        self.recheck = true;
    }
}

#[cfg(windows)]
pub fn apply_rule(
    rule: &ProcessRule,
    pid: u32,
    create_time: ProcessBirthMs,
) -> Result<(), ActionError> {
    // Efficiency mode first: turning it on also lowers the priority, which an
    // explicit priority in the same rule then overrides.
    if let Some(on) = rule.efficiency {
        actions::set_efficiency_mode(pid, create_time, on)?;
    }
    if let Some(priority) = rule.priority {
        actions::set_priority(pid, create_time, priority)?;
    }
    if let Some(sets) = rule.cpu_sets {
        actions::set_cpu_sets(pid, create_time, sets)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ProcessRule, RuleEngine};
    use crate::ProcessBirthMs;

    #[test]
    fn full_executable_profile_waits_for_path_and_ignores_same_name_elsewhere() {
        let mut engine = RuleEngine::default();
        engine.set_rules(vec![ProcessRule {
            id: "game".into(), name: r"C:\Games\game.exe".into(), enabled: true,
            priority: None, efficiency: None, cpu_sets: Some(crate::actions::CpuSets::Performance),
        }]);
        let mut applied = Vec::new();
        engine.apply_with([(10, ProcessBirthMs::from_raw(1), "game.exe", None)], |_, pid, _| { applied.push(pid); Ok(()) });
        engine.apply_with([
            (10, ProcessBirthMs::from_raw(1), "game.exe", Some(r"c:\games\GAME.EXE")),
            (11, ProcessBirthMs::from_raw(2), "game.exe", Some(r"C:\Other\game.exe")),
        ], |_, pid, _| { applied.push(pid); Ok(()) });
        assert_eq!(applied, [10]);
    }
    #[test]
    fn unicode_case_variants_match_stored_rules_once_per_process() {
        for (saved, running) in [
            ("EDITOR.EXE", "editor.exe"),
            ("РЕДАКТОР.EXE", "Редактор.exe"),
            ("ÉDITEUR.EXE", "éditeur.exe"),
            ("ΟΣ-1.EXE", "ος-1.exe"),
        ] {
            let mut engine = RuleEngine::default();
            engine.set_rules(vec![ProcessRule {
                id: "rule".into(),
                name: saved.into(),
                enabled: true,
                priority: None,
                efficiency: Some(true),
                cpu_sets: None,
            }]);
            let mut applied = Vec::new();
            for _ in 0..2 {
                engine.apply_with(
                    [
                        (1, ProcessBirthMs::from_raw(1), saved, None),
                        (2, ProcessBirthMs::from_raw(2), running, None),
                        (3, ProcessBirthMs::from_raw(3), "unrelated.exe", None),
                    ],
                    |_, pid, _| {
                        applied.push(pid);
                        Ok(())
                    },
                );
            }
            assert_eq!(applied, [1, 2], "{saved} / {running}");
            assert_eq!(engine.stats()["rule"].applied, 2);
        }
    }
}
