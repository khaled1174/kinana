//! Every process on this computer, in one snapshot: what the runner needs to
//! find and stop the processes an agent detached. On macOS it is one
//! `sysctl(KERN_PROC_ALL)`, the call `ps` itself makes; the runner takes a
//! snapshot every 20 ms, and starting `ps` each time cost about 0.4 of a core.
//! Elsewhere, and when the kernel's answer is not the expected one, `ps`.
//! The first table of this program is also compared with `ps`, so a system
//! that lays its records out differently keeps using `ps`.
use std::process::{Command, Stdio};

/// Tells a process from a later one that reused its PID ([`Started::matches`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Started {
    /// Seconds and microseconds, from the kernel.
    #[cfg(target_os = "macos")]
    Kernel(i64, i32),
    /// The text of `ps -o lstart=`, in whole seconds.
    Listed(String),
}

impl Started {
    /// Whether both are the start of one process. Between the two forms, which
    /// meet only when one read of the table fell back to `ps`, the whole
    /// second decides, as it does between two listings.
    pub(super) fn matches(&self, other: &Self) -> bool {
        #[cfg(target_os = "macos")]
        if let (Self::Kernel(seconds, _), Self::Listed(text))
        | (Self::Listed(text), Self::Kernel(seconds, _)) = (self, other)
        {
            return listed_seconds(text) == Some(*seconds);
        }
        self == other
    }
}

/// `Wed Dec 30 08:04:44 2026`, in UTC, as seconds since 1970.
#[cfg(target_os = "macos")]
fn listed_seconds(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, month, day, time, year] = parts[..] else {
        return None;
    };
    let month = MONTHS.iter().position(|name| *name == month)? as i64;
    let (day, year): (i64, i64) = (day.parse().ok()?, year.parse().ok()?);
    if !(1..=31).contains(&day) || !(1970..10_000).contains(&year) {
        return None;
    }
    let mut seconds = 0;
    let mut fields = 0;
    for field in time.split(':') {
        seconds = seconds * 60 + field.parse::<u8>().ok().map(i64::from)?;
        fields += 1;
    }
    // Days before the month, counting years from March so that a leap day is
    // the last one of its year.
    let (years, months) = if month < 2 {
        (year - 1, month + 10)
    } else {
        (year, month - 2)
    };
    let days = years * 365 + years / 4 - years / 100 + years / 400 + (months * 153 + 2) / 5 + day
        - 719_469;
    (fields == 3).then_some(days * 86_400 + seconds)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Process {
    pub pid: u32,
    pub parent: u32,
    pub started: Started,
}

/// Every process now, zombies included; empty when it cannot be read.
/// `expected` is a process that cannot be missing (a child not waited for): a
/// table without it is not complete.
pub(super) fn snapshot(expected: Option<u32>) -> Vec<Process> {
    #[cfg(target_os = "macos")]
    if let Some(table) = kernel::table(expected) {
        static CONFIRMED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if CONFIRMED.get().is_some() {
            return table;
        }
        let listed = listed();
        // Where `ps` cannot run (it is setuid; a sandbox refuses it), the
        // table that passed its own checks is all there is.
        if listed.is_empty() {
            return table;
        }
        if !confirmed(&table, &listed) {
            return listed;
        }
        let _ = CONFIRMED.set(());
        return table;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = expected;
    listed()
}

/// Whether `ps` shows this process as `table` does, and gives every other
/// process in both the same start time.
#[cfg(target_os = "macos")]
fn confirmed(table: &[Process], listed: &[Process]) -> bool {
    let own = std::process::id();
    let rows: std::collections::HashMap<u32, &Process> =
        listed.iter().map(|row| (row.pid, row)).collect();
    let same = |process: &Process| {
        rows.get(&process.pid).is_none_or(|row| {
            row.started.matches(&process.started)
                && (process.pid != own || row.parent == process.parent)
        })
    };
    rows.contains_key(&own) && table.iter().all(same)
}

fn listed() -> Vec<Process> {
    #[cfg(test)]
    tests::PS_STARTED.with(|count| count.set(count.get() + 1));
    let mut command = Command::new("/bin/ps");
    command
        .args(["-A", "-o", "pid=,ppid=,lstart="])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Comparable with the kernel's times ([`Started::matches`]).
    #[cfg(target_os = "macos")]
    command.env("TZ", "UTC0");
    // An agent started at the same moment must not inherit this pipe.
    let child = crate::sources::spawn(&mut command);
    let Ok(output) = child.and_then(|child| child.wait_with_output()) else {
        return Vec::new();
    };
    parse_listing(&String::from_utf8_lossy(&output.stdout))
}

fn parse_listing(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some(Process {
                pid: parts.next()?.parse().ok()?,
                parent: parts.next()?.parse().ok()?,
                started: Started::Listed(parts.collect::<Vec<_>>().join(" ")),
            })
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod kernel {
    use super::{Process, Started};
    use std::io;

    /// `struct kinfo_proc` (sys/sysctl.h), the same on both 64-bit
    /// architectures, and the fields read from it.
    pub(super) const RECORD: usize = 648;
    pub(super) const START_SECONDS: usize = 0;
    pub(super) const START_MICROSECONDS: usize = 8;
    pub(super) const PID: usize = 40;
    pub(super) const PARENT: usize = 560;

    pub(super) const ENOMEM: i32 = 12;
    /// Far above the most processes macOS allows.
    pub(super) const LARGEST: usize = 100_000 * RECORD;

    pub(super) fn table(expected: Option<u32>) -> Option<Vec<Process>> {
        // This process's parent may exit during the read, so the parent on
        // either side of it is accepted.
        let before = std::os::unix::process::parent_id();
        let table = parse(&read(process_list)?)?;
        let parents = [before, std::os::unix::process::parent_id()];
        complete(&table, std::process::id(), parents, expected).then_some(table)
    }

    /// Whether the processes that must be there are where the kernel should
    /// have put them: this one, the first one (whose parent is the kernel) and
    /// `expected`. It shows that nothing is cut off and that the record layout
    /// is the expected one.
    pub(super) fn complete(
        table: &[Process],
        own: u32,
        parents: [u32; 2],
        expected: Option<u32>,
    ) -> bool {
        let has = |pid: u32, parents: &[u32]| {
            let mut rows = table.iter().filter(|process| process.pid == pid);
            rows.next()
                .is_some_and(|process| parents.is_empty() || parents.contains(&process.parent))
                && rows.next().is_none()
        };
        has(own, &parents) && has(1, &[0]) && expected.is_none_or(|pid| has(pid, &[]))
    }

    /// The raw table. `call` fills a buffer and returns the bytes written, or
    /// for an empty buffer the bytes needed; the table may grow in between. A
    /// full buffer may hold a table cut short, so it is read again.
    pub(super) fn read(mut call: impl FnMut(&mut [u8]) -> io::Result<usize>) -> Option<Vec<u8>> {
        let mut spare = 64 * RECORD;
        for _ in 0..5 {
            let size = call(&mut []).ok()?.checked_add(spare)?;
            if size > LARGEST {
                return None;
            }
            let mut buffer = vec![0; size];
            match call(&mut buffer) {
                Ok(length) if length < size => {
                    buffer.truncate(length);
                    return Some(buffer);
                }
                Ok(length) if length == size => spare *= 4,
                Err(error) if error.raw_os_error() == Some(ENOMEM) => spare *= 4,
                _ => return None,
            }
        }
        None
    }

    /// `None` when any record is not what the layout says it should be.
    pub(super) fn parse(bytes: &[u8]) -> Option<Vec<Process>> {
        let (records, []) = bytes.as_chunks::<RECORD>() else {
            return None;
        };
        let mut table = Vec::with_capacity(records.len());
        for record in records {
            let int =
                |at: usize| Some(i32::from_ne_bytes(record.get(at..at + 4)?.try_into().ok()?));
            let seconds = i64::from_ne_bytes(
                record
                    .get(START_SECONDS..START_SECONDS + 8)?
                    .try_into()
                    .ok()?,
            );
            let microseconds = int(START_MICROSECONDS)?;
            let pid = u32::try_from(int(PID)?).ok()?;
            let parent = u32::try_from(int(PARENT)?).ok()?;
            if !(0..1_000_000).contains(&microseconds) {
                return None;
            }
            // The kernel's own entry, which `ps` leaves out too: to `kill`,
            // 0 means the caller's process group.
            if pid != 0 {
                table.push(Process {
                    pid,
                    parent,
                    started: Started::Kernel(seconds, microseconds),
                });
            }
        }
        Some(table)
    }

    fn process_list(buffer: &mut [u8]) -> io::Result<usize> {
        unsafe extern "C" {
            fn sysctl(
                name: *mut i32,
                name_length: u32,
                old: *mut u8,
                old_length: *mut usize,
                new: *const u8,
                new_length: usize,
            ) -> i32;
        }
        // CTL_KERN, KERN_PROC, KERN_PROC_ALL
        let mut name = [1, 14, 0];
        let mut length = buffer.len();
        let old = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr()
        };
        // SAFETY: `name` holds three integers; the kernel writes at most
        // `length` bytes to `old`, which is null or a buffer of that size,
        // and keeps no pointer. Nothing is set (`new` is null).
        let result = unsafe { sysctl(name.as_mut_ptr(), 3, old, &mut length, std::ptr::null(), 0) };
        if result == 0 {
            Ok(length)
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    thread_local! {
        /// How many times this thread started `ps`.
        pub(in crate::agent_runner) static PS_STARTED: std::cell::Cell<usize> =
            const { std::cell::Cell::new(0) };
    }

    #[test]
    fn a_listing_is_read_by_columns_and_broken_lines_are_skipped() {
        let table = parse_listing(
            "  7     1 Wed Dec  3 08:04:44 2026    \n\nx 1 Wed\n 8\n   9 7 Wed Dec 30 08:04:44 2026\n",
        );
        let row = |pid, parent, text: &str| Process {
            pid,
            parent,
            started: Started::Listed(text.into()),
        };
        assert_eq!(
            table,
            [
                row(7, 1, "Wed Dec 3 08:04:44 2026"),
                row(9, 7, "Wed Dec 30 08:04:44 2026")
            ]
        );
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::super::kernel::*;
        use super::*;
        use std::io;

        #[test]
        fn a_listed_time_is_the_same_second_as_the_kernel_one() {
            for (text, seconds) in [
                ("Thu Jan 1 00:00:00 1970", 0),
                ("Tue Feb 29 23:59:59 2000", 951_868_799),
                ("Wed Mar 1 00:00:00 2000", 951_868_800),
                ("Wed Dec 30 08:04:44 2026", 1_798_617_884),
                ("Mon Mar 1 00:00:00 2100", 4_107_542_400),
            ] {
                let listed = Started::Listed(text.into());
                assert_eq!(listed_seconds(text), Some(seconds), "{text}");
                for microseconds in [0, 999_999] {
                    assert!(listed.matches(&Started::Kernel(seconds, microseconds)));
                    assert!(Started::Kernel(seconds, microseconds).matches(&listed));
                    assert!(!listed.matches(&Started::Kernel(seconds + 1, microseconds)));
                }
            }
            for text in ["", "-", "Wed Dec 30 08:04 2026", "Wed Foo 30 08:04:44 2026"] {
                assert_eq!(listed_seconds(text), None, "{text}");
            }
            // Between two kernel times the microseconds count.
            assert!(!Started::Kernel(5, 1).matches(&Started::Kernel(5, 2)));
        }

        /// The same processes, parents and start times as `ps`. Processes come
        /// and go meanwhile, so `ps` runs between two reads: what is in both
        /// must be in `ps`, and what `ps` shows must be in either, unless it
        /// started after the first.
        fn compare_with_ps(expected: u32) {
            let taken = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            let before = kernel::table(Some(expected)).expect("the first table");
            let ps = listed();
            let after = kernel::table(Some(expected)).expect("the second table");
            for table in [&before, &after, &ps] {
                assert!(table.iter().any(|process| process.pid == expected));
                assert!(table.iter().all(|process| process.pid != 0));
            }
            assert!(confirmed(&before, &ps));

            let mut compared = 0;
            for process in before.iter().filter(|process| after.contains(process)) {
                let row = ps.iter().find(|row| row.pid == process.pid);
                let row = row.unwrap_or_else(|| panic!("ps lacks {process:?}"));
                assert_eq!(row.parent, process.parent, "{process:?}");
                assert!(row.started.matches(&process.started), "{row:?} {process:?}");
                compared += 1;
            }
            assert!(compared > 10, "only {compared} processes compared");
            for row in &ps {
                let known = before
                    .iter()
                    .chain(&after)
                    .any(|process| process.pid == row.pid && process.started.matches(&row.started));
                let Started::Listed(text) = &row.started else {
                    panic!("not a listing: {row:?}");
                };
                // The kernel notes the start about a millisecond before it
                // lists the process, perhaps in the second before.
                assert!(
                    known || listed_seconds(text).is_some_and(|second| second + 1 >= taken),
                    "the kernel table lacks {row:?}"
                );
            }
        }

        #[test]
        fn the_kernel_table_is_the_one_ps_prints() {
            let mut zombie = Command::new("/usr/bin/true").spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
            compare_with_ps(zombie.id());
            zombie.wait().unwrap();
        }

        /// The same while hundreds of processes start and end: children that
        /// exit at once, zombies collected late and orphans.
        #[test]
        fn the_kernel_table_is_the_one_ps_prints_while_processes_come_and_go() {
            let mut busy = Command::new("/usr/bin/perl")
                .args([
                    "-MPOSIX=:sys_wait_h",
                    "-e",
                    r#"$| = 1; print "x"; my $end = time + 60;
                    while (time < $end && getppid() != 1) {
                        for (1..20) {
                            my $child = fork; last if !defined $child;
                            if (!$child) { if ($_ % 4 == 0 && !fork) { select undef, undef, undef, 0.01; } POSIX::_exit(0); }
                        }
                        select undef, undef, undef, 0.005;
                        1 while waitpid(-1, WNOHANG) > 0;
                    }"#,
                ])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut started = [0];
            io::Read::read_exact(busy.stdout.as_mut().unwrap(), &mut started).unwrap();
            let result = std::panic::catch_unwind(|| {
                for _ in 0..10 {
                    compare_with_ps(busy.id());
                }
            });
            busy.kill().unwrap();
            busy.wait().unwrap();
            result.unwrap();
        }

        fn process(pid: u32, parent: u32, started: Started) -> Process {
            Process {
                pid,
                parent,
                started,
            }
        }

        #[test]
        fn a_table_without_a_process_that_must_be_there_is_refused() {
            let at = Started::Kernel(5, 0);
            let row = |pid, parent| process(pid, parent, at.clone());
            let table = [row(1, 0), row(7, 3), row(9, 7)];
            assert!(complete(&table, 7, [3, 1], Some(9)));
            assert!(complete(&table, 7, [2, 3], None));
            assert!(!complete(&table, 7, [3, 1], Some(10)), "the agent");
            assert!(!complete(&table, 7, [4, 1], None), "another parent");
            assert!(!complete(&table[1..], 7, [3, 1], None), "no first process");
            assert!(!complete(&table[..1], 7, [3, 1], None), "not this one");
            let twice = [table.as_slice(), &[row(7, 3)]].concat();
            assert!(!complete(&twice, 7, [3, 1], None), "listed twice");
        }

        #[test]
        fn a_table_that_ps_contradicts_is_not_confirmed() {
            let own = std::process::id();
            let text = |text: &str| Started::Listed(text.into());
            let ps = [
                process(own, 3, text("Thu Jan 1 00:00:05 1970")),
                process(own + 1, own, text("Thu Jan 1 00:00:06 1970")),
            ];
            let table = |parent, first, second| {
                [
                    process(own, parent, Started::Kernel(first, 7)),
                    process(own + 1, 1, Started::Kernel(second, 7)),
                    process(own + 2, 1, Started::Kernel(1, 7)),
                ]
            };
            assert!(confirmed(&table(3, 5, 6), &ps));
            assert!(!confirmed(&table(4, 5, 6), &ps), "own parent");
            assert!(!confirmed(&table(3, 6, 6), &ps), "own start");
            assert!(!confirmed(&table(3, 5, 7), &ps), "another start");
            assert!(!confirmed(&table(3, 5, 6), &ps[1..]), "not in ps");
        }

        fn record(pid: i32, parent: i32, seconds: i64, microseconds: i32) -> Vec<u8> {
            let mut record = vec![0xAA; RECORD];
            for (at, value) in [
                (PID, pid),
                (PARENT, parent),
                (START_MICROSECONDS, microseconds),
            ] {
                record[at..at + 4].copy_from_slice(&value.to_ne_bytes());
            }
            record[START_SECONDS..START_SECONDS + 8].copy_from_slice(&seconds.to_ne_bytes());
            record
        }

        #[test]
        fn a_table_with_an_unexpected_layout_is_refused_whole() {
            let good = [record(0, 0, 5, 0), record(7, 1, 5, 999_999)].concat();
            assert_eq!(
                parse(&good).unwrap(),
                [Process {
                    pid: 7,
                    parent: 1,
                    started: Started::Kernel(5, 999_999)
                }]
            );
            assert_eq!(parse(&good[..good.len() - 1]), None);
            for bad in [
                record(-1, 1, 5, 0),
                record(8, -1, 5, 0),
                record(8, 1, 5, -1),
                record(8, 1, 5, 1_000_000),
            ] {
                assert_eq!(parse(&[good.clone(), bad].concat()), None);
            }
        }

        #[test]
        fn a_growing_table_is_read_again_and_a_wrong_length_is_refused() {
            let no_memory = || Err(io::Error::from_raw_os_error(ENOMEM));
            // Grows by 300 records after each size query: the third try fits.
            let (mut records, mut sizes) = (100, vec![]);
            let bytes = read(|buffer| {
                if buffer.is_empty() {
                    let needed = records * RECORD;
                    records += 300;
                    return Ok(needed);
                }
                sizes.push(buffer.len() / RECORD);
                if buffer.len() < records * RECORD {
                    return no_memory();
                }
                buffer[..records * RECORD].fill(1);
                Ok(records * RECORD)
            });
            assert_eq!(bytes, Some(vec![1; 1000 * RECORD]));
            assert_eq!(sizes, [164, 656, 1724]);

            // Never fits: gives up after a few tries.
            let mut calls = 0;
            let bytes = read(|buffer| {
                calls += 1;
                if buffer.is_empty() {
                    Ok(RECORD)
                } else {
                    no_memory()
                }
            });
            assert_eq!((bytes, calls), (None, 10));

            // Exactly full: perhaps cut short, so read again with more room.
            let mut sizes = vec![];
            let bytes = read(|buffer| {
                if !buffer.is_empty() {
                    sizes.push(buffer.len() / RECORD);
                }
                Ok(buffer.len().clamp(RECORD, 65 * RECORD))
            });
            assert_eq!(bytes.map(|bytes| bytes.len()), Some(65 * RECORD));
            assert_eq!(sizes, [65, 257]);

            // A length past the buffer, an absurd size and any other error.
            assert_eq!(read(|buffer| Ok(buffer.len() + RECORD)), None);
            assert_eq!(read(|_| Ok(LARGEST)), None);
            assert_eq!(read(|_| Ok(usize::MAX)), None);
            assert_eq!(read(|_| Err(io::Error::from_raw_os_error(1))), None);
        }
    }
}
