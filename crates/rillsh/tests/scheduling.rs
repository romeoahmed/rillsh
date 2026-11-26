//! Real process waits complement deterministic VM readiness tests.
use std::{
    io,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn merge_advances_a_peer_and_reaps_the_losing_job() -> io::Result<()> {
    for operation in ["capture", "run"] {
        let directory = tempfile::tempdir()?;
        let source = format!(
            r#"do {{
  let blocked = items [()] |> map {{ () => {operation} plan {{ ^sh -c "echo $$ > started; exec sleep 30" }} }}
  let ready = stream plan {{ ^sh -c "while test ! -s started; do sleep 0.01; done; printf ready" }}
  merge [blocked, ready] |> take 1 |> each write_bytes
}}"#
        );
        let mut child = Command::new(env!("CARGO_BIN_EXE_rillsh"))
            .args(["--color=never", "-c", &source])
            .current_dir(directory.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let completed = loop {
            if child.try_wait()?.is_some() {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if !completed {
            let pid = rustix::process::Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
            rustix::process::kill_process(pid, rustix::process::Signal::INT)?;
        }
        let result = child.wait_with_output()?;
        assert!(completed, "a pending {operation} prevented peer progress");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"ready");
        let pid = std::fs::read_to_string(directory.path().join("started"))?;
        let pid = rustix::process::Pid::from_raw(pid.trim().parse().unwrap()).unwrap();
        assert_eq!(
            rustix::process::test_kill_process(pid),
            Err(rustix::io::Errno::SRCH),
            "{operation} child outlived its stream"
        );
    }
    Ok(())
}
