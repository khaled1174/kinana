//! Every process on this computer, in one snapshot: what the runner needs to
//! find and stop the processes an agent detached. On macOS it is one
//! `sysctl(KERN_PROC_ALL)`, the call `ps` itself makes; the runner takes a
//! snapshot every 20 ms, and starting `ps` each time cost about 0.4 of a core.
//! Elsewhere, and when the kernel's answer is not the expected one, `ps`.
use std::process::{Command, Stdio};

/// Tells a process from a later one that reused its PID. The two forms never
/// compare equal, so a process known by one is not stopped on the other's word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Started {
    /// Seconds and microseconds, from the kernel.
    #[cfg(target_os = "macos")]
    Kernel(i64, i32),
    /// The text of `ps -o lstart=`, in whole seconds.
    Listed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Process {
    pub pid: u32,
    pub parent: u32,
    pub started: Started,
}

/// Every process now, zombies included; empty when it cannot be read.
pub(super) fn snapshot() -> Vec<Process> {
    #[cfg(target_os = "macos")]
    if let Some(table) = kernel::table() {
        return table;
    }
    listed()
}

fn listed() -> Vec<Process> {
    #[cfg(test)]
    tests::PS_STARTED.with(|count| count.set(count.get() + 1));
    let Ok(output) = Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid=,lstart="])
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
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

    pub(super) fn table() -> Option<Vec<Process>> {
        // This process, where the kernel should have put it: proof that the
        // record layout is the expected one. Its parent may exit meanwhile,
        // so the parent on either side of the read is accepted.
        let before = std::os::unix::process::parent_id();
        let table = parse(&read(process_list)?)?;
        let parents = [before, std::os::unix::process::parent_id()];
        let own = std::process::id();
        table
            .iter()
            .any(|process| process.pid == own && parents.contains(&process.parent))
            .then_some(table)
    }

    /// The raw table. `call` fills a buffer and returns the bytes written, or
    /// for an empty buffer the bytes needed; the table may grow in between.
    pub(super) fn read(mut call: impl FnMut(&mut [u8]) -> io::Result<usize>) -> Option<Vec<u8>> {
        let mut spare = 64 * RECORD;
        for _ in 0..5 {
            let size = call(&mut []).ok()?.checked_add(spare)?;
            if size > LARGEST {
                return None;
            }
            let mut buffer = vec![0; size];
            match call(&mut buffer) {
                Ok(length) if length <= size => {
                    buffer.truncate(length);
                    return Some(buffer);
                }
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

        /// `lstart` as `ps` prints it in UTC, spaces collapsed.
        fn lstart(started: &Started) -> String {
            let Started::Kernel(seconds, _) = started else {
                panic!("not from the kernel: {started:?}");
            };
            let days = seconds.div_euclid(86_400);
            let (mut year, mut left) = (1970, days);
            let leap = |year: i64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            while left >= 365 + i64::from(leap(year)) {
                left -= 365 + i64::from(leap(year));
                year += 1;
            }
            let lengths = [
                31,
                28 + i64::from(leap(year)),
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            let mut month = 0;
            while left >= lengths[month] {
                left -= lengths[month];
                month += 1;
            }
            let second = seconds.rem_euclid(86_400);
            format!(
                "{} {} {} {:02}:{:02}:{:02} {year}",
                ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize],
                [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec"
                ][month],
                left + 1,
                second / 3600,
                second / 60 % 60,
                second % 60
            )
        }

        /// The same processes, parents and start times as `ps`. Processes come
        /// and go meanwhile, so `ps` runs between two snapshots: what is in
        /// both must be in `ps`, and what `ps` shows must be in either, unless
        /// it started after the first.
        #[test]
        fn the_kernel_table_is_the_one_ps_prints() {
            let mut zombie = Command::new("/usr/bin/true").spawn().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
            let taken = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            let before = table().expect("the first snapshot");
            let output = Command::new("/bin/ps")
                .args(["-A", "-o", "pid=,ppid=,lstart="])
                .env_clear()
                .env("TZ", "UTC0")
                .output()
                .unwrap();
            let after = table().expect("the second snapshot");
            let ps = parse_listing(&String::from_utf8_lossy(&output.stdout));
            for table in [&before, &after, &ps] {
                assert!(table.iter().any(|process| process.pid == zombie.id()));
                assert!(table.iter().all(|process| process.pid != 0));
            }
            zombie.wait().unwrap();

            let mut compared = 0;
            for process in before.iter().filter(|process| after.contains(process)) {
                let row = ps.iter().find(|row| row.pid == process.pid);
                let row = row.unwrap_or_else(|| panic!("ps lacks {process:?}"));
                assert_eq!(row.parent, process.parent, "{process:?}");
                assert_eq!(row.started, Started::Listed(lstart(&process.started)));
                compared += 1;
            }
            assert!(compared > 10, "only {compared} processes compared");
            for row in &ps {
                let known = before.iter().chain(&after).any(|process| {
                    process.pid == row.pid
                        && row.started == Started::Listed(lstart(&process.started))
                });
                let started_since = (taken..taken + 60).any(|second| {
                    row.started == Started::Listed(lstart(&Started::Kernel(second, 0)))
                });
                assert!(known || started_since, "the kernel table lacks {row:?}");
            }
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

            // A length past the buffer, an absurd size and any other error.
            assert_eq!(read(|buffer| Ok(buffer.len() + RECORD)), None);
            assert_eq!(read(|_| Ok(LARGEST)), None);
            assert_eq!(read(|_| Ok(usize::MAX)), None);
            assert_eq!(read(|_| Err(io::Error::from_raw_os_error(1))), None);
        }
    }
}
