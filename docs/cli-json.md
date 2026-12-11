# JSON CLI Output Contract

This is the contract for commands implemented through stage 6.2 (the implemented portion), according to §4 of SPEC.md. It is relied on by the router skill and the interface. Commands planned for later stages are not part of it. Changing keys or types here requires an explicit update to the contract and its tests.

With `--json`, the operation writes one JSON value to stdout followed by a newline, without human-readable text before or after it. It may write a warning to stderr. Check the exit code before using the report. Object key order is not guaranteed; list order depends on the command's meaning. Paths, hashes, dates, identifiers, and display messages are variable values represented as strings. Do not infer ownership from a path or hash value in the report.

| Command with `--json` | Output schema in `$defs` |
| --- | --- |
| `migrate` / `migrate --rollback` | `Migration` |
| `init` | `Init` |
| `init --install-router` | `Init` with `router` |
| `scan` | `Scan` |
| `scan --import` | `Import` |
| `add` | `Import` |
| `show` | `Show` |
| `search` | `Search` |
| `suggest` | `Suggest` |
| `classify` | `Classify` |
| `review` | `Review` |
| `review <id> <id>... --accept [--confirm <token>]` | `BatchReview` |
| `build` | `Build` |
| `groups` | `Groups` |
| `use` | `Use` |
| `status` | `Status` |
| `unuse` | `Unuse` |
| `adopt` | `Adopt` |
| `bundle create` | `BundleSave` |
| `bundle edit` | `BundleSave` |
| `bundle show` | `Bundle` |
| `doctor` | `Doctor` |
| `doctor --rebuild-index` | `Doctor` |
| `undo` | `Undo` |
| `help` | `Help` |
| `--help` | `Help` |
| `--version` | `Version` |
| `category` | `Edit` |
| `dimensions` | `Dimensions` |
| `pin` | `Pin` |
| `remove` | `Remove` |
| `bundle delete` | `BundleDelete` |
| `report` | `Report` |
| `health` | `Health` |
| `list` | `A list of Skill` |
| `list --brief` | `BriefCatalog` |
| `bundle list` | `A list of Bundle` |

Flags, filters, and `--dry-run` do not change the command schema, with two documented exceptions: `scan --import`, and `list --brief`, which returns a `BriefCatalog` object instead of a list (sections “Release 7 contract” and “Release 8 contract” below). `doctor --rebuild-index` adds the optional `rebuild` field. `list` and `bundle list` are root-level lists, not objects with a general wrapper. `--help` for any command and `kinana --json help <command>` return `{ "help": "..." }`, and `--version` returns `{ "version": "..." }`; the text content may change. With clap's built-in `help` command, put `--json` before it; what follows is interpreted as a command path for help.

| Exit code | stdout with `--json` |
| --- | --- |
| `0` | The documented report, including previews and no-change operations. |
| `1` | `Error` for an execution error or invalid options (`INVALID_ARGUMENTS` for parser errors). Exception: when `doctor` completes diagnosis and finds a failed check, it returns `Doctor` with `healthy: false`, without an `error` wrapper. |
| `2` | `Error` when an explicit decision is required or a conflict exists, such as confirmation of bulk classification or an activation target conflict. |

The error shape is exact in its keys and types: `{"error":{"code":"string","reason_code":"string","message":"string"}}`. The internal `needs_decision` field is not sent; the exit code distinguishes the decision. `code` is a machine-actionable code and `reason_code` is a stable reason for interface translation (equal to code by default, and may be more specific, such as IO_PERMISSION_DENIED); `message` is for diagnostic explanation. Do not rely on the message text or display it directly in the Arabic interface. System failure codes before the operation starts or termination by a signal are outside this contract. If writing to stdout fails, a complete report may not be delivered.

`doctor` evaluation and rebuilding are independent: a valid rebuild preview may succeed with code 0 despite `healthy: false` for the current index; execution may return `rebuilt: true` and code 1 if a project issue remains. Check both fields, not just one.

**`scan` (0.8, owner decision 2026-12-02 on item 20):** `content_hash` in `ScanEntry` is the hash of the skill without `.git` at its root, as in `Import` and the index. Thus, a skill that is itself a Git repository is `duplicate` of its copy in the store, not `variant`. The shape does not change, and the hash changes only for these skills.

`category <id> <category>` sets a classification from box.toml without approving the description or deleting its proposal, and supports preview. `list --query <text>` applies literal core search and then list filters, and `list --state` accepts pending/proposal/approved/original; the output shape is unchanged.

`list --stack <value>` and `list --stage <value>` show skills carrying the value, and combine with `--category` and the other filters (all are required together); the output shape is unchanged. A value not in its list in box.toml is an `INVALID_STACK` / `INVALID_STAGE` error with code 1, and a valid value carried by no skill returns `[]`. See “Classification dimensions — Release 6 contract” below for dimension details.

`pinned` is always present as a Boolean in Skill and Metadata, and means false when absent from old TOML, without writing it. `pin --unset` sets false; repeating it makes no change. pin does not change dist, skills, or the index.

The Cursor expansion before stage 7 does not change contract keys or types: agent fields and Agent.name may contain `cursor`, its new path is `.agents/skills`, shared with Codex, and `--agent all` in activation/deactivation/adopt includes all three agents. `list --agent cursor` is supported. Classification through Cursor is unsupported and rejected by the parser, and global router installation remains limited to the two approved destinations. The owner approved adding outdated/update. Release 3 explicitly adds their contracts and the optional fields below.

Approved 6.4 change: Audit preserves textual findings and adds rules_version (new version 2, old version 0) and structured details, with a stable reason, severity, and location for each match. Reading old data does not write metadata; clean must not be inferred from missing details. The schema contract explicitly changes to 2, and commands test the new shape.

All objects in the schema are closed (`additionalProperties: false`). Fields listed in `required` are always mandatory. Other fields may only be omitted; if present, they must match their type. `null` is permitted only where specified by the schema; empty lists remain `[]`.

- `Metadata.proposal` and `empty_directories` are omitted when absent/empty. `Classification.classified_from` is omitted for old data/not classified by the model; when present its value is `full` or `excerpt`. `overlaps_with` is omitted when empty. `Classification.stack`, `Classification.stage`, `Proposal.stack`, and `Proposal.stage` are omitted when empty or absent from old TOML, because Metadata mirrors the meta file, where an empty dimension is not written; the present value is always `Skill.stack` and `Skill.stage`.
- `Description.improved`, `approved_at`, and `Review.proposed` are present fields that accept `null`, as do the optional source fields and `ClassifiedItem.classified_from`, `Estimate.calibration`, `Rebuild.backup`, `Adopt.activation`, and `Observation.lock`.
- `BundleSkill.group`, `Lock.bundle`, `Lock.restoration`, and `LockedSkill.ownership` are fields that may be omitted, especially in previews/old data. Ownership identity is an opaque string.
- `Restoration.original_lock_mode` and `original_empty_lock` appear only when needed to restore a previously empty lock. Folder names and identities in `directories` do not give a CLI client permission to delete.
- `Classify.estimated_tokens` separates the per-call fixed amount and total from skill text; `calibration` carries the reference usage measurement when using a Claude estimate, otherwise `null`. `prompt_sha256` is not a field in CLI output. Desktop confirmation to run `claude` or `auto` also binds to the fingerprint of the text to be sent and the setting for automatic description approval as read by the preview (owner decision 2026-12-02, item 03), so a same-cost edit or setting change after preview is rejected with `CLASSIFY_ESTIMATE_CHANGED` before any call. The two fields exist only in the desktop preview, like `direct_pi`, and do not appear in `Estimate` in CLI output; its shape remains as is.


Approved addition 3: `outdated` groups by repository, reference, and type, with one fetch per group, and returns Outdated with code 0 if complete=true and code 1 on item errors while retaining them in the report. States: unchanged, source_advanced, outdated, tracking_required, unsupported_source, error. complete means the check finished without error; tracking_required and unsupported_source are informational states without fetching, and do not mean the skill is up to date.

`update <id>` returns Update with a full preview and code 2 if requires_confirmation=true; `--dry-run` returns the preview with code 0 without writing. After review, repeat the command with `--confirm <preview_token>` (and `--allow-risky` if needed). Actual success is code 0, as is no need for a change, with the current preview token or without `--confirm`. **0.8, item 24 (a):** `--confirm` with another preview token when no change remains (such as repeating an applied confirmation) is Error `SOURCE_PREVIEW_STALE` with code 2 and no write, not Update with code 0. Rejection/conflict is Error with code 2, and execution/source failure is Error with code 1. `--ref` accepts a branch name or branch:name or tag:name or commit:SHA or default; it is saved only after confirmation. --yes alone is rejected and does not replace confirmation. preview_token is opaque; the client does not create its token or infer its validity from its shape. **0.9 (“Suggest an improvement”, §3.9 of the proposal):** if the skill has an approved improvement (`[improvement]` in meta) whose rounds do not apply to the new version, `warnings` contains an item with `reason_code` `IMPROVEMENT_NO_LONGER_APPLIES`, along with an optional `improvement` field: `round` and `index` (starting at 0) for the first non-applicable replacement, and `reason` (`not_found`, `not_unique`, `empty`, `unchanged`, or `overlaps`). None of the rounds are applied, they remain saved in meta, and dist is built from the new source and active description. The field does not appear with any other warning; it is an optional addition: contract number unchanged. **0.10, item 5 (owner 2026-12-08):** rounds are rerun on the new source with the active description, and each replacement passes the allowlist again. If rejected: the same warning, with `reason` value `protected_line`, and an optional `protected_reason` field containing an allowlist term (`forbidden_character`, `code_line`, `nfkc_word`, `new_word`, `mixed_script`, or `new_symbol`). The field and value names are the implementer's recommendation, pending the owner. Optional addition: contract number unchanged. **0.10, item 9 (N2, owner 2026-12-08):** “The source update preview shows the built copy audit, and the confirmation button is blocked with the reason in the same way as decision (a) in 0.9.” Thus Update adds five fields, always present: `built_audit` audits the built copy (new source with active description and approved rounds, if applicable), which is what the gate reads at confirmation; `new_audit` remains the source audit as in meta. `risk_approval_required` is true if the new source or its built copy is `risky`, meaning confirmation requires `--allow-risky`. `approvable` is false if confirmation will be rejected regardless of what is passed: `reason_code` contains the reason (`RISKY_STAGE_EXPOSED`: the built copy becomes risky and the skill is active through a link), `linked_projects` gives paths of linked projects, and `preview_token` is an empty string. This preview was Error `RISKY_STAGE_EXPOSED`; it became Update with exit 2, with and without `--dry-run`, and the text names the projects and does not request `--confirm`. Confirmation in this case is Error `RISKY_STAGE_EXPOSED` with code 2 and its message names the projects. Otherwise `approvable` is true, `reason_code` is `null`, and `linked_projects` is empty. CLI text displays `Built copy audit` and its results, and requests `--allow-risky` based on `risk_approval_required`. Field names, retaining exit code 2, and preview instead of error: implementer's recommendation, pending the owner. Adding fields, contract number unchanged (implementer's recommendation).

FileDiff declares the type, size, permissions, and hash of both sides, and unified_diff for the displayed text. diff_byte_limit=524288, and a text file whose old and new text total exceeds 65536 bytes has its text omitted, with truncated=true and omitted_files incremented; its hashes and information remain. null in unified_diff may mean binary, a permission/type change with no textual diff, or text that was not displayed; truncated distinguishes omission due to the limit.

Metadata.proposal_source_changed is optional and marks an existing proposal whose source changed; it is cleared on review or creation of a new classification result. Source.tracking_ref and tracking_kind are optional, and their absence preserves compatibility with old metadata without guessing. LockedSkill.target_root is optional and constrained to the fixed agent path; old Cursor entries without the field remain in .cursor/skills, and new ones carry .agents/skills. generation_hash is optional for a generation hash that includes file permissions; its absence keeps old lock verification by content. No field authorizes a general path or deletion without ownership. Three logical activations appear with all across only two physical destinations.

The following schema is JSON Schema Draft 2020-12. Extract the fence contents between the markers; `x-commands` selects the command schema and `x-error` the error schema. `x-contract-version` is this document's version, not a field added to CLI reports. `x-released-in` is the release in which this version shipped: **version 8 is the Release 0.2.0 contract and is pinned there** (owner decision, eighth round); the first 0.3 contract is version 9, and adding `skipped` in the updated candidate is version 10. `x-current-release` remains pinned to the latest published release. The test binds `x-development-release` to the candidate package version. The test `crates/cli/tests/json_contract.rs` reads this same text, verifies the command inventory, and compares keys and types against outputs from real operations. The schema is not generated from Rust models.

<!-- cli-json-contract:start -->
```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "x-contract-version": 8,
  "x-released-in": "0.2.0",
  "x-current-release": { "contract": 11, "released-in": "0.3.0" },
  "x-development-contract": 13,
  "x-development-release": "0.11.0-beta",
  "x-commands": {
    "init": {
      "$ref": "#/$defs/Init"
    },
    "pin": {
      "$ref": "#/$defs/Pin"
    },
    "network-project": {
      "$ref": "#/$defs/NetworkProject"
    },
    "remove": {
      "$ref": "#/$defs/Remove"
    },
    "bundle delete": {
      "$ref": "#/$defs/BundleDelete"
    },
    "report": {
      "$ref": "#/$defs/Report"
    },
    "health": {
      "$ref": "#/$defs/Health"
    },
    "category": {
      "$ref": "#/$defs/Edit"
    },
    "dimensions": {
      "$ref": "#/$defs/Dimensions"
    },
    "scan": {
      "$ref": "#/$defs/Scan"
    },
    "scan --import": {
      "$ref": "#/$defs/Import"
    },
    "add": {
      "$ref": "#/$defs/Import"
    },
    "show": {
      "$ref": "#/$defs/Show"
    },
    "classify": {
      "$ref": "#/$defs/Classify"
    },
    "review": {
      "$ref": "#/$defs/Review"
    },
    "build": {
      "$ref": "#/$defs/Build"
    },
    "groups": {
      "$ref": "#/$defs/Groups"
    },
    "use": {
      "$ref": "#/$defs/Use"
    },
    "status": {
      "$ref": "#/$defs/Status"
    },
    "unuse": {
      "$ref": "#/$defs/Unuse"
    },
    "adopt": {
      "$ref": "#/$defs/Adopt"
    },
    "bundle create": {
      "$ref": "#/$defs/BundleSave"
    },
    "bundle edit": {
      "$ref": "#/$defs/BundleSave"
    },
    "bundle show": {
      "$ref": "#/$defs/BundleView"
    },
    "doctor": {
      "$ref": "#/$defs/Doctor"
    },
    "doctor --rebuild-index": {
      "$ref": "#/$defs/Doctor"
    },
    "doctor --repair": {
      "$ref": "#/$defs/DoctorRepair"
    },
    "undo": {
      "$ref": "#/$defs/Undo"
    },
    "refresh-audit": {
      "$ref": "#/$defs/RefreshAudit"
    },
    "help": {
      "$ref": "#/$defs/Help"
    },
    "--help": {
      "$ref": "#/$defs/Help"
    },
    "--version": {
      "$ref": "#/$defs/Version"
    },
    "list": {
      "type": "array",
      "items": {
        "$ref": "#/$defs/Skill"
      }
    },
    "list --brief": {
      "$ref": "#/$defs/BriefCatalog"
    },
    "bundle list": {
      "type": "array",
      "items": {
        "$ref": "#/$defs/BundleView"
      }
    },
    "search": {
      "$ref": "#/$defs/Search"
    },
    "suggest": {
      "$ref": "#/$defs/Suggest"
    },
    "init --install-router": {
      "$ref": "#/$defs/Init"
    },
    "outdated": {
      "$ref": "#/$defs/Outdated"
    },
    "update": {
      "$ref": "#/$defs/Update"
    },
    "migrate": {
      "$ref": "#/$defs/Migration"
    },
    "migrate --rollback": {
      "$ref": "#/$defs/Migration"
    }
  },
  "x-error": {
    "$ref": "#/$defs/Error"
  },
  "$defs": {
    "Health": {
      "type": "object",
      "properties": {
        "skill_id": {
          "type": "string"
        },
        "skill_digest": {
          "type": "string"
        },
        "levels": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/HealthLevel"
          }
        },
        "reports": {
          "$ref": "#/$defs/HealthReports"
        },
        "agent_load": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AgentLoad"
          }
        },
        "evals": {
          "$ref": "#/$defs/Evals"
        },
        "eval_guide": {
          "$ref": "#/$defs/EvalGuide"
        },
        "improvement": {
          "$ref": "#/$defs/HealthImprovement"
        }
      },
      "required": [
        "skill_id",
        "skill_digest",
        "levels",
        "reports",
        "agent_load",
        "evals",
        "eval_guide"
      ],
      "additionalProperties": false
    },
    "HealthImprovement": {
      "type": "object",
      "properties": {
        "pending": {
          "type": "string",
          "enum": [
            "none",
            "pending",
            "stale",
            "unreadable"
          ]
        },
        "rounds": {
          "type": "integer"
        },
        "last_round": {
          "$ref": "#/$defs/HealthImprovementRound"
        },
        "applies": {
          "type": "boolean"
        },
        "no_longer_applies": {
          "$ref": "#/$defs/HealthNoLongerApplies"
        },
        "follow_up": {
          "$ref": "#/$defs/HealthFollowUp"
        }
      },
      "required": [
        "pending",
        "rounds"
      ],
      "additionalProperties": false
    },
    "HealthImprovementRound": {
      "type": "object",
      "properties": {
        "approved_at": {
          "type": "string"
        },
        "evidence": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "approved_at",
        "evidence"
      ],
      "additionalProperties": false
    },
    "HealthNoLongerApplies": {
      "type": "object",
      "properties": {
        "code": {
          "type": "string",
          "enum": [
            "IMPROVEMENT_NO_LONGER_APPLIES"
          ]
        },
        "round": {
          "type": "integer"
        },
        "edit": {
          "type": "integer"
        },
        "reason": {
          "type": "string",
          "enum": [
            "empty",
            "not_found",
            "not_unique",
            "unchanged",
            "overlaps",
            "protected_line"
          ]
        },
        "protected_reason": {
          "type": "string"
        }
      },
      "required": [
        "code",
        "round",
        "edit",
        "reason"
      ],
      "additionalProperties": false
    },
    "HealthFollowUp": {
      "type": "object",
      "properties": {
        "approved_at": {
          "type": "string"
        },
        "window_seconds": {
          "type": "integer"
        },
        "before": {
          "$ref": "#/$defs/HealthFollowWindow"
        },
        "after": {
          "$ref": "#/$defs/HealthFollowWindow"
        },
        "worse": {
          "type": "boolean"
        },
        "stale_copies": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/HealthStaleCopy"
          }
        }
      },
      "required": [
        "approved_at",
        "window_seconds",
        "before",
        "after",
        "worse",
        "stale_copies"
      ],
      "additionalProperties": false
    },
    "HealthFollowWindow": {
      "type": "object",
      "properties": {
        "from": {
          "type": "string"
        },
        "to": {
          "type": "string"
        },
        "total": {
          "type": "integer"
        },
        "failed": {
          "type": "integer"
        },
        "partial": {
          "type": "integer"
        },
        "worked": {
          "type": "integer"
        }
      },
      "required": [
        "from",
        "to",
        "total",
        "failed",
        "partial",
        "worked"
      ],
      "additionalProperties": false
    },
    "HealthStaleCopy": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "agent": {
          "type": "string",
          "enum": [
            "claude",
            "codex",
            "cursor"
          ]
        }
      },
      "required": [
        "project",
        "agent"
      ],
      "additionalProperties": false
    },
    "HealthLevel": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "agent": {
          "type": "string",
          "enum": [
            "claude",
            "codex",
            "cursor"
          ]
        },
        "level": {
          "type": "integer"
        }
      },
      "required": [
        "project",
        "agent",
        "level"
      ],
      "additionalProperties": false
    },
    "HealthReports": {
      "type": "object",
      "properties": {
        "total": {
          "type": "integer"
        },
        "by_outcome": {
          "$ref": "#/$defs/HealthOutcomes"
        },
        "retention_days": {
          "type": "integer"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/HealthItem"
          }
        }
      },
      "required": [
        "total",
        "by_outcome",
        "retention_days",
        "items"
      ],
      "additionalProperties": false
    },
    "HealthOutcomes": {
      "type": "object",
      "properties": {
        "failed": {
          "type": "integer"
        },
        "partial": {
          "type": "integer"
        },
        "worked": {
          "type": "integer"
        }
      },
      "required": [
        "failed",
        "partial",
        "worked"
      ],
      "additionalProperties": false
    },
    "HealthItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "agent": {
          "type": "string",
          "enum": [
            "claude",
            "codex",
            "cursor"
          ]
        },
        "project": {
          "type": "string"
        },
        "received_at": {
          "type": "string"
        },
        "outcome": {
          "type": "string",
          "enum": [
            "failed",
            "partial",
            "worked"
          ]
        },
        "same_skill_version": {
          "type": "boolean"
        },
        "withheld": {
          "type": "array",
          "items": {
            "type": "string",
            "enum": [
              "tried",
              "expected",
              "happened",
              "fix"
            ]
          }
        },
        "tried": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "expected": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "happened": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "fix": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "id",
        "agent",
        "project",
        "received_at",
        "outcome",
        "same_skill_version",
        "withheld"
      ],
      "additionalProperties": false
    },
    "AgentLoad": {
      "type": "object",
      "properties": {
        "agent": {
          "type": "string",
          "enum": [
            "claude",
            "codex",
            "cursor",
            "any"
          ]
        },
        "status": {
          "type": "string",
          "enum": [
            "loads",
            "loads_with_caveat",
            "contradicts_docs",
            "does_not_load",
            "hint"
          ]
        },
        "findings": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AgentLoadFinding"
          }
        }
      },
      "required": [
        "agent",
        "status",
        "findings"
      ],
      "additionalProperties": false
    },
    "AgentLoadFinding": {
      "type": "object",
      "properties": {
        "rule": {
          "type": "string",
          "enum": [
            "CL-1",
            "CL-2",
            "CL-4",
            "CX-2",
            "CX-3",
            "CU-1",
            "CU-2",
            "CU-3",
            "AS-1",
            "AS-2",
            "AS-3",
            "ST-1",
            "ST-2",
            "ST-3",
            "ST-4"
          ]
        },
        "category": {
          "type": "string",
          "enum": [
            "docs",
            "spec",
            "style"
          ]
        },
        "effect": {
          "type": "string",
          "enum": [
            "loads",
            "loads_with_caveat",
            "contradicts_docs",
            "does_not_load",
            "hint"
          ]
        },
        "source": {
          "type": "string"
        },
        "read_on": {
          "type": "string"
        }
      },
      "required": [
        "rule",
        "category",
        "effect"
      ],
      "additionalProperties": false
    },
    "Evals": {
      "anyOf": [
        {
          "$ref": "#/$defs/EvalsAbsent"
        },
        {
          "$ref": "#/$defs/EvalsValid"
        },
        {
          "$ref": "#/$defs/EvalsInvalid"
        }
      ]
    },
    "EvalsAbsent": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "absent"
          ]
        }
      },
      "required": [
        "status"
      ],
      "additionalProperties": false
    },
    "EvalsValid": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "valid"
          ]
        },
        "count": {
          "type": "integer"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/EvalItem"
          }
        },
        "file": {
          "type": "string",
          "enum": [
            "evals/evals.json",
            "evals.json"
          ]
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string",
            "enum": [
              "EVALS_ROOT_FILE",
              "EVALS_BOTH_FILES",
              "EVALS_EXPECTATIONS_FIELD",
              "EVALS_BOTH_FIELDS"
            ]
          }
        }
      },
      "required": [
        "status",
        "count",
        "items",
        "file",
        "warnings"
      ],
      "additionalProperties": false
    },
    "EvalsInvalid": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "invalid"
          ]
        },
        "reason_code": {
          "type": "string",
          "enum": [
            "EVALS_TOO_LARGE",
            "EVALS_NOT_JSON",
            "EVALS_SCHEMA",
            "EVALS_NAME_MISMATCH",
            "EVALS_DUPLICATE_ID",
            "EVALS_FILE_MISSING"
          ]
        },
        "file": {
          "type": "string",
          "enum": [
            "evals/evals.json",
            "evals.json"
          ]
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string",
            "enum": [
              "EVALS_ROOT_FILE",
              "EVALS_BOTH_FILES",
              "EVALS_EXPECTATIONS_FIELD",
              "EVALS_BOTH_FIELDS"
            ]
          }
        }
      },
      "required": [
        "status",
        "reason_code",
        "file",
        "warnings"
      ],
      "additionalProperties": false
    },
    "EvalItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "prompt_chars": {
          "type": "integer"
        },
        "has_expected_output": {
          "type": "boolean"
        },
        "files": {
          "type": "integer"
        },
        "expectations": {
          "type": "integer"
        }
      },
      "required": [
        "id",
        "prompt_chars",
        "has_expected_output",
        "files",
        "expectations"
      ],
      "additionalProperties": false
    },
    "EvalGuide": {
      "anyOf": [
        {
          "$ref": "#/$defs/EvalGuideAbsent"
        },
        {
          "$ref": "#/$defs/EvalGuidePresent"
        },
        {
          "$ref": "#/$defs/EvalGuideInvalid"
        }
      ]
    },
    "EvalGuideAbsent": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "absent"
          ]
        }
      },
      "required": [
        "status"
      ],
      "additionalProperties": false
    },
    "EvalGuidePresent": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "present"
          ]
        },
        "bytes": {
          "type": "integer"
        },
        "lines": {
          "type": "integer"
        },
        "substantive": {
          "type": "boolean"
        },
        "sections": {
          "$ref": "#/$defs/EvalGuideSections"
        }
      },
      "required": [
        "status",
        "bytes",
        "lines",
        "substantive",
        "sections"
      ],
      "additionalProperties": false
    },
    "EvalGuideSections": {
      "type": "object",
      "properties": {
        "questions": {
          "type": "integer"
        },
        "behaviors": {
          "type": "integer"
        },
        "negatives": {
          "type": "integer"
        },
        "notes": {
          "type": "integer"
        }
      },
      "required": [
        "questions",
        "behaviors",
        "negatives",
        "notes"
      ],
      "additionalProperties": false
    },
    "EvalGuideInvalid": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string",
          "enum": [
            "invalid"
          ]
        },
        "reason_code": {
          "type": "string",
          "enum": [
            "EVAL_MD_TOO_LARGE",
            "EVAL_MD_NOT_UTF8",
            "EVAL_MD_NOT_REGULAR"
          ]
        }
      },
      "required": [
        "status",
        "reason_code"
      ],
      "additionalProperties": false
    },
    "Report": {
      "type": "object",
      "properties": {
        "recorded": {
          "type": "boolean"
        },
        "report": {
          "$ref": "#/$defs/HealthReport"
        },
        "limits": {
          "$ref": "#/$defs/HealthLimits"
        }
      },
      "required": [
        "recorded",
        "report",
        "limits"
      ],
      "additionalProperties": false
    },
    "HealthReport": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "skill_id": {
          "type": "string"
        },
        "skill_digest": {
          "type": "string"
        },
        "agent": {
          "type": "string",
          "enum": [
            "claude",
            "codex",
            "cursor"
          ]
        },
        "project": {
          "type": "string"
        },
        "received_at": {
          "type": "string"
        },
        "outcome": {
          "type": "string",
          "enum": [
            "failed",
            "partial",
            "worked"
          ]
        },
        "tried": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "expected": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "happened": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "fix": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "withheld": {
          "type": "array",
          "items": {
            "type": "string",
            "enum": [
              "tried",
              "expected",
              "happened",
              "fix"
            ]
          }
        }
      },
      "required": [
        "id",
        "skill_id",
        "skill_digest",
        "agent",
        "project",
        "received_at",
        "outcome",
        "tried",
        "expected",
        "happened",
        "withheld"
      ],
      "additionalProperties": false
    },
    "HealthLimits": {
      "type": "object",
      "properties": {
        "field_chars": {
          "type": "integer"
        },
        "report_bytes": {
          "type": "integer"
        },
        "per_skill_agent_day": {
          "type": "integer"
        },
        "retention_days": {
          "type": "integer"
        }
      },
      "required": [
        "field_chars",
        "report_bytes",
        "per_skill_agent_day",
        "retention_days"
      ],
      "additionalProperties": false
    },
    "Edit": {
      "type": "object",
      "properties": {
        "changed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "built": {
          "$ref": "#/$defs/Build"
        },
        "committed": {
          "type": "boolean"
        }
      },
      "required": [
        "changed",
        "built",
        "committed"
      ],
      "additionalProperties": false
    },
    "RefreshAudit": {
      "type": "object",
      "properties": {
        "rules_version": {
          "type": "integer"
        },
        "older": {
          "type": "integer"
        },
        "raised": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/LevelChange"
          }
        },
        "lowered": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/LevelChange"
          }
        },
        "unchanged": {
          "type": "integer"
        },
        "changed": {
          "type": "boolean"
        },
        "preview_token": {
          "type": "string"
        },
        "requires_confirmation": {
          "type": "boolean"
        },
        "dry_run": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        }
      },
      "required": [
        "rules_version",
        "older",
        "raised",
        "lowered",
        "unchanged",
        "changed",
        "preview_token",
        "requires_confirmation",
        "dry_run",
        "committed"
      ],
      "additionalProperties": false
    },
    "LevelChange": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "from": {
          "type": "string"
        },
        "to": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "from",
        "to"
      ],
      "additionalProperties": false
    },
    "NetworkProject": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "network": {
          "type": "boolean"
        },
        "volume": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "consented": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "dry_run": {
          "type": "boolean"
        }
      },
      "required": [
        "project",
        "network",
        "volume",
        "consented",
        "changed",
        "dry_run"
      ],
      "additionalProperties": false
    },
    "Pin": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "pinned": {
          "type": "boolean"
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        }
      },
      "required": [
        "id",
        "pinned",
        "dry_run",
        "changed",
        "committed"
      ],
      "additionalProperties": false
    },
    "Dimensions": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "stack": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        }
      },
      "required": [
        "id",
        "stack",
        "stage",
        "dry_run",
        "changed",
        "committed"
      ],
      "additionalProperties": false
    },
    "Remove": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        },
        "removed_paths": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "bundles_changed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "id",
        "dry_run",
        "changed",
        "committed",
        "removed_paths",
        "bundles_changed"
      ],
      "additionalProperties": false
    },
    "BundleDelete": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        }
      },
      "required": [
        "name",
        "dry_run",
        "changed",
        "committed"
      ],
      "additionalProperties": false
    },
    "Source": {
      "type": "object",
      "properties": {
        "kind": {
          "type": "string"
        },
        "url": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "subpath": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "commit": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "found_in": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "tracking_ref": {
          "type": "string"
        },
        "tracking_kind": {
          "type": "string"
        }
      },
      "required": [
        "kind",
        "url",
        "subpath",
        "commit",
        "found_in"
      ],
      "additionalProperties": false
    },
    "Classification": {
      "type": "object",
      "properties": {
        "category": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "when_to_use": {
          "type": "string"
        },
        "when_not": {
          "type": "string"
        },
        "classified_by": {
          "type": "string"
        },
        "tags": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "classified_from": {
          "type": "string"
        },
        "overlaps_with": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stack": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "category",
        "role",
        "when_to_use",
        "when_not",
        "classified_by",
        "tags"
      ],
      "additionalProperties": false
    },
    "Description": {
      "type": "object",
      "properties": {
        "original": {
          "type": "string"
        },
        "improved": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "active": {
          "type": "string"
        },
        "approved_at": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "original",
        "improved",
        "active",
        "approved_at"
      ],
      "additionalProperties": false
    },
    "Audit": {
      "type": "object",
      "properties": {
        "level": {
          "type": "string"
        },
        "findings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "rules_version": {
          "type": "integer"
        },
        "details": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AuditFinding"
          }
        }
      },
      "required": [
        "level",
        "findings",
        "rules_version",
        "details"
      ],
      "additionalProperties": false
    },
    "AuditFinding": {
      "type": "object",
      "properties": {
        "rule": {
          "type": "string"
        },
        "strength": {
          "type": "string"
        },
        "level": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        },
        "path": {
          "type": "string"
        },
        "line": {
          "anyOf": [
            {
              "type": "integer"
            },
            {
              "type": "null"
            }
          ]
        },
        "end_line": {
          "anyOf": [
            {
              "type": "integer"
            },
            {
              "type": "null"
            }
          ]
        },
        "excerpt": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "forms": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "rule",
        "strength",
        "level",
        "reason_code",
        "path",
        "line",
        "end_line",
        "excerpt"
      ],
      "additionalProperties": false
    },
    "Proposal": {
      "type": "object",
      "properties": {
        "category": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "when_to_use": {
          "type": "string"
        },
        "when_not": {
          "type": "string"
        },
        "improved_description": {
          "type": "string"
        },
        "tags": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "overlaps_with": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "confidence": {
          "type": "number"
        },
        "stack": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "category_reason": {
          "type": "string"
        },
        "description_support": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SupportClaim"
          }
        }
      },
      "required": [
        "category",
        "role",
        "when_to_use",
        "when_not",
        "improved_description",
        "tags",
        "overlaps_with",
        "confidence"
      ],
      "additionalProperties": false
    },
    "SupportClaim": {
      "type": "object",
      "properties": {
        "sentence": {
          "type": "string"
        },
        "file": {
          "type": "string"
        },
        "quote": {
          "type": "string"
        }
      },
      "required": ["sentence", "file", "quote"],
      "additionalProperties": false
    },
    "Metadata": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "content_hash": {
          "type": "string"
        },
        "added_at": {
          "type": "string"
        },
        "source": {
          "$ref": "#/$defs/Source"
        },
        "classification": {
          "$ref": "#/$defs/Classification"
        },
        "description": {
          "$ref": "#/$defs/Description"
        },
        "audit": {
          "$ref": "#/$defs/Audit"
        },
        "empty_directories": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "proposal": {
          "$ref": "#/$defs/Proposal"
        },
        "pinned": {
          "type": "boolean"
        },
        "proposal_source_changed": {
          "type": "boolean"
        },
        "classification_context": {
          "$ref": "#/$defs/ClassificationContext"
        }
      },
      "required": [
        "id",
        "content_hash",
        "added_at",
        "source",
        "classification",
        "description",
        "audit",
        "pinned"
      ],
      "additionalProperties": false
    },
    "Skill": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "name": {
          "type": "string"
        },
        "description": {
          "type": "string"
        },
        "category": {
          "type": "string"
        },
        "audit_level": {
          "type": "string"
        },
        "content_hash": {
          "type": "string"
        },
        "added_at": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "source": {
          "$ref": "#/$defs/Source"
        },
        "tags": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "pinned": {
          "type": "boolean"
        },
        "stack": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "when_to_use": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "name",
        "description",
        "category",
        "audit_level",
        "content_hash",
        "added_at",
        "role",
        "source",
        "tags",
        "pinned",
        "stack",
        "stage",
        "when_to_use"
      ],
      "additionalProperties": false
    },
    "ScanEntry": {
      "type": "object",
      "properties": {
        "path": {
          "type": "string"
        },
        "name": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "description": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "content_hash": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "status": {
          "type": "string"
        },
        "skill_id": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "source": {
          "$ref": "#/$defs/Source"
        },
        "error": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "path",
        "name",
        "description",
        "content_hash",
        "status",
        "skill_id",
        "source",
        "error"
      ],
      "additionalProperties": false
    },
    "ScanCounts": {
      "type": "object",
      "properties": {
        "new": {
          "type": "integer"
        },
        "duplicate": {
          "type": "integer"
        },
        "variant": {
          "type": "integer"
        },
        "broken": {
          "type": "integer"
        }
      },
      "required": [
        "new",
        "duplicate",
        "variant",
        "broken"
      ],
      "additionalProperties": false
    },
    "Scan": {
      "type": "object",
      "properties": {
        "entries": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ScanEntry"
          }
        },
        "counts": {
          "$ref": "#/$defs/ScanCounts"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "entries",
        "counts",
        "warnings"
      ],
      "additionalProperties": false
    },
    "Show": {
      "type": "object",
      "properties": {
        "skill": {
          "$ref": "#/$defs/Skill"
        },
        "metadata": {
          "$ref": "#/$defs/Metadata"
        },
        "raw_skill_md": {
          "type": "string"
        },
        "locations": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "variants": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ScanEntry"
          }
        },
        "agent_load": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AgentLoad"
          }
        }
      },
      "required": [
        "skill",
        "metadata",
        "raw_skill_md",
        "locations",
        "variants"
      ],
      "additionalProperties": false
    },
    "Agent": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "available": {
          "type": "boolean"
        },
        "project_skills": {
          "type": "string"
        },
        "global_skills": {
          "type": "string"
        }
      },
      "required": [
        "name",
        "available",
        "project_skills",
        "global_skills"
      ],
      "additionalProperties": false
    },
    "Init": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "index": {
          "type": "string"
        },
        "agents": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Agent"
          }
        },
        "dry_run": {
          "type": "boolean"
        },
        "created": {
          "type": "boolean"
        },
        "planned_actions": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "router": {
          "$ref": "#/$defs/RouterInstall"
        }
      },
      "required": [
        "vault",
        "index",
        "agents",
        "dry_run",
        "created",
        "planned_actions"
      ],
      "additionalProperties": false
    },
    "ImportItem": {
      "type": "object",
      "properties": {
        "id": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "name": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "path": {
          "type": "string"
        },
        "status": {
          "type": "string"
        },
        "content_hash": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "audit": {
          "$ref": "#/$defs/Audit"
        },
        "selected": {
          "type": "boolean"
        },
        "error": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "id",
        "name",
        "path",
        "status",
        "content_hash",
        "audit",
        "selected",
        "error"
      ],
      "additionalProperties": false
    },
    "Import": {
      "type": "object",
      "properties": {
        "source": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "requires_preparation": {
          "type": "boolean"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ImportItem"
          }
        },
        "imported": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "duplicates": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "variants": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "committed": {
          "type": "boolean"
        },
        "index_updated": {
          "type": "boolean"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "source",
        "dry_run",
        "requires_preparation",
        "items",
        "imported",
        "duplicates",
        "variants",
        "committed",
        "index_updated",
        "warnings"
      ],
      "additionalProperties": false
    },
    "BuildItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "path": {
          "type": "string"
        },
        "description_source": {
          "type": "string"
        },
        "changed": {
          "type": "boolean"
        }
      },
      "required": [
        "id",
        "path",
        "description_source",
        "changed"
      ],
      "additionalProperties": false
    },
    "Build": {
      "type": "object",
      "properties": {
        "dry_run": {
          "type": "boolean"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BuildItem"
          }
        },
        "removed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "finder_files_removed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "dry_run",
        "items",
        "removed",
        "warnings"
      ],
      "additionalProperties": false
    },
    "Calibration": {
      "type": "object",
      "properties": {
        "claude_version": {
          "type": "string"
        },
        "model": {
          "type": "string"
        },
        "source_log": {
          "type": "string"
        },
        "input_tokens": {
          "type": "integer"
        },
        "cache_creation_input_tokens": {
          "type": "integer"
        },
        "cache_read_input_tokens": {
          "type": "integer"
        },
        "total_input_tokens": {
          "type": "integer"
        },
        "prompt_utf8_bytes": {
          "type": "integer"
        },
        "estimated_prompt_tokens": {
          "type": "integer"
        },
        "cli_overhead_tokens": {
          "type": "integer"
        }
      },
      "required": [
        "claude_version",
        "model",
        "source_log",
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "total_input_tokens",
        "prompt_utf8_bytes",
        "estimated_prompt_tokens",
        "cli_overhead_tokens"
      ],
      "additionalProperties": false
    },
    "Estimate": {
      "type": "object",
      "properties": {
        "fixed_tokens_per_call": {
          "type": "integer"
        },
        "fixed_tokens_total": {
          "type": "integer"
        },
        "skill_tokens_total": {
          "type": "integer"
        },
        "total_input_tokens": {
          "type": "integer"
        },
        "retry_limit_input_tokens": {
          "type": "integer"
        },
        "calibration": {
          "anyOf": [
            {
              "$ref": "#/$defs/Calibration"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "fixed_tokens_per_call",
        "fixed_tokens_total",
        "skill_tokens_total",
        "total_input_tokens",
        "retry_limit_input_tokens",
        "calibration"
      ],
      "additionalProperties": false
    },
    "ClassifyStop": {
      "type": "object",
      "properties": {
        "reason_code": {
          "type": "string"
        },
        "message": {
          "type": "string"
        },
        "classified": {
          "type": "integer"
        },
        "remaining": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "providers": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ProviderStatus"
          }
        }
      },
      "required": [
        "reason_code",
        "message",
        "classified",
        "remaining"
      ],
      "additionalProperties": false
    },
    "ClassifiedItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "category": {
          "type": "string"
        },
        "classified_by": {
          "type": "string"
        },
        "proposal_created": {
          "type": "boolean"
        },
        "attempts": {
          "type": "integer"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "classified_from": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "estimated_skill_tokens": {
          "type": "integer"
        },
        "auto_approval_refused": {
          "$ref": "#/$defs/AutoApprovalRefusal"
        }
      },
      "required": [
        "id",
        "category",
        "classified_by",
        "proposal_created",
        "attempts",
        "warnings",
        "classified_from",
        "estimated_skill_tokens"
      ],
      "additionalProperties": false
    },
    "AutoApprovalRefusal": {
      "type": "object",
      "properties": {
        "reason_code": {
          "type": "string",
          "enum": [
            "PROPOSAL_SOURCE_CHANGED",
            "ORIGINAL_DESCRIPTION_CHOSEN",
            "AUDIT_RISKY",
            "INVALID_AGENT_PROPOSAL",
            "DESCRIPTION_INVALID_TEXT",
            "DESCRIPTION_DOES_NOT_FIT",
            "DESCRIPTION_UNSUPPORTED",
            "DESCRIPTION_DROPS_ORIGINAL",
            "SKILL_MD_UNREADABLE"
          ]
        },
        "sentences": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SentenceSupport"
          }
        }
      },
      "required": ["reason_code"],
      "additionalProperties": false
    },
    "SentenceSupport": {
      "type": "object",
      "properties": {
        "sentence": {
          "type": "string"
        },
        "supported": {
          "type": "boolean"
        },
        "reason_code": {
          "type": "string",
          "enum": [
            "QUOTE_MISSING",
            "QUOTE_FILE_NOT_ALLOWED",
            "QUOTE_TOO_SHORT",
            "QUOTE_NOT_FOUND",
            "QUOTE_UNRELATED",
            "QUOTE_NOT_WHOLE_SENTENCE",
            "NEGATION_NEEDS_REVIEW",
            "ORIGINAL_SENTENCE_DROPPED"
          ]
        },
        "hints": {
          "type": "array",
          "items": {
            "type": "string",
            "enum": ["NEGATION", "RESTRICTION", "CONDITION", "UNUSUAL_CHARACTERS"]
          }
        },
        "file": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "quote": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": ["sentence", "supported", "file", "quote"],
      "additionalProperties": false
    },
    "Classify": {
      "type": "object",
      "properties": {
        "dry_run": {
          "type": "boolean"
        },
        "selected": {
          "type": "integer"
        },
        "estimated_agent_calls": {
          "type": "integer"
        },
        "estimated_tokens": {
          "$ref": "#/$defs/Estimate"
        },
        "agent_calls": {
          "type": "integer"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ClassifiedItem"
          }
        },
        "committed": {
          "type": "boolean"
        },
        "build": {
          "$ref": "#/$defs/Build"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stopped": {
          "$ref": "#/$defs/ClassifyStop"
        },
        "providers": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ProviderStatus"
          }
        },
        "skipped": {
          "type": "array",
          "items": {
            "type": "object",
            "properties": {
              "id": { "type": "string" },
              "agent": { "type": "string" },
              "reason_code": { "type": "string" },
              "attempts": { "type": "integer" }
            },
            "required": ["id", "agent", "reason_code", "attempts"],
            "additionalProperties": false
          }
        },
        "pi_confirmation": {
          "$ref": "#/$defs/PiConfirmation"
        },
        "auto_approved": {
          "type": "object",
          "properties": {
            "ids": {
              "type": "array",
              "items": {
                "type": "string"
              }
            },
            "commit": {
              "type": "string"
            }
          },
          "required": ["ids", "commit"],
          "additionalProperties": false
        }
      },
      "required": [
        "dry_run",
        "selected",
        "estimated_agent_calls",
        "estimated_tokens",
        "agent_calls",
        "items",
        "committed",
        "build",
        "warnings"
      ],
      "additionalProperties": false
    },
    "Review": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "original": {
          "type": "string"
        },
        "current": {
          "type": "string"
        },
        "proposed": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "active": {
          "type": "string"
        },
        "decision": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        },
        "build": {
          "$ref": "#/$defs/Build"
        },
        "support": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SentenceSupport"
          }
        }
      },
      "required": [
        "id",
        "original",
        "current",
        "proposed",
        "active",
        "decision",
        "dry_run",
        "committed",
        "build"
      ],
      "additionalProperties": false
    },
    "BundleSkill": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "group": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "role"
      ],
      "additionalProperties": false
    },
    "Bundle": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "title": {
          "type": "string"
        },
        "agents": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "skills": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BundleSkill"
          }
        }
      },
      "required": [
        "name",
        "title",
        "agents",
        "skills"
      ],
      "additionalProperties": false
    },
    "ActivationRisk": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "role": {
          "type": "string",
          "enum": [
            "skill",
            "primary",
            "secondary"
          ]
        },
        "audit_level": {
          "type": "string",
          "enum": [
            "risky"
          ]
        },
        "rules_version": {
          "anyOf": [{ "type": "integer" }, { "type": "null" }]
        },
        "details": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AuditFinding"
          }
        }
      },
      "required": [
        "id",
        "role",
        "audit_level",
        "rules_version",
        "details"
      ],
      "additionalProperties": false
    },
    "ActivationDecision": {
      "type": "object",
      "properties": {
        "requires_confirmation": {
          "type": "boolean"
        },
        "risky": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ActivationRisk"
          }
        }
      },
      "required": [
        "requires_confirmation",
        "risky"
      ],
      "additionalProperties": false
    },
    "BundleMemberView": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "group": {
          "type": "string"
        },
        "audit_level": {
          "type": "string",
          "enum": [
            "clean",
            "review",
            "risky"
          ]
        }
      },
      "required": [
        "id",
        "role",
        "audit_level"
      ],
      "additionalProperties": false
    },
    "BundleView": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "title": {
          "type": "string"
        },
        "agents": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "skills": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BundleMemberView"
          }
        },
        "risky_members": {
          "type": "integer"
        }
      },
      "required": [
        "name",
        "title",
        "agents",
        "skills",
        "risky_members"
      ],
      "additionalProperties": false
    },
    "BundleSave": {
      "type": "object",
      "properties": {
        "dry_run": {
          "type": "boolean"
        },
        "operation": {
          "type": "string"
        },
        "bundle": {
          "$ref": "#/$defs/Bundle"
        },
        "path": {
          "type": "string"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "dry_run",
        "operation",
        "bundle",
        "path",
        "changed",
        "committed",
        "warnings"
      ],
      "additionalProperties": false
    },
    "Group": {
      "type": "object",
      "properties": {
        "skill_ids": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "category": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "reasons": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "skill_ids",
        "category",
        "reasons"
      ],
      "additionalProperties": false
    },
    "Groups": {
      "type": "object",
      "properties": {
        "candidates": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Group"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "candidates",
        "warnings"
      ],
      "additionalProperties": false
    },
    "OwnedDirectory": {
      "type": "object",
      "properties": {
        "path": {
          "type": "string"
        },
        "identity": {
          "type": "string"
        }
      },
      "required": [
        "path",
        "identity"
      ],
      "additionalProperties": false
    },
    "Restoration": {
      "type": "object",
      "properties": {
        "created_lock": {
          "type": "boolean"
        },
        "original_lock_mode": {
          "type": "integer"
        },
        "original_empty_lock": {
          "type": "string"
        },
        "directories": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/OwnedDirectory"
          }
        }
      },
      "required": [
        "created_lock",
        "directories"
      ],
      "additionalProperties": false
    },
    "LockedSkill": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "agent": {
          "type": "string"
        },
        "mode": {
          "type": "string"
        },
        "name": {
          "type": "string"
        },
        "invocation": {
          "type": "string"
        },
        "content_hash": {
          "type": "string"
        },
        "ownership": {
          "type": "string"
        },
        "target_root": {
          "type": "string"
        },
        "generation_hash": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "agent",
        "mode",
        "name",
        "invocation",
        "content_hash"
      ],
      "additionalProperties": false
    },
    "Lock": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "restoration": {
          "$ref": "#/$defs/Restoration"
        },
        "bundle": {
          "type": "string"
        },
        "active": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/LockedSkill"
          }
        }
      },
      "required": [
        "vault",
        "active"
      ],
      "additionalProperties": false
    },
    "ActivationItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "agent": {
          "type": "string"
        },
        "mode": {
          "type": "string"
        },
        "invocation": {
          "type": "string"
        },
        "name": {
          "type": "string"
        },
        "source": {
          "type": "string"
        },
        "target": {
          "type": "string"
        },
        "content_hash": {
          "type": "string"
        },
        "changed": {
          "type": "boolean"
        }
      },
      "required": [
        "id",
        "agent",
        "mode",
        "invocation",
        "name",
        "source",
        "target",
        "content_hash",
        "changed"
      ],
      "additionalProperties": false
    },
    "Use": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "index_changed": {
          "type": "boolean"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ActivationItem"
          }
        },
        "lock": {
          "$ref": "#/$defs/Lock"
        },
        "gitignore_suggestions": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "preview_token": {
          "type": "string"
        },
        "network": {
          "$ref": "#/$defs/NetworkUse"
        }
      },
      "required": [
        "project",
        "dry_run",
        "changed",
        "index_changed",
        "items",
        "lock",
        "gitignore_suggestions",
        "warnings"
      ],
      "additionalProperties": false
    },
    "NetworkUse": {
      "type": "object",
      "properties": {
        "volume": {
          "type": "string"
        },
        "links_local_only": {
          "type": "boolean"
        }
      },
      "required": [
        "volume",
        "links_local_only"
      ],
      "additionalProperties": false
    },
    "ActivationStatus": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "agent": {
          "type": "string"
        },
        "target": {
          "type": "string"
        },
        "state": {
          "type": "string"
        },
        "message": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "agent",
        "target",
        "state",
        "message",
        "reason_code"
      ],
      "additionalProperties": false
    },
    "ProjectStatus": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "state": {
          "type": "string"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ActivationStatus"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "project",
        "state",
        "items",
        "warnings"
      ],
      "additionalProperties": false
    },
    "Status": {
      "type": "object",
      "properties": {
        "projects": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ProjectStatus"
          }
        }
      },
      "required": [
        "projects"
      ],
      "additionalProperties": false
    },
    "Unuse": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "removed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "removed_directories": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "lock_removed": {
          "type": "boolean"
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "project",
        "dry_run",
        "changed",
        "removed",
        "removed_directories",
        "lock_removed",
        "warnings"
      ],
      "additionalProperties": false
    },
    "AdoptionCandidate": {
      "type": "object",
      "properties": {
        "target": {
          "type": "string"
        },
        "agent": {
          "type": "string"
        },
        "id": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "content_hash": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "link_to": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "eligible": {
          "type": "boolean"
        },
        "reason": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        }
      },
      "required": [
        "target",
        "agent",
        "id",
        "content_hash",
        "link_to",
        "eligible",
        "reason",
        "reason_code"
      ],
      "additionalProperties": false
    },
    "Adopt": {
      "type": "object",
      "properties": {
        "dry_run": {
          "type": "boolean"
        },
        "candidates": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/AdoptionCandidate"
          }
        },
        "activation": {
          "anyOf": [
            {
              "$ref": "#/$defs/Use"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "dry_run",
        "candidates",
        "activation"
      ],
      "additionalProperties": false
    },
    "Observation": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "status": {
          "type": "string"
        },
        "message": {
          "type": "string"
        },
        "lock": {
          "anyOf": [
            {
              "$ref": "#/$defs/Lock"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "project",
        "status",
        "message",
        "lock"
      ],
      "additionalProperties": false
    },
    "Rebuild": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "index": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "rebuilt": {
          "type": "boolean"
        },
        "mode": {
          "type": "string"
        },
        "skills": {
          "type": "integer"
        },
        "groups": {
          "type": "integer"
        },
        "projects": {
          "type": "integer"
        },
        "activations": {
          "type": "integer"
        },
        "other_vaults_preserved": {
          "type": "boolean"
        },
        "other_vaults_recovery_required": {
          "type": "boolean"
        },
        "observations": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Observation"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "backup": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "vault",
        "index",
        "dry_run",
        "rebuilt",
        "mode",
        "skills",
        "groups",
        "projects",
        "activations",
        "other_vaults_preserved",
        "other_vaults_recovery_required",
        "observations",
        "warnings",
        "backup"
      ],
      "additionalProperties": false
    },
    "Check": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        },
        "passed": {
          "type": "boolean"
        },
        "message": {
          "type": "string"
        }
      },
      "required": [
        "name",
        "reason_code",
        "passed",
        "message"
      ],
      "additionalProperties": false
    },
    "Doctor": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "index": {
          "type": "string"
        },
        "agents": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Agent"
          }
        },
        "checks": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Check"
          }
        },
        "healthy": {
          "type": "boolean"
        },
        "projects": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ProjectStatus"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "rebuild": {
          "$ref": "#/$defs/Rebuild"
        }
      },
      "required": [
        "vault",
        "index",
        "agents",
        "checks",
        "healthy",
        "projects",
        "warnings"
      ],
      "additionalProperties": false
    },
    "DoctorRepair": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "preview_token": {
          "type": "string"
        },
        "backup_directory": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "restore": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "unstage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "recreate_directories": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "staging_removed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "backed_up": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "blocked": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "untracked": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "after": {
          "anyOf": [
            {
              "$ref": "#/$defs/Doctor"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "vault",
        "dry_run",
        "preview_token",
        "backup_directory",
        "restore",
        "unstage",
        "recreate_directories",
        "staging_removed",
        "backed_up",
        "blocked",
        "untracked",
        "warnings",
        "after"
      ],
      "additionalProperties": false
    },
    "Undo": {
      "type": "object",
      "properties": {
        "vault": {
          "type": "string"
        },
        "reverted_commit": {
          "type": "string"
        },
        "resulting_commit": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "dry_run": {
          "type": "boolean"
        },
        "finder_files_removed": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "vault",
        "reverted_commit",
        "resulting_commit",
        "dry_run"
      ],
      "additionalProperties": false
    },
    "ErrorDetail": {
      "type": "object",
      "properties": {
        "code": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        },
        "message": {
          "type": "string"
        },
        "activation_preview": {
          "$ref": "#/$defs/ActivationDecision"
        }
      },
      "required": [
        "code",
        "reason_code",
        "message"
      ],
      "additionalProperties": false
    },
    "Error": {
      "type": "object",
      "properties": {
        "error": {
          "$ref": "#/$defs/ErrorDetail"
        }
      },
      "required": [
        "error"
      ],
      "additionalProperties": false
    },
    "Help": {
      "type": "object",
      "properties": {
        "help": {
          "type": "string"
        }
      },
      "required": [
        "help"
      ],
      "additionalProperties": false
    },
    "Version": {
      "type": "object",
      "properties": {
        "version": {
          "type": "string"
        }
      },
      "required": [
        "version"
      ],
      "additionalProperties": false
    },
    "Search": {
      "type": "object",
      "properties": {
        "query": {
          "type": "string"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Skill"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "query",
        "items",
        "warnings"
      ],
      "additionalProperties": false
    },
    "ProjectSignal": {
      "type": "object",
      "properties": {
        "path": {
          "type": "string"
        },
        "category": {
          "type": "string"
        },
        "reason": {
          "type": "string"
        }
      },
      "required": [
        "path",
        "category",
        "reason"
      ],
      "additionalProperties": false
    },
    "StackSignal": {
      "type": "object",
      "properties": {
        "path": {
          "type": "string"
        },
        "stack": {
          "type": "string"
        },
        "reason": {
          "type": "string"
        }
      },
      "required": [
        "path",
        "stack",
        "reason"
      ],
      "additionalProperties": false
    },
    "SuggestMatch": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "matched_stacks": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "matched_category": {
          "type": "boolean"
        }
      },
      "required": [
        "id",
        "matched_stacks",
        "matched_category"
      ],
      "additionalProperties": false
    },
    "SuggestedBundle": {
      "type": "object",
      "properties": {
        "bundle": {
          "$ref": "#/$defs/Bundle"
        },
        "matched_categories": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "match_count": {
          "type": "integer"
        },
        "risky_members": {
          "type": "integer"
        }
      },
      "required": [
        "bundle",
        "matched_categories",
        "match_count",
        "risky_members"
      ],
      "additionalProperties": false
    },
    "Suggest": {
      "type": "object",
      "properties": {
        "project": {
          "type": "string"
        },
        "categories": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "signals": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/ProjectSignal"
          }
        },
        "bundles": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SuggestedBundle"
          }
        },
        "skills": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Skill"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stacks": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stack_signals": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/StackSignal"
          }
        },
        "matches": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SuggestMatch"
          }
        }
      },
      "required": [
        "project",
        "categories",
        "signals",
        "bundles",
        "skills",
        "warnings",
        "stacks",
        "stack_signals",
        "matches"
      ],
      "additionalProperties": false
    },
    "RouterTarget": {
      "type": "object",
      "properties": {
        "agent": {
          "type": "string"
        },
        "path": {
          "type": "string"
        },
        "changed": {
          "type": "boolean"
        },
        "action": {
          "type": "string"
        },
        "previous_cli_path": {
          "type": "string"
        }
      },
      "required": [
        "agent",
        "path",
        "changed",
        "action"
      ],
      "additionalProperties": false
    },
    "BriefSkill": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "when_to_use": {
          "type": "string"
        },
        "when_not": {
          "type": "string"
        },
        "description": {
          "type": "string"
        },
        "category": {
          "type": "string"
        },
        "stack": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "stage": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "audit_level": {
          "type": "string",
          "enum": [
            "clean",
            "review",
            "risky"
          ]
        }
      },
      "required": [
        "id",
        "role",
        "when_to_use",
        "when_not",
        "description",
        "category",
        "stack",
        "stage",
        "audit_level"
      ],
      "additionalProperties": false
    },
    "BriefBundleSkill": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "role": {
          "type": "string"
        },
        "audit_level": {
          "type": "string",
          "enum": [
            "clean",
            "review",
            "risky"
          ]
        }
      },
      "required": [
        "id",
        "role",
        "audit_level"
      ],
      "additionalProperties": false
    },
    "BriefBundle": {
      "type": "object",
      "properties": {
        "name": {
          "type": "string"
        },
        "members": {
          "type": "integer"
        },
        "title": {
          "type": "string"
        },
        "skills": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BriefBundleSkill"
          }
        },
        "risky_members": {
          "type": "integer"
        }
      },
      "required": [
        "name",
        "members",
        "risky_members"
      ],
      "additionalProperties": false
    },
    "BriefCatalog": {
      "type": "object",
      "properties": {
        "skills": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BriefSkill"
          }
        },
        "bundles": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BriefBundle"
          }
        },
        "bundles_total": {
          "type": "integer"
        },
        "total": {
          "type": "integer"
        },
        "limit": {
          "type": "integer"
        },
        "page": {
          "type": "integer"
        },
        "pages": {
          "type": "integer"
        },
        "hint": {
          "type": "string"
        }
      },
      "required": [
        "skills",
        "bundles",
        "bundles_total",
        "total",
        "limit",
        "page",
        "pages",
        "hint"
      ],
      "additionalProperties": false
    },
    "RouterInstall": {
      "type": "object",
      "properties": {
        "dry_run": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "skill_hash": {
          "type": "string"
        },
        "cli_path": {
          "type": "string"
        },
        "targets": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/RouterTarget"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      },
      "required": [
        "dry_run",
        "changed",
        "skill_hash",
        "cli_path",
        "targets",
        "warnings"
      ],
      "additionalProperties": false
    },
    "SourceStatus": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "status": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        },
        "repository": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "reference": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "tracking_kind": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "old_commit": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "new_commit": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "content_changed": {
          "anyOf": [
            {
              "type": "boolean"
            },
            {
              "type": "null"
            }
          ]
        },
        "error": {
          "anyOf": [
            {
              "$ref": "#/$defs/ErrorDetail"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "id",
        "status",
        "reason_code",
        "repository",
        "reference",
        "tracking_kind",
        "old_commit",
        "new_commit",
        "content_changed",
        "error"
      ],
      "additionalProperties": false
    },
    "Outdated": {
      "type": "object",
      "properties": {
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SourceStatus"
          }
        },
        "groups_fetched": {
          "type": "integer"
        },
        "complete": {
          "type": "boolean"
        }
      },
      "required": [
        "items",
        "groups_fetched",
        "complete"
      ],
      "additionalProperties": false
    },
    "SourceFileInfo": {
      "type": "object",
      "properties": {
        "kind": {
          "type": "string"
        },
        "mode": {
          "type": "integer"
        },
        "bytes": {
          "type": "integer"
        },
        "content_hash": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        }
      },
      "required": [
        "kind",
        "mode",
        "bytes",
        "content_hash"
      ],
      "additionalProperties": false
    },
    "SourceFileDiff": {
      "type": "object",
      "properties": {
        "path": {
          "type": "string"
        },
        "change": {
          "type": "string"
        },
        "old": {
          "anyOf": [
            {
              "$ref": "#/$defs/SourceFileInfo"
            },
            {
              "type": "null"
            }
          ]
        },
        "new": {
          "anyOf": [
            {
              "$ref": "#/$defs/SourceFileInfo"
            },
            {
              "type": "null"
            }
          ]
        },
        "unified_diff": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "truncated": {
          "type": "boolean"
        }
      },
      "required": [
        "path",
        "change",
        "old",
        "new",
        "unified_diff",
        "truncated"
      ],
      "additionalProperties": false
    },
    "SourceUpdateWarning": {
      "type": "object",
      "properties": {
        "reason_code": {
          "type": "string"
        },
        "old_description": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "new_description": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "improvement": {
          "type": "object",
          "properties": {
            "round": {
              "type": "integer"
            },
            "index": {
              "type": "integer"
            },
            "reason": {
              "type": "string"
            },
            "protected_reason": {
              "type": "string"
            }
          },
          "required": [
            "round",
            "index",
            "reason"
          ],
          "additionalProperties": false
        }
      },
      "required": [
        "reason_code",
        "old_description",
        "new_description"
      ],
      "additionalProperties": false
    },
    "Update": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "repository": {
          "type": "string"
        },
        "reference": {
          "type": "string"
        },
        "tracking_kind": {
          "type": "string"
        },
        "old_commit": {
          "type": "string"
        },
        "new_commit": {
          "type": "string"
        },
        "status": {
          "type": "string"
        },
        "old_content_hash": {
          "type": "string"
        },
        "new_content_hash": {
          "type": "string"
        },
        "files": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SourceFileDiff"
          }
        },
        "old_audit": {
          "$ref": "#/$defs/Audit"
        },
        "new_audit": {
          "$ref": "#/$defs/Audit"
        },
        "built_audit": {
          "$ref": "#/$defs/Audit"
        },
        "risk_approval_required": {
          "type": "boolean"
        },
        "approvable": {
          "type": "boolean"
        },
        "reason_code": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "linked_projects": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/SourceUpdateWarning"
          }
        },
        "preview_token": {
          "type": "string"
        },
        "dry_run": {
          "type": "boolean"
        },
        "requires_confirmation": {
          "type": "boolean"
        },
        "changed": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        },
        "diff_byte_limit": {
          "type": "integer"
        },
        "omitted_files": {
          "type": "integer"
        }
      },
      "required": [
        "id",
        "repository",
        "reference",
        "tracking_kind",
        "old_commit",
        "new_commit",
        "status",
        "old_content_hash",
        "new_content_hash",
        "files",
        "old_audit",
        "new_audit",
        "built_audit",
        "risk_approval_required",
        "approvable",
        "reason_code",
        "linked_projects",
        "warnings",
        "preview_token",
        "dry_run",
        "requires_confirmation",
        "changed",
        "committed",
        "diff_byte_limit",
        "omitted_files"
      ],
      "additionalProperties": false
    },
    "Migration": {
      "type": "object",
      "additionalProperties": false,
      "required": [
        "version",
        "action",
        "source_state",
        "target_state",
        "journal",
        "preview_token",
        "changed",
        "dry_run",
        "projects",
        "warnings",
        "reason_codes",
        "routers",
        "state_files",
        "control_paths"
      ],
      "properties": {
        "version": {
          "type": "integer"
        },
        "action": {
          "type": "string"
        },
        "source_state": {
          "type": "string"
        },
        "target_state": {
          "type": "string"
        },
        "journal": {
          "anyOf": [
            {
              "type": "string"
            },
            {
              "type": "null"
            }
          ]
        },
        "preview_token": {
          "type": "string"
        },
        "changed": {
          "type": "boolean"
        },
        "dry_run": {
          "type": "boolean"
        },
        "projects": {
          "type": "array",
          "items": {
            "type": "object",
            "additionalProperties": false,
            "required": [
              "project",
              "from",
              "to",
              "state"
            ],
            "properties": {
              "project": {
                "type": "string"
              },
              "from": {
                "type": "string"
              },
              "to": {
                "type": "string"
              },
              "state": {
                "type": "string"
              }
            }
          }
        },
        "warnings": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "reason_codes": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "routers": {
          "type": "array",
          "items": {
            "type": "object",
            "additionalProperties": false,
            "required": [
              "agent",
              "from",
              "to",
              "state"
            ],
            "properties": {
              "agent": {
                "type": "string"
              },
              "from": {
                "type": "string"
              },
              "to": {
                "type": "string"
              },
              "state": {
                "type": "string"
              }
            }
          }
        },
        "state_files": {
          "type": "array",
          "items": {
            "type": "object",
            "additionalProperties": false,
            "required": [
              "from",
              "to",
              "kind",
              "operation",
              "mode"
            ],
            "properties": {
              "from": {
                "type": "string"
              },
              "to": {
                "anyOf": [
                  {
                    "type": "string"
                  },
                  {
                    "type": "null"
                  }
                ]
              },
              "kind": {
                "type": "string"
              },
              "operation": {
                "type": "string"
              },
              "mode": {
                "type": "integer"
              }
            }
          }
        },
        "control_paths": {
          "type": "array",
          "items": {
            "type": "string"
          }
        }
      }
    },
    "BatchReview": {
      "type": "object",
      "properties": {
        "decision": {
          "type": "string"
        },
        "items": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/BatchReviewItem"
          }
        },
        "preview_token": {
          "type": "string"
        },
        "requires_confirmation": {
          "type": "boolean"
        },
        "dry_run": {
          "type": "boolean"
        },
        "committed": {
          "type": "boolean"
        },
        "build": {
          "$ref": "#/$defs/Build"
        }
      },
      "required": [
        "decision",
        "items",
        "preview_token",
        "requires_confirmation",
        "dry_run",
        "committed",
        "build"
      ],
      "additionalProperties": false
    },
    "BatchReviewItem": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string"
        },
        "original": {
          "type": "string"
        },
        "current": {
          "type": "string"
        },
        "proposed": {
          "type": "string"
        },
        "active": {
          "type": "string"
        }
      },
      "required": [
        "id",
        "original",
        "current",
        "proposed",
        "active"
      ],
      "additionalProperties": false
    },
    "ClassificationContext": {
      "type": "object",
      "properties": {
        "prompt_version": {
          "type": "integer"
        },
        "category_reason": {
          "type": "string"
        }
      },
      "required": [
        "prompt_version",
        "category_reason"
      ],
      "additionalProperties": false
    },
    "PiConfirmation": {
      "type": "object",
      "properties": {
        "provider": {
          "type": "string"
        },
        "model": {
          "type": "string"
        },
        "model_default": {
          "type": "boolean"
        },
        "skills": {
          "type": "integer"
        },
        "max_calls": {
          "type": "integer"
        },
        "token": {
          "type": "string"
        }
      },
      "required": [
        "provider",
        "model",
        "model_default",
        "skills",
        "max_calls",
        "token"
      ],
      "additionalProperties": false
    },
    "ProviderStatus": {
      "type": "object",
      "properties": {
        "agent": {
          "type": "string"
        },
        "status": {
          "type": "string"
        },
        "reason_code": {
          "type": "string"
        },
        "planned_calls": {
          "type": "integer"
        }
      },
      "required": [
        "agent",
        "status",
        "planned_calls"
      ],
      "additionalProperties": false
    }
  }
}
```
<!-- cli-json-contract:end -->

Revalidate only the contract:

```sh
cargo test --locked -p kinana --test json_contract
```

The tests deliberately reject extra and missing keys and incorrect types inside nested objects and list items, while accepting changes to paths, times, and key order. Adding a new clap command without a contract/test case fails the inventory check. The contract tests do not call a live model and do not need a network connection.

`search` searches literal AND terms in the name, active description, role, tags, and “when to use” (`when_to_use`), up to 100 results sorted by FTS5 relevance (name 8, description 4, role 2, tags 2, “when to use” 1), then by id. Searching by a tag returns its skill. The “when not to use” (`when_not`) field is not searched and is not stored in the index. When there are more than 100 matches, warnings mentions truncation; exactly 100 does not produce a warning. Do not interpret user FTS or SQL operators. Input: 1–32 parts containing letters/numbers, up to 4096 UTF-8 bytes, without NUL. A missing index (`INDEX_MISSING`) or one out of sync with vault files (`INDEX_STALE`) returns an error with guidance to run doctor --rebuild-index, without an implicit rebuild.

`suggest` reads only the specified project files; signals are reviewable explanations, not model classification. Bundles are sorted by the number of distinct classifications matched in primary skills, then by name; secondary provides no default coverage. With no signals, all bundles and an empty skills list are shown; with signals, matching skills are also shown. A corrupt/large/unusual manifest or symlink is skipped with a warning. Cargo is treated as a backend-api signal, as are Python project/build-system/Poetry; Flutter and Expo/React Native and ios/android map to mobile, React/Next to web-frontend, and Dockerfile to devops. React within Expo alone does not add web-frontend. No writes occur, and no files or agents are executed. Version 6 additions (detected technologies, skill ordering, and the reason for each match) are in the “Classification dimensions” section below.

`init --install-router` returns Init with `router: RouterInstall` present; ordinary init omits it. `changed` describes the need to install or upgrade, even in dry-run, and targets are always the two specified destinations, each with an `action` (version 7): `install`, `upgrade`, or `unchanged`. A matching installation changes nothing. A foreign directory or an owned directory that has been modified/replaced returns ROUTER_CONFLICT and exit code 2; do not overwrite anything other than an unchanged previously owned copy, and do not change other global settings. On failure, preserve what the user modified and mention the recovery path in the error message.

## Kinana migration — version 4 contract

`migrate --dry-run --json` displays the plan without any writes. By default, without --dry-run or --confirm, it displays Migration and returns 2 when there is a change, and 0 when there is no change. --confirm is bound to the preview fingerprint and returns the same report after execution, with dry_run=false and a journal for the recovery path. --rollback uses the same shape with action=rollback. Fields and keys are fixed, and moving the lock file does not add fields to the existing use/status shapes.

Commands read the old state and lock without writing. Modification commands before migration reject with exit code 2 and MIGRATION_REQUIRED. Conflicts/changes to the fingerprint/source/interruption/writer busy reject with exit code 2 and MIGRATION_CONFLICT or MIGRATION_PREVIEW_CHANGED or MIGRATION_CHANGED or MIGRATION_SOURCE_CHANGED or MIGRATION_INCOMPLETE or STATE_CONFLICT or STATE_BUSY. Operational IO/SQLite errors remain exit code 1 under the Error contract. NO_MIGRATION is decision 2 when a nonexistent rollback is requested. No writes occur during reading or preview, and there is no needs_decision field in JSON.

Migration also includes routers for the two owned global destinations, state_files for each item with its operation, permissions, and destination (null for WAL/SHM preserved at the original location and during recovery), and control_paths for all control and recovery paths. In preview, journal is the recovery root; after execution, it is the specific operation directory. Rollback retains the new state in rolled-back-state and does not delete its data.

## Delete a skill or bundle — version 5 contract

References in version 5 through 8 sections to SPEC.md mean the text after applying [phase-8-spec-proposal.diff](phase-8-spec-proposal.diff), a proposal the owner has not approved and that has not been applied to SPEC.md.

Version 5 explicitly adds the `remove` and `bundle delete` contracts under §5.7 of SPEC.md, without changing any existing shape. They are the only two commands that delete from the vault, and they do not write to any project or lock file.

`remove <id>` returns Remove. `removed_paths` are paths relative to the vault root, using `/` separators, for what was or will be deleted, in this order: `skills/<id>`, then `meta/<id>.toml`, then `dist/<id>`, then `dist/.manual/<id>`; the two dist paths are listed only if the generated copy exists. `bundles_changed` contains bundle names from which the skill item was removed, in name order, and is `[]` if no bundle listed it. Paths are for display and do not grant a CLI client permission to delete.

`bundle delete <name>` returns BundleDelete and deletes only `bundles/<name>.toml`.

For both commands, as with `pin`: with `--dry-run`, `dry_run=true`, `changed=true`, and `committed=false`, with no writes (no files, staging, Git, or index); successful execution has `changed=true` and `committed=true` in one commit that can be undone with `undo`. There is no successful result with `changed=false`: a nonexistent target is an error.

| Condition | `code` | Exit code |
| --- | --- | --- |
| Unsafe skill ID (path separator, `..`, absolute path, disallowed characters) | `INVALID_SKILL_ID` | 1 |
| Skill not found in the vault | `SKILL_NOT_FOUND` | 1 |
| Symlink in vault path or at skill directory, meta, bundle file, or dist location | `SYMLINK_PATH` | 1 |
| Skill is enabled in a registered project; message lists project paths, remedy is `unuse` first | `SKILL_IN_USE` | 2 |
| Deletion leaves a bundle rejected by current validation rules; message names the bundle | `BUNDLE_WOULD_BE_INVALID` | 2 |
| Skill directory contains content `undo` cannot restore (nested `.git` directory, file not tracked by Git, unregistered empty directory); message lists paths (version 8) | `SKILL_HAS_UNRECOVERABLE_CONTENT` | 2 |
| Generated copy in dist is modified or not owned | `BUILD_CONFLICT` | 2 |
| Unsafe bundle name | `INVALID_BUNDLE_NAME` | 1 |
| Bundle not found | `BUNDLE_NOT_FOUND` | 1 |
| Vault is not clean or state changed during inspection | `GIT_DIRTY_VAULT` / `BUNDLE_CHANGED` / `ACTIVATION_CONFLICT` | 2 |
| Commit recorded, then index refresh failed | `INDEX_REFRESH_FAILED` | 1 |
| Commit recorded, then private staging directory cleanup failed | `REMOVAL_CLEANUP_FAILED` | 1 |

If a registered project lock cannot be read or validated, `remove` stops with its original error (such as `INVALID_PROJECT_LOCK`, `INVALID_TOML`, or `SYMLINK_PATH`) and the project path in the message, because non-use has not been established. A registered project whose directory is missing, has no lock, or has a lock for another vault does not block deletion. Under current validation rules, a bundle left with no skills is valid; it is saved with an empty `skills` list and appears in `bundles_changed`.

In the last two table cases, the deletion is recorded in Git despite exit code 1; the message says so. Reread `list` or `bundle list` instead of assuming the target remains, and repair with `doctor --rebuild-index` or by removing the mentioned staging directory. `show` and `pin` return `IO_ERROR` with `reason_code: IO_NOT_FOUND` for a nonexistent ID, as before; `remove` uses `SKILL_NOT_FOUND`, the one used by `classify` and `use`.

## Classification dimensions — version 6 contract

Version 6 adds the “technology” (`stack`) and “work stage” (`stage`) dimensions under §3 “Classification dimensions”, §5.3, and §6 of SPEC.md. All changes are additions: no existing key is removed and no type changes. `category` remains a single-value “domain”.

**New fields always present in `Skill`** (that is, in `list`, `search.items`, `show.skill`, and `suggest.skills`):

| Key | Type | Meaning |
| --- | --- | --- |
| `stack` | `string[]` | Values from the `stacks` list in box.toml, in list order; `[]` for a skill without a technology or an old meta file |
| `stage` | `string[]` | Values from the `stages` list, in list order; `[]` when absent |
| `when_to_use` | `string` | “When to use” text from classification, which is searchable; empty text when absent |

`Metadata.classification` and `Metadata.proposal` include `stack` and `stage` only when nonempty (see the removal rule above). `ClassifiedItem` does not change; read the two dimensions after classification from `show` or `list`.

**`dimensions <id> [--stack <value>]... [--stage <value>]... [--clear-stack] [--clear-stage]`** returns Dimensions: `id: string`, `stack: string[]`, `stage: string[]` (the values after modification or in its preview, in list order and without duplicates), `dry_run: boolean`, `changed: boolean`, and `committed: boolean`. The specified option replaces its entire dimension list, and repeating it adds a value; `--clear-*` empties the dimension and cannot be combined with its option; an unspecified dimension remains unchanged. As with `pin`: in a preview, `changed` describes the expected difference and `committed=false` with no writes; a request matching the current state has `changed=false` and `committed=false` without a commit; actual execution makes one commit that can be undone with `undo`. It does not change `classified_by`, the description, the pending proposal, or dist.

**`suggest`** always adds three present keys:

| key | type | meaning |
| --- | --- | --- |
| `stacks` | `string[]` | `stack` values detected from project files, in the order of the box.toml list, and only from it |
| `stack_signals` | `StackSignal[]` | For each signal: `path: string`, `stack: string`, and `reason: string` |
| `matches` | `SuggestMatch[]` | In the same order and count as `skills`: `id: string`, `matched_stacks: string[]`, and `matched_category: boolean` |

Signals: a valid `package.json` maps to `node`; its `react`/`next`/`expo`/`react-native` dependencies map to the value with the same name; `pubspec.yaml` for Flutter maps to `flutter`; `Cargo.toml` to `rust`; `pyproject.toml` to `python`; `Dockerfile` to `docker`; and `Package.swift` or a `*.xcodeproj` / `*.xcworkspace` directory at the project root to `swift`. The meanings of `signals` and `categories` do not change. A skill is shown if it matches a detected technology or detected category, ordered by: descending number of matched technologies, then those also matching the category, then id; thus React skills precede other `web-frontend` skills in a React project. `bundles` ordering remains as before. A symlink in place of the Xcode marker is skipped with a warning.

**Error codes** (all are `Error` in the usual shape):

| case | `code` | exit code |
| --- | --- | --- |
| `stack` value is not in the `stacks` list: in `dimensions`, in `list --stack`, in any metadata write that changes the dimension, or in a saved proposal when `review --accept` or rewriting it | `INVALID_STACK` | 1 |
| `stage` value is not in the `stages` list, in the same places (`list --stage`) | `INVALID_STAGE` | 1 |
| `dimensions` with no option, or an option with `--clear-*` for its dimension | `INVALID_ARGUMENTS` | 1 |
| `stacks` or `stages` list in box.toml or the settings request contains an empty element, leading/trailing whitespace, a control character, or a duplicate | `INVALID_STACKS` / `INVALID_STAGES` | 1 |
| Saving settings that remove a value from the list while a skill or saved proposal still uses it; the message names the values and skill ids | `STACK_IN_USE` / `STAGE_IN_USE` | 1 |
| Vault rows in the index differ from its files, including the “when to use” text, during `search` and `list --query`; no implicit repair | `INDEX_STALE` | 1 |
| Index file has version 1 or 2 but its table columns do not fully match that version's layout, or a write to a version 1 file (beta 0.1.0 index); it is not modified | `INDEX_CONFLICT` | 2 |

`INVALID_STACKS`, `STACK_IN_USE`, and their counterparts come from the core settings path used by the interface (there is not yet a CLI command to edit the two lists); `INVALID_STACKS` / `INVALID_STAGES` also come from `classify` if box.toml is manually changed to an invalid list. A value outside the list in the agent response is not a CLI error: the entire response is rejected as a classification outside its list (`INVALID_AGENT_PROPOSAL` in item warnings), followed by one retry, then fallback to keywords as with other schema errors.

**Classification:** The agent response schema now has ten required fields, adding `stack` and `stage` constrained to the two lists, and `Classify.estimated_tokens.fixed_tokens_per_call` grows accordingly (the instruction text, the two lists, and the schema in the request, plus a second schema copy via `--json-schema`); the `Estimate` and `Calibration` shapes do not change. The keyword fallback adds to `stack` only technologies explicitly named in the original name and description; it does not remove an existing value or write `stage`.

**Index:** Its schema version is now 2, adding a `when_to_use` column, and is written to a separate `~/.kinana/index-v2.db` file built from vault files. The beta 0.1.0 index (`~/.kinana/index.db`, version 1) is neither migrated nor written; beta continues to use it. Details are in the “Release 8 contract” section below and in [migration.md](migration.md).

## Brief index and router text — Release 7 contract

Release 7 adds `list --brief` and adds one key to `RouterTarget`, according to §4 and §6 of SPEC.md. No existing key is removed or changes type. Release 8 adds page keys to `BriefCatalog` (the next section).

**`list --brief [--limit <n>] [--page <n>]`** returns `BriefCatalog`, an object at the root with eight always-present keys:

| key | type | meaning |
| --- | --- | --- |
| `skills` | `BriefSkill[]` | One page of skills after filters, in the same order as `list` (pinned first, then id) |
| `bundles` | `BriefBundle[]` | Bundles ordered by name on the first page, with all members as long as they fit in the page budget (below); `[]` on subsequent pages |
| `bundles_total` | `integer` | Number of all bundles in the vault; greater than the length of `bundles` on subsequent pages and when the page cannot fit them all |
| `total` | `integer` | Number of skills passing the filters across all pages |
| `limit` | `integer` | Page size: 20 by default, or the `--limit` value from 1 to 50 |
| `page` | `integer` | This page number, starting at 1 |
| `pages` | `integer` | Number of pages, at least 1 |
| `hint` | `string` | Message asking to narrow the results and naming the next page if any; says if page text was shortened below 200 characters, if bundles are shown by name and member count only (with `kinana bundle show <name>`), and if not all bundles are shown (with `kinana bundle list`); empty when the page contains everything passing the filters and all bundles in full and its text was not shortened |

`BriefSkill`, all keys always present:

| key | type | meaning |
| --- | --- | --- |
| `id` | `string` | Skill identifier, which is passed to `use` |
| `role` | `string` | Role from classification; empty for an unclassified skill, and a copy of the original description for one classified by keywords. Truncated like `description` |
| `when_to_use` | `string` | “When to use”; empty for one not classified by the agent. Truncated like `description` |
| `when_not` | `string` | “When not to use”, from the meta file; empty for one not classified by the agent. Truncated like `description` |
| `description` | `string` | Active description, truncated to at most 200 characters at a character boundary, ending in `…` if truncated; or to 120 then 60 characters if the page exceeds its budget (below) |
| `category` | `string` | Category |
| `stack` | `string[]` | Technology values in box.toml list order; `[]` if absent |
| `stage` | `string[]` | Work-stage values in list order; `[]` if absent |

`BriefBundle`: `name: string`, `members: integer`, `title: string`, and `skills: BriefBundleSkill[]`. `name` and `members` (bundle member count) are always present. `title` (truncated to 200 characters) and `skills` are present except when the page shows bundles by name and member count only, in which case both are absent; `BriefBundleSkill`: `id: string` and `role: string` (`primary` or `secondary`, the member's priority in the bundle, not the skill role). `agents` and `group` are not shown; `bundle show` and `suggest` show them.

- Accepts all `list` filters (`--stack`, `--stage`, `--category`, `--agent`, `--audit`, `--pinned`, `--state`, and `--query`) together; all supplied filters must match, with the same validation and error codes: `INVALID_STACK`, `INVALID_STAGE`, and `INVALID_AGENT` with exit code 1, and search errors with `--query`. A valid value carried by no skill returns `skills: []`.
- **The full index is not returned in one response.** The limit is enforced in code and applies with or without filters. A page beyond the last is not an error: `skills: []` and `hint` states the number of pages. `--limit` outside 1–50, `--page` less than 1, or either without `--brief`: `INVALID_ARGUMENTS` with exit code 1.
- Filters apply only to `skills`. `bundles` are neither filtered nor paginated: a bundle is what `use <bundle>` activates in full.
- Reads from vault files: works when the index is missing, and writes no index or any other file. Only `--query` goes through search and its index as in `list`; its warnings are written to stderr.
- **Text length limit and page budget:** `role`, `when_to_use`, `when_not`, `description`, and bundle `title` are truncated to 200 characters. The `skills` and `bundles` arrays together do not exceed 1,100 bytes of compact JSON per skill allowed by `limit`. If full bundles do not fit alongside skills with their full text, they are shown by name and member count only, and this is added to `hint` with `kinana bundle show <name>`. Then if skills do not fit alongside them, with bundles charged at no more than a quarter of the budget, all skill text is truncated to 120 characters and then 60, and `hint` says the text was truncated and `kinana show <id>` displays it in full. Finally, bundles are shown in name order to the extent they fit in the remainder, and `hint` states how many of `bundles_total` were shown and that `kinana bundle list` shows them all. Page skills, their order, and the number of pages do not change. `category` is also truncated, and `stack` and `stage` contain only their respective values from `box.toml`, each once and in list order. The identifier and bundle name are not truncated and have no length limit, and the permitted `stack` and `stage` values in `box.toml` likewise have no limit (in count or length, duplicates are shown once); these alone can exceed the budget: a page whose identifiers or permitted values are very long exceeds the limit by the amount over it, and the engine does not remove a skill from the page for that reason. No field is transformed except by truncation and removal of control characters (next item). A character here is a Unicode scalar, so truncation does not split a character but may separate a combining mark from its base character.
- **All text is data** written by skill and bundle authors or the classifier, and is not an instruction to the client. All control characters (Unicode `Cc` category, including C1) and complete terminal sequences are removed from every text in JSON: CSI (`ESC [` through its final character), OSC (`ESC ]` through BEL or `ESC \`), and the two-character sequence; line separators (LF, CR, VT, FF, and NEL) and Tab become spaces. U+2028, U+2029, and direction characters are not control characters and remain in JSON. Text output without `--json` is a `Skills: N of T (page P of Q)` line, then one line per skill (`id`, then category, then `stack=`, `stage=`, `role=`, `use=`, `not=`, and `desc=`, separated by Tab), then `Bundles: M of N` and one line per bundle (`name`, then `title`, then members, or `name` then `members=<count>` in the short display), then a `Hint: ...` line if a message exists; control characters, U+2028, U+2029, bidi override characters U+202A–U+202E, and U+2066–U+2069 are replaced with spaces in it. The text output format is for display and is not a contract.

Measured size on a test vault of 200 agent-classified skills and 8 bundles, using `ceil(bytes / 4)` as the token estimate: before the page limit, the response without a filter was 178,518 bytes (about 44,630 tokens); after it and the text length limit, the default page was 20,912 bytes (about 5,228 tokens), the largest possible page (`--limit 50`) was 45,146 bytes (about 11,287 tokens), and `--stack react` for twelve skills was 14,507 bytes (about 3,627 tokens). With fields of about 30,000 characters in each skill, the default page remains 13,674 bytes (about 3,419 tokens) and the largest page 33,814 bytes (about 8,454 tokens). With 300 bundles with long names and sixty members each, the default page is about 5,618 tokens and contains 29 bundles by name and count, and the largest page is about 13,826 tokens and contains 72. Details and measurement conditions are in §4 of the proposal [phase-8-spec-proposal.diff](phase-8-spec-proposal.diff). Narrow results with filters before requesting a next page.

**`init --install-router`:** `RouterTarget` adds an always-present `action: string`:

| `action` | destination state | `changed` |
| --- | --- | --- |
| `install` | Nothing at the path | `true` |
| `upgrade` | Unmodified owned copy with previously shipped text; replaced with current text by atomic swap | `true` |
| `relocate` | Unmodified owned copy with the current template naming another CLI path (the app moved); the current path is written by atomic swap. `previous_cli_path` contains the old path and is absent for other actions | `true` |
| `unchanged` | Unmodified owned copy with current text | `false` |

`--dry-run` shows the same action and writes nothing. `RouterInstall.changed` is true if at least one destination changed, and `skill_hash` is always the hash of the installed text (template with path). **CLI path (owner decision, 2026-11-17):** `RouterInstall.cli_path` is the full path named by the installed text: the running `kinana` executable, or `kinana` next to the running program (`Kinana.app/Contents/MacOS/kinana` next to the app), after resolving links. It is written in the text as one shell word between single quotes, with each `'` in it written as `'\''`. It is rejected with `ROUTER_CLI_PATH_INVALID` and exit code 2 without writing if it is not absolute or UTF-8, or contains a control character, line separator, or `` ` ``, or exceeds 400 bytes when quoted, or the installed text exceeds 3,584 bytes; and with `ROUTER_CLI_PATH_TEMPORARY` and exit code 2 if the app is at the root of a mounted disk image (`/Volumes/<image>/<name>.app`) or in App Translocation. An app on an external disk (`/Volumes/<disk>/Applications/...`) is accepted. The ownership file for text with a path is version 2 and adds `cli_path` and `template_hash`; beta 0.1.0 considers it a conflict and does not overwrite it (tested with the actual executable). After a successful upgrade, `warnings` may contain the path of a previous copy that changed during the operation and was preserved. A modified owned copy, previous text without an ownership file, foreign directory, or symlink in place of the destination remains `ROUTER_CONFLICT` with exit code 2 and no writes to either destination. The interface settings path shows the upgrade with reason `UPGRADE_ROUTER` in its plan (not CLI output), and its confirmation token covers the displayed action for each destination.

## Owner review decisions — Release 8 contract

Release 8 adds six keys to `BriefCatalog` (`bundles_total`, `total`, `limit`, `page`, `pages`, and `hint`, in the previous section) and a `members` key to `BriefBundle`, and changes behaviors without changing the shape of any other output. The sole exception to the rule against removing keys: `title` and `skills` are absent from `BriefBundle` when the page displays bundles by name and member count only. Release 7, which added them, was not shipped in any release (beta 0.1.0 was on release 4), so no published client depends on their presence. No key's type changes. The only new error code is `SKILL_HAS_UNRECOVERABLE_CONTENT` (below); `INDEX_MIGRATION_FAILED`, documented in release 6, is no longer emitted because in-place migration was canceled.

**Index file:** The value of `index` in `Init`, `Doctor`, and `Rebuild` is now the path `~/.kinana/index-v2.db`. After upgrading from beta 0.1.0, the first command that writes this file builds it from the vault files and does not change `~/.kinana/index.db` (the beta index) by even one byte. What the client sees:

| Case | Output |
| --- | --- |
| First write command after upgrade, including `scan` | Succeeds as usual; the index is built beforehand without being mentioned in its output |
| `list`, `search`, `show`, `report`, `health`, `suggest`, `status`, `groups`, `bundle list`, and `bundle show` before the index is built, with or without `--dry-run` (0.7) | The index is not built and nothing is written. `search`, `list --query`, and `show` return the same output they return after the build |
| `doctor`, `outdated`, and previews without confirmation before the index is built (0.7, owner decision 2026-11-30): `doctor --repair`, `review` without a decision, `review <id>... --accept`, `classify` for multiple skills without `--yes`, `adopt` without `--yes`, `refresh-audit`, and `update` without `--confirm` | The index is not built and nothing is written. Output is as after the build, except in the next row, and `doctor` and the `adopt` preview read the in-memory copy. Full table in [0.7-read-commands.md](0.7-read-commands.md) |
| `update <id>` without `--confirm`, and `refresh-audit` without `--confirm` when the audit changes, before the index is built (0.7) | `INDEX_MISSING` with exit code 1 and no writes, as they behave with `--dry-run`. They used to build the index and return the preview with exit code 2. Their token binds to the index file, so it cannot bind to a file that does not yet exist |
| A command with `--dry-run` that needs the index before it is built (`use`, `remove`, and others) | `INDEX_MISSING` with exit code 1, with no writes |
| `search` or `list --query` after beta has changed the vault | `INDEX_STALE` with exit code 1, pointing to `doctor --rebuild-index` or any command that changes the vault; search does not write the index |
| Foreign or unknown file in `index-v2.db` | `INDEX_CONFLICT` with exit code 2; it is not modified or built over |
| Writing to a version 1 file, including `doctor --rebuild-index` | `INDEX_CONFLICT` with exit code 2; it is not modified |

In the legacy `~/.skillsbox` case (read-only before `migrate`), the index path remains `index.db`; search responds from its existing columns without “when to use” and writes nothing.

**`undo`:** Returns `SKILL_IN_USE` with exit code 2 if undoing the latest commit would remove a skill enabled in a project registered to this vault, during execution and with `--dry-run`, before any writes. The message names the skill and projects and says to run `unuse` for each project before undoing. The `Undo` shape does not change except for the optional field below.

**`build`, `undo`, and Finder files (owner decision 2026-11-17):** Before checking the hash, both commands look for Git-untracked `.DS_Store` files at any depth inside `skills/<id>/`. If deleting them makes the skill directory hash exactly equal the recorded `content_hash`, they are the only difference: they are deleted from disk and listed by the optional `finder_files_removed` field in `Build` and `Undo` using paths relative to the vault, and the text output lists them on a final line using the unified escaping format (below in `doctor`); the JSON field contains the paths as is. Under `--dry-run`, the field lists what would be deleted and nothing is deleted; validation proceeds as if they were deleted. Nothing is deleted until the command is proven entirely valid without them; a rejection from `undo`, such as `UNDO_UNMANAGED_COMMIT` or `SKILL_IN_USE`, leaves them in place. Any other difference in the skill retains `SOURCE_HASH_MISMATCH` and deletes nothing. A tracked `.DS_Store` is part of the imported skill and is not deleted. Deletion is not a commit because the files are untracked, so `undo` does not restore them. The hash definition is unchanged, so beta 0.1.0 computes the same hash; other commands reject as before and delete nothing. The field is absent when there is nothing to report, and internal `build` in other commands does not add it. **`use` (owner decision, round six):** If untracked `.DS_Store` files are the only difference in the required skills, the `SOURCE_HASH_MISMATCH` message lists their paths using the unified escaping format and suggests `kinana build` with only those skill IDs; with any other difference the message remains as before with no suggestion. The code and exit code do not change, and `use` writes nothing.

**`remove` and content not restored by `undo`:** A `.git` directory at any depth inside `skills/<id>/`, a file not tracked by Git, or an empty directory not recorded by a meta file stops `remove` with `SKILL_HAS_UNRECOVERABLE_CONTENT` and exit code 2, during execution and with `--dry-run`, before any writes and before checking vault cleanliness. The message lists up to ten paths. An untracked `.DS_Store` inside a skill directory is not content for this check, does not make the vault unclean, and is deleted with the skill (owner decision 2026-11-17). The `Remove` shape does not change.

**`doctor` and interrupted changes:** `checks` includes a new check `name: "interrupted_change"` and `reason_code: "DOCTOR_INTERRUPTED_CHANGE"`. It fails if vault files differ from the latest commit, if staging directories whose names begin with `.skillsbox-` remain at the vault root or in `dist/` or `.git/`, if a skill in `skills/` and `meta/` does not match, or if a generated copy remains in `dist/` without its skill; a skill without a generated copy (a vault not yet built) does not make it fail. Its message lists only what was found and prints neither any shell command nor the vault path (owner decision, round six): files that differ from the latest commit, missing empty directories recorded by a meta file in it, paths replaced by something else and which must be moved first, files not in the latest commit that remain in place, and staging directories. It suggests `kinana doctor --repair` to preview restoring only the differing files, not the whole vault, and then `kinana build`. Each name uses one escaping format: `\` is written as `\\`, and every character that could make a name appear to be another name or change its line is written as `\u{..}`: control characters, directional characters, line and paragraph separators, invisible and formatting characters (soft hyphen, zero-width characters including joiners and non-joiners, word joiner, variation selectors, tags, and Hangul fillers), and every space other than ordinary ASCII space. Lookalike letters from other scripts are not escaped. The list stops at ten and reports the number remaining (§5.7 of SPEC.md); its failure sets `healthy: false` and exit code 1 like any check. The `Doctor` shape does not change.

**`classify` stopped (owner decision, round eight):** An optional `stopped` field in `Classify`, in release 8, appears when execution stops before the last skill: `reason_code` is `CANCELLED` (cancellation by the app), `AGENT_USAGE_LIMIT` (Claude Code usage limit), or `AGENT_CREDIT_EXHAUSTED` (credits exhausted); `message` is fixed text that may mention when the limit resets; `classified` is the number of saved skills; and `remaining` is the IDs of skills not classified, in their order. Completed skills are saved in one commit (`committed: true`) and none are removed; the skill in progress when stopped and the rest are untouched, and no keyword classification is saved for them. `agent_calls` counts every model call that started, including an interrupted one. Exit code is 0, and the stop reason is written to stderr. Other Claude errors (timeout, invalid response) fall back to keywords as before.

**`doctor --repair` (owner decision, rounds four and six):** New `DoctorRepair` shape, in release 8. Without `--confirm` (or with `--dry-run`), a preview writes nothing: `dry_run: true`; full lists with no ten-item limit: `restore` (paths in the latest commit that differ in the index or on disk, restored from it), `unstage` (staged but not in it, removed from the index and kept on disk), `recreate_directories` (empty directories recorded by a meta file in the latest commit), and `staging_removed` (staging directories `.skillsbox-`, moved to the backup and not deleted); `blocked` and `untracked` are untouched. `preview_token` has the form `YYYYMMDDTHHMMSSZ.<64 hex>` and is empty when nothing will be repaired; `backup_directory` is `~/.kinana/repair-backups/<same timestamp>`, and `null` when nothing will be repaired. `--confirm <token>` takes the writer lock and rebuilds the plan; any change in the latest commit, Git index, bytes of any path in the plan, their types or permissions, or a token not in this format is rejected with `DOCTOR_REPAIR_STALE` and exit code 2, without any writes. Then, before the vault is touched, `~/.kinana` is created if absent (0700), and the following are copied to `backup_directory`: tracked files in `restore` that exist on disk, at their paths under `vault/`; content held only by the Git index (staged content that differs from the latest commit), for each path in `restore` and `unstage` under `index/`; `.git/index` as `git-index`; and staging directories under `stages/` (links are copied as links and not followed), along with `MANIFEST.txt` containing the hash and original permissions of every file. Directories are 0700 and files are 0600, and each copy is verified. Failure at any step returns `DOCTOR_REPAIR_BACKUP_FAILED` and exit code 2, with the vault unchanged. Then paths are passed to `git restore` via `--pathspec-from-file` with NUL delimiters and `--literal-pathspecs`, without a shell; next, the empty directories are created, staging directories are deleted after being copied, and the vault index is rebuilt if a file changed. If Git fails midway, `GIT_ERROR` is returned with a message naming the backup directory. Output has `dry_run: false`, `backed_up` for copied files, `after` with the full `doctor` report after repair, and exit code 0. No new commit is made, and Kinana does not delete the backup directory. It does not delete files untracked by Git outside staging directories or change Git history; files inside a staging directory move with it and do not appear in `untracked`. A staging directory counts only inside a real directory (the vault root and `dist/` and `.git/` when they are not links), and a staging directory that is a link is moved as a link without reading its target. Any failure after the vault is touched names the backup directory and asks the user to run `kinana doctor`. `--repair` cannot be combined with `--rebuild-index`, and `--confirm` requires `--repair`. Text output lists every path in the unified escaping format and ends with the line `kinana doctor --repair --confirm <token>` alone.

**Pending agent proposal:** `stack` and `stage` remain in `metadata.proposal` in JSON as documented in release 6. Their storage in the meta file is now in the `[proposal_dimensions]` table beside `[proposal]`, so beta 0.1.0 reads the vault and the proposal remains pending (§3 of SPEC.md). The table is not part of any JSON output.

Classification computes the context overlap cost for each skill based on its category. It displays `fixed_tokens_total` as the sum of request costs and `fixed_tokens_per_call` as their average rounded up.

## Version 0.3 — Release 9 contract

0.3.0 ships the release 9 contract. `x-current-release` identifies the current release and contract; the baseline schema for release 8 remains pinned to 0.2.0. The owner accepted the additions on 2026-11-19. No existing keys are removed and their types do not change except where explicitly stated. The corresponding SPEC text is applied to SPEC.md (batches 1–4).

**Batch 1 — `review <id> <id>... --accept [--confirm <token>]`** returns `BatchReview`: `decision` (`"accept"`), and `items` in the order IDs were passed, each with `id`, `original` (SKILL.md description), `current` (active description before acceptance), `proposed`, and `active` (`improved` after execution), plus `preview_token` in the form `r1.<64 hex>` that does not change with ID order, and `requires_confirmation`, `dry_run`, `committed`, and `build`.

| Case | Exit code | Writes |
| --- | --- | --- |
| Without `--confirm` | 2, `requires_confirmation: true` | None |
| Without `--confirm` with `--dry-run` | 0 | None |
| Matching `--confirm` with `--dry-run` | 0, `requires_confirmation: false` | None |
| Matching `--confirm` | 0, `committed: true` | One commit, reversible with `undo` |
| Token does not match current state | `REVIEW_PREVIEW_CHANGED` with code 2 | None |
| Skill has no proposal | `NO_DESCRIPTION_PROPOSAL` with code 2; message names the ID | None |
| Proposal source changed | `PROPOSAL_SOURCE_CHANGED` with code 2 | None |
| Duplicate, more than 200, or multiple IDs without `--accept` | `INVALID_ARGUMENTS` with code 1 | None |

A single ID without `--confirm` remains unchanged under the previous `Review` contract. A single ID with `--confirm` follows `BatchReview`.

**Batch 2 — Classification quality:**

- `Proposal.category_reason` (`string`, optional): the agent's reason for choosing the category, up to 160 characters. Absent from older proposals. Stored in `[proposal_dimensions]` beside `[proposal]`, not inside it.
- `Metadata.classification_context` (`ClassificationContext`, optional): `prompt_version` (`integer`; the prompt sent: 1 with names only, which is what the product sends until the evaluation gate passes, and 2 with definitions) and `category_reason`. Absent after keyword classification, for classifications older than 0.3, and when the classification it was written for changes (editing the category or reclassifying from a version that does not know the table). Stored in `[classification_context]` with a `binds` hash not exposed in JSON.
- The agent response schema now has 11 fields: `category_reason` is required, `maxLength` 160. A response without it returns `INVALID_AGENT_PROPOSAL`, as with any missing field.
- New codes when saving settings and before any classification call: `INVALID_DEFINITION`, `UNKNOWN_DEFINITION_KEY`, and `DEFINITIONS_TOO_LARGE`, all with code 1 and no writes.

**Batch 3 — Codex and `auto` behavior:**

| Request | Previous (0.2) | 0.3 |
| --- | --- | --- |
| `classify --agent codex` (with or without `--dry-run`) | Keyword classification with `AGENT_CODEX_UNSUPPORTED` as a warning, code 0 | `AGENT_CODEX_UNSUPPORTED` error with code 2 before any read, write, or call. The code is the contract; `message` is fixed English text for the CLI (“Codex is not supported for classification: Kinana cannot guarantee that it does not read files on this computer. …”), and the UI translates the code and does not display the message |
| `classify` without `--agent` (`auto`) | Keywords with `AGENT_CODEX_UNSUPPORTED` | (a) Claude is not on the device (`AGENT_EXECUTABLE_NOT_FOUND` or `AGENT_PLATFORM_UNSUPPORTED`): with Pi enabled, it moves to Pi after confirmation (`PI_CONFIRMATION_REQUIRED` first, with no run or writes beforehand), and a Pi failure after that stops with `AGENT_AUTO_UNAVAILABLE`, not keywords (owner correction 2026-11-18). With Pi disabled: execution stops with code 2, and the reason is in `stopped.providers`. If `claude` exists but fails the trust conditions (inside the vault or source, a directory another user can write to, or available only through a relative `PATH` entry), report `AGENT_EXECUTABLE_UNTRUSTED` and treat it as case (b), not (a); do not run it. Claude that responded during the run and then disappeared also follows (b). (b) Claude exists but did not succeed (trust, isolation, capabilities, or stopped by usage limit, credits, or login): use Pi if enabled, otherwise stop execution: `stopped.reason_code = "AGENT_AUTO_UNAVAILABLE"`, code 2; skills completed before that are saved in one commit, and this skill and the rest receive no writes. After stopping Claude, do not call it again in the same run |
| `--agent claude` | Claude, then keywords on visible failure | Never falls back to keywords: provider failure, including Claude being absent, stops execution with `stopped.reason_code = "AGENT_CLAUDE_UNAVAILABLE"`, code 2, and `stopped.providers` gives the reason. Completed skills are saved and the rest receive no writes. A stop due to usage limit, credits, or login retains its code (`AGENT_USAGE_LIMIT`, `AGENT_CREDIT_EXHAUSTED`, or `AGENT_NOT_LOGGED_IN`), exit code 2, and `stopped.providers` marks the provider `failed` with that same code (2026-11-18). The same applies to `--agent pi` |
| `--agent keywords` | — | The only keyword path |

- `Classify.providers` (`ProviderStatus[]`, absent with `keywords`): providers in order. Each has `agent`, `status` (`planned`, `failed`, `disabled`, or `unsupported`), optional `reason_code`, and `planned_calls`. With `auto`: Claude `planned`, then Codex `unsupported` with `AGENT_CODEX_UNSUPPORTED` and 0 calls.
- `ClassifyStop.providers` (appears with `AGENT_AUTO_UNAVAILABLE`): same status, with Claude `failed` (`planned_calls` is the batch plan as displayed, not actual calls; actual calls are in `agent_calls`) and a code for its failure reason, such as `AGENT_EXECUTABLE_NOT_FOUND`, `AGENT_CAPABILITY_UNPROVEN`, or `AGENT_TOOLS_NOT_ISOLATED`.
- `estimated_agent_calls` also counts Claude calls with `auto`, so batch confirmation (`--yes`) is required as with `claude`.
- `Classify.skipped` (contract 10): appears if skills remain unclassified because of `INVALID_AGENT_PROPOSAL` after the second attempt or `AGENT_TIMEOUT`, or `AGENT_OUTPUT_LIMIT` from Pi without retry (owner decision 2026-12-02, item 44; new value, same shape), and, from 0.8, from Claude as well (`agent: "claude"`, `attempts: 1`) with `--agent claude` and `auto`, instead of stopping with `AGENT_CLAUDE_UNAVAILABLE` or `AGENT_AUTO_UNAVAILABLE`. Each entry has `id`, `agent`, `reason_code`, and `attempts`, in the order skills were processed. No proposal or modification is saved for them; successes remain in `items` and are saved in one commit. If execution reaches the end with skipped entries, it returns the `Classify` report and code 2 without `stopped`. If it stops later, `stopped.remaining` includes every unclassified skill, including skipped ones, and `stopped.classified` is the number of saved skills. Attempts for skipped skills count in `agent_calls`.
- `stopped.reason_code` values that prompt the user (exit code 2, with the two choice buttons in the dialog): `AGENT_AUTO_UNAVAILABLE`, `AGENT_PI_UNAVAILABLE`, `AGENT_CLAUDE_UNAVAILABLE`, `PI_CONFIRMATION_REQUIRED`, `AGENT_USAGE_LIMIT`, `AGENT_CREDIT_EXHAUSTED`, `AGENT_NOT_LOGGED_IN`, and `AGENT_MODEL_UNAVAILABLE` (Pi only, 2026-11-19) (`STOPS_THAT_ASK` in core). `CANCELLED` remains code 0. CLI prints a fixed warning to stderr, and the dialog displays the reason.
- `ClassifiedItem.attempts` is now the total provider calls for the skill (Claude then Pi), and `agent_calls` is the total for the whole run.
- **Settings:** `classification_agent` accepts `claude`, `auto`, and `keywords`. A legacy `codex` value in `box.toml` is read as is and can still be saved as long as it has not changed. Selecting it again is rejected with `AGENT_CODEX_UNSUPPORTED`.

**Batch 4 — Experimental Pi (off by default):**

- New `classify --agent pi`. With Pi off: `AGENT_PI_DISABLED` with code 2 before any read or write. With Pi enabled: if Pi fails at the provider level, execution stops with `stopped.reason_code = "AGENT_PI_UNAVAILABLE"`, code 2, and `stopped.providers[0].reason_code` gives the reason. No fallback to keywords.
- Possible Pi reasons in `reason_code`:
  - `AGENT_VERSION_UNVERIFIED`: version not reviewed; no text was sent to it.
  - `AGENT_PACKAGE_UNVERIFIED` (2026-11-18): a file in the reviewed, hash-pinned installed package changed, is missing, or is not a regular file; there is an extra file in the installed tree; or `pi` does not point to the reviewed executable. Checked before running Pi at all, even before `--version`.
  - `PI_APPEND_SYSTEM_FILE` (2026-11-19): Pi's additional instruction file `APPEND_SYSTEM.md` exists where Pi 1.5.2 looks for it (`PI_CODING_AGENT_DIR`, otherwise `~/.pi/agent`; and `.pi` in the empty working directory), or it could not be checked. Checked before running Pi at all, even before `--version`, by entry name alone without reading its contents. Pi was not run and no text was sent to it. The message names the file path and says how the user can bypass it (rename or temporarily move it during classification).
  - `AGENT_TOOLS_NOT_ISOLATED`: a tool event, `toolCall` block, message whose role is neither `user` nor `assistant`, missing or nonconforming first `system` message (2026-11-19: it is runtime evidence for Pi tools such as Claude's `init`, so only `agent_start` and `turn_start` may precede it; a log ending without it is rejected; its condition: exactly once, no special text, with exactly two sections, `preamble` matching the Kinana prompt and `cwd` for the Pi directory, and `toolsAdded` empty or absent), a second `user` message in an attempt, unknown event type, `entry_appended` whose entry is not a message that passes validation, `queue_update` with a nonempty queue, a field in either that 1.5.2 does not send, or missing session header. The process is stopped immediately without retry, and the message gives the event and reason. Type table in section 8 of `docs/pi-classification-proposal.md`.
  - `AGENT_CONNECTION_FAILED` (2026-11-19): a Pi request to the model provider failed, so Pi started an automatic retry (`auto_retry_start`). Rejection and stop are exactly as for `AGENT_TOOLS_NOT_ISOLATED`: the process was stopped before retrying, no retry by Kinana, and nothing it returned was used. Only the reason changes.
  - `INVALID_AGENT_PROPOSAL` after one additional attempt, `AGENT_TIMEOUT`, and `AGENT_OUTPUT_LIMIT` (output exceeded Pi's limit based on request length, without retry; 2026-12-02, item 44): recorded for the skill in `skipped` when classifying via named Pi, and execution continues with the next skills.
  - **Known Pi errors (2026-11-19):** become fixed codes like Claude's codes, stop the entire run without retry or writes, and raw Pi text is never shown (not in JSON, stderr, or the dialog). Matched from `errorMessage` in Pi's error response, or from the last non-warning line on stderr when Pi exits before running; the text is matched inside the stderr reader and then discarded:
    - `AGENT_NOT_LOGGED_IN`: not logged in, session ended, or refresh rejected (as in the live test).
    - `AGENT_USAGE_LIMIT` and `AGENT_CREDIT_EXHAUSTED`: provider usage limit or credits. Pi first retries an ordinary 429, which becomes `AGENT_CONNECTION_FAILED`.
    - `AGENT_MODEL_UNAVAILABLE` (new): the model in Pi settings is unavailable to Kinana.
    - With `--agent pi`, the code becomes `stopped.reason_code` with exit code 2. With `auto`, the Pi reason is in `stopped.providers` under `AGENT_AUTO_UNAVAILABLE`.
  - `AGENT_EXIT_FAILED` (any unknown error), `AGENT_EXECUTABLE_NOT_FOUND`, and other known process codes.
- With `auto`: `providers` now has three entries in order. Claude `planned`. Then Pi: `fallback` (and `planned_calls` is the maximum it might add if Claude fails) when enabled, otherwise `disabled` with `AGENT_PI_DISABLED`. Then Codex `unsupported`.
- `classified_by` can be `"pi"`.
- `estimated_tokens.calibration` is `null` with `--agent pi`: the estimate covers only request text and is not calibrated.
- **Pi confirmation in `auto` (2026-11-18):** `classify [--confirm <token>]`. Before Pi's first call in a run, explicit confirmation is required:
  - The preview (`--dry-run`) for an `auto` run with Pi enabled has `pi_confirmation` (`PiConfirmation`): `provider`, `model`, `model_default` (contract 11, below), `skills`, `max_calls` (twice the number of skills: a call and an additional attempt), and `token` in the form `pc3.<64 hex>` (was `pc2.` before contract 11; from 0.8 `pc3.<agent>.<64 hex>`, see “item 02” below). The token binds Pi settings, `--full`, and each skill by its ID and hash of what will be sent to Pi (selected text and file names), and does not change with skill order (owner decision 2026-11-19).
  - A run without `--confirm` that reaches a skill Claude did not classify stops before running Pi with `stopped.reason_code = "PI_CONFIRMATION_REQUIRED"`, code 2, and `pi_confirmation` for remaining skills (`stopped.remaining`), with Pi in `stopped.providers` in `fallback` status and reason `PI_CONFIRMATION_REQUIRED`. Completed skills are saved; the rest receive no writes. Lack of confirmation means rejection.
  - `--confirm` with a token that does not match current settings, skills, their content, and `--full`: `PI_CONFIRMATION_CHANGED` error with code 2 before any call. `--confirm` with non-`auto` or with Pi disabled: `INVALID_ARGUMENTS` with code 1.
  - Explicit `--agent pi` does not need this confirmation: it is the user's own choice.
- New settings code: `INVALID_PI_SETTINGS`. The `[classification_pi]` table in `box.toml` is written only when enabling or modifying Pi, and contains `enabled`, `provider`, `model`, `thinking`, and `account`. Enabling Pi without an explicit `provider` is rejected with `INVALID_PI_SETTINGS` when saving, and during `classify` with `--agent pi` or `auto` when Pi is enabled (preview and execution), before any run, with code 1 and no writes (2026-11-18). The model became optional in contract 11 (below).

**Contract 11 — approved r5 proposals (owner decision 2026-11-24, r7):**

Raises `x-current-release` contract to 11. Additions are from [docs/0.3-r5-proposals](0.3-r5-proposals/), each in its own commit.

- **Pi: providers and models, model optional** ([01](0.3-r5-proposals/01-pi-models-json.md)):
  - **`pi_confirmation`** (in `classify --json`): new required field `model_default: boolean`. `model` is the model that will always be passed to Pi (the selected model, or Pi's provider default when `model_default` is true), and is never empty. Token prefix `pc3.` replaces `pc2.`; the old `pc2.` token is rejected with `PI_CONFIRMATION_CHANGED` (code 2, no writes).
  - **`PI_CONFIRMATION_REQUIRED` stop message** names “(Pi's default for this provider)” after the default model. The code and other fields are unchanged.
  - **`INVALID_PI_SETTINGS`:** an empty model alone is no longer a reason for it. Empty provider with Pi enabled, empty model for a provider without a default in the verified Pi release, and invalid formats remain reasons. `@` is now accepted in the model.
  - **`box.toml` `[classification_pi]`:** `model` may be empty or absent with `enabled = true`.
  - **Desktop only (no CLI command):** bridge command `pi_models` returns `{version, providers: [{id, models: [{id, context, max_out, thinking, images}], default_model: string|null, default_listed: boolean}], skipped_rows}`, or an error with a fixed code: current gate codes (`AGENT_EXECUTABLE_NOT_FOUND`, `AGENT_PACKAGE_UNVERIFIED`, `AGENT_VERSION_UNVERIFIED`, `PI_APPEND_SYSTEM_FILE`, among others), `AGENT_TIMEOUT`, `AGENT_EXIT_FAILED`, and new `PI_MODELS_UNREADABLE`.

- **Automatic description approval** ([02](0.3-r5-proposals/02-auto-approve-json.md); scope in SPEC §5.3 item 4b: non-high-risk skills, r6):
  - **`classify --json`:** new optional `auto_approved: {ids: string[], commit: string}` field, appears only when at least one description was approved. `ids` in report order, and `commit` is the approval commit (after the classification commit, if any). `warnings` may contain a line beginning with `AUTO_APPROVAL_FAILED:`. Other fields are unchanged, and `committed` concerns the classification commit: it may be `false` with `auto_approved` when classification did not change a file (proposal matches pending one). CLI no longer writes an `AUTO_APPROVED:` notice; text output reports approval on a line `Approved automatically: …`.
  - **Reclassifying a skill with an approved description (r6):** a proposal matching the selected description needs no new field: `proposal_created = false` for a skill classified by a provider (`classified_by` is not `keywords`), and its `warnings` contains `The proposed description matches the one you chose; nothing waits for review.`
  - **Behavior:** non-dry `classify` with a provider may end with an approval commit after the classification commit. A subsequent `undo` reverts only the approval.
  - **`box.toml`:** new top-level `auto_approve_descriptions` key (boolean, default true, written only as false). Beta 0.2 reads the vault with it (coexistence test), and deletes it when saving settings, re-enabling the feature. **Since 2026-12-05 (KIN-27, owner decision):** default false, written only as true. A vault that has not written it becomes disabled after updating. Earlier versions (0.7 and before) interpret absence as enabled (known limit, pending owner decision). **Since 0.9 (owner decision 2026-12-05 after RC2, and 0.9 command on 2026-12-06):** it is always written with its value, including `false`: a new vault gets the value; a vault written by an earlier release without the line gets `auto_approve_descriptions = false` in a separate commit (`Record auto_approve_descriptions = false in box.toml`) before its first commit written by 0.9; and turning it off after it has run writes `false` instead of deleting the line. JSON contract unchanged. Details in SPEC §5.3, and tests `auto_approval_explicit.rs` and `beta_auto_approval_explicit.rs`.
  - **Saving settings (desktop):** `auto_approve_descriptions?: boolean` in the `save` action; omission preserves the current value.
  - **Desktop:** bridge command `undo_auto_approval(commit)` reverts only if `commit` is HEAD; otherwise `AUTO_APPROVAL_NOT_LATEST`.

- **Displaying audit finding reasons: names and forms** ([04](0.3-r5-proposals/04-audit-forms-json.md); text in SPEC §8 after the finding record):
  - **Each audit finding record** (`AuditFinding`: `metadata.audit.details[]` in `show --json`, and scan, import, and update reports that include the audit): new optional `forms: string[]` field, for `secrets` findings only and absent when empty. Two fixed values replace a literal value: `literal secret value (hidden)` and `private key block (hidden)`.
  - **Storage:** written to `[audit]` in `meta/<id>.toml` with the finding. Beta 0.2 reads and ignores it (no `deny_unknown_fields` on the record), and removes it if it rewrites the audit.
  - **No change** to `rules_version`, levels, `reason_code`, or `excerpt`.

**Changes after independent review of batches 2 and 3:**
- `classify --agent codex` is now rejected before taking the state lock and before any index build.
- `auto` preview shows each skill's current classification, as in `claude` preview, not keyword classification.
- `AGENT_AUTO_UNAVAILABLE` and `AGENT_PI_UNAVAILABLE` messages ask to classify only the remaining skills (`stopped.remaining`).
- A validly shaped response that fails the second validation also stops `auto` and Pi, instead of saving with keywords.
- Agent `category_reason` cannot be empty (`minLength` 1).
- A definition value no longer in its list (left by 0.2) is ignored in request and preview, removed on first save, and does not stop classification.
- `UNKNOWN_DEFINITION_KEY` is rejected only for a key absent from both the old and new lists.

**Audit precision — rules version 3 (2026-11-20):**

- **`Audit.rules_version`:** becomes `3` for new audits. An audit saved under an older version remains as is until an explicit rescan. Rules in [the proposal](audit-rules-precision-proposal.md), results in [0.3-audit-precision-results.md](0.3-audit-precision-results.md).
- **New command `refresh-audit [--confirm <token>]`** returns `RefreshAudit`:
  - `rules_version` and `older`: audits saved under older rules, including version 0.
  - `raised` then `lowered` (`LevelChange`: `id`, `from`, and `to`), sorted by ID, and `unchanged`.
  - `changed`, `preview_token`, `requires_confirmation`, `dry_run`, and `committed`.

| Case | Exit code | Writes |
| --- | --- | --- |
| Without `--confirm`, no audit changes | 0, `changed: false` | None |
| Without `--confirm`, audits change | 2, `requires_confirmation: true` | None |
| Matching `--confirm` with `--dry-run` | 0, `committed: false` | None |
| Matching `--confirm` | 0, `committed: true` | One commit with only changed audits, reversible with `undo` |
| Token does not match state | `SETTINGS_PREVIEW_CHANGED` with code 1 | None |

**Environment audit precision — rules version 4 (r3 proposal, 2026-11-23; owner approval 2026-11-25):**

- **`Audit.rules_version`:** `4` for new audits since r3, remains 4 by owner decision. An audit saved at an older version remains as is until an explicit rescan (`refresh-audit`).
- **The `AuditFinding` shape does not change.**
- **`reason_code` for forced recursive deletion:** `AUDIT_RECURSIVE_DELETE_STRONG`, under rule `destructive`.
- `line` and `end_line` are meaningless (null) for a reason not located on a line, and `excerpt` is null when it may contain sensitive information.
- Rules in SPEC §8 (secrets rule row), and contract text from [the proposal](0.3-r3-proposals/05-audit-json.md).

### A1 — Excerpt policy (approved 2026-11-26)

Audit rules version 5. A previous audit retains its version, level, reasons, locations, and forms when read, and all its excerpts return JSON null until an explicit rescan. The current audit returns null if an excerpt is redacted. This applies to the direct Audit object and to nested details and previews. Field shape and contract number remain fixed.

### A1 — Rules version 6 (owner decision 2026-12-02, items 16 and N2 in 0.7)

`Audit.rules_version` becomes `6` for new audits, with rules in SPEC §8 (“Excerpt redaction”). Field shape and contract number remain fixed. A stored finding path or a line in `findings` containing a token-like or URL-like form redacted by N2 is read with its path empty and the line dropped; a path containing URL credentials is also read that way. An audit saved at version 5 or earlier is counted by `refresh-audit` under `older`, and its excerpts return null on read until an explicit rescan. Published 0.6.1 reads a version 6 audit without error or writes (`crates/cli/tests/beta061_rules_version.rs`).

### Item 7 — Rules version 7 (0.10, owner decision 2026-12-08)

`Audit.rules_version` becomes `7` for new audits. New rule in `AuditFinding.rule`: `dynamic_context`, strong finding only (`strength: "strong"`, `level: "risky"`, `reason_code: "AUDIT_DYNAMIC_CONTEXT_STRONG"`), for a command run by Claude Code when loading a skill (`` !`…` `` and ```` ```! ````; SPEC §8, “Static check at import”). `rule` is free text in the schema, so field shape and contract number do not change (implementer recommendation, pending owner). `RISKY_ACTIVATION_REQUIRES_CONFIRMATION` details (`activation_preview.risky[].details`) carry this rule like other strong rules. An audit saved at version 6 or earlier is counted by `refresh-audit` in `older`; rescanning it raises a skill with this command to `risky`. Published 0.8.0 and 0.9.0 read a version 7 audit with this rule without error or writes, while each CLI continues to reject enabling the skill, and their `refresh-audit` preview does not count it as old and shows it lowered to their rules' level (`crates/cli/tests/beta_rules_version_7.rs`, ignored by default).

### Item 10 — Rules version 8 (0.11, owner directive 2026-12-09)

`Audit.rules_version` becomes `8` for new audits. Field shape and contract number remain fixed; no new code or field. The `dynamic_context` rule keeps the same `reason_code`, `strength`, and `level`; what changed is when the variable is counted (SPEC §8, `dynamic_context` row): `` `$1! `` and ```` ``$1! ```` are not counted. An audit saved at version 7 is old and counted by `refresh-audit` in `older`; rescanning it may lower a skill to `clean` (shown in `lowered` before confirmation). Published 0.8.0, 0.9.0, and 0.10.0 read a version 8 audit without error or writes, while each CLI continues to reject enabling a skill whose saved audit is risky, and their `refresh-audit` preview does not count it as old and shows levels according to their rules (`crates/cli/tests/beta_rules_version_8.rs`, ignored by default, replaces `beta_rules_version_7.rs`).

### R03 — Resume rollback (approved 2026-11-26)

Migration report remains version 1 and JSON shape is fixed. The existing status field distinguishes restore from restored in rollback preview. The existing cursor returns MIGRATION_INCOMPLETE for ordinary commands. The prior preview token becomes invalid after restoration advances. Log cursors are internal.

### R20 — Release source data (approved 2026-11-26)

Release tooling adds source_provenance data containing revision and tree_sha256 for the path inventory, Git patterns, and file hashes, and locks for the Cargo.lock and app/package-lock.json hashes. Each stage verifies the preceding statement and carries the source into its statement. source_tree_sha256 in the DMG packaging statement remains the application tree hash as before. Kinana command contract remains fixed.


### A2 — Development contract 12 (approved 2026-11-26)

`use` or `adopt`, or their previews, returns exit code 2 when asked to enable a risky skill requiring a change. error.code is RISKY_ACTIVATION_REQUIRES_CONFIRMATION and asks the user to open Kinana. error.activation_preview may contain a requires_confirmation marker and risky entries with a brief reason and location. It contains no confirmation token, excerpt, or staging path. Rejection remains in force for any supplied token. Risky activation happens only in the UI after acknowledging the reasons and using a token that matches the plan.

Ordinary `use` preview returns preview_token. Reusing the token is optional in the ordinary case; if a supplied token's plan has changed, it is rejected with USE_PREVIEW_CHANGED and exit code 2. The 0.3 lock shape and bundle files do not change. list --brief includes audit_level for the skill and each displayed member, and risky_members for the bundle even when truncated. bundle list and bundle show display the marker for each member and the count; suggest displays the count. Published release contract remains 11, and x-development-contract identifies the in-development 0.4 contract.

### F1 — Approve imported description (0.4)

CLI commands and JSON output remain fixed. The bridge's import preview adds source description, and the desktop confirmation step carries optional descriptions bound to the selected copy paths and preview hashes.

### F2 — Choose batch agent after scan (0.4)

CLI contract remains fixed. Desktop uses agent selection in the existing preview and run requests.

### F3-F4 — Confirm undo of automatic approval (0.4)

CLI and bridge contracts remain fixed. After confirmation, the UI calls undo_auto_approval using the same commit ID.

### F5 — Save the latest reason a skill was skipped (0.4)

Details bridge adds optional skipped_classification with fields agent, reason_code, and skipped_at. CLI commands and vault Git file shape remain fixed.

### F6 — Clarify the project state with no activations (0.4)

CLI and bridge contracts remain fixed. The change concerns display of the no_lock state and the empty activation list.

### F7-F8 — Choose folder copies and number scan results (0.4)

CLI and bridge contracts remain fixed. Folder selections become the current selection and primary paths.

### C15 — Select Pi session by version (0.4)

`pi_models.version` displays the package version that ran the listing. Provider default is read from the version registry. `pi_confirmation` is absent when package and model cannot be verified. Token remains `pc3.` and is bound to the version, resolved model, and selection method. A stale token is rejected with `PI_CONFIRMATION_CHANGED` before agents start. If the package changes after resolving the model, Pi refuses to send text and the same code appears in provider stop reasons.

### H1 — Skill health (0.6)

`x-development-contract` rises to 13 with this section (JSON proposal approved 2026-11-28, §0). Published release contract remains 11.

`report <skill-id> --agent <claude|codex|cursor> --tried <text> --expected <text> --happened <text> [--fix <text>] [--outcome failed|partial|worked]` returns Report. The project is the nearest registered project in `projects.toml` containing the current working directory; the command accepts no path, file, or attachment and does not read stdin. `recorded=true` after one atomic write to `~/.kinana/skill-health-<blake3(vault root)>.json` (permissions 0600), not to the project, vault, or Git. With `--dry-run`, all validation runs and the report is returned as it would be saved with `recorded=false`, without writes.

`report.id` begins with `hr1.`. `skill_digest` is a fingerprint of the registered skill content at report time, not its text. `project` is the project path as registered. `outcome` defaults to `failed`. A field that may contain a secret value under the A1 detector is `null` and its name is in `withheld`; `fix` is absent if not supplied. `limits` lists 600 characters per field, 3072 UTF-8 bytes for report fields together, 10 reports per skill and agent per 24 hours, and 90 days retention. 50 reports per skill are retained (oldest removed in the same write) and 2000 per vault.

`report` does not use exit code 2. Every rejection writes nothing:

| Case | `code` | Exit code |
| --- | --- | --- |
| Working directory outside any registered project, or project level 0 for this agent | `SKILL_HEALTH_OFF` | 1 |
| Skill not found in vault | `SKILL_NOT_FOUND` | 1 |
| Empty field, field contains a control character other than newline, or unknown `--agent` or `--outcome` value | `REPORT_FIELD_INVALID` | 1 |
| Field over 600 characters, or report fields over 3 KiB | `REPORT_TOO_LARGE` | 1 |
| Daily limit for skill and agent, 2000 reports per vault, or 4 MiB state file limit | `REPORT_LIMIT_REACHED` | 1 |
| State file corrupt; it is not replaced, resolution is `kinana doctor` | `REPORT_STATE_UNREADABLE` | 1 |
| Required option missing or unknown option (such as `--file` or `--project`) | `INVALID_ARGUMENTS` | 1 |

`kinana report --help` contains the instructions to which the router refers: required and optional fields, “Short facts only, never the request or file contents.”, and stopping at `SKILL_HEALTH_OFF`.

`health <skill-id> [--text]` returns Health and is read-only: it writes nothing, starts no process, and does not depend on the level. `levels` contains every registered project and agent at level 1, and level 0 only for a project and agent with saved reports for this skill. `reports.total` and `by_outcome` cover skill reports during the retention period from registered projects, and `items` contains up to 10 reports, newest first. `same_skill_version` compares `skill_digest` at report time with the current skill digest. Without `--text`, `tried`, `expected`, `happened`, and `fix` are not shown; with it, they appear as they do in Report. `agent_load`, `evals`, and `eval_guide` are read from the built copy in `dist` if present, otherwise from source. The only new error is `REPORT_STATE_UNREADABLE` (exit 1); a missing skill is `SKILL_NOT_FOUND`.

**0.9 (SPEC “0.9 — Suggest an improvement”):** `health` adds the optional `improvement` field; no existing field changes, and the contract number remains 13. The field is absent if there is no approved round in `[improvement]` of `meta/<id>.toml` and no pending suggestion. Like the rest of `health`, it is read-only and starts no process:
- `pending` is the state of the pending suggestion in local state: `none`, `pending` (awaiting review in the app), `stale` (based on an older `SKILL.md` or description, `IMPROVEMENT_SOURCE_CHANGED`, and not approved), or `unreadable` (the proposals file cannot be read, and `health` still responds).
- `rounds` is the number of approved rounds (may be 0 with a pending suggestion). The following fields appear only when the count is not 0: `last_round` for the latest round: `approved_at` and `evidence` as saved (`report:<id>` or `rule:<RULE-ID>`). The latest approval's `commit` is not shown here because it comes from git and `health` starts no process; the app displays it with the undo preview.
- `applies`: whether all rounds apply in order to the `SKILL.md` body built from the source and active description (each `old` exactly once). With `false`, `no_longer_applies` appears: `code` is `IMPROVEMENT_NO_LONGER_APPLIES`, `round` and `edit` (both starting from 0) identify the first replacement that did not apply, and `reason` is one of `empty`, `not_found`, `not_unique`, `unchanged`, and `overlaps`; and (0.10, item 5) `protected_line` appears if the replacement did not pass the allowlist when replayed, along with `protected_reason`, the allowlist keyword (`forbidden_character`, `code_line`, `nfkc_word`, `new_word`, `mixed_script`, or `new_symbol`). Rounds are replayed here as in the build: on the source with the active description, and each replacement passes the allowlist again. The value and field name are the implementer's recommendation, pending the owner's decision. This is a warning, not an error: the command exits 0.
- `follow_up`: follow-up. `approved_at` is for the latest round, and `window_seconds` is the length of each window (the shorter of the time since approval and 30 days); `before` and `after` each have `from`, `to`, `total`, `failed`, `partial`, and `worked` from saved skill reports (`before` ends before approval, and `after` starts at approval). `worse` becomes `true` if there are at least three `after` reports and their `failed` plus `partial` rate is higher than `before` (with no reports before, the prior rate is zero). `stale_copies` lists registered projects where the skill is copied and the copy is still older than dist, with `project` and `agent`; their reports remain included in the count.
- Field names, `round` and `edit` numbering starting from 0, the `after` window of 30 days (the first 30 days after approval), handling of no reports before, the `unreadable` value, and omission of `commit` are the implementer's recommendation, pending the owner's decision.

### L1 — Load compatibility (0.6)

`show` adds the optional `agent_load` field; no existing field changes. `agent_load` is a list of agents with a result only, ordered claude, then codex, then cursor, then any; `[]` means no result. `status` for each row is its most severe load effect, `hint` results do not raise it, and the status of an `any` row is always `hint`. `source` and `read_on` are only for the `docs` and `spec` categories; the sources are `code.claude.com/docs/en/skills`, `learn.chatgpt.com/docs/build-skills`, `cursor.com/docs/skills`, and `agentskills.io/specification`. Each rule's read date is in `read_on` (from 0.9, SPEC “C18”): CL-2 and CL-4 on 2026-12-06, the rest on 2026-11-28. The result is a hint: it does not change `audit_level` or block activation. In `evals`, `id` is always a string, a numeric identifier is written in its decimal form, and request text and expectations are not returned.

### C19 — Unreviewed Pi isolated on macOS (0.7)

Accepted by the owner on 2026-11-29 in `docs/0.7-pi-sandbox-proposal.md`, and implemented on 2026-11-30. JSON shape and contract number do not change: one new option and three new reason codes.

- **Option:** `classify --agent pi|auto --pi-unreviewed <VERSION>`. The version must exactly match the warning message. Without it, or with another version, an unreviewed Pi version remains rejected as in 0.6.
- **Four conditions (all required, otherwise the existing rejection `AGENT_VERSION_UNVERIFIED` or `AGENT_PACKAGE_UNVERIFIED`):**
  1. macOS, with `/usr/bin/sandbox-exec` present. Pi uses the published package layout (`pi` points to `dist/bundle/cli.js`), and Pi is a node script, so Kinana runs its own node with `cli.js` inside the sandbox.
  2. Self-check: 31 probes (including that writing `auth.json` is denied and the Pi environment contains only the fixed allowlist and provider key), using the same node file and sandbox profile, against synthetic files. Success is saved in `pi-sandbox-check.json` beside the index, keyed by node content, macOS version, profile, and probes.
  3. Proxy: every connection passes through Kinana's CONNECT proxy on 127.0.0.1, which opens a tunnel only to provider addresses in Kinana's table on port 443.
  4. Confirmation: `--pi-unreviewed` with the same version.
- **New reason codes** in `stopped.providers[].reason_code` (and with `--agent pi`, stopping with exit code 2 under `AGENT_PI_UNAVAILABLE`). In all cases Pi was not run and no text was sent to it:
  - `PI_UNREVIEWED_CONFIRMATION_REQUIRED`: conditions are met, and confirmation is missing or for another version. The message contains the warning text verbatim: “Pi <v> was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address.”, followed by the required option.
  - `PI_SANDBOX_CHECK_FAILED`: self-check failed, or sandbox setup could not be completed.
  - `PI_PROVIDER_NOT_IN_TABLE`: the provider is not in Kinana's table.
- **Unchanged:** event guard, gate flags, absence of `APPEND_SYSTEM.md`, and matching `pi --version` to the package version. The package is fingerprinted when the gate opens, and any change to it before each run is rejected with `PI_CONFIRMATION_CHANGED`. Reviewed versions run as in 0.6 without sandboxing.

### 25 — `undo` after derived-file update failure (0.7)

Accepted by the owner on 2026-12-02 (option A). JSON shape and contract number do not change: one new error code, in the usual `Error` form.

`undo` records the undo commit, then updates `dist/` and the index. If the update fails, it returns `DIST_REFRESH_FAILED` or `INDEX_REFRESH_FAILED` with exit code 1, and the undo is recorded. The next `undo` used to reverse that undo. Now it is rejected as long as the undo commit is the latest commit and `dist/` or the index has not been updated (the index as checked by `search`), both in execution and in `--dry-run`, before any write. The message asks for `kinana build` followed by `kinana doctor --rebuild-index`. After those, `undo` works as before.

| State | `code` | Exit code |
| --- | --- | --- |
| Undo commit was recorded, then `dist/` could not be updated | `DIST_REFRESH_FAILED` | 1 |
| `undo` after undoing a failed derived-file update, with `dist/` or the index not yet updated | `UNDO_REFRESH_INCOMPLETE` | 2 |

### 32 — Network volumes and `IO_UNSUPPORTED` (0.7)

Accepted by the owner on 2026-12-02 (options 1 and 3, along with fixing staging-directory leaks). JSON shape and contract number do not change: one new error code and one new reason code, in the usual `Error` form.

- **Network volume:** before any write in an activation transaction (`use`, `unuse`, `remove`, `bundle delete`, and `update`, and manual copies in `build`), including in `--dry-run`, the target or its staging directory is rejected if it is on an `smbfs`, `afpfs`, `nfs`, or `webdav` (also `ftp` and `cifs`) filesystem, as read by `statfs` on macOS. The message names the path and type. Nothing is written and no staging directory remains.
- **Operation unsupported by the filesystem:** the system error ENOTSUP and its equivalents (`Unsupported`) remain `code: IO_ERROR` with exit code 1, and `reason_code` is now `IO_UNSUPPORTED` instead of `IO_ERROR`. In an activation transaction, the message names the operation (such as `fsync (F_FULLFSYNC)`), path, and system message with its number (`os error 45`). A staging directory that failed to stage before publication is deleted.

| State | `code` | Exit code |
| --- | --- | --- |
| Target or its staging directory is on a network volume | `NETWORK_VOLUME_UNSUPPORTED` | 2 |
| Filesystem refused the operation (ENOTSUP); `reason_code` is `IO_UNSUPPORTED` | `IO_ERROR` | 1 |

### KIN-28 — Projects on network volumes (0.8, phase 1)

Accepted by the owner on 2026-12-04 (0.8 plan, phase 1). Replaces item 32's rejection for projects only; the vault remains on the device disk and its rejection with `NETWORK_VOLUME_UNSUPPORTED` remains. One new command, one new option, one new error code, and one new optional `network` field in the `use` report (shown only for a project on a network volume); no existing field or contract number changes. As in H19, the addition is optional, and a 0.7 reader does not see it for a local project.

- **Per-project consent:** a project on `smbfs`, `afpfs`, `nfs`, or `webdav` (also `ftp` and `cifs`) is written to only after the user consents for that project, because saving there is less durable than on the device disk. Without consent, `use`, `unuse`, and `adopt`, their previews, and `--dry-run` are rejected with `NETWORK_PROJECT_CONSENT_REQUIRED` and exit code 2; the message names the path, volume type, and option. Nothing is written.
- **Option `--accept-network-project`** on `use`, `unuse`, and `adopt`: explicit consent from the command line. For a writing command, consent is recorded for the project after the command succeeds, so the next command does not need it; a command rejected for any reason records nothing (0.8 security review, P1-a). For a preview (`--dry-run`, and `adopt` without `--yes`), it permits preview and records nothing. It has no effect on a local project. (Implementer's recommendation, pending the owner's decision: the option records consent as the app dialog does. Alternative: consent applies only to the command, with recording only through `network-project --accept`.)
- **`network-project --project <path>`** displays status without writing; `--accept` records consent, `--revoke` withdraws it, and `--dry-run` displays the result without writing. `network` says whether the project is on a network volume, `volume` is its type or null, `consented` says whether consent is recorded, and `changed` says whether the command changed anything. Consent for a local project is not recorded. Consent is saved in local state beside the index, in `network-projects-<blake3(vault root)>.json` with mode 0600, not in the project or `projects.toml`.
- **Mode (owner decision 2026-12-04):** `use` without `--mode` copies (`copy`) on a project on a network volume, and links (`link`) elsewhere as before. `--mode link` is allowed on a network volume, with a warning in `warnings` starting with `This project is on a network volume: a linked skill points to the vault on this Mac` because the link points to this device's vault and will be broken from any other device and from the server itself. The `use` report (and the activation report inside `adopt`) for a project on a network volume has `network`: `volume` is the volume type, and `links_local_only` says whether activation uses a link. `adopt` links as before, so it carries the warning on a network volume (implementer's recommendation, pending the owner's decision; alternative: `adopt` copies on a network volume).
- **Vault:** it remains on the device disk. Activation (`use` and `adopt`) is rejected if the vault root is on a network volume, even if the project is local or consented; vault writes in an activation transaction (`remove`, `bundle delete`, `update`, and manual copies in `build`) remain rejected as in item 32.

- **Saving on a network volume:** the volume refuses `F_FULLFSYNC` and exclusive rename (ENOTSUP), so ordinary `fsync` and publication relative to two opened directory descriptors without following links are used (the symbolic link is created in place, the file by hard link where supported by the volume, otherwise by rename after verifying the target is empty), followed by `fsync` on the directory and rereading every published node to compare it with what was written. A mismatch is `IO_ERROR` with exit code 1 and `reason_code` `IO_VERIFY_MISMATCH`; the message starts with `verify (re-read) failed for <path>`. Any failure restores what was there and deletes staging directories. The system error message contains the operation (`fsync`, `rename`, or `verify (re-read)`), path, and error number (`os error N`). The `ownership` fingerprint in the lock for a project on a network volume is computed from inode, type, and size (and for a symbolic link, from its destination instead of inode because it is created in place); the owned-directory identity is `0:<inode>:0`; shape and types do not change. Connection loss in tests is **simulated** (`KINANA_TEST_NETWORK_FAULT` in development builds only; not read in release builds), with the same error shape: `IO_ERROR`, exit code 1, and the message contains the operation, path, and `os error 57`. Anything appearing at the target during publication, or a containing directory being replaced, is rejected with `ACTIVATION_CONFLICT` and exit code 2 (message starts with `Exclusive activation publication refused:`); anything found at the target is not replaced (there remains a short window for a file on a volume that refuses hard links, as in the SPEC). The race in tests is **simulated** (`KINANA_TEST_NETWORK_RACE` in development builds only).

| State | `code` | Exit code |
| --- | --- | --- |
| Project is on a network volume and has no consent | `NETWORK_PROJECT_CONSENT_REQUIRED` | 2 |
| What was read after publication on the network volume does not match what was written; `reason_code` is `IO_VERIFY_MISMATCH` | `IO_ERROR` | 1 |

### Item 45 — `evals.json` location and field (0.8)

Accepted by the owner (KIN-16 item 1). `EvalsValid` and `EvalsInvalid` add the `file` and `warnings` fields; no existing field or contract number changes. `file` is `evals/evals.json` (the canonical file, read first) or `evals.json` (the root, when the canonical file does not exist). `warnings` is a list of codes, sorted with no duplicates, and may be empty:

- `EVALS_ROOT_FILE`: the root file was read because the canonical file is absent.
- `EVALS_BOTH_FILES`: both exist, and only the canonical file was read. An invalid canonical file is not replaced by the root file.
- `EVALS_EXPECTATIONS_FIELD` (in `valid` only): a test has `expectations` without `assertions`, so it was counted.
- `EVALS_BOTH_FIELDS` (in `valid` only): a test has both fields, so only `assertions` was counted.

`EvalItem.expectations` keeps its name and is the count of `assertions` or, when absent, `expectations`. A symbolic link named `evals` is `invalid` with reason `EVALS_SCHEMA` and `file: "evals/evals.json"`; it is not followed.

### H19 — Test guide `evals/EVAL.md` (0.8)

Accepted by the owner on 2026-11-30. Health adds the `eval_guide` field beside `evals`; no existing field or contract number changes. `evals/EVAL.md` is read under that exact name as it appears in the directory listing, from the same copy from which `evals` is read, without running anything or writing.

- `absent`: no `evals` directory, or no `EVAL.md` in it.
- `present`: `bytes` is file size, `lines` is its line count, `substantive` says whether anything beyond headings and comments remains, and `sections` counts items under each section type (`questions`, `behaviors`, `negatives`, and `notes`) using NVIDIA SkillEvaluator 1.2.1 parser rules.
- `invalid` with a reason code: `EVAL_MD_TOO_LARGE` above 256 KiB, `EVAL_MD_NOT_UTF8`, `EVAL_MD_NOT_REGULAR` when `EVAL.md` or `evals` is a symbolic link, a directory where a file is expected, a file where a directory is expected, or a special file. The link is not followed.

File text, headings, and items are not returned; only counts.

### Item 02 — Pi confirmation token names the agent (0.8)

Accepted by the owner on 2026-12-02 (“02 in CLI: the token carries the agent name”). Only the text of `pi_confirmation.token` changes: no field is added or removed, and the contract number does not change. The token remains an opaque value passed through as-is to `--confirm`.

- Preview token (`--dry-run` for running `auto`) has the form `pc3.auto.<64 hex>`: Pi if Claude does not classify. `classify --confirm` with it tries Claude first for every skill, as in 0.7.
- Stop token `PI_CONFIRMATION_REQUIRED` has the form `pc3.pi.<64 hex>`: resume the remaining skills through Pi. `classify --confirm` with it sends them directly to Pi; Claude is neither run nor looked up, as when resuming from the prompt. Thus result items do not show “claude did not classify” warnings, and two invalid Pi responses skip the skill by name in `skipped` (the Pi rule in 0.7) instead of `AGENT_AUTO_UNAVAILABLE`. `providers` in this resumption contains Pi alone.
- The agent is also inside the hash: changing `pi` to `auto` in the token, or vice versa, is rejected with `PI_CONFIRMATION_CHANGED`, exit code 2, before any call. A 0.7 token (`pc3.<64 hex>` without an agent) is also rejected.
- `estimated_tokens.direct_pi.token` (running `--agent pi` in the prompt) has the form `pc3.pi.<64 hex>` and remains only for comparing preview with start.

### KIN-27 — Proposed description tied to skill text (0.8)

Accepted by the owner on 2026-12-04. All the following fields are optional additions. No existing field changes, and `x-development-contract` does not change (remains 13; this is the implementer's recommendation, pending the owner's decision).

- **`Proposal.description_support`:** a list of `SupportClaim`. Each element has `sentence`, `file`, and `quote`, which are what the agent returned for each new sentence. Appears when nonempty.
- **Text direction and hidden characters (0.8 security review):** a proposed description, sentence, or quote containing U+202A through U+202E, U+2066 through U+2069, U+200E, or U+200F, or another hidden character according to the name rule (U+200B, U+2060, U+FEFF, and others, except line separator, Tab, and CR in a quote), gets `DESCRIPTION_INVALID_TEXT`. No new code.
- **`ClassifiedItem.auto_approval_refused` (`AutoApprovalRefusal`):** appears when the proposed description was not automatically approved in this run and automatic approval is enabled. Contains:
  - `reason_code` from a closed list: `PROPOSAL_SOURCE_CHANGED`, `ORIGINAL_DESCRIPTION_CHOSEN`, `AUDIT_RISKY`, `INVALID_AGENT_PROPOSAL`, `DESCRIPTION_INVALID_TEXT`, `DESCRIPTION_DOES_NOT_FIT`, `DESCRIPTION_UNSUPPORTED`, and `DESCRIPTION_DROPS_ORIGINAL` (0.8 security review, I2, and re-review, N1: the proposal removes a sentence from the active description, whichever it is; coordinator recommendation, pending the owner's decision). If both reasons apply, use `DESCRIPTION_UNSUPPORTED`. Also `SKILL_MD_UNREADABLE` (0.8 security review: SKILL.md in the vault cannot be read by the pinned reader; implementer's recommendation, pending the owner's decision).
  - `sentences`, only with `DESCRIPTION_UNSUPPORTED` and `DESCRIPTION_DROPS_ORIGINAL`: the new sentences and their quote results, then every sentence removed from the active description: the one chosen by the user (approved improvement or original), otherwise the SKILL.md description, each sentence once.
- **`Review.support`:** in the `review <id>` preview for a skill with a pending proposal. A `SentenceSupport` list for each sentence in the proposal that is not literally one of the SKILL.md description sentences (part of an original sentence counts as a new sentence), then for each active-description sentence removed by the proposal (`ORIGINAL_SENTENCE_DROPPED`). Absent when there are no new sentences.
- **`SentenceSupport`:**
  - `sentence` after whitespace normalization, and `supported`.
  - `reason_code` when unsupported: `QUOTE_MISSING`, `QUOTE_FILE_NOT_ALLOWED`, `QUOTE_TOO_SHORT`, `QUOTE_NOT_FOUND`, `QUOTE_UNRELATED`, or `QUOTE_NOT_WHOLE_SENTENCE`; or `ORIGINAL_SENTENCE_DROPPED` for an original sentence removed by the proposal (without `file` or `quote`). Owner rule (2026-12-05): a new sentence is supported only when its quote is exactly the same sentence and is a complete sentence in the named file after whitespace normalization only. `QUOTE_UNRELATED`: the quote exists in the file but is not exactly the same sentence (before 2026-12-05 it meant a word in the sentence was absent from the quote; old records retain their code). `QUOTE_NOT_WHOLE_SENTENCE`: the quote is the sentence and exists literally, but is part of a longer sentence in the file (for example, after a list marker `- ` or after a heading without an end marker). `NEGATION_NEEDS_REVIEW` has not been assigned since 2026-12-05 and remains in the list because older records may carry it. `QUOTE_NOT_FOUND` includes a quote found only in SKILL.md frontmatter: search only its body.
  - `hints` (optional, absent when empty; owner 2026-12-05): “show differences” hints about the sentence itself, in order: `NEGATION` (a negation word or mark ❌ ✗ ✘ 🚫 ⛔), `RESTRICTION` (a prohibition word), `CONDITION` (a conditional word), `UNUSUAL_CHARACTERS` (a character Kinana cannot read normally that could hide a word). Never decides approval.
  - `file`: the filename named by the agent when it is `SKILL.md` or a path under `references/`, and `null` otherwise, including a name containing a text-direction character (0.8 security review).
  - `quote`: the agent's quote after whitespace normalization, and `null` when empty.
  - Nothing read from skill files is returned.
- **`list --state auto_unreviewed`:** skills whose active description was automatically approved and has not yet been reviewed, as in SPEC §5.3 4b. Output shape does not change.
- **`review <id> --keep`:** `keep` decision. Its shape is the same `Review` shape, with `decision: "keep"`.
  - Without an approved improved description, it is rejected with `NO_APPROVED_DESCRIPTION` (exit code 2).
  - It writes, so it requires a clean vault like other decisions.

### KIN-29 — Install from a GitHub URL (0.11, phase 1)

Ordered by the owner on 2026-12-09 (items 1, 2, 3, 6, and 7). No field or shape changes, and `x-development-contract` does not change (implementer's recommendation, pending the owner's decision). All fetch errors are `Error` with exit code 1; nothing is written to the vault, and the temporary directory is deleted.

- **Fetch limits (item 1):** same numbers as ZIP, applying to `add <URL>`, the app preview, and `outdated` and `update` fetches because they use the same fetch.
  - `SOURCE_DOWNLOAD_TOO_LARGE`: what git wrote in the temporary directory during clone or fetch (the package and `.git` data) exceeded 128 MiB. Measured during download every 100 ms and once afterward; stops the entire git process group.
  - `SOURCE_CHECKOUT_TOO_LARGE`: checkout files (excluding `.git`) exceed 256 MiB. Checked before writing using blob sizes (`git ls-tree`), during checkout, and once afterward. In 0.11 (review sec1-2), before checkout Kinana writes `.git/info/attributes` containing `* -text -ident -filter !eol !working-tree-encoding`, so `.gitattributes` attributes in the repository (`eol`, `ident`, `working-tree-encoding`, and others) do not change files, and the written files are the blobs themselves byte for byte. The post-checkout check remains. (Implementer's reading, pending the owner's decision.)
  - `SOURCE_TOO_MANY_FILES`: more than 10,000 entries after checkout. In 0.11 (review sec1-3), an entry means a file (blob or symbolic link), directory, or submodule entry (gitlink, counted even if not fetched). Counted before writing with `git ls-tree -r -t`, during checkout, and afterward. (Implementer's reading, pending the owner's decision.)
  - `SOURCE_PATH_TOO_DEEP` (new in 0.11, review sec1-3): a path in the commit tree is deeper than 64 components or longer than 1024 bytes, the ZIP limits (`MAX_MEMBER_DEPTH` and `MAX_MEMBER_PATH_BYTES`). Checked from `git ls-tree` before writing any file, so nothing is written and the temporary directory is deleted. ZIP rejects the same path with generic `INVALID_ARCHIVE` and has no special code, so this is a new code. (Implementer's reading, pending the owner's decision.)
  - `SOURCE_FETCH_TIMEOUT`: the complete fetch (clone or fetch, reading, and checkout) exceeded 120 seconds.
  - `CANCELLED` remains as is: cancellation from the UI stops the git process group and deletes the temporary directory.
  - Kinana exits without cancellation (Ctrl-C on `kinana add <URL>`, app close, or SIGKILL) from 0.11 (review sec1-1): for each GitHub temporary directory, a monitor (`/bin/sh` in a dedicated process group) reads from a pipe to which only Kinana writes. If the pipe closes without the normal completion signal, the monitor stops the git group Kinana started and named for it (STOP then KILL, waits at most 5 seconds) and deletes the temporary directory. Any later fetch deletes `source-<pid>-*` directories whose process has exited (not the current process's directory, and not symbolic links). No new code or field. (Implementer's reading, pending the owner's decision: the CLI does not install a Ctrl-C handler; the monitor covers it.)
- **URL forms (item 3):** table in SPEC §5.2. New forms `blob/<ref or sha>/<path>/SKILL.md` produce the same result as `tree/<ref or sha>/<path>`: `source.subpath` is the skill directory, and `tracking_ref` and `tracking_kind` come from the ref.
  - `SOURCE_REF_HAS_SLASH`: ref contains an encoded `/` (`%2F` or `%2f`) after `tree/` or `blob/`. Before 0.11 this was `INVALID_SOURCE_URL`. Rejected before any download, including with `add --dry-run`; the message suggests `tree/<commit-sha>/<path>`.
  - `SOURCE_REF_NOT_FOUND`: the first component after `tree/` or `blob/` is not a branch or tag in the repository (git message “not found in upstream”). Previously `SOURCE_GIT_ERROR`. The message suggests the commit sha. (Implementer's reading, pending the owner's decision.)
  - `INVALID_SOURCE_URL` remains for other rejected forms, including `blob/` for a file other than `SKILL.md`.
  - `SYMLINK_PATH`: the path named by the URL (`tree/…/<path>` or `blob/…/<path>/SKILL.md`) or one of its components is a symbolic link in the repository. Rejected after checkout and before reading any skill; the message names the path through the link. Same code as for a local folder accessed through a link. Before 0.11 this was `SYMLINK_REJECTED` (review xr1, X8).
- **Git LFS pointers (item 6):** clone disables LFS filters, so an LFS file arrives as a text pointer (under 1024 bytes, begins `version https://git-lfs.github.com/spec/v1`, and contains an `oid sha256:` line and a `size ` line). Before 0.11, preview showed it as a regular file: skill `new`, review `review` because of “external network access string” (the URL on the first line); for `.bin` files in the test, also “executable or script file requires review”; and no warning or code.
  - In 0.11: for each skill containing pointers, `warnings` in Import has one line starting with `Git LFS files arrived as text pointers`, naming the skill and its files (paths relative to the skill, sorted, in the canonical escaped format). No new field in the CLI contract; scan level and skill status do not change.
  - App report (not part of the CLI contract): code `SOURCE_LFS_POINTER` in `diagnostic_codes`, and optional `lfs_pointers` field on the skill item with the same paths. `SOURCE_INSPECTION_NOTICE` appears only if there is another warning besides LFS warnings. (Code and field names are the implementer's recommendation, pending the owner's decision.)
