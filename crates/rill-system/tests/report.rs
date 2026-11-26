//! Status policy must not turn a real downstream failure into successful cutoff.
use rill_system::{
    job::Termination,
    plan::{Output, Plan, Redirect, Stage},
    report,
};
use rustix::process::Signal;

#[test]
fn sigpipe_requires_a_writer_and_reader_after_ordered_redirections() {
    let write = |stream| Redirect::Write {
        stream,
        path: "out".into(),
        append: false,
    };
    let dup = Redirect::ErrorToOutput;
    let out = write(Output::Stdout);
    let err = write(Output::Stderr);
    for (redirects, input, connected) in [
        (vec![dup.clone(), out.clone()], vec![], true),
        (vec![out.clone(), dup.clone()], vec![], false),
        (vec![dup.clone(), out.clone(), err], vec![], false),
        (vec![dup.clone(), out.clone(), dup.clone()], vec![], false),
        (vec![dup, out], vec![Redirect::Read("in".into())], false),
    ] {
        let plan = Plan {
            stages: vec![
                Stage {
                    redirects,
                    ..Stage::default()
                },
                Stage {
                    redirects: input,
                    ..Stage::default()
                },
            ],
        };
        let policy = report::classify(
            &plan,
            &[
                Termination::Signaled(Signal::PIPE.as_raw()),
                Termination::Exited(0),
            ],
        );
        assert_eq!(policy.cutoff[0], connected);
        assert_eq!(policy.failure, (!connected).then_some(0));
    }
}

#[test]
fn cleanup_provenance_and_connected_pipe_policy_preserve_failure_order() {
    let plan = Plan {
        stages: vec![Stage::default(), Stage::default()],
    };
    for (terminations, cleanup, expected) in [
        (
            [
                Termination::Signaled(Signal::PIPE.as_raw()),
                Termination::Exited(0),
            ],
            [false, false],
            None,
        ),
        (
            [
                Termination::Signaled(Signal::PIPE.as_raw()),
                Termination::Exited(7),
            ],
            [false, false],
            Some(1),
        ),
        (
            [
                Termination::Signaled(Signal::TERM.as_raw()),
                Termination::Exited(0),
            ],
            [true, false],
            None,
        ),
        (
            [
                Termination::Signaled(Signal::TERM.as_raw()),
                Termination::Exited(0),
            ],
            [false, false],
            Some(0),
        ),
        (
            [
                Termination::Exited(7),
                Termination::Signaled(Signal::TERM.as_raw()),
            ],
            [false, true],
            Some(0),
        ),
    ] {
        assert_eq!(
            report::classify_cutoff(&plan, &terminations, |i| cleanup[i]).failure,
            expected
        );
    }
}
