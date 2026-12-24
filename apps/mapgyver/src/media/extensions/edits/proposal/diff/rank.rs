use super::{Diagnostic, Severity};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(in super::super) struct Rank {
    hard_failures: usize,
    broken_constraints: usize,
    warnings: usize,
    untimed_warnings: usize,
    warning_ns: u64,
}

impl Rank {
    pub(in super::super) fn needs_repair(self) -> bool {
        self.hard_failures > 0 || self.broken_constraints > 0 || self.warnings > 0
    }

    pub(in super::super) fn from_diagnostics(diagnostics: &[Diagnostic]) -> Self {
        let mut rank = Self::default();
        let mut warnings = Vec::new();
        for issue in diagnostics {
            rank.hard_failures += usize::from(issue.severity == Severity::Error);
            rank.broken_constraints += usize::from(issue.constraint);
            if issue.severity != Severity::Warning {
                continue;
            }
            rank.warnings += 1;
            let interval = issue.time.as_ref().and_then(|time| {
                let start = time.start_ns.parse::<u64>().ok()?;
                let end = start.checked_add(time.length_ns.parse::<u64>().ok()?)?;
                Some((start, end))
            });
            if let Some(interval) = interval {
                warnings.push(interval);
            } else {
                rank.untimed_warnings += 1;
            }
        }
        // Overlapping warnings should not inflate the time affected.
        warnings.sort_unstable();
        let mut covered_until = 0;
        for (start, end) in warnings {
            rank.warning_ns += end.saturating_sub(start.max(covered_until));
            covered_until = covered_until.max(end);
        }
        rank
    }
}
