//! Line differences for «اقترح تحسينًا» (proposal §3.1 and §3.6): the
//! number of lines a proposal adds and removes, and the unified diff the
//! preview shows. Lines are compared byte for byte, line ending included;
//! nothing is normalized. The diff is the shortest edit script (Myers),
//! searched up to [`MAX_DIFFERENCES`] added plus removed lines; past that
//! there is no diff, and the caller says so instead of cutting it short.

/// The most added plus removed lines a diff is computed for. Far above the
/// owner's limit for one proposal ([`super::MAX_CHANGED_LINES`]), so every
/// proposal within it has its diff (recommendation of the implementer,
/// waiting for the owner).
pub const MAX_DIFFERENCES: usize = 1024;

/// Lines of context around each change in [`unified`].
pub const CONTEXT_LINES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Removed,
    Added,
}

/// `text` as lines, each with its line ending (the last may have none).
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The shortest edit script from `a` to `b`, or `None` when it needs more
/// than `limit` added plus removed lines.
fn script(a: &[&str], b: &[&str], limit: usize) -> Option<Vec<Op>> {
    // The common start and end cost nothing and are most of a proposal.
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (middle_a, middle_b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut ops = vec![Op::Same; prefix];
    ops.extend(myers(middle_a, middle_b, limit)?);
    ops.extend(std::iter::repeat_n(Op::Same, suffix));
    Some(ops)
}

/// Myers' O((N+M)D) search with the frontier of every step kept, then the
/// path traced back from the end.
fn myers(a: &[&str], b: &[&str], limit: usize) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let most = (n + m) as usize;
    if most == 0 {
        return Some(Vec::new());
    }
    let bound = most.min(limit);
    let offset = bound as isize + 1;
    let width = 2 * bound + 3;
    let mut frontier = vec![0_isize; width];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'search: for d in 0..=bound as isize {
        // Only the diagonals step `d` reads: -d-1 to d+1.
        trace.push(frontier[(offset - d - 1) as usize..=(offset + d + 1) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x = if k == -d || (k != d && frontier[index - 1] < frontier[index + 1]) {
                frontier[index + 1]
            } else {
                frontier[index - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            frontier[index] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'search;
            }
            k += 2;
        }
    }
    let total = found?;
    // Trace back: `trace[d]` is the frontier before step `d` was taken,
    // from diagonal -d-1.
    let mut ops = Vec::with_capacity(most);
    let (mut x, mut y) = (n, m);
    for d in (1..=total).rev() {
        let previous = &trace[d as usize];
        let at = |k: isize| previous[(k + d + 1) as usize];
        let k = x - y;
        let down = k == -d || (k != d && at(k - 1) < at(k + 1));
        let previous_k = if down { k + 1 } else { k - 1 };
        let previous_x = at(previous_k);
        let previous_y = previous_x - previous_k;
        while x > previous_x && y > previous_y {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        ops.push(if down { Op::Added } else { Op::Removed });
        (x, y) = (previous_x, previous_y);
    }
    while x > 0 && y > 0 {
        ops.push(Op::Same);
        x -= 1;
        y -= 1;
    }
    ops.reverse();
    Some(ops)
}

/// Lines added plus lines removed from `before` to `after`, or `None` when
/// that is more than [`MAX_DIFFERENCES`].
pub fn changed_lines(before: &str, after: &str) -> Option<usize> {
    let ops = script(&lines(before), &lines(after), MAX_DIFFERENCES)?;
    Some(ops.iter().filter(|op| **op != Op::Same).count())
}

/// The unified diff from `before` to `after` for the file `path`, with
/// [`CONTEXT_LINES`] lines of context: empty when they are the same, `None`
/// when the change is more than [`MAX_DIFFERENCES`] lines. A last line
/// without a line ending is marked `\ No newline at end of file`, as in
/// the source update preview.
pub fn unified(before: &str, after: &str, path: &str) -> Option<String> {
    let (a, b) = (lines(before), lines(after));
    let ops = script(&a, &b, MAX_DIFFERENCES)?;
    if ops.iter().all(|op| *op == Op::Same) {
        return Some(String::new());
    }
    // Positions in `a` and `b` before each op.
    let mut positions = Vec::with_capacity(ops.len());
    let (mut i, mut j) = (0, 0);
    for op in &ops {
        positions.push((i, j));
        match op {
            Op::Same => (i, j) = (i + 1, j + 1),
            Op::Removed => i += 1,
            Op::Added => j += 1,
        }
    }
    // Hunks: runs of changes with their context, merged when the context
    // of two runs meets.
    let changes: Vec<usize> = (0..ops.len()).filter(|&n| ops[n] != Op::Same).collect();
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for &n in &changes {
        let start = n.saturating_sub(CONTEXT_LINES);
        let end = (n + CONTEXT_LINES + 1).min(ops.len());
        match hunks.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => hunks.push((start, end)),
        }
    }
    let mut out = format!("--- a/{path}\n+++ b/{path}\n");
    for (start, end) in hunks {
        let (a_start, b_start) = positions[start];
        let a_len = ops[start..end]
            .iter()
            .filter(|op| **op != Op::Added)
            .count();
        let b_len = ops[start..end]
            .iter()
            .filter(|op| **op != Op::Removed)
            .count();
        let first = |at: usize, len: usize| if len == 0 { at } else { at + 1 };
        out.push_str(&format!(
            "@@ -{},{a_len} +{},{b_len} @@\n",
            first(a_start, a_len),
            first(b_start, b_len)
        ));
        for n in start..end {
            let (i, j) = positions[n];
            let (mark, line) = match ops[n] {
                Op::Same => (' ', a[i]),
                Op::Removed => ('-', a[i]),
                Op::Added => ('+', b[j]),
            };
            out.push(mark);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_added_and_removed_lines_only() {
        assert_eq!(changed_lines("a\nb\nc\n", "a\nb\nc\n"), Some(0));
        assert_eq!(changed_lines("a\nb\nc\n", "a\nB\nc\n"), Some(2));
        assert_eq!(changed_lines("a\nb\nc\n", "a\nc\n"), Some(1));
        assert_eq!(changed_lines("a\nc\n", "a\nb\nc\n"), Some(1));
        assert_eq!(changed_lines("", "x\n"), Some(1));
        // A changed line ending is a changed line.
        assert_eq!(changed_lines("a\nb", "a\nb\n"), Some(2));
        // Two edits far apart count their own lines, not what lies between.
        let before = (0..200).map(|n| format!("line {n}\n")).collect::<String>();
        let after = before
            .replace("line 10\n", "line ten\n")
            .replace("line 150\n", "line 150\nnew\n");
        assert_eq!(changed_lines(&before, &after), Some(3));
    }

    #[test]
    fn past_the_limit_there_is_no_count_and_no_diff() {
        let before = (0..=MAX_DIFFERENCES)
            .map(|n| format!("{n}\n"))
            .collect::<String>();
        assert_eq!(changed_lines(&before, ""), None);
        assert_eq!(unified(&before, "", "SKILL.md"), None);
        let within = (0..MAX_DIFFERENCES)
            .map(|n| format!("{n}\n"))
            .collect::<String>();
        assert_eq!(changed_lines(&within, ""), Some(MAX_DIFFERENCES));
    }

    #[test]
    fn the_unified_diff_has_context_and_merged_hunks() {
        let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n";
        let after = before.replace("\n2\n", "\ntwo\n").replace("\n14\n", "\n");
        assert_eq!(
            unified(before, &after, "SKILL.md").unwrap(),
            "--- a/SKILL.md\n+++ b/SKILL.md\n@@ -1,5 +1,5 @@\n 1\n-2\n+two\n 3\n 4\n 5\n@@ -11,6 +11,5 @@\n 11\n 12\n 13\n-14\n 15\n 16\n"
        );
        let near = before
            .replace("\n2\n", "\ntwo\n")
            .replace("\n7\n", "\nseven\n");
        let diff = unified(before, &near, "SKILL.md").unwrap();
        assert_eq!(diff.matches("@@ -").count(), 1, "{diff}");
        assert_eq!(unified(before, before, "SKILL.md").unwrap(), "");
        assert_eq!(
            unified("a\nb", "a\nc", "SKILL.md").unwrap(),
            "--- a/SKILL.md\n+++ b/SKILL.md\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        );
        assert_eq!(
            unified("", "x\n", "SKILL.md").unwrap(),
            "--- a/SKILL.md\n+++ b/SKILL.md\n@@ -0,0 +1,1 @@\n+x\n"
        );
    }
}
