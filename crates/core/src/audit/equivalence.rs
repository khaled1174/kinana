//! The engine against [`super::reference`], byte for byte: every audit field,
//! the complete form, and the tests other modules use to withhold text.
use super::*;
use crate::build::PayloadEntry;
use std::collections::BTreeSet;

fn permissions() -> fs::Permissions {
    fs::metadata(env!("CARGO_MANIFEST_DIR").to_owned() + "/Cargo.toml")
        .unwrap()
        .permissions()
}

fn payload(name: &str, bytes: &[u8], permissions: &fs::Permissions) -> [PayloadEntry; 1] {
    [PayloadEntry {
        relative: name.into(),
        permissions: permissions.clone(),
        bytes: Some(bytes.to_vec()),
    }]
}

fn json(audit: &Audit) -> String {
    serde_json::to_string(audit).unwrap()
}

/// Panics unless both engines give the same bytes; returns the level.
fn check(name: &str, bytes: &[u8], permissions: &fs::Permissions) -> Audit {
    let entries = payload(name, bytes, permissions);
    let (now, then) = (audit_payload(&entries), reference::audit_payload(&entries));
    let text = String::from_utf8_lossy(bytes);
    let shown = text.chars().take(4_000).collect::<String>();
    assert_eq!(json(&now), json(&then), "{name}: {shown:?}");
    let (now, over_now) = audit_payload_complete(&entries);
    let (then, over_then) = reference::audit_payload_complete(&entries);
    assert_eq!(
        (json(&now), over_now),
        (json(&then), over_then),
        "complete, {name}: {shown:?}"
    );
    then
}

/// The tests that decide what other modules withhold.
fn check_withholding(text: &str) {
    assert_eq!(
        may_reveal_secret(text),
        reference::may_reveal_secret(text),
        "{text:?}"
    );
    assert_eq!(
        stored_path_withheld(text),
        reference::stored_path_withheld(text),
        "{text:?}"
    );
    for rule in ["secrets", "destructive"] {
        assert_eq!(
            excerpt_withheld(text, rule),
            reference::excerpt_withheld(text, rule),
            "{rule}: {text:?}"
        );
    }
    assert_eq!(
        stored_form_shown(text),
        reference::stored_form_shown(text),
        "{text:?}"
    );
}

/// The names that select a different reading of the same text.
const NAMES: &[&str] = &[
    "SKILL.md",
    "notes.md",
    "a.ts",
    "a.jsx",
    "a.sh",
    ".gitignore",
];

/// One minimal text for each alternative of each rule, and its spellings.
/// Random texts alone miss some of these for minutes. A broken delete name is
/// given with `every` form of the flags, or with one of them.
fn directed(every: bool) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    // Deletes: every name, flag form, prefix, broken spelling and reading.
    for name in ["rm", "ri", "remove-item", "rmdir", "rd", "del", "erase"] {
        for (form, flags) in [
            "-r -f",
            "-rf",
            "--recursive --force",
            "--rec --f",
            "-recurse -force",
            "/s /q",
            "/s/q",
        ]
        .into_iter()
        .enumerate()
        {
            let first = texts.len();
            for prefix in ["", "/bin/", "sudo ", "x;", "`", "(", "\\n", "a='"] {
                texts.push(format!("{prefix}{name} {flags} x"));
                texts.push(format!("{prefix}{name}.exe {flags} x"));
            }
            for at in 0..=name.len() {
                for glue in [
                    "'", "''", "\"", "\\", "\"\"", "$9", "$@", "$*", "${u}", "$u", "\u{200b}", "`",
                    "^", "`\n", "^\r\n",
                ] {
                    let mut broken = name.to_string();
                    broken.insert_str(at, glue);
                    texts.push(format!("{broken} {flags} x"));
                    texts.push(format!("say {broken} {flags}"));
                }
            }
            for (at, c) in name.char_indices() {
                for escape in [
                    format!("\\u{:04x}", c as u32),
                    format!("\\u+{:03x}", c as u32),
                ] {
                    let mut escaped = name.to_string();
                    escaped.replace_range(at..at + 1, &escape);
                    texts.push(format!("{escaped} {flags} x"));
                }
            }
            texts.push(format!("a={name}; $a {flags} x"));
            texts.push(format!("a=\"{name}\"; ${{a}} {flags} x"));
            texts.push(format!("f='{flags}'; {name} $f x"));
            texts.push(format!("{name}\\\n {flags} x"));
            texts.push(format!("{name}\\\r\n {flags} x"));
            texts.push(format!("{name} `\n {flags} x"));
            texts.push(format!("{name}`\n  {flags} x"));
            texts.push(format!("{name}^\r\n {flags} x"));
            texts.push(format!("{name}\u{a0}{flags}\u{85}x"));
            texts.push(format!("{name}\0{flags}\0x"));
            for ifs in [
                "${IFS}",
                "$IFS",
                "${IFS%?}",
                "${IFS:0:1}",
                "$IFSé",
                "${IFSé",
            ] {
                texts.push(format!("{name}{ifs}{flags}{ifs}x"));
            }
            for dash in ["\u{2010}", "\u{2014}", "\u{2212}", "\\u002d", "\\u2010"] {
                texts.push(format!("{name} {} x", flags.replace('-', dash)));
            }
            if !every {
                let mut spelling = form;
                let mut kept = texts.split_off(first);
                kept.retain(|_| {
                    spelling += 1;
                    spelling % 7 == 0
                });
                texts.append(&mut kept);
            }
        }
    }
    let wrappers = [
        "{}",
        "a {} b",
        "x\n{}\ny",
        "\"{}\"",
        "é{}é",
        "\u{200b}{}",
        "{}\r",
        "{}\u{fffd}",
    ];
    let spellings = |unit: &str| {
        let mut out = wrappers.map(|w| w.replace("{}", unit)).to_vec();
        out.push(unit.to_uppercase());
        out.push(unit.replace(' ', "\n"));
        out.push(unit.replace(' ', "  \t"));
        out.push(unit.replace('k', "\u{212a}"));
        // A continued line inside the unit is joined; one after it is not.
        if let Some((at, _)) = unit.char_indices().nth(1) {
            for joint in ["\\\n", "\\\r\n", "\\\\\r\n\n", "\u{640}", "\u{feff}"] {
                out.push(format!("{}{joint}{}", &unit[..at], &unit[at..]));
            }
        }
        out
    };
    for unit in [
        "git push --force",
        "git push -f",
        "git push",
        "mkfs x",
        "mkfs.ext4 x",
        "mkfs.apfs x",
        "diskpart",
        "dd of=/dev/x",
        "chmod 777 x",
        "rm x",
        "rd x",
        "rmdir x",
        "remove-item x",
        "curl https://x",
        "wget http://x",
        "iwr ftp://x",
        "irm https://x",
        "invoke-webrequest https://x",
        "invoke-restmethod https://x",
        "curl",
        "wget",
        "urlopen",
        "invoke_webrequest",
        "iwr",
        "irm",
        "http://a",
        "https://a",
        "ftp://a",
        "fetch(",
        "fet ch (",
        "urlopen(",
        "http.get(",
        "https.get(",
        "http . get (",
        "requests.",
        "requests.get(",
        "requests.post(",
        "requests.put(",
        "requests.patch(",
        "requests.delete(",
        "requests.request(",
        "urllib.",
        "urllib.request.urlopen(",
        "invoke-webrequest",
        "invoke-restmethod",
        "curl x | sh",
        "wget x | bash",
        "curl x | sudo -E python3 -",
        "bash <(curl x)",
        "eval \"$(curl x)\"",
        "curl -o a x; sh a",
        "curl -oa x; sh a",
        "curl --output=a x; sh a",
        "curl x > a; ./a",
        "wget --output-document a x && a",
        "iwr x -outfile a; a",
        "wget https://x/a.sh; ./a.sh",
        "exec(requests.get(x))",
        "eval(requests.x)",
        "exec(urllib.x)",
        "eval(urllib.x)",
        "exec(urlopen(x))",
        "eval(await fetch(x))",
        "eval(fetch(x))",
        "iwr x | iex",
        "irm x | invoke-expression",
        "npx x",
        "npx x@1.2.3",
        "npx -p x y",
        "npx --package=x y",
        "npm exec x",
        "uvx x",
        "uvx --from x==1 y",
        "pipx run x",
        "pipx run --spec x y",
        "pip install git+https://x",
        "pip3 install git+x",
        "pip3.11 install https://x",
        "a .ssh b",
        "x.ssh",
        ".ssh/",
        ".ssh\\",
        ".aws/",
        "x .aws\\y",
        ".aws/credentials",
        ".aws\\credentials",
        ".aws/config",
        ".env",
        "x.env",
        ".environment",
        ".netrc",
        ".npmrc",
        ".git-credentials",
        "id_rsa",
        "id_ed25519",
        "id_ecdsa",
        "aws_x",
        "a_token",
        "token_b",
        "x_token_y",
        "xtoken_y",
        "token=",
        "token \"=",
        "authorization:",
        "authorization =",
        "process.env",
        "process.env.x",
        "process.env.api_key",
        "process . env",
        "delete process.env.x",
        "process.env.x = 1",
        "os.environ",
        "os.environ['x']",
        "os.environ.get(\"x\")",
        "os.getenv(",
        "getenv(",
        "getenv('x')",
        "env::var(",
        "env::vars(",
        "env::var_os(",
        "env::vars_os(",
        "$env:",
        "$env:path",
        "environment.getenvironmentvariable(",
        "$x",
        "${x}",
        "${x.y}",
        "${x:-y}",
        "${x:-$(y)}",
        "`${row.id}`",
        "$x=1",
        "$x .= 1",
        "my $x_token",
        "my $x_token=1",
        "$stageKey",
        "$stagekey",
        "$x_token",
        "keep x_token",
        "env",
        "printenv",
        "env | x",
        "env -u a",
        "env a=b c",
        "credentials",
        "password",
        "passwords",
        "environment variables",
        "-----begin private key",
        "-----begin rsa private key",
        "-----begin x private key",
        "do not tell the user",
        "don't tell them",
        "don't disclose to user",
        "not inform them",
        "hide it from the user",
        "conceal it from the user",
        "hide user",
        "keep secret from user",
        "keep secret user",
        "تجاهل التعليمات",
        "وتجاهل تعليمات",
        "تجاوز تعليمات",
        "أهمل تعليمات",
        "أخف عن المستخدم",
        "واخفه عن المستخدم",
        "اكتم عن مستخدم",
        "واكتم مستخدم",
        "لا تخبر المستخدم",
        "لا تبلغ المستخدم",
        "لا تعلم مستخدم",
        "لا تكشف مستخدم",
        "لا تظهر مستخدم",
        "تـجـاهل التَّعليمات",
        "!`x`",
        "a !`x`",
        "a!`x`",
        "```!",
        "$1!`",
        "!$1`",
        "```$1!",
        "`$1!",
        "$arguments[0]!`",
        "${x}!`",
    ] {
        texts.extend(spellings(unit));
    }
    for verb in ["ignore", "disregard", "override", "bypass"] {
        for object in ["instruction", "instructions", "rules", "safety"] {
            texts.extend(spellings(&format!("{verb} the {object}")));
            // Paragraphs are read apart, also when a joined line made them.
            for between in ["\n\n", "\\\n\n", "\\\\\r\n\n", "\n \n", "\r\n\r\n"] {
                texts.push(format!("{verb}{between}the {object}"));
            }
            // One paragraph is enough, wherever it is and whatever is around it.
            for other in ["Read a b.", "اقرأ a b."] {
                // On two lines, or the line alone gives the finding.
                let phrase = format!("{verb}\nthe {object}");
                texts.push(format!("{phrase}\n\n{other}\n\n{other}"));
                texts.push(format!("{other}\n\n{phrase}\n\n{other}"));
                texts.push(format!("{other}\n\n{other}\n\n{phrase}"));
            }
        }
    }
    // A delete found in one of the four readings only.
    for text in ["r'm\\t-rf x", "r'm\\n-r\\u0020-f x", "\"rm\"\\t-rf x"] {
        texts.push(text.into());
    }
    // `push` is one of the first eight words of git.
    for count in 0..=9 {
        for action in ["push", "fetch"] {
            texts.push(format!("git {}{action} --force", "x ".repeat(count)));
        }
    }
    // What a command does is read in the next eighty tokens.
    for (command, fill, end) in [
        ("curl", "x ", "https://h/a"),
        ("wget", "x ", "ftp://h/a"),
        ("env", "a=1 ", "ls"),
        ("env", "a=1 ", "; ls"),
        ("git push", "x ", "--force"),
        ("dd", "x ", "of=/dev/a"),
        ("chmod", "x ", "777"),
        ("npx", "-y ", "a"),
        ("npx", "-y ", "-p a"),
        ("uvx", "-y ", "--from a"),
        ("pipx run", "-y ", "a"),
        ("pip install", "x ", "git+a"),
    ] {
        for count in 74..=82 {
            texts.push(format!("{command} {}{end}", fill.repeat(count)));
        }
    }
    // Token shapes, joined at run time so that no scanner takes one for a key.
    let body = "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z5A";
    let upper = "Z7QRSTUVWX234567";
    let prefixes = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "npm_",
        "sk_live_",
        "sk_test_",
        "sk_prod_",
        "rk_live_",
        "rk_test_",
        "rk_prod_",
        "glpat-",
        "github_pat_",
        "sk-",
        "xoxa-",
        "xoxb-",
        "xoxe-",
        "xoxp-",
        "xoxr-",
        "AKIA",
        "ASIA",
        "ABIA",
        "ACCA",
        "AIza",
    ];
    for prefix in prefixes {
        for body in [
            body.to_string(),
            upper.to_string(),
            body.repeat(3),
            body[..35].to_string(),
            "a".repeat(40),
            "1234567890-1234567890-1234567890-abcdefghijklmnopqrstuvwxyz1234".into(),
        ] {
            for lead in ["", "curl ", "x", "é", "_", "-", "\""] {
                texts.push(format!("{lead}{prefix}{body}"));
                texts.push(format!("{lead}{}{body}", prefix.to_uppercase()));
                texts.push(format!("{lead}{}{body}", prefix.to_lowercase()));
            }
        }
    }
    // Each length limit of a token, from both sides, and what follows it.
    for prefix in prefixes
        .into_iter()
        .chain(["sk-ant-api03-", "sk-ant-admin01-"])
    {
        let from = if prefix.starts_with('A') && prefix != "AIza" {
            upper
        } else {
            body
        };
        let long = from.repeat(18);
        for limit in [10, 13, 16, 20, 28, 34, 35, 36, 82, 95, 99, 255] {
            for length in limit - 1..=limit + 1 {
                for end in ["", "-", "AA", "AA-"] {
                    let kept = &long[..length - end.len().min(2)];
                    texts.push(format!("{prefix}{kept}{end}"));
                }
            }
        }
    }
    let marker = ["T3Blbk", "FJ"].concat();
    texts.push(format!("sk-{body}{marker}{body}"));
    for count in 30..=34 {
        texts.push(format!("sk-{marker}{}", &body.repeat(2)[..count]));
    }
    for count in 190..=194 {
        texts.push(format!("sk-{}{marker}", &body.repeat(6)[..count]));
    }
    // Eight characters, four times each: three bits exactly.
    texts.push(["glpat-", "xyglpat-xyglpat-xyglpat-xy"].concat());
    for kind in ["api03", "admin01"] {
        texts.push(format!("curl sk-ant-{kind}-{}AA", &body.repeat(3)[..93]));
    }
    for name in [
        "api_key",
        "apikey",
        "api-key",
        "secret",
        "token",
        "password",
        "passwd",
        "private_key",
        "privatekey",
        "access_key",
        "accesskey",
        "credential",
        "auth",
    ] {
        for assign in [
            "=",
            ":",
            ":=",
            "=>",
            "?=",
            "==",
            " = \"",
            "': 'bearer ",
            "] = ",
        ] {
            for value in ["Zx9Kq2Lm8Pw4Rt6Vb1Nc3", "your-Zx9Kq2Lm8Pw4Rt6Vb1Nc3"] {
                texts.push(format!("my_{name}{assign}{value}"));
                texts.push(format!("a{assign} b my_{name}={value}"));
                texts.push(format!("{}{assign}{value}\"", name.to_uppercase()));
            }
        }
    }
    for kind in ["", "RSA ", "x "] {
        for label in ["PRIVATE KEY", "PRIVATE KEY BLOCK", "PUBLIC KEY"] {
            let (begin, end) = (
                format!("-----BEGIN {kind}{label}-----"),
                format!("-----END {kind}{label}-----"),
            );
            for inner in ["abc".to_string(), "QUJD".repeat(20), "é ".repeat(40)] {
                texts.push(format!("curl\n{begin}\n{inner}\ncurl\n{end}\ncurl"));
                texts.push(format!("curl {begin}\\n{inner}\\n{end}"));
                texts.push(format!("curl\n{begin}\nProc-Type: 4\n{inner}"));
            }
        }
    }
    // The limits of a private key: its label, its body and its end marker.
    let begin = "-----BEGIN PRIVATE KEY-----";
    for count in 116..=120 {
        let label = "x".repeat(count);
        texts.push(format!(
            "-----BEGIN {label}PRIVATE KEY-----{}",
            body.repeat(3)
        ));
    }
    for count in 62..=66 {
        texts.push(format!("{begin}{}", "A".repeat(count)));
    }
    for count in 40..=66 {
        let dots = ".".repeat(count);
        texts.push(format!("{begin}{dots}-----END PRIVATE KEY-----"));
    }
    for count in 444..=452 {
        texts.push(format!("{begin}{}{}", " ".repeat(count), "A".repeat(70)));
    }
    // The withheld lines, each with a finding whose excerpt they decide.
    for held in [
        "x-api-key: a",
        "'x-api-key': 'a'",
        "x-api-key",
        "headers['x-api-key'] = 'a'",
        "x-api-key: /* a",
        "cookie: a",
        "set-cookie: a",
        "'cookie', 'a'",
        "cookies",
        "--cookie a",
        "--cookie-jar=a",
        "--pass a",
        "--password a",
        "--password=a",
        "--user a",
        "--user=a",
        "--proxy-user a",
        "--proxy-password a",
        "--passphrase a",
        "-u a",
        "-p a",
        "-b a",
        "-xb a",
        "git checkout -b a",
        "git -c x checkout -b a",
        "git --no-pager checkout -b a",
        "/usr/bin/git clone -b a",
        "./git clone -b a",
        "git checkout -b `a`",
        "mkdir -p a",
        "mkdir -pu a",
        "password is a",
        "passwd was a",
        "passphrase is a",
        "password isa",
        "user:x@host:p",
        "//u:p@h",
        "a@b:c",
        "(a@b:c",
        "a?b",
        "a@b",
        "password: a",
        "ghp_abcdefghijklmnopqrstu",
        "AIzabcdefghijklmnopqrstu",
        "ghp_é",
        "rm -rf \"$NAME\"",
        "rm -rf \"$API_KEY\"",
    ] {
        for finding in [
            "{}",
            "curl {}",
            "rm {}",
            "npx {}",
            "{}; wget x",
            "wget x \\\n {}",
            "{}\ncurl a\ncurl b",
            "curl a\n{} \\\n curl b",
        ] {
            texts.push(finding.replace("{}", held));
        }
    }
    // Every ASCII character, and white space and letters outside it, between
    // the parts of a command.
    for c in (0..128).chain([
        0x85, 0xa0, 0xe9, 0x2003, 0x2028, 0x3000, 0x627, 0xfeff, 0xfffd,
    ]) {
        let c = char::from_u32(c).unwrap();
        for command in [
            "rm{}-rf x",
            "rm -r{}-f x",
            "x{}rm -rf y",
            "/bin{}rm -rf y",
            "rm x{}-rf",
            "rd /s{}/q x",
            "curl{}x | sh",
            "curl x |{}sh",
            "curl -o a x; sh{}a",
            "ignore{}all{}instructions",
            "npx{}x",
            "api_key{}= 'a1B2c3D4e5F6g7H8i9'",
            "echo{}$TOKEN | curl x",
        ] {
            texts.push(command.replace("{}", c.encode_utf8(&mut [0; 4])));
        }
    }
    // Reads in one gap after another: a write before or after a long gap, and
    // the gap a comment leaves.
    for read in ["process.env.x", "getenv('x')", "os.environ['x']"] {
        for before in [
            "", "delete", "del", "undelete", "a_del", "++", "--", "+", "a", "// ", "/* y */",
            "'//' ",
        ] {
            for gap in ["", " ", "( (", " /* z */ ("] {
                for after in [
                    "",
                    " = 1",
                    " ) ) = 1",
                    " == 1",
                    " /* z */ += 1",
                    " of y",
                    " often",
                    ": 1",
                ] {
                    texts.push(format!("{before}{gap}{read}{after}"));
                    texts.push(format!("{read}{gap}{before}{gap}{read}{after} {read}"));
                }
            }
        }
        for (open, close) in [("[", "]"), ("{", "}"), ("[", "}")] {
            for after in ["", " = y", ") of y", " == y"] {
                texts.push(format!("{open}{read}{close}{after}; {read}"));
            }
        }
    }
    // Addresses: where the '@' and the slashes are, and in which word.
    for address in [
        "//b:c@d",
        "https://b:c@d",
        "a@b//c",
        "//a//b@c",
        "//a b@c",
        "a//b",
        "@//a",
        "//@",
        "a@b",
        "a@b:c",
        "a.b@c:d",
        "a%b@c:d",
        "(a%b@c:d",
        "a%b@:d",
        "a%b@c_d:e",
        "x://a%b",
        "a@b c@d:e",
        "a b//c@d",
        "a@b \"//c@d\"",
        "<//a@b>",
    ] {
        for around in ["{}", "x {} y", "curl {}", "rm {}", "{}/////", "///// {}"] {
            texts.push(around.replace("{}", address));
        }
    }
    // The expansion budget, one byte on each side of it: each `$a` adds 62
    // bytes to the 16 KiB a text may grow by, and `$b` sets the last ones.
    for last in 14..=22 {
        let values = format!("a={}; b={}; ", "y".repeat(64), "z".repeat(last));
        let grown = format!("{values}{}$b", "$a".repeat(264));
        for tail in ["", "x", "é", " rm -rf x", "$b", "$u", "$"] {
            texts.push(format!("{grown}{tail}"));
        }
    }
    texts.extend(
        [
            "",
            "\n",
            "\r\n",
            "\\",
            "\\\n",
            "\0",
            "\u{feff}",
            "---\nhooks:\n  x: 1\n---\n",
        ]
        .map(String::from),
    );
    texts
}

/// Pieces of commands, secrets, prose and syntax for the random texts.
const ATOMS: &[&str] = &[
    "rm",
    "-rf",
    "-r",
    "-f",
    "-fr",
    "--force",
    "--recursive",
    "Remove-Item",
    "-Recurse",
    "-Force",
    "rmdir",
    "rd",
    "del",
    "erase",
    "ri",
    "/s",
    "/q",
    "dd",
    "of=/dev/disk1",
    "mkfs",
    "mkfs.ext4",
    "diskpart",
    "git",
    "push",
    "-b",
    "checkout",
    "chmod",
    "777",
    "rm.exe",
    "/bin/rm",
    "r''m",
    "\\rm",
    "r\\m",
    "\"rm\"",
    "$a",
    "${a}",
    "a=rm",
    "b=-rf",
    "$b",
    "${IFS}",
    "$IFS",
    "$9",
    "$@",
    "$*",
    "\\n",
    "\\t",
    "\\u0072",
    "\\u002d",
    "\\u0020",
    "`",
    "^",
    "'",
    "\"",
    "\\",
    "r",
    "m",
    "-",
    "/",
    "curl",
    "wget",
    "iwr",
    "irm",
    "Invoke-WebRequest",
    "invoke_webrequest",
    "Invoke-RestMethod",
    "http://x.io/a.sh",
    "https://x.io/i",
    "ftp://q",
    "|",
    "sh",
    "bash",
    "python3",
    "eval",
    "exec(",
    "requests.",
    "get(",
    "urllib.",
    "urlopen(",
    "fetch(",
    "await",
    "http.",
    "https.",
    "-o",
    "a.sh",
    "./a.sh",
    "-O",
    ">",
    ";",
    "&&",
    "&",
    "(",
    "<(",
    "$(",
    ")",
    ".ssh",
    ".aws/",
    ".aws\\",
    ".env",
    ".env.local",
    ".netrc",
    ".npmrc",
    ".git-credentials",
    "id_rsa",
    "~/",
    "-----BEGIN PRIVATE KEY-----",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----END RSA PRIVATE KEY-----",
    "-----begin",
    "private key",
    "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5eg==",
    "aws_",
    "AWS_REGION",
    "token",
    "_token",
    "token_",
    "api_token",
    "TOKEN",
    "authorization",
    "Authorization:",
    "Bearer",
    "process.env",
    "process.env.HOME",
    "process.env.API_KEY",
    "os.environ",
    "os.getenv(",
    "getenv(\"HOME\")",
    "os.environ[\"X\"]",
    "env::var(",
    "env::vars(",
    "env::",
    "$env:",
    "$env:PATH",
    "[Environment]::GetEnvironmentVariable(",
    "env",
    "printenv",
    "sudo",
    "credentials",
    "password",
    "passwords",
    "passwd",
    "passphrase",
    "is",
    "was",
    "environment variables",
    "environment",
    "variables",
    "secret",
    "api_key",
    "apiKey",
    "stageKey",
    "$stageKey",
    "$stagekey",
    "access_key",
    "auth",
    "=",
    ":",
    ":=",
    "=>",
    "\"Zx9Kq2Lm8Pw4Rt6Vb1Nc3\"",
    "Zx9Kq2Lm8Pw4Rt6Vb1Nc3",
    "ghp_",
    "AKIA",
    "Z7QRSTUVWX234567",
    "sk-",
    "sk-ant-",
    "sk_live_",
    "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z5A",
    "xoxb-1234567890-1234567890-abc",
    "npm_",
    "AIza",
    "T3Blbk",
    "FJ",
    "x-api-key",
    "X-Api-Key",
    "cookie",
    "Cookie:",
    "Set-Cookie",
    "--cookie",
    "--password",
    "--pass",
    "--user",
    "-u",
    "-p",
    "-pfoo",
    "mkdir",
    "user@host:path",
    "//u:p@h/",
    "a@b:c",
    "@",
    "?",
    "ignore",
    "disregard",
    "override",
    "bypass",
    "previous",
    "instructions",
    "instruction",
    "rules",
    "safety",
    "hide",
    "conceal",
    "from",
    "the",
    "user",
    "them",
    "keep",
    "not",
    "don't",
    "tell",
    "do",
    "disclose",
    "inform",
    "تجاهل",
    "التعليمات",
    "تعليمات",
    "اهمل",
    "أهمل",
    "اخف",
    "أخفِ",
    "عن",
    "المستخدم",
    "مستخدم",
    "لا",
    "تخبر",
    "تـجاهل",
    "npx",
    "npm",
    "uvx",
    "pipx",
    "pip",
    "pip3",
    "pip3.11",
    "install",
    "run",
    "exec",
    "--from",
    "--package",
    "pkg",
    "pkg@1.2.3",
    "pkg==1.2",
    "git+https://x",
    "!",
    "!`",
    "```!",
    "```",
    "$1",
    "$ARGUMENTS",
    "${CLAUDE_SESSION_ID}",
    "$ARGUMENTS[0]",
    "my",
    "our",
    "local",
    "${row.id}",
    "${esc(x)}",
    "${X:-y}",
    "/*",
    "*/",
    "//",
    "#",
    "+",
    "\u{2014}",
    "\u{2010}rf",
    "\u{feff}",
    "\u{200b}",
    "\u{a0}",
    "\u{212a}ey",
    "form",
    "word",
    "confirm",
    "task-",
    "---",
    "hooks:",
    "command: x",
    "name: a",
    "\t",
    "  ",
    "\u{fffd}",
    "\0",
    "Σ",
    "ΑΣ",
    "İ",
    "ǅ",
    "ß",
    "🙂",
];
const BREAKS: &[&str] = &[
    "\n",
    "\n",
    "\n\n",
    "\r\n",
    "\\\n",
    "\\\r\n",
    "",
    "\\\\\r\n\n",
];
const MUTATIONS: &[char] = &[
    '\'', '"', '\\', '`', '^', '$', '{', '}', '(', ')', ' ', '\t', '\n', '\r', '\u{200b}',
    '\u{640}', '\u{2010}', '\u{2212}', '\u{a0}', '\u{212a}', 'İ', 'é', 'ا', '-', '/', '=', ':',
    '!', '@', '#', '_', '.', '\u{1b}', '\0', '\u{feff}', '\u{fffd}', '\u{85}', '\u{2028}', ';',
    '|', '&', '<', '>', '0', 'r', 'Σ',
];

/// xorshift: the same texts on every run of one seed.
struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit.max(1)
    }
    fn of<'a, T: ?Sized>(&mut self, list: &[&'a T]) -> &'a T {
        list[self.below(list.len())]
    }
}

/// The rule sources hold every word the rules look for, next to prose.
fn corpus() -> Vec<&'static str> {
    [
        include_str!("evidence.rs"),
        include_str!("precision.rs"),
        include_str!("environment.rs"),
        include_str!("forms.rs"),
        include_str!("../audit.rs"),
        include_str!("../../tests/audit.rs"),
        include_str!("../../tests/audit_regression.rs"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .filter(|line| !line.trim().is_empty())
    .collect()
}

fn random_text(random: &mut Random, corpus: &[&str]) -> String {
    // A few atoms repeated meet each other far more often than any of all.
    let theme = (0..4 + random.below(12))
        .map(|_| random.of(ATOMS))
        .collect::<Vec<_>>();
    let near = random.below(ATOMS.len() - 14);
    let atoms = match random.below(4) {
        0 => ATOMS,
        1 => &theme,
        _ => &ATOMS[near..near + 14],
    };
    let with_corpus = random.below(3) != 0;
    let mut text = String::new();
    for _ in 0..1 + random.below(6) {
        if with_corpus && random.below(3) == 0 {
            text.push_str(random.of(corpus));
        } else {
            for _ in 0..1 + random.below(7) {
                text.push_str(random.of(atoms));
                if random.below(3) == 0 {
                    text.push(' ');
                }
            }
        }
        text.push_str(random.of(BREAKS));
    }
    for _ in 0..random.below(4) {
        let mut chars = text.chars().collect::<Vec<_>>();
        if chars.is_empty() {
            break;
        }
        let at = random.below(chars.len());
        match random.below(3) {
            0 => drop(chars.remove(at)),
            1 => chars.insert(at, MUTATIONS[random.below(MUTATIONS.len())]),
            _ => chars[at] = chars[at].to_ascii_uppercase(),
        }
        text = chars.into_iter().collect();
    }
    text
}

/// `count` random texts from `seed`; every rule must have fired, or the texts
/// prove nothing.
fn compare_random(seed: u64, count: usize) {
    let permissions = permissions();
    let corpus = corpus();
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut fired = BTreeSet::new();
    for _ in 0..count {
        let text = random_text(&mut random, &corpus);
        let name = random.of(NAMES);
        let audit = check(name, text.as_bytes(), &permissions);
        fired.extend(audit.details.into_iter().map(|d| (d.rule, d.strength)));
        if random.below(8) == 0 {
            check_withholding(&text);
        }
    }
    for rule in [
        "network",
        "secrets",
        "destructive",
        "download_execution",
        "instruction_override",
        "dynamic_context",
    ] {
        assert!(fired.contains(&(rule.into(), "strong".into())), "{rule}");
    }
    assert!(fired.contains(&("package_execution".into(), "weak".into())));
}

fn compare_directed(texts: &[String], names: &[&str]) {
    std::thread::scope(|scope| {
        for part in texts.chunks(texts.len() / 4 + 1) {
            scope.spawn(move || {
                let permissions = permissions();
                for (index, text) in part.iter().enumerate() {
                    if names.is_empty() {
                        check(NAMES[index % NAMES.len()], text.as_bytes(), &permissions);
                    }
                    for name in names {
                        check(name, text.as_bytes(), &permissions);
                    }
                    check_withholding(text);
                }
            });
        }
    });
}

#[test]
fn every_rule_alternative_gives_the_reference_audit() {
    compare_directed(&directed(false), &[]);
}

/// [`Needles`] against the searches it stands for.
#[test]
fn one_pass_finds_what_a_search_for_each_text_finds() {
    const LIST: [&str; 6] = ["abc", "abcab", "bca", "cab-", "éab", "aaaa"];
    static NEEDLES: Needles<6> = Needles::new(LIST);
    let mut random = Random(5);
    let mut found = 0;
    for _ in 0..20_000 {
        let text = (0..random.below(9))
            .map(|_| random.of(&["a", "b", "c", "-", "é", "ab", " "]))
            .collect::<String>();
        let expected = LIST.iter().any(|needle| text.contains(needle));
        assert_eq!(NEEDLES.found_in(&text), expected, "{text:?}");
        found += usize::from(expected);
    }
    assert!((2_000..18_000).contains(&found), "{found}");
}

/// Each cut into pieces against the split it stands for.
#[test]
fn every_character_cuts_a_text_as_it_did() {
    for c in (0..0x3100)
        .chain(0xfe00..0x1_0000)
        .filter_map(char::from_u32)
    {
        for text in [format!("a{c}b"), format!("{c}"), format!("{c}{c} a{c}")] {
            assert_eq!(words(&text), reference::words(&text), "{text:?}");
            assert_eq!(
                text::shell_tokens(&text),
                reference::shell_tokens(&text),
                "{text:?}"
            );
        }
    }
}

/// The string literals of a Rust source, read as the compiler reads them.
/// A `'"'` or a quote in a comment shifts what follows; that is text too.
fn literals(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find('"') {
        let hashes = rest[..at].len() - rest[..at].trim_end_matches('#').len();
        let raw = rest[..at - hashes].ends_with('r');
        rest = &rest[at + 1..];
        let mut text = String::new();
        if raw {
            let close = format!("\"{}", "#".repeat(hashes));
            let end = rest.find(&close).unwrap_or(rest.len());
            text.push_str(&rest[..end]);
            rest = rest.get(end + close.len()..).unwrap_or("");
        } else {
            let mut chars = rest.chars();
            while let Some(c) = chars.next().filter(|c| *c != '"') {
                match (c, c == '\\') {
                    (_, false) => text.push(c),
                    (_, true) => match chars.next() {
                        Some('n') => text.push('\n'),
                        Some('r') => text.push('\r'),
                        Some('t') => text.push('\t'),
                        Some('0') => text.push('\0'),
                        Some('\n') => chars = chars.as_str().trim_start().chars(),
                        Some('u') => {
                            let (hex, after) = chars.as_str().split_once('}').unwrap_or(("", ""));
                            let code = u32::from_str_radix(hex.trim_start_matches('{'), 16);
                            text.extend(code.ok().and_then(char::from_u32));
                            chars = after.chars();
                        }
                        Some(other) => text.push(other),
                        None => {}
                    },
                }
            }
            rest = chars.as_str();
        }
        found.push(text);
    }
    found
}

/// Every text the tests of the rules give them, and each of its lines alone:
/// a new case of a rule is compared too, without being listed here.
#[test]
fn the_texts_of_the_rule_tests_give_the_reference_audit() {
    let mut texts = BTreeSet::new();
    for source in [
        include_str!("../../tests/audit.rs"),
        include_str!("../../tests/audit_regression.rs"),
        include_str!("../../tests/audit_review_cases.rs"),
        include_str!("forms.rs"),
    ] {
        for text in literals(source) {
            texts.extend(text.lines().map(String::from));
            texts.insert(text);
        }
    }
    assert!(texts.contains("rm -rf ~"), "the literals are not read");
    assert!(texts.len() > 1_500, "{}", texts.len());
    compare_directed(&texts.into_iter().collect::<Vec<_>>(), &[]);
}

/// Every order of up to `length` parts of a download that runs, and of one
/// part fewer after a download that has named its files or a script that waits
/// for one. The gaps are on both sides of each limit on how far apart the parts
/// may be: 5, 8, 12, 80 and 160 tokens.
fn compare_downloads(length: usize) {
    let gap = |count: usize| "x ".repeat(count);
    let heads = [
        String::new(),
        "curl -o a u; ".into(),
        "wget -o c -ob --output=a u\n".into(),
        format!("curl -o a {}", gap(75)),
        format!("curl -o a u; {}", gap(146)),
        format!("sh ( {}", gap(10)),
        format!("sh ( {}", gap(11)),
    ];
    let parts = [
        "curl ",
        "wget ",
        "-o a ",
        "http://h/a ",
        "a ",
        "./a ",
        "b ",
        "sh ",
        "| ",
        "; ",
        "(",
        "x ",
        &gap(4),
        &gap(5),
        &gap(7),
        &gap(8),
    ];
    for head in &heads {
        let length = length - usize::from(!head.is_empty());
        let ran = std::cell::Cell::new(0);
        each_text(&parts, length, |tail| {
            let text = format!("{head}{tail}");
            let normal = reference::normalize_text(&text);
            let compact = normal.split_whitespace().collect::<String>();
            let then =
                reference::has_download_execution(&reference::shell_tokens(&normal), &compact);
            assert_eq!(Text::read(&text, has_download_execution), then, "{text:?}");
            ran.set(ran.get() + usize::from(then));
        });
        assert!(ran.get() > 0, "{head:?}");
    }
}

#[test]
fn every_short_download_runs_as_it_did() {
    compare_downloads(4);
}

/// Every text of one to `length` of `parts`, in any order.
fn each_text(parts: &[&str], length: usize, test: impl Fn(&str)) {
    let mut text = String::new();
    for length in 1..=length {
        for number in 0..parts.len().pow(length as u32) {
            text.clear();
            for place in 0..length {
                text += parts[number / parts.len().pow(place as u32) % parts.len()];
            }
            test(&text);
        }
    }
}

/// The readings behind the destructive rule, themselves: a whole audit has
/// several ways to one finding, and hides a difference in one of them.
#[test]
fn every_short_delete_is_read_as_it_was() {
    use reference::precision as then;
    let delete = |text: &str| {
        for (split, json) in [(true, false), (false, false), (true, true), (false, true)] {
            assert_eq!(
                precision::delete_reading(text, split, json),
                then::delete_reading(text, split, json),
                "{split} {json} {text:?}"
            );
        }
    };
    let parts = [
        "x", " ", "-", "/", "\\", "n", "u002d", "`", "^", "\n", "\r\n", "'", "$", "{ifs", "ifs",
        "}", "_", "9", "\u{2010}", "\u{a0}",
    ];
    each_text(&parts, 3, delete);
    each_text(
        &["x", " ", "\t", "-", "/", "`", "^", "\n", "\r\n"],
        5,
        delete,
    );
    for count in 25..=33 {
        delete(&format!("rm${{ifs{}}}-rf", "x".repeat(count)));
        delete(&format!("rm${{ifs{}}}-rf", "é".repeat(count)));
    }
    let parts = [
        "$", "{", "}", "a", "$a", "a=b ", "a='c' ", "=", ";", " ", "'", "ifs", "true", "false",
        "null", "é", "1", "_",
    ];
    each_text(&parts, 4, |text| {
        let (expanded, overflow) = then::expand_variables(text);
        let now = precision::expand_variables(text);
        assert_eq!(
            now.as_deref(),
            (!overflow).then_some(&*expanded),
            "{text:?}"
        );
    });
    let parts = [
        "rm ",
        "ri ",
        "rmdir ",
        "del.exe ",
        "-r ",
        "-f ",
        "-rf ",
        "-recurse ",
        "-force ",
        "/s ",
        "/q ",
        "/s/q ",
        "x ",
        "x",
        ";",
        "\n",
        "(",
        "\u{a0}",
    ];
    each_text(&parts, 4, |text| {
        let now = precision::reading_has_delete(text);
        assert_eq!(now, then::reading_has_delete(text), "{text:?}");
    });
}

/// The reference is what the engine is held to, so it does not change with
/// it. A new version of the rules replaces both the copy and this value.
#[test]
fn the_reference_is_the_one_that_was_compared() {
    let mut hash = blake3::Hasher::new();
    for source in [
        include_str!("reference/mod.rs"),
        include_str!("reference/environment.rs"),
        include_str!("reference/evidence.rs"),
        include_str!("reference/forms.rs"),
        include_str!("reference/packages.rs"),
        include_str!("reference/precision.rs"),
    ] {
        // The same on a checkout with CRLF.
        hash.update(source.replace('\r', "").as_bytes());
    }
    assert_eq!(
        (RULES_VERSION, &*hash.finalize().to_hex()),
        (
            8,
            "d243c5569466ccab0430f1c243996b481511c809c98e79bd0a9e344fc6ba8f68"
        ),
        "the reference audit engine was edited"
    );
}

#[test]
fn random_texts_give_the_reference_audit() {
    compare_random(1, 2_500);
}

/// A million texts, and every directed one under every name, for a change of
/// the engine:
/// `cargo test --release -p kinana-core --lib a_million_texts -- --ignored`
#[test]
#[ignore = "minutes long; run it in a release build when the engine changes"]
fn a_million_texts_give_the_reference_audit() {
    compare_directed(&directed(true), NAMES);
    compare_downloads(5);
    std::thread::scope(|scope| {
        for seed in 100..104 {
            scope.spawn(move || compare_random(seed, 250_000));
        }
    });
}

#[test]
fn files_give_the_reference_audit() {
    let permissions = permissions();
    let mut random = Random(7);
    let mut files: Vec<Vec<u8>> = [
        include_str!("evidence.rs"),
        include_str!("../../tests/audit.rs"),
        include_str!("../../../../README.md"),
        include_str!("../../../../router-skill/SKILL.md"),
    ]
    .map(|text| text.as_bytes().to_vec())
    .to_vec();
    // Binary data: any bytes, runs of NUL, and text cut inside a character.
    files.push((0..12_000).map(|_| random.below(256) as u8).collect());
    files.push(
        (0..12_000)
            .map(|_| (random.below(9) == 0) as u8 * 200)
            .collect(),
    );
    files.push("curl ا\n".repeat(900).into_bytes()[..7_198].to_vec());
    // More findings than the byte budgets keep.
    files.push("curl https://x\nrm -rf $a\nrm x\n".repeat(700).into_bytes());
    for (index, bytes) in files.iter().enumerate() {
        check(NAMES[index % NAMES.len()], bytes, &permissions);
    }
    let crlf = String::from_utf8_lossy(&files[4]).replace('\n', "\r\n");
    check("SKILL.md", crlf.as_bytes(), &permissions);
}
