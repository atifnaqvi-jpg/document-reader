//! D22-PIPE-1: a child that writes more than the pipe buffer must not deadlock the engine call.
//!
//! This is the regression guard for a **measured** defect. Before the fix, the wait loop called
//! `try_wait` until the child had exited and only then read its stdout. A child writing more than
//! the OS pipe buffer (64 KiB on Linux, small on Windows) blocks in `write`, so it never exits, so
//! the wait never returns, so the read that would unblock it never starts. The run then ends on the
//! deadline instead of with text: a dense A4 page produced **234,290 bytes** of TSV and the user got
//! "text recognition exceeded 120s".
//!
//! The test drives the shipped drain function, `ocr::collect_child_output`, against a real child
//! process. It does not reimplement the ordering: a test that reimplemented it would be testing its
//! own copy, which is the vacuous-guard shape this repository has already been bitten by.
//!
//! **Why the child is not `sh -c`:** the shipped path spawns with `env_clear()`, and a shell-based
//! child is unavailable on Windows, the platform the defect ships to. The child here is a tool that
//! exists in both gated environments, chosen at compile time.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use document_reader_lib::ocr::collect_child_output;

/// The measured size from the real page that exposed the defect. Kept literal rather than derived:
/// it is the number in the bug report, and a derived size would drift away from the evidence.
const MEASURED_TSV_BYTES: usize = 234_290;

/// Rows are 40 bytes; the head is 91. The child pads to the exact measured total.
const ROW: &str = "5\t1\t1\t1\t1\t1\t0\t0\t10\t10\t95\tword\n";
const HEAD: &str =
    "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";

/// A child that emits exactly [`MEASURED_TSV_BYTES`] of TSV on stdout and exits 0.
///
/// Built from the platform's own tooling so it runs everywhere: PowerShell on Windows, Python
/// elsewhere. Both are present in the environments this project gates on, and neither needs the
/// OCR payload, so this guard is not skipped on a fresh checkout.
fn child_command() -> Command {
    let total = MEASURED_TSV_BYTES;
    #[cfg(windows)]
    {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "$head=[Text.Encoding]::UTF8.GetBytes(\"{}\");\
                 $row=[Text.Encoding]::UTF8.GetBytes(\"{}\n\");\
                 $n={total}-$head.Length;\
                 $body=[byte[]]::new($n);\
                 for($i=0;$i -lt $n;$i++){{$body[$i]=$row[$i % $row.Length]}};\
                 $out=[Console]::OpenStandardOutput();\
                 $out.Write($head,0,$head.Length);\
                 $out.Write($body,0,$body.Length);\
                 $out.Flush()",
                HEAD.replace('\t', "`t").replace('\n', ""),
                ROW.trim_end().replace('\t', "`t")
            ),
        ]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("python3");
        command.args([
            "-c",
            &format!(
                "import sys\n\
                 head={HEAD:?}.encode()\n\
                 row={ROW:?}.encode()\n\
                 n={total}\n\
                 body_len=max(0,n-len(head))\n\
                 body=(row*(body_len//len(row)+1))[:body_len]\n\
                 sys.stdout.buffer.write(head+body)\n\
                 sys.stdout.buffer.flush()"
            ),
        ]);
        command
    }
}

/// Nothing is written to stdin; the thread only has to exist and finish, as the shipped writer does.
fn noop_writer() -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

fn spawn_child() -> std::process::Child {
    let mut command = child_command();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the child tool must exist in this environment");
    // The shipped path closes the engine's stdin to signal end of input. With no image to send,
    // closing it is the whole job — but it must happen, or a child that reads stdin would wait.
    drop(child.stdin.take());
    child
}

#[test]
fn a_child_producing_more_than_the_pipe_buffer_is_drained_not_deadlocked() {
    let child = spawn_child();

    let started = Instant::now();
    let output = collect_child_output(child, noop_writer(), Duration::from_secs(60));
    let elapsed = started.elapsed();

    // Under the old ordering this never returns: the child blocks in `write` at the pipe buffer
    // and the deadline expires. A pass here is the fix; the failure mode is a 60 s timeout.
    let stdout = output.expect("a large TSV must be read, not timed out");
    assert_eq!(
        stdout.len(),
        MEASURED_TSV_BYTES,
        "every byte must be captured, not only what fits in the pipe buffer"
    );
    assert!(
        stdout.starts_with("level\tpage_num"),
        "the head must survive the drain, or the parser would reject a truncated table"
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "draining must be concurrent with the wait, not bounded by the deadline; took {elapsed:?}"
    );
}
