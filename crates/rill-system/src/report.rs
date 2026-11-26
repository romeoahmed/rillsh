//! Exit policy preserves actual terminations while classifying connected-pipe cutoff.
use crate::{
    job::{Termination, is_sigpipe},
    plan::Plan,
};

pub struct Policy {
    /// One flag per stage whose termination the policy accepts as an expected cutoff.
    pub cutoff: Vec<bool>,
    /// Index of the rightmost stage that failed its exit policy.
    pub failure: Option<usize>,
}
#[must_use]
pub fn classify(plan: &Plan, terminations: &[Termination]) -> Policy {
    classify_cutoff(plan, terminations, |_| false)
}
/// Classify stage terminations in pipeline order, including an explicit stream cutoff.
///
/// Supply one termination per stage. The `expected` predicate identifies stages whose
/// termination the caller attributes to its own cutoff cleanup.
pub fn classify_cutoff(
    plan: &Plan,
    terminations: &[Termination],
    expected: impl Fn(usize) -> bool,
) -> Policy {
    let mut policy = Policy {
        cutoff: vec![false; plan.stages.len()],
        failure: None,
    };
    for (index, (stage, termination)) in plan.stages.iter().zip(terminations).enumerate().rev() {
        let accepted = matches!(termination, Termination::Exited(code) if u8::try_from(*code).is_ok_and(|code| stage.accepted_codes.contains(&code)));
        policy.cutoff[index] = policy.failure.is_none()
            && (expected(index)
                || (is_sigpipe(*termination)
                    && index + 1 < plan.stages.len()
                    && plan.output_connected(index)));
        if !accepted && !policy.cutoff[index] && policy.failure.is_none() {
            policy.failure = Some(index);
        }
    }
    policy
}
#[must_use]
pub fn exit_code(termination: Termination) -> u8 {
    match termination {
        Termination::Exited(code) => u8::try_from(code).unwrap_or(1).max(1),
        Termination::Signaled(signal) => {
            u8::try_from(signal.saturating_add(128).clamp(1, 255)).unwrap_or(1)
        }
    }
}
