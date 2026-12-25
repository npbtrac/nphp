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
}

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

/// How long a program whose memory is described is held before its first
/// instruction, to see whether pages come to be in its memory all the same.
const STOPPED_TIME: Duration = Duration::from_secs(1);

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
    let mut start_pages = String::new();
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
                memory_places = read_memory_places(process_id) + &start_pages;
            }
        } else if stop_signal == SIGTRAP_SIGNAL && peak_memory.is_none() {
            // The stop at exec: ask for the stop at exit too.
            if reads_places && start_pages.is_empty() {
                start_pages = format!(
                    "    before its first instruction:\n{}",
                    describe_file_pages(process_id)
                );
                // It is stopped, and runs nothing: a page that comes to be
                // in its memory now is put there by something else.
                std::thread::sleep(STOPPED_TIME);
                start_pages.push_str(&format!(
                    "    stopped there for {STOPPED_TIME:?} more:\n{}",
                    describe_file_pages(process_id)
                ));
            }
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

/// A part in the list [`split_program_parts`] writes: its 56 bytes, and
/// for a mapping of 64 KiB where its bytes are in the program and how
/// many they are.
type SplitPart = (Vec<u8>, Option<(u64, u64)>);

/// The bytes of the program at `program_bytes` with each part of it that
/// is only read and run, of more than 64 KiB, loaded as mappings of
/// 64 KiB each: the bytes of each are written once more after the
/// program's, the last first, so that no two that are neighbours in
/// memory are neighbours in the file (the kernel makes one mapping of
/// two that are), and the list of the parts is written anew at the end.
/// `None` for a file that is no program of 64 bits.
fn split_program_parts(program_bytes: &[u8]) -> Option<Vec<u8>> {
    const HEADER_SIZE: usize = 56;
    const WINDOW_SIZE: u64 = 65536;
    const PAGE_SIZE: usize = 4096;
    let read_number = |byte_offset: usize, byte_count: usize| -> Option<u64> {
        let number_bytes = program_bytes.get(byte_offset..byte_offset + byte_count)?;
        let mut whole_bytes = [0u8; 8];
        whole_bytes[..byte_count].copy_from_slice(number_bytes);
        Some(u64::from_le_bytes(whole_bytes))
    };
    if program_bytes.get(..5)? != b"\x7fELF\x02" || read_number(54, 2)? != HEADER_SIZE as u64 {
        return None;
    }
    let (list_offset, part_count) = (read_number(32, 8)? as usize, read_number(56, 2)? as usize);
    // Each part of the new list, and for a window where its bytes are in
    // the program and how many they are.
    let mut new_parts: Vec<SplitPart> = Vec::new();
    for part_index in 0..part_count {
        let part_offset = list_offset + part_index * HEADER_SIZE;
        let part_bytes = program_bytes.get(part_offset..part_offset + HEADER_SIZE)?;
        let part_kind = read_number(part_offset, 4)?;
        let part_flags = read_number(part_offset + 4, 4)?;
        let file_offset = read_number(part_offset + 8, 8)?;
        let part_address = read_number(part_offset + 16, 8)?;
        let file_size = read_number(part_offset + 32, 8)?;
        let memory_size = read_number(part_offset + 40, 8)?;
        // `PT_LOAD`, with no `PF_W`.
        let is_split = part_kind == 1
            && part_flags & 2 == 0
            && file_size == memory_size
            && file_size > WINDOW_SIZE;
        if !is_split {
            new_parts.push((part_bytes.to_vec(), None));
            continue;
        }
        let mut done_size = 0;
        while done_size < file_size {
            let window_size = WINDOW_SIZE.min(file_size - done_size);
            let mut window_bytes = part_bytes.to_vec();
            for (field_offset, field_value) in [
                (16, part_address + done_size),
                (24, part_address + done_size),
                (32, window_size),
                (40, window_size),
            ] {
                window_bytes[field_offset..field_offset + 8]
                    .copy_from_slice(&field_value.to_le_bytes());
            }
            new_parts.push((window_bytes, Some((file_offset + done_size, window_size))));
            done_size += window_size;
        }
    }
    let mut split_bytes = program_bytes.to_vec();
    for (window_bytes, window_place) in new_parts.iter_mut().rev() {
        let Some((source_offset, window_size)) = *window_place else {
            continue;
        };
        split_bytes.resize(split_bytes.len().next_multiple_of(PAGE_SIZE), 0);
        let copy_offset = split_bytes.len() as u64;
        let source_end = usize::try_from(source_offset + window_size).ok()?;
        split_bytes.extend_from_slice(program_bytes.get(source_offset as usize..source_end)?);
        window_bytes[8..16].copy_from_slice(&copy_offset.to_le_bytes());
    }
    let new_offset = split_bytes.len() as u64;
    let new_count = u16::try_from(new_parts.len()).ok()?;
    for (window_bytes, _) in &new_parts {
        split_bytes.extend_from_slice(window_bytes);
    }
    split_bytes[32..40].copy_from_slice(&new_offset.to_le_bytes());
    split_bytes[56..58].copy_from_slice(&new_count.to_le_bytes());
    Some(split_bytes)
}

/// How much a copy of `program_path` holds when each part of it is loaded
/// as mappings of 64 KiB ([`split_program_parts`]), and how many of them
/// have pages in memory: for a memory limit that is not met only where
/// the kernel puts in memory more of a mapping than what is around the
/// pages a program reads.
fn describe_split_copy(
    program_path: &Path,
    argument_items: &[&str],
    working_folder: &Path,
) -> String {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let program_bytes = std::fs::read(program_path).expect("the program");
    let Some(split_bytes) = split_program_parts(&program_bytes) else {
        return "    its parts cannot be split\n".to_string();
    };
    let copy_path = working_folder.join(format!("memory-copy-{}", std::process::id()));
    let _ = std::fs::remove_file(&copy_path);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(&copy_path)
        .and_then(|mut copy_file| copy_file.write_all(&split_bytes))
        .expect("writes the copy");
    let place_measure = trace_one_run(&copy_path, argument_items, working_folder, true);
    let _ = std::fs::remove_file(&copy_path);
    let mut total_items = Vec::new();
    let mut window_count = 0;
    let mut used_count = 0;
    let mut picture_text = String::new();
    // The pages before its first instruction come after those at its end.
    let end_text = place_measure
        .memory_places
        .split("before its first instruction:")
        .next()
        .unwrap_or_default();
    for place_line in end_text.lines().map(str::trim) {
        if ["VmHWM:", "RssAnon:", "RssFile:", "pages asked for:"]
            .iter()
            .any(|field_name| place_line.starts_with(field_name))
        {
            total_items.push(place_line);
        }
        if let Some((_, window_text)) = place_line.split_once(", 64 KiB a character: ") {
            window_count += window_text.len();
            picture_text.push_str(window_text);
            used_count += window_text
                .matches(|window_mark| window_mark != '.')
                .count();
        }
    }
    format!(
        "    loaded as mappings of 64 KiB: {}; {used_count} of its {window_count} mappings have pages in memory: {picture_text}\n",
        total_items.join(", ")
    )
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
                    describe_split_copy(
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
}

/// A compiled program whose parts are loaded as mappings of 64 KiB runs
/// as the program does, and the report says how much it holds.
#[test]
fn split_parts_of_a_program() {
    let work_folder = std::env::temp_dir().join(format!("nphp-split-parts-{}", std::process::id()));
    std::fs::create_dir_all(&work_folder).expect("the folder");
    let script_path = work_folder.join("split.php");
    std::fs::write(&script_path, "<?php eval('echo 6 * 7;'); echo \"\\n\";\n").expect("the script");
    let program_path = work_folder.join("split");
    let compile_status = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["compile", "-n"])
        .arg(&script_path)
        .arg("-o")
        .arg(&program_path)
        .status()
        .expect("nphp compiles");
    assert!(compile_status.success());
    let program_bytes = std::fs::read(&program_path).expect("the program");
    let split_bytes = split_program_parts(&program_bytes).expect("a program of 64 bits");
    assert!(split_bytes.len() > program_bytes.len());
    assert_eq!(split_bytes[64..program_bytes.len()], program_bytes[64..]);
    let plain_measure = trace_one_run(&program_path, &[], &work_folder, true);
    assert_eq!(plain_measure.run_output, b"42\n");
    assert!(
        plain_measure
            .memory_places
            .contains("before its first instruction:"),
        "{}",
        plain_measure.memory_places
    );
    let split_text = describe_split_copy(&program_path, &[], &work_folder);
    println!("{}{split_text}", plain_measure.memory_places);
    assert!(
        split_text.contains("loaded as mappings of 64 KiB: VmHWM:"),
        "{split_text}"
    );
    assert!(!split_text.contains(" 0 of its "), "{split_text}");
    assert!(split_program_parts(b"no program").is_none());
    let _ = std::fs::remove_dir_all(&work_folder);
}
