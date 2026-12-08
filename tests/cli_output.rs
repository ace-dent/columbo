// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Report streams and explicit output validation through the public CLI.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static DIRECTORY_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A BGZF file: one member holding a line of text, then the empty EOF member.
const BGZF: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x06, 0x00, 0x42, 0x43, 0x02, 0x00,
    0x28, 0x00, 0x4b, 0xce, 0x28, 0x32, 0xe4, 0x34, 0xe4, 0xd4, 0xe3, 0x74, 0xe4, 0x74, 0xe6, 0x02,
    0x00, 0x83, 0xbf, 0x7e, 0xe4, 0x0d, 0x00, 0x00, 0x00, 0x1f, 0x8b, 0x08, 0x04, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xff, 0x06, 0x00, 0x42, 0x43, 0x02, 0x00, 0x1b, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00,
];

/// A 1x1 grayscale PNG carrying a `caBX` chunk, which blocks a rewrite.
const SIGNED_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x7e, 0x9b,
    0x55, 0x00, 0x00, 0x00, 0x04, 0x63, 0x61, 0x42, 0x58, 0x63, 0x32, 0x70, 0x61, 0x47, 0x82, 0x51,
    0x26, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x60, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x01, 0xe5, 0x27, 0xde, 0xfc, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

/// A stored raw Deflate block of 1,000 `a` bytes, which Columbo re-plans as a
/// much smaller Huffman block.
fn stored_run() -> Vec<u8> {
    let mut stream = vec![0x01, 0xe8, 0x03, 0x17, 0xfc];
    stream.extend([b'a'; 1_000]);
    stream
}

/// A dynamic block of 24 literals with no distance codes: 160 bits. Strict
/// output must send two distance codes, which takes 164 bits and a 21st byte.
const EMPTY_DISTANCE_CODE: &[u8] = &[
    0x05, 0x80, 0x01, 0x0d, 0x00, 0x00, 0x00, 0xc1, 0xb2, 0xfe, 0xe8, 0x5f, 0xc1, 0x64, 0x20, 0xa0,
    0x06, 0x95, 0x14, 0xf1,
];

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        for _ in 0..128 {
            let sequence = DIRECTORY_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "columbo-cli-output-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create test directory: {error}"),
            }
        }
        panic!("could not create a unique test directory");
    }

    fn run(&self, destination: &Path, input: &[u8], extra: &[&str]) -> Output {
        fs::write(self.0.join("input.deflate"), input).unwrap();
        Command::new(env!("CARGO_BIN_EXE_columbo"))
            .current_dir(&self.0)
            .args(["--raw", "--verbose", "--out"])
            .arg(destination)
            .args(extra)
            .arg("input.deflate")
            .output()
            .unwrap()
    }

    fn run_report(&self, extra: &[&str], inputs: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_columbo"))
            .current_dir(&self.0)
            .args(["--raw", "--dry-run"])
            .args(extra)
            .args(inputs)
            .output()
            .unwrap()
    }

    /// Run with `input` on stdin and capture both output streams.
    fn run_piped(&self, arguments: &[&str], input: &[u8]) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_columbo"))
            .current_dir(&self.0)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Columbo reads all of stdin before writing, so this cannot deadlock;
        // a file input never reads it, so send nothing then.
        let mut stdin = child.stdin.take().unwrap();
        if !input.is_empty() {
            stdin.write_all(input).unwrap();
        }
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    fn assert_entries(&self, expected: &[&str]) {
        let mut entries: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        entries.sort();
        let mut expected: Vec<_> = expected.iter().map(std::ffi::OsString::from).collect();
        expected.sort();
        assert_eq!(entries, expected);
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct RestorePermissions {
    path: PathBuf,
    permissions: fs::Permissions,
}

impl RestorePermissions {
    fn capture(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            permissions: fs::metadata(path).unwrap().permissions(),
        }
    }
}

impl Drop for RestorePermissions {
    fn drop(&mut self) {
        fs::set_permissions(&self.path, self.permissions.clone()).unwrap();
    }
}

fn assert_destination_error(result: &Output) {
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.starts_with("cannot use --out destination "),
        "{stderr}"
    );
    assert!(!stderr.contains("could not optimize"), "{stderr}");
    assert!(result.stdout.is_empty());
}

fn assert_optimization_error(result: &Output) {
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("could not optimize"), "{stderr}");
    assert!(!stderr.contains("cannot use --out destination"), "{stderr}");
}

#[test]
fn redirected_reports_use_stdout_in_every_mode() {
    let directory = TestDirectory::new();
    fs::write(directory.0.join("input.deflate"), [0x03, 0x00]).unwrap();
    for flags in [&[][..], &["--verbose"][..]] {
        let result = directory.run_report(flags, &["input.deflate"]);
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(stdout.contains("\"input.deflate\""), "{stdout}");
        assert!(stdout.contains("dry run"), "{stdout}");
        assert!(result.stderr.is_empty(), "{result:?}");
        assert!(!result.stdout.contains(&0x1b), "{result:?}");
        assert!(!result.stderr.contains(&0x1b), "{result:?}");
        assert_eq!(
            fs::read(directory.0.join("input.deflate")).unwrap(),
            [0x03, 0x00]
        );
        directory.assert_entries(&["input.deflate"]);
    }
}

#[test]
fn a_larger_strict_candidate_is_reported_as_no_savings() {
    // A run that writes keeps the input, so no report may give the rejected
    // candidate's size as the result.
    let directory = TestDirectory::new();
    let input = directory.0.join("input.deflate");
    fs::write(&input, EMPTY_DISTANCE_CODE).unwrap();

    let result = directory.run_report(&[], &["input.deflate"]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "\"input.deflate\" 20 -> 20 bytes \
         (dry run; no savings; strict output is 1 byte larger; no output written)\n"
    );

    let result = directory.run_report(&["--verbose"], &["input.deflate"]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        stdout.contains("Size    20 → 20 bytes · no savings; strict output is 1 byte larger\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("20 → 21"), "{stdout}");

    let result = Command::new(env!("CARGO_BIN_EXE_columbo"))
        .current_dir(&directory.0)
        .args(["--raw", "input.deflate"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "\"input.deflate\" 20 -> 20 bytes \
         (no savings; strict output is 1 byte larger; left \"input.deflate\" unchanged)\n"
    );
    assert_eq!(fs::read(&input).unwrap(), EMPTY_DISTANCE_CODE);

    // Relaxed mode keeps the source, so there is no larger candidate to name.
    let result = directory.run_report(&["--strict", "0"], &["input.deflate"]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "\"input.deflate\" 20 -> 20 bytes (dry run; no savings; no output written)\n"
    );
}

#[test]
fn relaxed_mode_warns_once_on_stderr_in_every_mode() {
    let directory = TestDirectory::new();
    for name in ["first.deflate", "second.deflate"] {
        fs::write(directory.0.join(name), [0x03, 0x00]).unwrap();
    }
    for mode in [None, Some("--verbose")] {
        let mut flags = vec!["--strict", "0"];
        flags.extend(mode);
        let result = directory.run_report(&flags, &["first.deflate", "second.deflate"]);
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stdout.contains("\"first.deflate\""), "{stdout}");
        assert!(stdout.contains("\"second.deflate\""), "{stdout}");
        assert!(!stdout.contains("Caution:"), "{stdout}");
        assert_eq!(stderr.matches("Caution: strict mode disabled;").count(), 1);
        assert!(!result.stdout.contains(&0x1b), "{result:?}");
        assert!(!result.stderr.contains(&0x1b), "{result:?}");
    }
}

#[test]
fn batch_errors_stay_on_stderr_and_later_reports_use_stdout() {
    let directory = TestDirectory::new();
    fs::write(directory.0.join("bad.deflate"), [0xff]).unwrap();
    fs::write(directory.0.join("good.deflate"), [0x03, 0x00]).unwrap();
    for flags in [&[][..], &["--verbose"][..]] {
        let result = directory.run_report(flags, &["bad.deflate", "good.deflate"]);
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stdout.contains("\"good.deflate\""), "{stdout}");
        assert!(!stdout.contains("could not optimize"), "{stdout}");
        assert!(
            stderr.contains("could not optimize \"bad.deflate\":"),
            "{stderr}"
        );
        assert!(!stderr.contains("good.deflate"), "{stderr}");
        assert!(!result.stdout.contains(&0x1b), "{result:?}");
        assert!(!result.stderr.contains(&0x1b), "{result:?}");
    }
}

#[test]
fn help_uses_stdout_and_argument_errors_use_stderr() {
    let directory = TestDirectory::new();
    let help = directory.run_report(&["--help"], &[]);
    assert_eq!(help.status.code(), Some(0));
    assert!(help.stderr.is_empty(), "{help:?}");
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(
        stdout.contains("Reports go to stdout; warnings, errors, and the spinner go to stderr.")
    );

    let error = directory.run_report(&["--unknown"], &[]);
    assert_eq!(error.status.code(), Some(2));
    assert!(error.stdout.is_empty(), "{error:?}");
    assert!(String::from_utf8_lossy(&error.stderr).contains("unknown option: --unknown"));
}

#[test]
fn blocked_files_are_highlighted_in_every_mode() {
    let directory = TestDirectory::new();
    let files = [
        ("signed.png", SIGNED_PNG, "caBX chunk"),
        ("calls.vcf.gz", BGZF, "BGZF extra field"),
    ];
    for (name, contents, metadata) in files {
        fs::write(directory.0.join(name), contents).unwrap();
        for mode in [None, Some("--verbose")] {
            let result = Command::new(env!("CARGO_BIN_EXE_columbo"))
                .current_dir(&directory.0)
                .arg("--dry-run")
                .args(mode)
                .arg(name)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(0), "{result:?}");
            let stdout = String::from_utf8_lossy(&result.stdout);
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(stdout.contains(&format!("\"{name}\"")), "{stdout}");
            assert!(!stdout.contains("Warning:"), "{stdout}");
            assert!(
                stdout.contains(&format!("not optimized: {metadata}")),
                "{stdout}"
            );
            let warning = format!(
                "Warning: {metadata} in \"{name}\" prevents optimization; \
                 run again with --strip to remove it"
            );
            assert_eq!(stderr.matches(&warning).count(), 1, "{stderr}");
            assert!(!result.stdout.contains(&0x1b), "{result:?}");
            assert!(!result.stderr.contains(&0x1b), "{result:?}");
        }
        assert_eq!(fs::read(directory.0.join(name)).unwrap(), contents);
    }
}

#[test]
fn stripping_reports_payload_removal_and_dry_run_keeps_the_source() {
    let directory = TestDirectory::new();
    let input = [0x03, 0x00, 0xde, 0xad];
    fs::write(directory.0.join("input.deflate"), input).unwrap();
    let result = directory.run_report(&["--strip"], &["input.deflate"]);
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        stdout.contains("Stripped 2 bytes of extraneous data"),
        "{stdout}"
    );
    assert_eq!(fs::read(directory.0.join("input.deflate")).unwrap(), input);

    let result = directory.run(Path::new("output.deflate"), &input, &["--strip"]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        fs::read(directory.0.join("output.deflate")).unwrap(),
        [0x03, 0]
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("Stripped 2 bytes of extraneous data"));
}

#[test]
fn missing_parent_fails_before_optimization() {
    let directory = TestDirectory::new();
    // A reserved Deflate block type would fail optimization if reached.
    let result = directory.run(Path::new("missing/output.deflate"), &[0xff], &[]);
    assert_destination_error(&result);
    assert_eq!(fs::read(directory.0.join("input.deflate")).unwrap(), [0xff]);
    directory.assert_entries(&["input.deflate"]);
}

#[test]
fn directory_destination_fails_without_changing_its_contents() {
    let directory = TestDirectory::new();
    let output = directory.0.join("output");
    fs::create_dir(&output).unwrap();
    fs::write(output.join("keep"), b"existing data").unwrap();
    let result = directory.run(&output, &[0xff], &[]);
    assert_destination_error(&result);
    assert_eq!(fs::read(output.join("keep")).unwrap(), b"existing data");
    directory.assert_entries(&["input.deflate", "output"]);
}

#[test]
fn file_used_as_parent_fails_before_optimization() {
    let directory = TestDirectory::new();
    fs::write(directory.0.join("parent"), b"existing data").unwrap();
    let result = directory.run(Path::new("parent/output.deflate"), &[0xff], &[]);
    assert_destination_error(&result);
    assert_eq!(
        fs::read(directory.0.join("parent")).unwrap(),
        b"existing data"
    );
    directory.assert_entries(&["input.deflate", "parent"]);
}

#[test]
fn output_without_a_final_file_component_fails_before_optimization() {
    let directory = TestDirectory::new();
    for destination in ["missing/", "missing/.", ".", ".."] {
        let result = directory.run(Path::new(destination), &[0xff], &[]);
        assert_destination_error(&result);
        directory.assert_entries(&["input.deflate"]);
    }
}

#[test]
fn read_only_output_fails_without_changing_the_file() {
    let directory = TestDirectory::new();
    let output = directory.0.join("output.deflate");
    fs::write(&output, b"existing data").unwrap();
    let restore = RestorePermissions::capture(&output);
    let mut permissions = restore.permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&output, permissions).unwrap();

    let result = directory.run(&output, &[0xff], &[]);
    assert_destination_error(&result);
    assert_eq!(fs::read(&output).unwrap(), b"existing data");
    assert!(fs::metadata(&output).unwrap().permissions().readonly());
    directory.assert_entries(&["input.deflate", "output.deflate"]);
}

#[cfg(unix)]
#[test]
fn unwritable_parent_fails_for_both_new_and_existing_output() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let directory = TestDirectory::new();
    if fs::metadata(&directory.0).unwrap().uid() == 0 {
        // Root can bypass ordinary Unix directory permissions.
        return;
    }
    let parent = directory.0.join("parent");
    fs::create_dir(&parent).unwrap();
    fs::write(parent.join("existing.deflate"), b"existing data").unwrap();
    let _restore = RestorePermissions::capture(&parent);
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();

    for name in ["missing.deflate", "existing.deflate"] {
        let result = directory.run(&parent.join(name), &[0xff], &[]);
        assert_destination_error(&result);
    }
    assert_eq!(
        fs::read(parent.join("existing.deflate")).unwrap(),
        b"existing data"
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    directory.assert_entries(&["input.deflate", "parent"]);
}

#[test]
fn successful_probe_leaves_existing_output_intact_and_cleans_up() {
    let directory = TestDirectory::new();
    let output = directory.0.join("output.deflate");
    fs::write(&output, b"existing data").unwrap();
    let before = fs::metadata(&output).unwrap();
    let result = directory.run(&output, &[0xff], &[]);
    assert_optimization_error(&result);
    assert_eq!(fs::read(&output).unwrap(), b"existing data");
    assert_eq!(
        fs::metadata(&output).unwrap().modified().unwrap(),
        before.modified().unwrap()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        assert_eq!(fs::metadata(&output).unwrap().ino(), before.ino());
    }
    directory.assert_entries(&["input.deflate", "output.deflate"]);
}

#[test]
fn successful_probe_does_not_create_the_final_destination() {
    let directory = TestDirectory::new();
    let result = directory.run(Path::new("output.deflate"), &[0xff], &[]);
    assert_optimization_error(&result);
    directory.assert_entries(&["input.deflate"]);
}

#[test]
fn dry_run_ignores_an_unusable_output_destination() {
    let directory = TestDirectory::new();
    let result = directory.run(
        Path::new("missing/output.deflate"),
        &[0x03, 0x00],
        &["--dry-run"],
    );
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        fs::read(directory.0.join("input.deflate")).unwrap(),
        [0x03, 0x00]
    );
    directory.assert_entries(&["input.deflate"]);
}

#[cfg(unix)]
#[test]
fn symlink_probe_leaves_the_link_and_its_target_untouched() {
    use std::os::unix::fs::symlink;

    let directory = TestDirectory::new();
    let target = directory.0.join("target");
    let output = directory.0.join("output.deflate");
    fs::write(&target, b"target data").unwrap();
    symlink(&target, &output).unwrap();
    let result = directory.run(&output, &[0xff], &[]);
    assert_optimization_error(&result);
    assert_eq!(fs::read_link(&output).unwrap(), target);
    assert_eq!(fs::read(&target).unwrap(), b"target data");

    fs::remove_file(&target).unwrap();
    let result = directory.run(&output, &[0xff], &[]);
    assert_optimization_error(&result);
    assert_eq!(fs::read_link(&output).unwrap(), target);
    directory.assert_entries(&["input.deflate", "output.deflate"]);
}

#[test]
fn piped_output_matches_out_and_reports_move_to_stderr() {
    let directory = TestDirectory::new();
    let input = stored_run();
    fs::write(directory.0.join("input.deflate"), &input).unwrap();
    let reference = directory.run_piped(
        &["--raw", "--out", "expected.deflate", "input.deflate"],
        &[],
    );
    assert_eq!(reference.status.code(), Some(0), "{reference:?}");
    let expected = fs::read(directory.0.join("expected.deflate")).unwrap();
    assert!(expected.len() < input.len());

    for verbose in [false, true] {
        for (arguments, stdin, name) in [
            (&["--raw", "-"][..], &input[..], "\"<stdin>\""),
            (
                &["--raw", "--stdout", "input.deflate"][..],
                &[][..],
                "\"input.deflate\"",
            ),
        ] {
            let mut arguments = arguments.to_vec();
            if verbose {
                arguments.push("--verbose");
            }
            let result = directory.run_piped(&arguments, stdin);
            assert_eq!(result.status.code(), Some(0), "{result:?}");
            assert_eq!(result.stdout, expected, "{arguments:?}");
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(stderr.contains(name), "{stderr}");
            assert_eq!(stderr.contains("Format   raw Deflate"), verbose, "{stderr}");
            assert!(!result.stderr.contains(&0x1b), "{result:?}");
        }
    }
    assert_eq!(fs::read(directory.0.join("input.deflate")).unwrap(), input);
    directory.assert_entries(&["expected.deflate", "input.deflate"]);
}

#[test]
fn piped_output_is_the_original_when_nothing_is_saved() {
    let directory = TestDirectory::new();
    let result = directory.run_piped(&["--raw", "-"], &[0x03, 0x00]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(result.stdout, [0x03, 0x00]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("\"<stdin>\" 2 -> 2 bytes (no savings; copied original to \"<stdout>\")"),
        "{stderr}"
    );
    directory.assert_entries(&[]);
}

#[test]
fn stdin_with_out_writes_the_file_and_reports_on_stdout() {
    let directory = TestDirectory::new();
    let input = stored_run();
    let piped = directory.run_piped(&["--raw", "-"], &input);
    assert_eq!(piped.status.code(), Some(0), "{piped:?}");

    let result = directory.run_piped(&["--raw", "-", "--out", "output.deflate"], &input);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.starts_with("\"<stdin>\" 1005 -> "), "{stdout}");
    assert!(result.stderr.is_empty(), "{result:?}");
    assert_eq!(
        fs::read(directory.0.join("output.deflate")).unwrap(),
        piped.stdout
    );
    directory.assert_entries(&["output.deflate"]);
}

#[test]
fn failed_piped_input_writes_nothing_to_stdout() {
    let directory = TestDirectory::new();
    for flags in [&[][..], &["--verbose"][..]] {
        let mut arguments = vec!["--raw", "-"];
        arguments.extend(flags);
        let result = directory.run_piped(&arguments, &[0xff]);
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty(), "{result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("could not optimize \"<stdin>\":"),
            "{stderr}"
        );
    }
    directory.assert_entries(&[]);
}

#[cfg(unix)]
#[test]
fn stdout_that_is_the_input_file_is_refused_before_reading() {
    let directory = TestDirectory::new();
    let input = stored_run();
    let path = directory.0.join("input.deflate");
    for from_stdin in [false, true] {
        fs::write(&path, &input).unwrap();
        // Like `>>`: no truncation, so a write would append to the input.
        let append = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_columbo"));
        command
            .current_dir(&directory.0)
            .arg("--raw")
            .stdout(append);
        if from_stdin {
            command.arg("-").stdin(fs::File::open(&path).unwrap());
        } else {
            command
                .args(["--stdout", "input.deflate"])
                .stdin(Stdio::null());
        }
        let result = command.output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.starts_with("stdout is the input "), "{stderr}");
        assert_eq!(fs::read(&path).unwrap(), input);
    }
    directory.assert_entries(&["input.deflate"]);
}

#[test]
fn stdout_redirected_to_another_file_receives_the_output() {
    let directory = TestDirectory::new();
    let input = stored_run();
    fs::write(directory.0.join("input.deflate"), &input).unwrap();
    let piped = directory.run_piped(&["--raw", "--stdout", "input.deflate"], &[]);
    assert_eq!(piped.status.code(), Some(0), "{piped:?}");

    let output = fs::File::create(directory.0.join("output.deflate")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_columbo"))
        .current_dir(&directory.0)
        .args(["--raw", "--stdout", "input.deflate"])
        .stdin(Stdio::null())
        .stdout(output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert_eq!(
        fs::read(directory.0.join("output.deflate")).unwrap(),
        piped.stdout
    );
    assert_eq!(fs::read(directory.0.join("input.deflate")).unwrap(), input);
}
