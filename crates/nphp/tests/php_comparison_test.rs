//! The comparison with PHP: `comparison/script-epic-12.php` (everything
//! epic 12 built but `include`), `comparison/script-epic-12-include.php`
//! (`include`, on 100 files, each once), `comparison/script-epic-13.php`
//! (everything epic 13 built: floats, strings, comparisons, `if`, `while`),
//! `comparison/script-epic-14.php` (everything epic 14 built: functions,
//! `return`, functions that call themselves),
//! `comparison/script-epic-15.php` (everything epic 15 built but
//! `include`: names, constants, `eval`, `__FILE__`),
//! `comparison/script-epic-16.php` (everything epic 16 built: PHP's
//! messages, the functions a script sets for them and for the end,
//! settings, and the limits on memory and time),
//! `comparison/script-epic-17.php` (everything epic 17 built: the other
//! operators, ways to give a value, strings, casts and statements),
//! `comparison/script-epic-18.php` (what epic 18 has built of arrays),
//! `comparison/script-epic-19.php` (default values, and arguments given by
//! name, to functions found by their names too) and
//! `comparison/script-overall.php` (some of what each epic built), run
//! by `php -n` and by nphp in both of its modes, in 3 rounds. Each round
//! runs PHP once, then each mode. Only the averages decide: over the 3
//! rounds nphp takes at most 50% of PHP's time and 20% of its memory in
//! interpreter mode, 25% and 10% in compiler mode: the standard of each
//! part (`dev-docs/08-benchmarks.md`), for every script since Dec 22,
//! 2026. The script of `include` may take 70% of the time in interpreter
//! mode and 30% in compiler mode ([`INCLUDE_LIMITS`]), as the owner set
//! for `eval` and `include`, with the same memory; `eval` is in
//! `script-epic-15.php`, among other parts, which has the others' limits.
//!
//! An `include` takes far longer than a loop of numbers, and so does
//! output: they could hide a slow loop. So `include` has a script of its
//! own, and an epic's script is measured again without its output
//! ([`ScriptPart`]), with the same limits.
//!
//! The scripts use random numbers, so what they print differs from run to
//! run. Each counts its totals in two ways, which must agree, prints as
//! many lines as under PHP, leaving out PHP's messages (how many are shown
//! can depend on what `rand()` picked), and ends with what PHP ends with
//! after its totals ([`check_totals`]). The time to compile is
//! not counted.
//!
//! Time is the whole process, from start to end; memory is its peak
//! resident memory (`VmHWM`, read just before it exits). Both are
//! measured from outside the process, the same way for PHP and nphp.
//!
//! It times programs, so it runs only when asked, in the comparison image
//! (CI does this on every pull request) or on any Linux machine with PHP:
//!
//! ```text
//! cargo test --release --test php_comparison_test -- --ignored --nocapture
//! ```
//!
//! `PHP_BINARY` names another PHP than the `php` in PATH.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ROUND_COUNT: usize = 3;
/// The limits of every script but the one of `include`.
const SCRIPT_LIMITS: ScriptLimits = ScriptLimits {
    interpreter_time_percent: 50.0,
    interpreter_memory_percent: 20.0,
    compiler_time_percent: 25.0,
    compiler_memory_percent: 10.0,
};
/// The limits of `script-epic-12-include.php`: more time, as much memory.
const INCLUDE_LIMITS: ScriptLimits = ScriptLimits {
    interpreter_time_percent: 70.0,
    compiler_time_percent: 30.0,
    ..SCRIPT_LIMITS
};

unsafe extern "C" {
    fn ptrace(trace_request: i32, ...) -> i64;
    fn waitpid(process_id: i32, wait_status: *mut i32, wait_options: i32) -> i32;
    fn kill(process_id: i32, signal_number: i32) -> i32;
    fn posix_fadvise(file_number: i32, first_byte: i64, byte_count: i64, given_advice: i32) -> i32;
    fn mmap(
        wanted_address: *mut u8,
        byte_count: usize,
        page_protection: i32,
        map_flags: i32,
        file_number: i32,
        first_byte: i64,
    ) -> *mut u8;
    fn munmap(mapped_address: *mut u8, byte_count: usize) -> i32;
}

/// `PROT_READ`, and with `PROT_EXEC`.
const READ_PROTECTION: i32 = 1;
const RUN_PROTECTION: i32 = 1 | 4;
/// `MAP_PRIVATE`.
const PRIVATE_MAP: i32 = 2;

/// `POSIX_FADV_DONTNEED`: the file's pages may leave the memory.
const DROP_PAGES_ADVICE: i32 = 4;

const KILL_SIGNAL: i32 = 9;
/// How long one measured run may take: past it, the program is stopped
/// and the test fails with its name. PHP's longest run takes
/// about 23 seconds on an Intel i5-10400.
const MEASURED_RUN_LIMIT: Duration = Duration::from_secs(600);

const PTRACE_TRACEME: i32 = 0;
const PTRACE_CONT: i32 = 7;
const PTRACE_SETOPTIONS: i32 = 0x4200;
const PTRACE_O_TRACEEXIT: i64 = 0x40;
const PTRACE_EVENT_EXIT: i32 = 6;
const SIGTRAP_SIGNAL: i32 = 5;

/// One run: its time, its peak memory in KiB, what it printed, and, when
/// asked for, where its memory was when it was about to exit.
struct RunMeasure {
    run_time: Duration,
    peak_memory: i64,
    run_output: Vec<u8>,
    memory_places: String,
}

/// Runs `program_path` with `argument_items` in `working_folder`, and
/// measures it.
///
/// The peak memory is the process's own `VmHWM`, read when it is about to
/// exit (ptrace's exit event stops it there). The parent's `wait4` would
/// give a peak that counts the memory of the process that started it, from
/// before `exec`: a floor of a few MiB that would hide nphp's own number.
fn measure_run(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> RunMeasure {
    trace_one_run(program_path, argument_items, working_folder, false)
}

/// [`measure_run`], which also reads where the memory is when
/// `reads_places` is set ([`read_memory_places`]): that takes time, so
/// such a run's time is not one to compare.
fn trace_one_run(
    program_path: &Path,
    argument_items: &[&str],
    working_folder: &Path,
    reads_places: bool,
) -> RunMeasure {
    let mut run_command = Command::new(program_path);
    run_command
        .args(argument_items)
        .current_dir(working_folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    // The child asks to be traced: it stops at its exec.
    unsafe {
        run_command.pre_exec(|| {
            if ptrace(PTRACE_TRACEME, 0i32, 0usize, 0usize) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let start_time = Instant::now();
    let mut child_process = run_command
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("{}: {spawn_error}", program_path.display()));
    let process_id = child_process.id() as i32;
    let mut output_pipe = child_process.stdout.take().expect("its output");
    // Its output is read on a thread, so a full pipe never blocks it.
    let output_thread = std::thread::spawn(move || {
        let mut run_output = Vec::new();
        output_pipe
            .read_to_end(&mut run_output)
            .expect("reads its output");
        run_output
    });
    // A watch stops the program past its time limit; the wait below
    // then ends (it doesn't look at the clock itself, so the time
    // measured is the program's own).
    let (end_sender, end_receiver) = std::sync::mpsc::channel::<()>();
    let watch_thread = std::thread::spawn(move || {
        let is_late = end_receiver.recv_timeout(MEASURED_RUN_LIMIT).is_err();
        if is_late {
            unsafe { kill(process_id, KILL_SIGNAL) };
        }
        is_late
    });
    let program_text = format!("{} {argument_items:?}", program_path.display());
    let check_trace = |trace_result: i64, trace_name: &str| {
        if trace_result < 0 {
            panic!(
                "{program_text}: {trace_name} failed: {}",
                std::io::Error::last_os_error()
            );
        }
    };
    let mut peak_memory = None;
    let mut memory_places = String::new();
    let exit_status = loop {
        let mut wait_status = 0;
        let waited_id = unsafe { waitpid(process_id, &mut wait_status, 0) };
        assert_eq!(
            waited_id,
            process_id,
            "{program_text}: waitpid failed: {}",
            std::io::Error::last_os_error()
        );
        let is_stopped = wait_status & 0xFF == 0x7F;
        if !is_stopped {
            break wait_status;
        }
        let stop_signal = (wait_status >> 8) & 0xFF;
        let mut resume_signal = 0;
        if stop_signal == SIGTRAP_SIGNAL && wait_status >> 16 == PTRACE_EVENT_EXIT {
            peak_memory = Some(read_peak_memory(process_id));
            if reads_places {
                memory_places = read_memory_places(process_id);
            }
        } else if stop_signal == SIGTRAP_SIGNAL && peak_memory.is_none() {
            // The stop at exec: ask for the stop at exit too.
            check_trace(
                unsafe { ptrace(PTRACE_SETOPTIONS, process_id, 0usize, PTRACE_O_TRACEEXIT) },
                "ptrace(PTRACE_SETOPTIONS)",
            );
        } else {
            resume_signal = stop_signal;
        }
        check_trace(
            unsafe { ptrace(PTRACE_CONT, process_id, 0usize, resume_signal as usize) },
            "ptrace(PTRACE_CONT)",
        );
    };
    let run_time = start_time.elapsed();
    let _ = end_sender.send(());
    let is_late = watch_thread.join().unwrap_or(false);
    assert!(
        !is_late,
        "{program_text} ran past its time limit of {MEASURED_RUN_LIMIT:?}, and was stopped"
    );
    // waitpid reaped it; this only lets std know (it gives an error).
    let _ = child_process.wait();
    let run_output = output_thread.join().expect("its output");
    // A run that only says where the memory is may be of a copy of the
    // program in another folder, which a script that reads its place
    // can tell.
    assert!(
        exit_status == 0 || reads_places,
        "{} {argument_items:?} did not exit with 0",
        program_path.display()
    );
    RunMeasure {
        run_time,
        peak_memory: peak_memory.expect("the stop at exit"),
        run_output,
        memory_places,
    }
}

/// Where the memory of a living process is, for the report of a memory
/// limit that is not met: its totals by kind (its own pages, a file's),
/// then each mapping with pages in memory, with how much of it they are
/// and how many of them are in huge pages.
fn read_memory_places(process_id: i32) -> String {
    let mut place_text = String::new();
    let status_text = std::fs::read_to_string(format!("/proc/{process_id}/status"))
        .unwrap_or_else(|read_error| format!("its status: {read_error}"));
    for status_line in status_text.lines() {
        if ["VmHWM:", "VmRSS:", "RssAnon:", "RssFile:", "RssShmem:"]
            .iter()
            .any(|field_name| status_line.starts_with(field_name))
        {
            place_text.push_str(&format!("    {}\n", status_line.replace('\t', " ")));
        }
    }
    let map_text = std::fs::read_to_string(format!("/proc/{process_id}/smaps"))
        .unwrap_or_else(|read_error| format!("its mappings: {read_error}"));
    let mut mapping_name = String::new();
    let mut field_items: Vec<String> = Vec::new();
    let mut is_resident = false;
    let mut add_mapping = |mapping_name: &str, field_items: &[String], is_resident: bool| {
        if is_resident {
            place_text.push_str(&format!("    {mapping_name}: {}\n", field_items.join(", ")));
        }
    };
    for map_line in map_text.lines() {
        let Some((field_name, field_value)) = map_line.split_once(':') else {
            continue;
        };
        // A mapping's first line is its addresses, which have no space
        // before the colon of a device's numbers; a field's name has none
        // at all.
        if field_name.contains(' ') || field_name.contains('-') {
            add_mapping(&mapping_name, &field_items, is_resident);
            mapping_name = map_line.split_whitespace().collect::<Vec<_>>().join(" ");
            field_items.clear();
            is_resident = false;
            continue;
        }
        let field_value = field_value.trim();
        let is_named = [
            "Size",
            "Rss",
            "Referenced",
            "Anonymous",
            "AnonHugePages",
            "FilePmdMapped",
            "ShmemPmdMapped",
        ]
        .contains(&field_name);
        if !is_named {
            continue;
        }
        if field_name == "Rss" {
            is_resident = field_value != "0 kB";
        }
        if field_value != "0 kB" {
            field_items.push(format!("{field_name} {field_value}"));
        }
    }
    add_mapping(&mapping_name, &field_items, is_resident);
    place_text.push_str(&describe_file_pages(process_id));
    place_text
}

/// The pages of each file a living process has mapped that are in its
/// memory, 64 KiB (what Linux maps around a page that is read) a
/// character: `.` for none, `#` for all 16, else how many, in base 16.
/// Before them, how many times the process asked for a page.
fn describe_file_pages(process_id: i32) -> String {
    use std::os::unix::fs::FileExt;
    let mut page_text = String::new();
    let stat_text = std::fs::read_to_string(format!("/proc/{process_id}/stat")).unwrap_or_default();
    let stat_items: Vec<&str> = stat_text
        .rsplit_once(") ")
        .map_or("", |(_, later_text)| later_text)
        .split_whitespace()
        .collect();
    if stat_items.len() > 9 {
        page_text.push_str(&format!(
            "    pages asked for: {} in memory, {} read from the disk\n",
            stat_items[7], stat_items[9]
        ));
    }
    let Ok(page_file) = std::fs::File::open(format!("/proc/{process_id}/pagemap")) else {
        page_text.push_str("    its pages cannot be read\n");
        return page_text;
    };
    let map_text = std::fs::read_to_string(format!("/proc/{process_id}/maps")).unwrap_or_default();
    for map_line in map_text.lines().filter(|map_line| map_line.contains('/')) {
        let Some((start_text, end_text)) = map_line
            .split_whitespace()
            .next()
            .and_then(|range_text| range_text.split_once('-'))
        else {
            continue;
        };
        let (Ok(start_address), Ok(end_address)) = (
            u64::from_str_radix(start_text, 16),
            u64::from_str_radix(end_text, 16),
        ) else {
            continue;
        };
        let page_count = ((end_address - start_address) / 4096) as usize;
        let mut entry_bytes = vec![0u8; page_count * 8];
        if page_file
            .read_exact_at(&mut entry_bytes, start_address / 4096 * 8)
            .is_err()
        {
            page_text.push_str(&format!("    {start_text}: its pages cannot be read\n"));
            continue;
        }
        let window_text: String = entry_bytes
            .chunks(16 * 8)
            .map(|window_bytes| {
                let present_count = window_bytes
                    .chunks(8)
                    .filter(|entry| entry[7] & 0x80 != 0)
                    .count();
                match present_count {
                    0 => '.',
                    16 => '#',
                    _ => char::from_digit(present_count as u32, 16).unwrap_or('?'),
                }
            })
            .collect();
        page_text.push_str(&format!(
            "    {start_text}, 64 KiB a character: {window_text}\n"
        ));
    }
    page_text
}

/// How much a copy of `program_path` holds, for each way a file can come
/// to be in memory: in the folder of the measured programs and in the
/// folder of this test's own program (in CI one is the container's own
/// file system and the other the repository's), written in one piece and
/// a page at a time, and read again from the disk. For a memory limit
/// that is not met only where the kernel maps more of a file than a
/// program reads.
fn describe_program_copies(
    program_path: &Path,
    argument_items: &[&str],
    working_folder: &Path,
) -> String {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    let program_bytes = std::fs::read(program_path).expect("the program");
    let test_program = std::env::current_exe().expect("this test's own program");
    let own_folder = test_program.parent().expect("its folder");
    let mut copy_text = String::new();
    for copy_folder in [working_folder, own_folder] {
        for (write_name, piece_size, is_dropped) in [
            ("written in one piece", usize::MAX, false),
            ("written a page at a time", 4096, false),
            (
                "written in one piece, read again from the disk",
                usize::MAX,
                true,
            ),
            (
                "written a page at a time, read again from the disk",
                4096,
                true,
            ),
        ] {
            let copy_path = copy_folder.join(format!("memory-copy-{}", std::process::id()));
            let _ = std::fs::remove_file(&copy_path);
            {
                use std::os::unix::fs::OpenOptionsExt;
                let mut copy_file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o755)
                    .open(&copy_path)
                    .expect("the copy");
                for byte_piece in program_bytes.chunks(piece_size.min(program_bytes.len().max(1))) {
                    copy_file.write_all(byte_piece).expect("writes the copy");
                }
                if is_dropped {
                    copy_file.sync_all().expect("the copy reaches the disk");
                    unsafe { posix_fadvise(copy_file.as_raw_fd(), 0, 0, DROP_PAGES_ADVICE) };
                }
            }
            let place_measure = trace_one_run(&copy_path, argument_items, working_folder, true);
            let _ = std::fs::remove_file(&copy_path);
            let total_items: Vec<&str> = place_measure
                .memory_places
                .lines()
                .filter(|place_line| {
                    ["VmHWM:", "RssAnon:", "RssFile:"]
                        .iter()
                        .any(|field_name| place_line.trim_start().starts_with(field_name))
                })
                .map(str::trim)
                .collect();
            copy_text.push_str(&format!(
                "    in {}, {write_name}: {}\n",
                copy_folder.display(),
                total_items.join(", ")
            ));
        }
    }
    let read_ahead_items: Vec<String> = std::fs::read_dir("/sys/block")
        .map(|folder_entries| {
            folder_entries
                .filter_map(|folder_entry| folder_entry.ok())
                .filter_map(|folder_entry| {
                    let ahead_text =
                        std::fs::read_to_string(folder_entry.path().join("queue/read_ahead_kb"))
                            .ok()?;
                    Some(format!(
                        "{} {} kB",
                        folder_entry.file_name().to_string_lossy(),
                        ahead_text.trim()
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    copy_text.push_str(&format!(
        "    read ahead: {}\n",
        read_ahead_items.join("; ")
    ));
    copy_text.push_str(&describe_fault_sizes(working_folder));
    copy_text.push_str(&describe_fault_sizes(own_folder));
    copy_text.push_str(&describe_memory_settings(own_folder));
    copy_text
}

/// How much of a mapped file the kernel puts in a process's memory when
/// one byte of it is read: a file of 8 MiB in `probe_folder`, written in
/// one piece or a page at a time, kept in memory or read again from the
/// disk, mapped to read or to run, and read at three places 3 MiB apart.
/// Each line gives what the mapping holds after each read.
fn describe_fault_sizes(probe_folder: &Path) -> String {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    const PROBE_SIZE: usize = 8 << 20;
    let probe_bytes: Vec<u8> = (0..PROBE_SIZE)
        .map(|byte_index| (byte_index / 4096) as u8 | 1)
        .collect();
    let mut size_text = String::new();
    for (write_name, piece_size, is_dropped) in [
        ("one piece", PROBE_SIZE, false),
        ("a page at a time", 4096, false),
        ("one piece, read again from the disk", PROBE_SIZE, true),
    ] {
        for (map_name, page_protection) in
            [("to read", READ_PROTECTION), ("to run", RUN_PROTECTION)]
        {
            let probe_path = probe_folder.join(format!("memory-probe-{}", std::process::id()));
            let _ = std::fs::remove_file(&probe_path);
            let mut probe_file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&probe_path)
                .expect("the probe");
            for byte_piece in probe_bytes.chunks(piece_size) {
                probe_file.write_all(byte_piece).expect("writes the probe");
            }
            if is_dropped {
                probe_file.sync_all().expect("the probe reaches the disk");
                unsafe { posix_fadvise(probe_file.as_raw_fd(), 0, 0, DROP_PAGES_ADVICE) };
            }
            // Safety: a new private mapping of the whole file, read inside
            // its size and unmapped before the file is closed.
            let mapped_address = unsafe {
                mmap(
                    core::ptr::null_mut(),
                    PROBE_SIZE,
                    page_protection,
                    PRIVATE_MAP,
                    probe_file.as_raw_fd(),
                    0,
                )
            };
            if mapped_address as isize == -1 {
                size_text.push_str(&format!(
                    "    {write_name}, mapped {map_name}: not mapped\n"
                ));
                let _ = std::fs::remove_file(&probe_path);
                continue;
            }
            let mut held_items = Vec::new();
            for read_place in [20 << 10, (3 << 20) + (20 << 10), (6 << 20) + (20 << 10)] {
                // Safety: inside the mapping.
                let read_byte = unsafe { core::ptr::read_volatile(mapped_address.add(read_place)) };
                assert_ne!(read_byte, 0);
                held_items.push(format!(
                    "{} kB",
                    read_mapping_memory(mapped_address as usize)
                ));
            }
            unsafe { munmap(mapped_address, PROBE_SIZE) };
            let _ = std::fs::remove_file(&probe_path);
            size_text.push_str(&format!(
                "    in {}, {write_name}, mapped {map_name}, after one, two and three bytes read: {}\n",
                probe_folder.display(),
                held_items.join(", ")
            ));
        }
    }
    size_text
}

/// The `Rss` in kB of this process's mapping that starts at
/// `mapped_address`.
fn read_mapping_memory(mapped_address: usize) -> u64 {
    let map_text = std::fs::read_to_string("/proc/self/smaps").expect("its mappings");
    let start_text = format!("{mapped_address:x}-");
    map_text
        .lines()
        .skip_while(|map_line| !map_line.starts_with(&start_text))
        .find_map(|map_line| map_line.strip_prefix("Rss:"))
        .and_then(|value_text| value_text.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}

/// What of the machine decides how much of a file or of its own memory
/// a program holds: the kernel, its settings for huge pages, and the
/// file system below `program_folder`.
fn describe_memory_settings(program_folder: &Path) -> String {
    let read_setting = |setting_path: &str| {
        std::fs::read_to_string(setting_path)
            .map(|setting_text| setting_text.trim().to_string())
            .unwrap_or_else(|read_error| read_error.to_string())
    };
    let mut setting_text = format!("    kernel: {}\n", read_setting("/proc/version"));
    let huge_folder = "/sys/kernel/mm/transparent_hugepage";
    for setting_name in ["enabled", "defrag", "shmem_enabled"] {
        setting_text.push_str(&format!(
            "    huge pages, {setting_name}: {}\n",
            read_setting(&format!("{huge_folder}/{setting_name}"))
        ));
    }
    let mut size_items: Vec<String> = std::fs::read_dir(huge_folder)
        .map(|folder_entries| {
            folder_entries
                .filter_map(|folder_entry| folder_entry.ok())
                .filter_map(|folder_entry| folder_entry.file_name().into_string().ok())
                .filter(|entry_name| entry_name.starts_with("hugepages-"))
                .map(|entry_name| {
                    format!(
                        "{entry_name} {}",
                        read_setting(&format!("{huge_folder}/{entry_name}/enabled"))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    size_items.sort();
    setting_text.push_str(&format!(
        "    huge pages by size: {}\n",
        size_items.join("; ")
    ));
    // The mount with the longest path that holds the folder.
    let mount_text = read_setting("/proc/self/mountinfo");
    let folder_mount = mount_text
        .lines()
        .filter(|mount_line| {
            mount_line
                .split_whitespace()
                .nth(4)
                .is_some_and(|mount_path| program_folder.starts_with(mount_path))
        })
        .max_by_key(|mount_line| mount_line.split_whitespace().nth(4).map_or(0, str::len))
        .unwrap_or("unknown");
    setting_text.push_str(&format!(
        "    {} is on: {folder_mount}\n",
        program_folder.display()
    ));
    setting_text
}

/// `VmHWM` of a living process, in KiB.
fn read_peak_memory(process_id: i32) -> i64 {
    let status_text =
        std::fs::read_to_string(format!("/proc/{process_id}/status")).expect("its status");
    status_text
        .lines()
        .find_map(|status_line| status_line.strip_prefix("VmHWM:"))
        .and_then(|value_text| value_text.trim().trim_end_matches("kB").trim().parse().ok())
        .expect("VmHWM")
}

/// How many turns the loop of each script has.
const TURN_COUNT: i64 = 1_000_000;
/// How many files the script of `include` includes, each once: what is
/// kept of a file for its next include makes no difference there.
const FILE_COUNT: i64 = 100;

/// How much of a script is measured.
#[derive(Clone, Copy, PartialEq)]
enum ScriptPart {
    WholeScript,
    /// Without the output of its turns.
    OnlyNumbers,
}

/// The text of a script's part: what is left out goes from a comment of
/// the script's to the end of its loop.
fn cut_script(script_text: &str, script_part: ScriptPart) -> String {
    let cut_mark = match script_part {
        ScriptPart::WholeScript => return script_text.to_string(),
        ScriptPart::OnlyNumbers => "    // echo,",
    };
    let cut_start = script_text.find(cut_mark).expect("the part's comment");
    let loop_end = script_text.find("}\n?>\n\ntotals").expect("the loop's end");
    format!("{}{}", &script_text[..cut_start], &script_text[loop_end..])
}

/// The beginnings of PHP's messages: each is a blank line, then one of
/// these, the message and its place, on one line.
const MESSAGE_STARTS: [&str; 4] = ["Deprecated: ", "Notice: ", "Warning: ", "Fatal error: "];

/// Checks a run's totals: every line after `totals` that is made of
/// numbers has the same number twice, and the last of them is the count
/// of turns. Gives how many lines the run printed, leaving out the two
/// lines of each of PHP's messages, and what it printed after its totals
/// (a function for the end, for example), which must be what PHP prints.
fn check_totals(run_name: &str, run_output: &[u8], expected_count: i64) -> (usize, String) {
    let output_text = String::from_utf8_lossy(run_output);
    let (_, total_text) = output_text
        .rsplit_once("\ntotals\n")
        .unwrap_or_else(|| panic!("{run_name} printed no totals"));
    let mut last_total = None;
    let mut end_text = String::new();
    for total_line in total_text.lines() {
        // A total may be a float: the two ways print the same text.
        let total_items: Vec<&str> = total_line.split(' ').collect();
        if !end_text.is_empty()
            || !total_items
                .iter()
                .all(|total_text| total_text.parse::<f64>().is_ok())
        {
            assert!(last_total.is_some(), "{run_name} printed {total_text:?}");
            end_text.push_str(total_line);
            end_text.push('\n');
            continue;
        }
        assert!(
            total_items.iter().all(|total| *total == total_items[0]),
            "{run_name}: two ways of one total differ: {total_line}"
        );
        last_total = total_items[0].parse::<i64>().ok();
    }
    assert_eq!(last_total, Some(expected_count), "{run_name}: the turns");
    let message_count = output_text
        .lines()
        .filter(|output_line| {
            MESSAGE_STARTS
                .iter()
                .any(|message_start| output_line.starts_with(message_start))
        })
        .count();
    (output_text.lines().count() - 2 * message_count, end_text)
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

/// Whether a limit is met, for the report.
fn describe_limit(is_met: bool) -> &'static str {
    if is_met { "met" } else { "NOT MET" }
}

/// A mode of nphp's in the comparison: how it runs the script, and the
/// most of PHP's time and memory it may take.
struct ComparedMode<'run> {
    mode_name: &'static str,
    run_program: &'run Path,
    run_arguments: &'run [&'run str],
    max_time_percent: f64,
    max_memory_percent: f64,
}

/// The most of PHP's time and memory a script may take in each mode, as
/// a share of PHP's.
struct ScriptLimits {
    interpreter_time_percent: f64,
    interpreter_memory_percent: f64,
    compiler_time_percent: f64,
    compiler_memory_percent: f64,
}

/// The average time in milliseconds, and memory in KiB.
fn find_average(measure_items: &[RunMeasure]) -> (f64, f64) {
    let run_count = measure_items.len() as f64;
    let time_total: f64 = measure_items
        .iter()
        .map(|run_measure| 1000.0 * run_measure.run_time.as_secs_f64())
        .sum();
    let memory_total: i64 = measure_items
        .iter()
        .map(|run_measure| run_measure.peak_memory)
        .sum();
    (time_total / run_count, memory_total as f64 / run_count)
}

/// Runs the rounds of one script, PHP then each mode; prints them, and
/// gives the limits that are not met.
fn compare_script(
    script_label: &str,
    script_name: &str,
    expected_count: i64,
    script_folder: &Path,
    mode_items: &[ComparedMode],
) -> Vec<String> {
    let php_binary = find_php_binary();
    let mut php_measures = Vec::new();
    let mut mode_measures: Vec<Vec<RunMeasure>> = mode_items.iter().map(|_| Vec::new()).collect();
    println!("{script_label}:");
    for round_number in 1..=ROUND_COUNT {
        let mut php_measure = measure_run(&php_binary, &["-n", script_name], script_folder);
        let php_output = core::mem::take(&mut php_measure.run_output);
        let (php_lines, php_end) = check_totals("php -n", &php_output, expected_count);
        drop(php_output);
        let mut round_text = format!(
            "  round {round_number}: php {:.2} ms {} KiB",
            1000.0 * php_measure.run_time.as_secs_f64(),
            php_measure.peak_memory
        );
        php_measures.push(php_measure);
        for (compared_mode, measure_items) in mode_items.iter().zip(&mut mode_measures) {
            let mut nphp_measure = measure_run(
                compared_mode.run_program,
                compared_mode.run_arguments,
                script_folder,
            );
            let run_name = format!("{script_label} in {}", compared_mode.mode_name);
            let nphp_output = core::mem::take(&mut nphp_measure.run_output);
            let (nphp_lines, nphp_end) = check_totals(&run_name, &nphp_output, expected_count);
            assert_eq!(nphp_lines, php_lines, "{run_name}: as many lines as PHP");
            assert_eq!(
                nphp_end, php_end,
                "{run_name}: what PHP prints after its totals"
            );
            round_text.push_str(&format!(
                ", {} {:.2} ms {} KiB",
                compared_mode.mode_name,
                1000.0 * nphp_measure.run_time.as_secs_f64(),
                nphp_measure.peak_memory
            ));
            measure_items.push(nphp_measure);
        }
        println!("{round_text}");
    }
    let (php_time, php_memory) = find_average(&php_measures);
    let mut failure_items = Vec::new();
    for (compared_mode, measure_items) in mode_items.iter().zip(&mode_measures) {
        let (nphp_time, nphp_memory) = find_average(measure_items);
        let mode_name = compared_mode.mode_name;
        for (measured_name, nphp_value, php_value, unit_name, max_percent) in [
            (
                "time",
                nphp_time,
                php_time,
                "ms",
                compared_mode.max_time_percent,
            ),
            (
                "memory",
                nphp_memory,
                php_memory,
                "KiB",
                compared_mode.max_memory_percent,
            ),
        ] {
            let used_percent = 100.0 * nphp_value / php_value;
            let is_met = used_percent <= max_percent;
            println!(
                "  {mode_name}, average {measured_name}: {nphp_value:.2} {unit_name} against {php_value:.2} {unit_name}, {used_percent:.1}% (at most {max_percent}%): {}",
                describe_limit(is_met)
            );
            if !is_met {
                failure_items.push(format!(
                    "{script_label} in {mode_name}: {measured_name} {used_percent:.1}%"
                ));
            }
            if (!is_met || std::env::var_os("NPHP_REPORT_MEMORY").is_some())
                && measured_name == "memory"
            {
                // One more run, not measured, to say where the memory is.
                let place_measure = trace_one_run(
                    compared_mode.run_program,
                    compared_mode.run_arguments,
                    script_folder,
                    true,
                );
                let program_size = std::fs::metadata(compared_mode.run_program)
                    .map_or(0, |program_metadata| program_metadata.len());
                println!(
                    "  where it is ({}, {program_size} bytes):\n{}{}{}",
                    compared_mode.run_program.display(),
                    place_measure.memory_places,
                    describe_memory_settings(script_folder),
                    describe_program_copies(
                        compared_mode.run_program,
                        compared_mode.run_arguments,
                        script_folder
                    )
                );
            }
        }
    }
    println!();
    failure_items
}

#[test]
#[ignore = "times programs: run with --ignored, in the comparison image"]
fn compare_scripts_with_php() {
    let php_version = Command::new(find_php_binary())
        .args(["-n", "-r", "echo PHP_VERSION;"])
        .output_within_limit()
        .expect("PHP runs");
    println!(
        "PHP {} (php -n: no OPcache, no JIT)",
        String::from_utf8_lossy(&php_version.stdout)
    );
    // The shares differ from one processor to another: the log names it.
    let processor_name = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|cpu_text| {
            cpu_text
                .lines()
                .find_map(|cpu_line| cpu_line.strip_prefix("model name"))
                .map(|name_part| name_part.trim_start_matches([' ', '\t', ':']).to_string())
        })
        .unwrap_or_else(|| String::from("unknown"));
    println!("Processor: {processor_name}\n");
    let nphp_binary = Path::new(env!("CARGO_BIN_EXE_nphp"));
    let comparison_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
    // The scripts and their parts run in a folder of their own.
    let program_folder =
        std::env::temp_dir().join(format!("nphp-comparison-{}", std::process::id()));
    let folder_name = "parts-epic-12-include";
    let include_folder = program_folder.join(folder_name);
    std::fs::create_dir_all(&include_folder).expect("a folder");
    for folder_entry in std::fs::read_dir(comparison_folder.join(folder_name)).expect("files") {
        let source_path = folder_entry.expect("a file").path();
        let file_name = source_path.file_name().expect("a name");
        std::fs::copy(&source_path, include_folder.join(file_name)).expect("a copy");
    }
    let program_folder = program_folder.canonicalize().expect("the folder");
    let folder_text = program_folder.to_str().expect("utf-8");
    let mut failure_items = Vec::new();
    for (source_name, script_part, part_label, script_name, expected_count) in [
        (
            "script-epic-12.php",
            ScriptPart::OnlyNumbers,
            ", only numbers and loops",
            "only-numbers.php",
            TURN_COUNT,
        ),
        (
            "script-epic-12.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-12.php",
            TURN_COUNT,
        ),
        (
            "script-epic-12-include.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-12-include.php",
            FILE_COUNT,
        ),
        (
            "script-epic-13.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-13.php",
            TURN_COUNT,
        ),
        (
            "script-epic-14.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-14.php",
            TURN_COUNT,
        ),
        (
            "script-epic-15.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-15.php",
            TURN_COUNT,
        ),
        (
            "script-epic-16.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-16.php",
            TURN_COUNT,
        ),
        (
            "script-epic-17.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-17.php",
            TURN_COUNT,
        ),
        (
            "script-epic-18.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-18.php",
            TURN_COUNT,
        ),
        (
            "script-epic-19.php",
            ScriptPart::WholeScript,
            "",
            "script-epic-19.php",
            TURN_COUNT,
        ),
        (
            "script-overall.php",
            ScriptPart::WholeScript,
            "",
            "script-overall.php",
            TURN_COUNT,
        ),
    ] {
        let script_text =
            std::fs::read_to_string(comparison_folder.join(source_name)).expect("the script");
        if expected_count == TURN_COUNT {
            // In one loop, or in 10,000 passes over a list of 100 values.
            assert!(
                script_text.contains("$turn_index < 1000000;")
                    || (script_text.contains("$pass_index < 10000;")
                        && script_text.contains("$item_index < 100;")),
                "{source_name}: a million turns"
            );
        }
        std::fs::write(
            program_folder.join(script_name),
            cut_script(&script_text, script_part),
        )
        .expect("the script's part");
        // Compiled before the rounds: the time to compile is not counted.
        let program_path = program_folder.join(script_name.trim_end_matches(".php"));
        let compile_output = Command::new(nphp_binary)
            .current_dir(&program_folder)
            .args(["compile", "-n", script_name, "-o"])
            .arg(&program_path)
            .output_within_limit()
            .expect("nphp runs");
        assert_eq!(
            compile_output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&compile_output.stderr)
        );
        let script_limits = match source_name {
            "script-epic-12-include.php" => &INCLUDE_LIMITS,
            _ => &SCRIPT_LIMITS,
        };
        failure_items.extend(compare_script(
            &format!("{source_name}{part_label}"),
            script_name,
            expected_count,
            &program_folder,
            &[
                ComparedMode {
                    mode_name: "interpreter mode",
                    run_program: nphp_binary,
                    run_arguments: &["-n", script_name],
                    max_time_percent: script_limits.interpreter_time_percent,
                    max_memory_percent: script_limits.interpreter_memory_percent,
                },
                ComparedMode {
                    mode_name: "compiler mode",
                    run_program: &program_path,
                    run_arguments: &["--root", folder_text],
                    max_time_percent: script_limits.compiler_time_percent,
                    max_memory_percent: script_limits.compiler_memory_percent,
                },
            ],
        ));
    }
    let _ = std::fs::remove_dir_all(&program_folder);
    assert!(
        failure_items.is_empty(),
        "limits not met:\n{}",
        failure_items.join("\n")
    );
}

/// The report of a memory limit that is not met says where the memory
/// is: the totals of a run, its mappings, and the machine's settings.
#[test]
fn read_places_of_a_run() {
    let test_program = std::env::current_exe().expect("this test's own program");
    let program_folder = test_program.parent().expect("its folder");
    let place_measure = trace_one_run(&test_program, &["--list"], program_folder, true);
    assert!(place_measure.peak_memory > 0);
    for expected_part in [
        "VmHWM:",
        "RssAnon:",
        "RssFile:",
        "Rss ",
        "pages asked for: ",
        ", 64 KiB a character: #",
    ] {
        assert!(
            place_measure.memory_places.contains(expected_part),
            "{expected_part} in:\n{}",
            place_measure.memory_places
        );
    }
    // A run that is only measured reads none of it.
    let plain_measure = measure_run(&test_program, &["--list"], program_folder);
    assert_eq!(plain_measure.memory_places, "");
    let setting_text = describe_memory_settings(program_folder);
    for expected_part in ["kernel: ", "huge pages, enabled: ", " is on: "] {
        assert!(
            setting_text.contains(expected_part),
            "{expected_part} in:\n{setting_text}"
        );
    }
    println!("{}{setting_text}", place_measure.memory_places);
    let copy_text = describe_program_copies(&test_program, &["--list"], program_folder);
    assert_eq!(copy_text.matches("VmHWM:").count(), 8, "{copy_text}");
    println!("{copy_text}");
}
