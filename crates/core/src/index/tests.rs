//! The row check of `check_connection` against the query it replaced.
use super::*;
use rusqlite::{StatementStatus, types::Value};

const COLUMNS: [&str; 7] = [
    "vault",
    "id",
    "name",
    "description",
    "role",
    "tags",
    "when_to_use",
];

/// The check as first written: for each skill, count its full-text rows.
/// Correct by reading, but one full-text scan per skill.
fn reference_query(version: i64) -> String {
    let new_column = if version == SCHEMA_VERSION {
        " AND f.when_to_use=s.when_to_use"
    } else {
        ""
    };
    format!(
        "SELECT (SELECT count(*) FROM skills) != (SELECT count(*) FROM skills_fts)
         OR EXISTS (SELECT 1 FROM skills AS s WHERE
             (SELECT count(*) FROM skills_fts AS f
              WHERE f.vault=s.vault AND f.id=s.id AND f.name=s.name
              AND f.description=s.description AND f.role=s.role AND f.tags=s.tags{new_column}) != 1)"
    )
}

fn columns(version: i64) -> &'static [&'static str] {
    &COLUMNS[..if version == SCHEMA_VERSION { 7 } else { 6 }]
}

/// The tables of either schema version; schema 1 lacks only `when_to_use`.
fn tables(version: i64) -> String {
    if version == SCHEMA_VERSION {
        return TABLES.into();
    }
    TABLES
        .replace("when_to_use TEXT NOT NULL DEFAULT '', ", "")
        .replace(",when_to_use", "")
}

fn index(version: i64, tables: &str) -> Connection {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(&format!(
            "PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {version}; {tables}"
        ))
        .unwrap();
    connection
}

fn insert(connection: &Connection, version: i64, table: &str, vault: &str, id: &str) {
    let columns = columns(version);
    let (fixed, values) = if table == "skills" {
        (
            ",category,audit_level,content_hash,added_at",
            ",'c','a','h','t'",
        )
    } else {
        ("", "")
    };
    let texts = columns[2..]
        .iter()
        .map(|column| format!(",'{column} of {id}'"))
        .collect::<String>();
    // A row that a unique key refuses is simply not added.
    let _ = connection.execute(
        &format!(
            "INSERT INTO {table} ({}{fixed}) VALUES (?1,?2{texts}{values})",
            columns.join(",")
        ),
        [vault, id],
    );
}

fn filled(version: i64, tables: &str, vaults: usize, skills: usize) -> Connection {
    let connection = index(version, tables);
    connection.execute_batch("BEGIN").unwrap();
    for vault in 0..vaults {
        for id in 0..skills {
            for table in ["skills", "skills_fts"] {
                let (vault, id) = (format!("/vault-{vault}"), format!("skill-{id}"));
                insert(&connection, version, table, &vault, &id);
            }
        }
    }
    connection.execute_batch("COMMIT").unwrap();
    connection
}

/// The verdict of both queries, which must agree, and of `check_connection`
/// wherever the schema checks before it pass.
fn inconsistent(connection: &Connection, version: i64, case: &str) -> bool {
    let verdict = |sql: &str| -> bool { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
    let expected = verdict(&reference_query(version));
    assert_eq!(verdict(&mismatch_query(version)), expected, "{case}");
    if check_schema(connection).is_ok() {
        match check_connection(connection) {
            Ok(found) => assert!(!expected && found == version, "{case}"),
            Err(error) => {
                assert!(expected, "{case}: {error}");
                assert_eq!(error.code, "INDEX_CORRUPT", "{case}");
                assert_eq!(
                    error.message, "Skill rows and full-text search rows do not match",
                    "{case}"
                );
            }
        }
    }
    expected
}

#[test]
fn named_index_damage_is_judged_as_before() {
    let cases: &[(&str, bool, &str)] = &[
        ("untouched", false, ""),
        (
            "both empty",
            false,
            "DELETE FROM skills; DELETE FROM skills_fts",
        ),
        (
            "full-text row missing",
            true,
            "DELETE FROM skills_fts WHERE rowid=2",
        ),
        (
            "skill row missing",
            true,
            "DELETE FROM skills WHERE rowid=2",
        ),
        (
            "one full-text row twice",
            true,
            "INSERT INTO skills_fts SELECT * FROM skills_fts WHERE rowid=2",
        ),
        (
            "a duplicate hides a missing row: the counts are equal",
            true,
            "DELETE FROM skills_fts WHERE rowid=1;
          INSERT INTO skills_fts SELECT * FROM skills_fts WHERE rowid=2",
        ),
        (
            "the same in another vault",
            true,
            "DELETE FROM skills_fts WHERE rowid=4;
          INSERT INTO skills_fts SELECT * FROM skills_fts WHERE rowid=5",
        ),
        (
            "a row moved to another vault",
            true,
            "UPDATE skills_fts SET vault='/z' WHERE rowid=1",
        ),
        (
            "two rows exchange their text",
            true,
            "UPDATE skills_fts SET name='name of skill-1' WHERE rowid=1;
          UPDATE skills_fts SET name='name of skill-0' WHERE rowid=2",
        ),
        (
            "letter case",
            true,
            "UPDATE skills_fts SET role=upper(role) WHERE rowid=1",
        ),
        (
            "trailing space",
            true,
            "UPDATE skills_fts SET role=role||' ' WHERE rowid=1",
        ),
        (
            "NULL is not empty",
            true,
            "UPDATE skills SET role='' WHERE rowid=1; UPDATE skills_fts SET role=NULL WHERE rowid=1",
        ),
        (
            "empty on both sides",
            false,
            "UPDATE skills SET role='' WHERE rowid=1; UPDATE skills_fts SET role='' WHERE rowid=1",
        ),
        (
            "a number is not its text",
            true,
            "UPDATE skills SET role='1' WHERE rowid=1; UPDATE skills_fts SET role=1 WHERE rowid=1",
        ),
        (
            "a numeric id is not its text",
            true,
            "UPDATE skills SET id='1' WHERE rowid=1; UPDATE skills_fts SET id=1 WHERE rowid=1",
        ),
        (
            "a blob is not its text",
            true,
            "UPDATE skills SET role='a' WHERE rowid=1; UPDATE skills_fts SET role=x'61' WHERE rowid=1",
        ),
        (
            "text after a NUL counts",
            true,
            "UPDATE skills SET role='a'||char(0)||'b' WHERE rowid=1;
          UPDATE skills_fts SET role='a'||char(0)||'c' WHERE rowid=1",
        ),
        (
            "the same text with a NUL",
            false,
            "UPDATE skills SET role='a'||char(0)||'b' WHERE rowid=1;
          UPDATE skills_fts SET role='a'||char(0)||'b' WHERE rowid=1",
        ),
    ];
    for version in [LEGACY_SCHEMA_VERSION, SCHEMA_VERSION] {
        for (case, expected, damage) in cases {
            let connection = filled(version, &tables(version), 2, 3);
            connection.execute_batch(damage).unwrap();
            let case = format!("schema {version}: {case}");
            assert_eq!(
                inconsistent(&connection, version, &case),
                *expected,
                "{case}"
            );
        }
    }
    let connection = filled(SCHEMA_VERSION, TABLES, 2, 3);
    connection
        .execute("UPDATE skills_fts SET when_to_use='' WHERE rowid=6", [])
        .unwrap();
    assert!(inconsistent(&connection, SCHEMA_VERSION, "when_to_use"));
}

/// Repeatable pseudo-random numbers (splitmix64).
struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

#[test]
fn random_index_damage_is_judged_as_before() {
    let text = |text: &str| Value::Text(text.into());
    let values = [
        Value::Null,
        text(""),
        text("a"),
        text("A"),
        text("a "),
        text("a\0b"),
        text("a\0c"),
        text("\u{e9}"),
        text("e\u{301}"),
        text("1"),
        text("1.0"),
        text("/vault-0"),
        text("skill-1"),
        Value::Integer(1),
        Value::Real(1.0),
        Value::Blob(vec![]),
        Value::Blob(b"a".to_vec()),
    ];
    // The layout check compares column names only, so a tampered file may
    // also declare `skills` without its key, constraints, types or collation.
    let schemas: [fn(String) -> String; 5] = [
        |tables| tables,
        |tables| tables.replacen(", PRIMARY KEY(vault,id)", "", 1),
        |tables| {
            tables
                .replacen(", PRIMARY KEY(vault,id)", "", 1)
                .replace(" NOT NULL", "")
        },
        |tables| tables.replace(" TEXT NOT NULL", " TEXT NOT NULL COLLATE NOCASE"),
        |tables| {
            tables
                .replace("role TEXT NOT NULL", "role")
                .replace("tags TEXT NOT NULL", "tags INTEGER")
        },
    ];
    let mut random = Random(12);
    // Sound, different counts, equal counts that still do not match.
    let mut seen = [0; 3];
    for round in 0..3000 {
        let version = *random.pick(&[LEGACY_SCHEMA_VERSION, SCHEMA_VERSION]);
        let schema = random.below(schemas.len());
        let connection = filled(
            version,
            &schemas[schema](tables(version)),
            1 + random.below(2),
            random.below(4),
        );
        let mut case = format!("round {round}, schema {version}, variant {schema}");
        for _ in 0..random.below(4) {
            let table = *random.pick(&["skills", "skills_fts"]);
            let row = 1 + random.below(6) as i64;
            let step = random.below(6);
            case.push_str(&format!("; {step} {table} {row}"));
            // A statement that a constraint refuses leaves the row as it was.
            let _ = match step {
                0 => connection.execute(&format!("DELETE FROM {table} WHERE rowid=?1"), [row]),
                1 => connection.execute(
                    &format!("INSERT INTO {table} SELECT * FROM {table} WHERE rowid=?1"),
                    [row],
                ),
                2 => {
                    let vault = format!("/vault-{}", random.below(3));
                    insert(&connection, version, table, &vault, "skill-1");
                    Ok(1)
                }
                3 => {
                    // A duplicate in place of another row keeps the counts.
                    let from = 1 + random.below(6) as i64;
                    let columns = columns(version).join(",");
                    connection.execute(
                        &format!(
                            "UPDATE {table} SET ({columns})=
                             (SELECT {columns} FROM {table} WHERE rowid=?2) WHERE rowid=?1"
                        ),
                        [row, from],
                    )
                }
                _ => {
                    let column = *random.pick(columns(version));
                    let value = random.pick(&values);
                    case.push_str(&format!(" {column}={value:?}"));
                    let both: &[&str] = if step == 4 {
                        &["skills", "skills_fts"]
                    } else {
                        &[table]
                    };
                    for table in both {
                        let _ = connection.execute(
                            &format!("UPDATE {table} SET {column}=?1 WHERE rowid=?2"),
                            params![value, row],
                        );
                    }
                    Ok(1)
                }
            };
        }
        let same_count: bool = connection
            .query_row(
                "SELECT (SELECT count(*) FROM skills) = (SELECT count(*) FROM skills_fts)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let outcome = match (inconsistent(&connection, version, &case), same_count) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        seen[outcome] += 1;
    }
    assert!(seen.iter().all(|count| *count > 300), "{seen:?}");
}

/// The work must follow the number of rows, whichever vaults they belong to:
/// twice the rows, twice the steps. One scan per skill makes it four times.
#[test]
fn the_row_check_reads_the_full_text_rows_once() {
    let steps = |query: fn(i64) -> String, version: i64, vaults: usize| {
        let connection = filled(version, &tables(version), vaults, 100);
        let mut statement = connection.prepare(&query(version)).unwrap();
        let inconsistent: bool = statement.query_row([], |row| row.get(0)).unwrap();
        assert!(!inconsistent);
        f64::from(statement.get_status(StatementStatus::VmStep))
    };
    for version in [LEGACY_SCHEMA_VERSION, SCHEMA_VERSION] {
        let growth = |query| steps(query, version, 4) / steps(query, version, 2);
        assert!(growth(mismatch_query) < 2.1, "{}", growth(mismatch_query));
        assert!(
            growth(reference_query) > 3.0,
            "the test can tell them apart"
        );
    }
}
