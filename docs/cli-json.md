# عقد مخرجات CLI بصيغة JSON

هذا عقد الأوامر المنفذة حتى المرحلة6.2 (الجزء المنفذ) وفق §4 من SPEC.md. تعتمد عليه مهارة الموجّه والواجهة. الأوامر المخططة لمراحل لاحقة ليست جزءًا منه. تغيير مفاتيح أو أنواع هنا يتطلب تعديلًا صريحًا للعقد واختباراته.

مع `--json` تكتب العملية قيمة JSON واحدة إلى stdout ثم سطرًا جديدًا، دون نص بشري قبله أو بعده. قد تكتب تحذيرًا إلى stderr. افحص رمز الخروج قبل استخدام التقرير. ترتيب مفاتيح الكائنات غير مضمون؛ ترتيب القوائم تابع لمعنى الأمر. المسارات والتجزئات والتواريخ والمعرّفات ورسائل العرض قيم متغيرة، وتُمثل بنصوص. لا تستنتج الملكية من قيمة مسار أو تجزئة في التقرير.

| الأمر مع `--json` | مخطط الناتج في `$defs` |
| --- | --- |
| `migrate` / `migrate --rollback` | `Migration` |
| `init` | `Init` |
| `init --install-router` | `Init` مع `router` |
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
| `list` | `قائمة من Skill` |
| `list --brief` | `BriefCatalog` |
| `bundle list` | `قائمة من Bundle` |

الأعلام والفلاتر و`--dry-run` لا تغيّر مخطط الأمر، مع استثناءين موثّقين: `scan --import`، و`list --brief` الذي يعيد كائن `BriefCatalog` بدل قائمة (قسما «عقد إصدار7» و«عقد إصدار8» أدناه). `doctor --rebuild-index` يضيف الحقل الاختياري `rebuild`. `list` و`bundle list` قائمتان في الجذر، وليستا كائنين بغلاف عام. `--help` لأي أمر و`kinana --json help <command>` يعيدان `{ "help": "..." }`، و`--version` يعيد `{ "version": "..." }`؛ محتوى النص قابل للتغير. مع أمر `help` المدمج في clap ضع `--json` قبله؛ ما يأتي بعده يُفسر كمسار أمر للمساعدة.

| رمز الخروج | stdout مع `--json` |
| --- | --- |
| `0` | التقرير الموثق، بما فيه المعاينة وعمليات بلا تغيير. |
| `1` | `Error` لخطأ تنفيذ أو خيارات غير صالحة (`INVALID_ARGUMENTS` لأخطاء parser). استثناء: `doctor` عند اكتمال التشخيص ووجود فحص فاشل يعيد `Doctor` مع `healthy: false`، بلا غلاف `error`. |
| `2` | `Error` عند الحاجة إلى قرار صريح أو وجود تعارض، مثل تأكيد التصنيف الجماعي أو تعارض هدف التفعيل. |

شكل الخطأ حرفيًا من حيث المفاتيح والأنواع: `{"error":{"code":"string","reason_code":"string","message":"string"}}`. الحقل الداخلي `needs_decision` لا يُرسل؛ رمز الخروج يميز القرار. `code` رمز قابل للمعالجة و`reason_code` سبب ثابت لترجمة الواجهة (يساوي code افتراضيًا، وقد يفصّل IO_PERMISSION_DENIED مثلًا)، و`message` للتوضيح التشخيصي؛ لا تعتمد على نص الرسالة أو تعرضه مباشرة في الواجهة العربية. رموز فشل النظام قبل بدء العملية أو الإنهاء بإشارة خارج هذا العقد. إذا تعذرت الكتابة إلى stdout فقد لا يصل تقرير كامل.

تقييم `doctor` وإعادة البناء مستقلان: معاينة إعادة بناء صالحة قد تنجح برمز0 رغم `healthy: false` للفهرس الحالي؛ التنفيذ قد يعيد `rebuilt: true` ورمز1 إذا بقي عطل في مشروع. تحقّق من الحقلين، لا من أحدهما وحده.

**`scan` (0.8، قرار المالك 2026-12-02 على البند 20):** `content_hash` في `ScanEntry` تجزئة المهارة بلا `.git` في جذرها، كما في `Import` والفهرس، فالمهارة التي هي مستودع Git بنفسها `duplicate` لنسختها في المخزن لا `variant`. الشكل لا يتغير، والتجزئة تتغير لهذه المهارات وحدها.

`category <id> <category>` يضبط تصنيفًا من box.toml دون اعتماد الوصف أو حذف اقتراحه، ويقبل المعاينة. `list --query <text>` يطبق بحث core الحرفي ثم مرشحات القائمة، و`list --state` يقبل pending/proposal/approved/original؛ شكل الناتج نفسه.

`list --stack <value>` و`list --stage <value>` يعرضان المهارات التي تحمل القيمة، ويجتمعان مع `--category` وبقية المرشحات (كلها مطلوبة معًا)؛ شكل الناتج نفسه. قيمة ليست في قائمتها في box.toml خطأ `INVALID_STACK` / `INVALID_STAGE` برمز1، وقيمة صحيحة لا تحملها أي مهارة تعيد `[]`. تفاصيل الأبعاد في قسم «أبعاد التصنيف — عقد إصدار6» أدناه.

`pinned` حاضر دائمًا كـBoolean في Skill وMetadata، ويعني false عند غيابه من TOML القديم دون كتابة. `pin --unset` يضبط false، والتكرار بلا تغيير. pin لا يغيّر dist أو skills أو الفهرس.

توسعة Cursor قبل المرحلة7 لا تغيّر مفاتيح أو أنواع العقد: حقول agent وAgent.name قد تحمل `cursor`، ومساره الجديد `.agents/skills` المشترك مع Codex، و`--agent all` في التفعيل/الإلغاء/adopt يشمل الوكلاء الثلاثة. `list --agent cursor` مدعوم. التصنيف عبر Cursor غير مدعوم ويرفضه parser، وتثبيت الموجّه العام يبقى للوجهتين المعتمدتين فقط. اعتمد المالك إضافة outdated/update. الإصدار3 يضيف عقديهما صراحةً والحقول الاختيارية أدناه.

تعديل6.4 المعتمد من المالك: Audit يحافظ على findings النصية ويضيف rules_version (الإصدار الجديد2، والقديم0) وdetails المهيكلة، مع سبب ثابت وقوة وموقع لكل مطابقة. القراءة القديمة لا تكتب metadata؛ لا تُستنتج clean من غياب التفاصيل. يتغير عقد المخطط صراحةً إلى2 وتختبر الأوامر الشكل الجديد.

جميع الكائنات في المخطط مغلقة (`additionalProperties: false`). الحقول المذكورة في `required` إلزامية دائمًا. الحقول الأخرى يجوز حذفها فقط، وإذا حضرت وجب أن تطابق نوعها. `null` مسموح فقط حيث ينص المخطط عليه؛ القوائم الفارغة تبقى `[]`.

- `Metadata.proposal` و`empty_directories` يُحذفان عند غيابهما/فراغهما. `Classification.classified_from` يُحذف للبيانات القديمة/غير المصنفة بالنموذج؛ عند وجوده قيمته `full` أو `excerpt`. `overlaps_with` يُحذف إذا كان فارغًا. `Classification.stack` و`Classification.stage` و`Proposal.stack` و`Proposal.stage` تُحذف إذا كانت فارغة أو غائبة عن TOML القديم، لأن Metadata مرآة لملف meta الذي لا يُكتب فيه البُعد الفارغ؛ القيمة الحاضرة دائمًا هي `Skill.stack` و`Skill.stage`.
- `Description.improved` و`approved_at` و`Review.proposed` حقول حاضرة تقبل `null`، وكذلك حقول المصدر الاختيارية و`ClassifiedItem.classified_from` و`Estimate.calibration` و`Rebuild.backup` و`Adopt.activation` و`Observation.lock`.
- `BundleSkill.group` و`Lock.bundle` و`Lock.restoration` و`LockedSkill.ownership` حقول قد تُحذف، خصوصًا في المعاينة/البيانات القديمة. هوية الملكية نص معتم.
- `Restoration.original_lock_mode` و`original_empty_lock` يظهران فقط عند الحاجة لاستعادة قفل فارغ سابق. أسماء المجلدات وهوياتها في `directories` لا تعطي إذن حذف لعميل CLI.
- `Classify.estimated_tokens` يفصل الثابت لكل استدعاء ومجموعه عن نص المهارات؛ `calibration` يحمل قياس usage المرجعي عند استعمال تقدير Claude، وإلا `null`. `prompt_sha256` ليس حقلًا في ناتج CLI. تأكيد سطح المكتب لتشغيل `claude` أو `auto` يربط أيضًا بصمة النص الذي سيُرسل وإعداد اعتماد الأوصاف تلقائيًا كما قرأته المعاينة (قرار المالك 2026-12-02، البند 03)، فتعديل بالتكلفة نفسها أو تغيير الإعداد بعد المعاينة يُرفض بـ`CLASSIFY_ESTIMATE_CHANGED` قبل أي استدعاء. الحقلان في معاينة سطح المكتب وحدها مثل `direct_pi`، ولا يظهران في `Estimate` في ناتج CLI، فشكله كما هو.


إضافة3 المعتمدة: `outdated` يجمع حسب المستودع والمرجع ونوعه، بسحب واحد للمجموعة، ويعيد Outdated برمز0 إذا complete=true وبرمز1 عند أخطاء العناصر مع بقائها في التقرير. الحالات: unchanged، source_advanced، outdated، tracking_required، unsupported_source، error. complete تعني اكتمال الفحص دون خطأ؛ tracking_required وunsupported_source حالتا معلومة دون سحب، ولا تعنيان أن المهارة محدثة.

`update <id>` يعيد Update بمعاينة كاملة ورمز2 إذا requires_confirmation=true؛ `--dry-run` يعيد المعاينة برمز0 دون كتابة. بعد المراجعة يُكرر الأمر مع `--confirm <preview_token>` (و`--allow-risky` عند الحاجة). النجاح الفعلي رمز0، وكذلك عدم الحاجة لتغيير مع رمز المعاينة الحالية أو بلا `--confirm`. **0.8، البند 24 (أ):** `--confirm` برمز معاينة أخرى حين لم يبقَ تغيير (مثل تكرار تأكيد طُبّق) Error ‏`SOURCE_PREVIEW_STALE` برمز2 بلا كتابة، لا Update برمز0. الرفض/التعارض Error برمز2، وفشل التنفيذ/المصدر Error برمز1. `--ref` يقبل اسم فرع أو branch:name أو tag:name أو commit:SHA أو default؛ يُحفظ بعد التأكيد فقط. --yes وحده مرفوض ولا يعوض التأكيد. preview_token معتم، لا يُنشئ العميل رمزه أو يستنتج صلاحيته من شكله. **0.9 («اقترح تحسينًا»، §3.9 من المقترح):** إذا كان للمهارة تحسين معتمد (`[improvement]` في meta) ولا تنطبق جولاته على النسخة الجديدة، تحمل `warnings` عنصرًا `reason_code` فيه `IMPROVEMENT_NO_LONGER_APPLIES`، ومعه حقل اختياري `improvement`: ‏`round` و`index` (يبدآن من 0) لأول استبدال لا ينطبق، و`reason` (`not_found` أو `not_unique` أو `empty` أو `unchanged` أو `overlaps`). لا يُطبَّق شيء من الجولات، وتبقى محفوظة في meta، وdist يُبنى من المصدر الجديد والوصف النشط. الحقل لا يظهر مع أي تحذير آخر، وهو إضافة اختيارية: رقم العقد كما هو. **0.10، البند 5 (المالك 2026-12-08):** الجولات تنعاد على المصدر الجديد بالوصف النشط، وكل استبدال يمر على قائمة السماح من جديد. إذا انرفض: نفس التحذير، و`reason` قيمته `protected_line`، ومعه حقل اختياري `protected_reason` بكلمة قائمة السماح (`forbidden_character` أو `code_line` أو `nfkc_word` أو `new_word` أو `mixed_script` أو `new_symbol`). اسم القيمة والحقل توصية المنفّذ، تنتظر المالك. إضافة اختيارية: رقم العقد كما هو. **0.10، البند 9 (N2، المالك 2026-12-08):** «معاينة تحديث المصدر تعرض فحص النسخة المبنية، وزر التأكيد يكون واقف مع السبب بنفس طريقة القرار (أ) في 0.9.» فيضيف Update خمسة حقول، موجودة دائمًا: `built_audit` فحص النسخة المبنية (المصدر الجديد مع الوصف النشط والجولات المعتمدة إن انطبقت)، وهو ما تقرأه البوابة عند التأكيد؛ و`new_audit` يبقى فحص المصدر كما في meta. و`risk_approval_required` صحيح إذا المصدر الجديد أو نسخته المبنية `risky`، يعني التأكيد يحتاج `--allow-risky`. و`approvable` خطأ إذا التأكيد بيرتفض مهما مُرّر: `reason_code` فيه السبب (`RISKY_STAGE_EXPOSED`: النسخة المبنية تصير خطرة والمهارة مفعّلة بالرابط)، و`linked_projects` مسارات المشاريع المربوطة، و`preview_token` نص فاضي. هذي المعاينة كانت Error ‏`RISKY_STAGE_EXPOSED`، وصارت Update بخروج 2 مع `--dry-run` وبدونه، والنص يسمّي المشاريع ولا يطلب `--confirm`. والتأكيد في هذي الحالة Error ‏`RISKY_STAGE_EXPOSED` برمز2 ورسالته تسمّي المشاريع. وإلا `approvable` صحيح و`reason_code` ‏null و`linked_projects` فاضية. ونص CLI يعرض `Built copy audit` ونتائجها، ويطلب `--allow-risky` من `risk_approval_required`. أسماء الحقول، وبقاء رمز الخروج 2، والمعاينة بدل الخطأ: توصية المنفّذ، تنتظر المالك. إضافة حقول، ورقم العقد كما هو (توصية المنفّذ).

FileDiff يعلن نوع وحجم وصلاحيات وتجزئة الطرفين، وunified_diff للنص المعروض. diff_byte_limit=524288، والملف النصي الذي يتجاوز مجموع نصه القديم والجديد65536 بايت لا يُعرض نصه، مع truncated=true وزيادة omitted_files؛ تبقى تجزئاته ومعلوماته. null في unified_diff قد يعني ثنائيًا أو تغيير صلاحية/نوع بلا فرق نصي، أو نصًا لم يُعرض؛ truncated يميز الحذف بسبب الحد.

Metadata.proposal_source_changed اختياري، ويعلّم اقتراحًا قائمًا تغيّر مصدره؛ يُمسح عند المراجعة أو إنشاء نتيجة تصنيف جديدة. Source.tracking_ref وtracking_kind اختياريان، والغياب يحفظ توافق metadata القديمة دون تخمين. LockedSkill.target_root اختياري ومقيد بمسار الوكيل الثابت؛ Cursor القديم دون الحقل يبقى في .cursor/skills، والجديد يحمل .agents/skills. generation_hash اختياري لتجزئة الجيل بما يشمل صلاحيات الملفات؛ غيابه يبقي تحقق القفل القديم بالمحتوى. لا يجيز أي حقل مسارًا عامًا أو حذفًا دون الملكية. تظهر ثلاثة تفعيلات منطقية عند all في وجهتين ماديتين فقط.

المخطط التالي JSON Schema Draft 2020-12. استخرج محتوى السياج بين العلامتين؛ `x-commands` يختار مخطط الأمر و`x-error` مخطط الأخطاء. `x-contract-version` نسخة هذا المستند، وليس حقلًا مضافًا إلى تقارير CLI. `x-released-in` الإصدار الذي شُحنت فيه هذه النسخة: **النسخة 8 هي عقد الإصدار 0.2.0 ومثبتة عنده** (قرار المالك، الجولة الثامنة)؛ عقد 0.3 الأول نسخة 9، وإضافة `skipped` في المرشح المحدّث نسخة 10. يبقى `x-current-release` مثبتًا عند آخر إصدار منشور. يربط الاختبار `x-development-release` بإصدار حزمة المرشح. الاختبار `crates/cli/tests/json_contract.rs` يقرأ هذا النص نفسه، يتحقق من جرد الأوامر، ويقارن المفاتيح والأنواع على مخرجات عمليات حقيقية. لا يُولّد المخطط من نماذج Rust.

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

إعادة التحقق من العقد وحده:

```sh
cargo test --locked -p kinana --test json_contract
```

تتعمد الاختبارات رفض المفتاح الزائد والمفقود والنوع الخاطئ داخل الكائنات المتداخلة وعناصر القوائم، وتقبل تغير المسارات والأوقات وترتيب المفاتيح. إضافة أمر جديد إلى clap بلا عقد/حالة اختبار تفشل فحص الجرد. لا تستدعي اختبارات العقد نموذجًا حيًا ولا تحتاج اتصالًا بالشبكة.

`search` يبحث بعبارات حرفية AND في الاسم والوصف النشط والدور والوسوم و«متى تُستخدم» (`when_to_use`)، حتى100 نتيجة مرتبة بملاءمة FTS5 (الاسم8، الوصف4، الدور2، الوسوم2، «متى تُستخدم»1) ثم id. البحث بوسم يعيد مهارته. حقل «متى لا تُستخدم» (`when_not`) لا يُبحث فيه ولا يُخزن في الفهرس. عند وجود أكثر من100 تطابق يذكر الاقتصاص في warnings؛100 بالضبط لا يولّد تحذيرًا. لا تُفسر معاملات FTS أو SQL من المستخدم. المدخل1–32 جزءًا حاويًا حروفًا/أرقامًا، حتى4096 بايت UTF-8، دون NUL. الفهرس المفقود (`INDEX_MISSING`) أو المنحرف عن ملفات المخزن (`INDEX_STALE`) يرجع خطأ مع إرشاد doctor --rebuild-index دون إعادة بناء ضمنية.

`suggest` يقرأ ملفات المشروع المحددة فقط؛ الإشارات تفسيرات قابلة للمراجعة وليست تصنيفًا بالنموذج. ترتب الحزم بعدد التصنيفات المختلفة المطابقة في مهارات primary، ثم الاسم؛ secondary لا يعطي تغطية افتراضية. بلا إشارات تُعرض جميع الحزم وقائمة skills فارغة؛ مع الإشارات تُعرض أيضًا المهارات المطابقة. manifest تالف/كبير/غير عادي أو رابط رمزي يُتخطى مع warning. يُعامل Cargo كإشارة backend-api، وPython project/build-system/Poetry كذلك؛ Flutter وExpo/React Native وios/android إلى mobile، وReact/Next إلى web-frontend، وDockerfile إلى devops. وجود React ضمن Expo وحده لا يضيف web-frontend. لا كتابة ولا تشغيل ملفات أو وكيل. إضافات الإصدار6 (التقنيات المكتشفة وترتيب المهارات وسبب كل تطابق) في قسم «أبعاد التصنيف» أدناه.

`init --install-router` يعيد Init مع `router: RouterInstall` حاضرًا؛ init العادي يحذفه. `changed` يصف الحاجة للتثبيت أو الترقية حتى في dry-run، وtargets الوجهتان المحددتان دائمًا، ولكل منهما `action` (إصدار7): `install` أو `upgrade` أو `unchanged`. التثبيت المطابق لا يغيّر شيئًا. مجلد أجنبي أو مملوك معدّل/مستبدل يرجع ROUTER_CONFLICT ورمز2؛ لا overwrite لغير النسخة المملوكة غير المعدلة من نص سابق، ولا إعدادات عامة أخرى. عند الفشل يحفظ ما عدّله المستخدم ويذكر مسار الاستعادة في رسالة الخطأ.

## ترحيل Kinana — عقد إصدار4

`migrate --dry-run --json` يعرض الخطة بلا أي كتابة. الوضع الافتراضي بلا --dry-run أو --confirm يعرض Migration ويرجع2 عند وجود تغيير، و0 إذا لا يوجد تغيير. --confirm يرتبط ببصمة المعاينة، ويعيد التقرير نفسه بعد التنفيذ مع dry_run=false وjournal لمسار الاستعادة. --rollback يستخدم الشكل نفسه مع action=rollback. الحقول والمفاتيح ثابتة، ولا يضيف نقل ملف القفل حقولًا إلى أشكال use/status الحالية.

تقرأ الأوامر الحالة والقفل القديمين دون كتابة. أوامر التعديل قبل الترحيل ترفض برمز2 وMIGRATION_REQUIRED. حالات التعارض/تغير البصمة/المصدر/المقاطعة/انشغال الكاتب ترفض برمز2 وMIGRATION_CONFLICT أو MIGRATION_PREVIEW_CHANGED أو MIGRATION_CHANGED أو MIGRATION_SOURCE_CHANGED أو MIGRATION_INCOMPLETE أو STATE_CONFLICT أو STATE_BUSY. أخطاء IO/SQLite التنفيذية تبقى برمز1 وفق عقد Error. NO_MIGRATION قرار2 عند طلب تراجع غير موجود. لا كتابة ضمن القراءة أو المعاينة، ولا حقل needs_decision في JSON.

يتضمن Migration أيضًا routers للوجهتين العامتين المملوكتين، وstate_files لكل عنصر مع العملية والصلاحية والوجهة (null لـWAL/SHM المحفوظين في الأصل والاستعادة)، وcontrol_paths لكل مسارات التحكم والاستعادة. في المعاينة journal هو جذر الاستعادة؛ بعد التنفيذ هو مجلد العملية المحدد. التراجع يحتفظ بالحالة الجديدة في rolled-back-state، ولا يحذف بياناتها.

## حذف مهارة أو حزمة — عقد إصدار5

إشارات أقسام الإصدارات 5 إلى 8 إلى SPEC.md تعني النص بعد تطبيق [phase-8-spec-proposal.diff](phase-8-spec-proposal.diff)، وهو مقترح لم يعتمده المالك بعد ولم يُطبَّق على SPEC.md.

الإصدار5 يضيف عقدي `remove` و`bundle delete` صراحةً وفق §5.7 من SPEC.md، دون تغيير أي شكل قائم. هما الأمران الوحيدان اللذان يحذفان من المخزن، ولا يكتبان في أي مشروع أو ملف قفل.

`remove <id>` يعيد Remove. `removed_paths` مسارات نسبية إلى جذر المخزن بفاصل `/` لما حُذف أو سيُحذف، بالترتيب: `skills/<id>` ثم `meta/<id>.toml` ثم `dist/<id>` ثم `dist/.manual/<id>`؛ يُذكر مسارا dist فقط إذا وُجدت النسخة المولدة. `bundles_changed` أسماء الحزم التي أُزيل منها عنصر المهارة بترتيب الاسم، و`[]` إن لم تذكرها حزمة. المسارات للعرض، ولا تعطي عميل CLI إذن حذف.

`bundle delete <name>` يعيد BundleDelete، ويحذف `bundles/<name>.toml` وحده.

في الأمرين، كما في `pin`: مع `--dry-run` يكون `dry_run=true` و`changed=true` و`committed=false` دون أي كتابة (لا ملفات ولا تجهيز ولا Git ولا فهرس)؛ والتنفيذ الناجح `changed=true` و`committed=true` بـcommit واحد يُتراجع عنه بـ`undo`. لا توجد نتيجة ناجحة بـ`changed=false`: الهدف غير الموجود خطأ.

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| معرّف مهارة غير آمن (فاصل مسار، `..`، مسار مطلق، أحرف غير مسموحة) | `INVALID_SKILL_ID` | 1 |
| مهارة غير موجودة في المخزن | `SKILL_NOT_FOUND` | 1 |
| رابط رمزي في مسار المخزن أو مكان مجلد المهارة أو meta أو ملف الحزمة أو dist | `SYMLINK_PATH` | 1 |
| المهارة مفعّلة في مشروع مسجل؛ الرسالة تذكر مسارات المشاريع، والحل `unuse` أولًا | `SKILL_IN_USE` | 2 |
| الحذف يترك حزمة مرفوضة بقواعد التحقق الحالية؛ الرسالة تذكر اسم الحزمة | `BUNDLE_WOULD_BE_INVALID` | 2 |
| في مجلد المهارة ما لا يعيده `undo` (مجلد `.git` متداخل، ملف لا يتتبعه Git، مجلد فارغ غير مسجل)؛ الرسالة تذكر المسارات (إصدار8) | `SKILL_HAS_UNRECOVERABLE_CONTENT` | 2 |
| النسخة المولدة في dist معدلة أو غير مملوكة | `BUILD_CONFLICT` | 2 |
| اسم حزمة غير آمن | `INVALID_BUNDLE_NAME` | 1 |
| حزمة غير موجودة | `BUNDLE_NOT_FOUND` | 1 |
| مخزن غير نظيف أو حالة تغيرت أثناء الفحص | `GIT_DIRTY_VAULT` / `BUNDLE_CHANGED` / `ACTIVATION_CONFLICT` | 2 |
| سُجّل الـcommit ثم تعذر تحديث الفهرس | `INDEX_REFRESH_FAILED` | 1 |
| سُجّل الـcommit ثم تعذر حذف مجلد التجهيز الخاص | `REMOVAL_CLEANUP_FAILED` | 1 |

قفل مشروع مسجل تتعذر قراءته أو التحقق منه يوقف `remove` بخطئه الأصلي (مثل `INVALID_PROJECT_LOCK` أو `INVALID_TOML` أو `SYMLINK_PATH`) مع مسار المشروع في الرسالة، لأن عدم الاستخدام غير مثبت. مشروع مسجل مجلده مفقود أو بلا قفل أو قفله لمخزن آخر لا يمنع الحذف. الحزمة التي تبقى بلا مهارات مقبولة في قواعد التحقق الحالية، فتُحفظ بقائمة `skills` فارغة وتظهر في `bundles_changed`.

في الحالتين الأخيرتين من الجدول الحذف مسجّل في Git رغم رمز الخروج1؛ الرسالة تذكر ذلك. أعد قراءة `list` أو `bundle list` بدل افتراض بقاء الهدف، والإصلاح `doctor --rebuild-index` أو إزالة مجلد التجهيز المذكور. `show` و`pin` يعيدان لمعرّف غير موجود `IO_ERROR` مع `reason_code: IO_NOT_FOUND` كما كانا؛ `remove` يستعمل `SKILL_NOT_FOUND` المستخدم في `classify` و`use`.

## أبعاد التصنيف — عقد إصدار6

الإصدار6 يضيف بُعدي «التقنية» (`stack`) و«مرحلة العمل» (`stage`) وفق §3 «أبعاد التصنيف» و§5.3 و§6 من SPEC.md. كل التغييرات إضافات: لا يُحذف مفتاح قائم ولا يتغير نوعه. `category` يبقى «المجال» بقيمة واحدة.

**حقول جديدة حاضرة دائمًا في `Skill`** (أي في `list` و`search.items` و`show.skill` و`suggest.skills`):

| المفتاح | النوع | المعنى |
| --- | --- | --- |
| `stack` | `string[]` | قيم من قائمة `stacks` في box.toml بترتيب القائمة؛ `[]` لمهارة بلا تقنية أو ملف meta قديم |
| `stage` | `string[]` | قيم من قائمة `stages` بترتيب القائمة؛ `[]` عند الغياب |
| `when_to_use` | `string` | نص «متى تُستخدم» من التصنيف، وهو مما يُبحث فيه؛ نص فارغ عند الغياب |

`Metadata.classification` و`Metadata.proposal` يحملان `stack` و`stage` فقط إذا كانا غير فارغين (انظر قاعدة الحذف أعلاه). `ClassifiedItem` لا يتغير؛ اقرأ البُعدين بعد التصنيف من `show` أو `list`.

**`dimensions <id> [--stack <value>]... [--stage <value>]... [--clear-stack] [--clear-stage]`** يعيد Dimensions: `id: string` و`stack: string[]` و`stage: string[]` (القيم بعد التعديل أو في معاينته، بترتيب القائمة ودون تكرار) و`dry_run: boolean` و`changed: boolean` و`committed: boolean`. الخيار المذكور يستبدل قائمة بُعده كاملة، وتكراره يضيف قيمة؛ `--clear-*` يفرغ البُعد ولا يجتمع مع خياره؛ البُعد غير المذكور يبقى كما هو. كما في `pin`: المعاينة `changed` تصف الفرق المتوقع و`committed=false` دون أي كتابة؛ الطلب المطابق للحالة الحالية `changed=false` و`committed=false` بلا commit؛ التنفيذ الفعلي commit واحد يُتراجع عنه بـ`undo`. لا يغيّر `classified_by` ولا الوصف ولا الاقتراح المنتظر ولا dist.

**`suggest`** يضيف ثلاثة مفاتيح حاضرة دائمًا:

| المفتاح | النوع | المعنى |
| --- | --- | --- |
| `stacks` | `string[]` | قيم `stack` المكتشفة من ملفات المشروع، بترتيب قائمة box.toml، ومنها فقط |
| `stack_signals` | `StackSignal[]` | لكل إشارة: `path: string` و`stack: string` و`reason: string` |
| `matches` | `SuggestMatch[]` | بترتيب `skills` نفسه وعدده: `id: string` و`matched_stacks: string[]` و`matched_category: boolean` |

الإشارات: `package.json` صالح إلى `node`، واعتماداته `react`/`next`/`expo`/`react-native` إلى القيمة بالاسم نفسه، و`pubspec.yaml` لـFlutter إلى `flutter`، و`Cargo.toml` إلى `rust`، و`pyproject.toml` إلى `python`، و`Dockerfile` إلى `docker`، و`Package.swift` أو مجلد `*.xcodeproj` / `*.xcworkspace` في جذر المشروع إلى `swift`. `signals` و`categories` لا يتغير معناهما. تُعرض المهارة إذا طابقت تقنية مكتشفة أو مجالًا مكتشفًا، بالترتيب: عدد التقنيات المطابقة تنازليًا، ثم المطابِقة للمجال أيضًا، ثم id؛ فمهارات React تسبق بقية `web-frontend` في مشروع React. ترتيب `bundles` كما كان. رابط رمزي مكان علامة Xcode يُتخطى مع warning.

**رموز الأخطاء** (كلها `Error` بالشكل المعتاد):

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| قيمة `stack` ليست في قائمة `stacks`: في `dimensions`، في `list --stack`، في أي كتابة لـmetadata تغيّر البُعد، أو في اقتراح محفوظ عند `review --accept` أو إعادة كتابته | `INVALID_STACK` | 1 |
| قيمة `stage` ليست في قائمة `stages`، في المواضع نفسها (`list --stage`) | `INVALID_STAGE` | 1 |
| `dimensions` بلا أي خيار، أو خيار مع `--clear-*` لبُعده | `INVALID_ARGUMENTS` | 1 |
| قائمة `stacks` أو `stages` في box.toml أو في طلب الإعدادات فيها عنصر فارغ أو بمسافات طرفية أو محرف تحكم أو مكرر | `INVALID_STACKS` / `INVALID_STAGES` | 1 |
| حفظ إعدادات يحذف من القائمة قيمة ما زالت تحملها مهارة أو اقتراح محفوظ؛ الرسالة تذكر القيم ومعرّفات المهارات | `STACK_IN_USE` / `STAGE_IN_USE` | 1 |
| صفوف المخزن في الفهرس تختلف عن ملفاته، ومنها نص «متى تُستخدم»، عند `search` و`list --query`؛ لا إصلاح ضمني | `INDEX_STALE` | 1 |
| ملف فهرس يحمل نسخة1 أو2 لكن أعمدة جداوله لا تطابق تخطيط نسخته كاملة، أو كتابة في ملف نسخة1 (فهرس بيتا 0.1.0)؛ لا يُعدَّل | `INDEX_CONFLICT` | 2 |

`INVALID_STACKS` و`STACK_IN_USE` ونظيراهما تصدر من مسار إعدادات core الذي تستعمله الواجهة (لا يوجد أمر CLI لتعديل القائمتين بعد)، و`INVALID_STACKS` / `INVALID_STAGES` أيضًا من `classify` إذا عُدّل box.toml يدويًا بقائمة غير صالحة. قيمة خارج القائمة في رد الوكيل ليست خطأ CLI: يُرفض الرد كله كتصنيف خارج قائمته (`INVALID_AGENT_PROPOSAL` داخل تحذيرات العنصر)، ثم محاولة واحدة، ثم الرجوع للكلمات المفتاحية كما في بقية أخطاء المخطط.

**التصنيف:** مخطط رد الوكيل صار عشرة حقول إلزامية بإضافة `stack` و`stage` مقيدين بالقائمتين، و`Classify.estimated_tokens.fixed_tokens_per_call` يكبر تبعًا لذلك (نص التعليمات والقائمتان والمخطط داخل الطلب، ونسخة المخطط الثانية عبر `--json-schema`)؛ شكل `Estimate` و`Calibration` لا يتغير. البديل بالكلمات يضيف إلى `stack` التقنيات المسماة صراحة في الاسم والوصف الأصلي فقط، ولا يحذف قيمة موجودة ولا يكتب `stage`.

**الفهرس:** نسخة مخططه صارت2 بإضافة عمود `when_to_use`، وتُكتب في ملف مستقل `~/.kinana/index-v2.db` يُبنى من ملفات المخزن. فهرس بيتا 0.1.0 (`~/.kinana/index.db`، نسخة1) لا يُرحَّل ولا يُكتب، والبيتا يستمر في استعماله. التفاصيل في قسم «عقد إصدار8» أدناه وفي [migration.md](migration.md).

## الفهرس المختصر ونص الموجّه — عقد إصدار7

الإصدار7 يضيف `list --brief` ويضيف مفتاحًا واحدًا إلى `RouterTarget`، وفق §4 و§6 من SPEC.md. لا يُحذف مفتاح قائم ولا يتغير نوعه. الإصدار8 يضيف مفاتيح الصفحات إلى `BriefCatalog` (القسم التالي).

**`list --brief [--limit <n>] [--page <n>]`** يعيد `BriefCatalog`، كائنًا في الجذر بثمانية مفاتيح حاضرة دائمًا:

| المفتاح | النوع | المعنى |
| --- | --- | --- |
| `skills` | `BriefSkill[]` | صفحة واحدة من المهارات بعد المرشحات، بترتيب `list` نفسه (المفضلة أولًا ثم id) |
| `bundles` | `BriefBundle[]` | الحزم بترتيب الاسم في الصفحة الأولى، بأعضائها كاملين ما دامت تتسع في ميزانية الصفحة (أدناه)؛ `[]` في الصفحات التالية |
| `bundles_total` | `integer` | عدد كل حزم المخزن؛ أكبر من طول `bundles` في الصفحات التالية وحين لا تتسع الصفحة لها كلها |
| `total` | `integer` | عدد المهارات التي تجتاز المرشحات في كل الصفحات |
| `limit` | `integer` | حجم الصفحة: 20 افتراضيًا، أو قيمة `--limit` من 1 إلى 50 |
| `page` | `integer` | رقم هذه الصفحة، ابتداءً من 1 |
| `pages` | `integer` | عدد الصفحات، 1 على الأقل |
| `hint` | `string` | رسالة تطلب التضييق وتذكر الصفحة التالية إن وُجدت، وتذكر إن قُص نص الصفحة أقصر من 200 حرف، وإن عُرضت الحزم بالاسم وعدد الأعضاء فقط (مع `kinana bundle show <name>`)، وإن لم تُعرض كل الحزم (مع `kinana bundle list`)؛ فارغة حين تحمل الصفحة كل ما يجتاز المرشحات وكل الحزم كاملة ولم يُقص نصها أقصر |

`BriefSkill`، وكل مفاتيحه حاضرة دائمًا:

| المفتاح | النوع | المعنى |
| --- | --- | --- |
| `id` | `string` | معرّف المهارة، وهو ما يُمرَّر إلى `use` |
| `role` | `string` | الدور من التصنيف؛ فارغ لمهارة لم تُصنَّف، ونسخة من الوصف الأصلي للمصنفة بالكلمات المفتاحية. مقصوص مثل `description` |
| `when_to_use` | `string` | «متى تُستخدم»؛ فارغ لغير المصنفة بالوكيل. مقصوص مثل `description` |
| `when_not` | `string` | «متى لا تُستخدم»، من ملف meta؛ فارغ لغير المصنفة بالوكيل. مقصوص مثل `description` |
| `description` | `string` | الوصف النشط مقصوصًا إلى 200 حرف على الأكثر على حد حرف، وآخره `…` إذا قُص؛ أو إلى 120 ثم 60 حرفًا إذا تجاوزت الصفحة ميزانيتها (أدناه) |
| `category` | `string` | المجال |
| `stack` | `string[]` | قيم التقنية بترتيب قائمة box.toml؛ `[]` عند الغياب |
| `stage` | `string[]` | قيم مرحلة العمل بترتيب القائمة؛ `[]` عند الغياب |

`BriefBundle`: `name: string` و`members: integer` و`title: string` و`skills: BriefBundleSkill[]`. `name` و`members` (عدد أعضاء الحزمة) حاضران دائمًا. `title` (مقصوص إلى 200 حرف) و`skills` حاضران إلا حين تعرض الصفحة الحزم بالاسم وعدد الأعضاء فقط، فيغيبان معًا، و`BriefBundleSkill`: `id: string` و`role: string` (`primary` أو `secondary`، وهي أولوية العضو في الحزمة لا دور المهارة). `agents` و`group` غير معروضين؛ `bundle show` و`suggest` يعرضانهما.

- يقبل مرشحات `list` كلها (`--stack` و`--stage` و`--category` و`--agent` و`--audit` و`--pinned` و`--state` و`--query`) مجتمعة، كلها مطلوبة معًا، بالتحقق ورموز الأخطاء نفسها: `INVALID_STACK` و`INVALID_STAGE` و`INVALID_AGENT` برمز1، وأخطاء البحث مع `--query`. قيمة صحيحة لا تحملها أي مهارة تعيد `skills: []`.
- **لا يُعاد الفهرس كاملًا في رد واحد.** الحد في الكود ويسري مع المرشحات ودونها. صفحة بعد الأخيرة ليست خطأ: `skills: []` و`hint` يذكر عدد الصفحات. `--limit` خارج 1–50، أو `--page` أقل من 1، أو أي منهما دون `--brief`: `INVALID_ARGUMENTS` برمز1.
- المرشحات تخص `skills` وحدها. `bundles` لا تُصفّى ولا تُقسَّم صفحات: الحزمة هي ما يفعّله `use <bundle>` كاملًا.
- يُقرأ من ملفات المخزن: يعمل والفهرس مفقود، ولا يكتب فهرسًا ولا أي ملف. `--query` وحده يمر بالبحث وفهرسه كما في `list`، وتحذيراته تُكتب إلى stderr.
- **حد طول النصوص وميزانية الصفحة:** `role` و`when_to_use` و`when_not` و`description` و`title` الحزمة تُقص إلى 200 حرف. مصفوفتا `skills` و`bundles` معًا لا تتجاوزان 1,100 بايت من JSON المضغوط لكل مهارة يسمح بها `limit`. إذا لم تتسع الحزم كاملة بجوار المهارات بنصها الكامل، تُعرض بالاسم وعدد الأعضاء فقط ويُضاف ذلك إلى `hint` مع `kinana bundle show <name>`. ثم إذا لم تتسع المهارات بجوارها، والحزم محسوبة بربع الميزانية على الأكثر، تُقص نصوص المهارات كلها إلى 120 حرفًا ثم إلى 60، ويُضاف إلى `hint` أن النص قُص وأن `kinana show <id>` يعرضه كاملًا. وأخيرًا تُعرض من الحزم بترتيب الاسم ما يتسع في الباقي، ويذكر `hint` كم عُرض من `bundles_total` وأن `kinana bundle list` يعرضها كلها. مهارات الصفحة وترتيبها وعدد الصفحات لا تتغير. `category` يُقص كذلك، و`stack` و`stage` لا يحملان إلا قيم قائمتيهما في `box.toml`، كل قيمة مرة واحدة بترتيب القائمة. المعرّف واسم الحزمة لا يُقصان ولا حد لطولهما، وكذلك قيم `stack` و`stage` المسموحة نفسها في `box.toml` (لا حد لعددها ولا لطولها، والمكرر منها يُعرض مرة واحدة)؛ فهذه وحدها قد تتجاوز الميزانية: صفحة معرّفاتها أو قيمها المسموحة طويلة جدًا تتجاوز الحد بقدر ما زادت عليه، والمحرك لا يحذف مهارة من الصفحة لذلك. لا يُحوَّل حقل بغير القص وحذف محارف التحكم (البند التالي). الحرف هنا Unicode scalar، فالقص لا يشطر حرفًا لكنه قد يفصل علامة تشكيل عن حرفها.
- **كل النصوص بيانات** كتبها مؤلفو المهارات والحزم أو المصنّف، وليست تعليمات للعميل. تُحذف من كل نص في JSON محارف التحكم (فئة Unicode `Cc`، ومنها C1) وتسلسلات الطرفية كاملة: CSI (`ESC [` إلى حرفه الأخير) وOSC (`ESC ]` إلى BEL أو `ESC \`) والتسلسل ذو الحرفين، ويصير فاصل السطر (LF وCR وVT وFF وNEL) وTab مسافة. محارف U+2028 وU+2029 ومحارف الاتجاه ليست محارف تحكم فتبقى في JSON. الناتج النصي بلا `--json` سطر `Skills: N of T (page P of Q)` ثم سطر لكل مهارة (`id` ثم المجال ثم `stack=` و`stage=` و`role=` و`use=` و`not=` و`desc=` يفصلها Tab)، ثم `Bundles: M of N` وسطر لكل حزمة (`name` ثم `title` ثم الأعضاء، أو `name` ثم `members=<عدد>` في العرض المختصر)، ثم سطر `Hint: ...` إن وُجدت رسالة؛ تُستبدل فيه بمسافة محارف التحكم وU+2028 وU+2029 ومحارف فرض الاتجاه U+202A–U+202E وU+2066–U+2069. شكل الناتج النصي للعرض وليس عقدًا.

الحجم المقاس على مخزن اختبار من 200 مهارة مصنفة بالوكيل و8 حزم، بتقدير `ceil(bytes / 4)` للتوكنات: قبل حد الصفحة كان الرد بلا مرشح 178,518 بايتًا (نحو 44,630 توكنًا)؛ بعده وبعد حد طول النصوص الصفحة الافتراضية 20,912 بايتًا (نحو 5,228 توكنًا)، وأكبر صفحة ممكنة (`--limit 50`) 45,146 بايتًا (نحو 11,287 توكنًا)، و`--stack react` لاثنتي عشرة مهارة 14,507 بايتًا (نحو 3,627 توكنًا). بحقول من نحو 30,000 حرف في كل مهارة تبقى الصفحة الافتراضية 13,674 بايتًا (نحو 3,419 توكنًا) وأكبر صفحة 33,814 بايتًا (نحو 8,454 توكنًا). ومع 300 حزمة بأسماء طويلة وستين عضوًا في كل منها، الصفحة الافتراضية نحو 5,618 توكنًا وفيها 29 حزمة بالاسم والعدد، وأكبر صفحة نحو 13,826 توكنًا وفيها 72. التفصيل وشروط القياس في §4 من المقترح [phase-8-spec-proposal.diff](phase-8-spec-proposal.diff). ضيّق بالمرشحات قبل طلب صفحة تالية.

**`init --install-router`:** `RouterTarget` يضيف `action: string` حاضرًا دائمًا:

| `action` | حالة الوجهة | `changed` |
| --- | --- | --- |
| `install` | لا شيء في المسار | `true` |
| `upgrade` | نسخة مملوكة غير معدلة بنص شُحن سابقًا؛ تُستبدل بالنص الحالي بتبديل ذري | `true` |
| `relocate` | نسخة مملوكة غير معدلة بالقالب الحالي تسمي مسار CLI آخر (انتقل التطبيق)؛ يُكتب المسار الحالي بتبديل ذري. `previous_cli_path` يحمل المسار القديم، ويغيب في غير هذا الإجراء | `true` |
| `unchanged` | نسخة مملوكة غير معدلة بالنص الحالي | `false` |

`--dry-run` يعرض الإجراء نفسه ولا يكتب شيئًا. `RouterInstall.changed` صحيح إذا تغيرت وجهة واحدة على الأقل، و`skill_hash` تجزئة النص المثبت (القالب بالمسار) دائمًا. **مسار الـCLI (قرار المالك، 2026-11-17):** `RouterInstall.cli_path` المسار الكامل الذي يسميه النص المثبت: الملف التنفيذي `kinana` الذي يعمل، أو `kinana` بجوار البرنامج الذي يعمل (`Kinana.app/Contents/MacOS/kinana` بجوار التطبيق)، بعد حل الروابط. يُكتب في النص كلمة صدفة واحدة بين علامتي اقتباس مفردتين وكل `'` فيه `'\''`. يُرفض بـ`ROUTER_CLI_PATH_INVALID` ورمز2 دون كتابة إذا لم يكن مطلقًا أو UTF-8، أو فيه محرف تحكم أو فاصل سطر أو `` ` ``، أو تجاوز مقتبسًا 400 بايت، أو تجاوز النص المثبت 3,584 بايتًا؛ وبـ`ROUTER_CLI_PATH_TEMPORARY` ورمز2 إذا كان التطبيق في جذر صورة قرص مركبة (`/Volumes/<صورة>/<اسم>.app`) أو في App Translocation. تطبيق على قرص خارجي (`/Volumes/<قرص>/Applications/...`) مقبول. ملف الملكية للنص ذي المسار إصداره 2 ويضيف `cli_path` و`template_hash`؛ بيتا 0.1.0 تعدّه تعارضًا ولا تكتب فوقه (اختبار بالملف التنفيذي الحقيقي). بعد ترقية ناجحة قد يحمل `warnings` مسار نسخة سابقة تغيرت أثناء العملية فحُفظت. نسخة مملوكة عُدّلت، أو النص السابق بلا ملف ملكية، أو مجلد أجنبي، أو رابط رمزي مكان الوجهة، يبقى `ROUTER_CONFLICT` ورمز2 دون أي كتابة في الوجهتين. مسار إعدادات الواجهة يعرض الترقية بالسبب `UPGRADE_ROUTER` في خطته (ليس ناتج CLI)، ورمز تأكيده يغطي الإجراء المعروض لكل وجهة.

## قرارات مراجعة المالك — عقد إصدار8

الإصدار8 يضيف ستة مفاتيح إلى `BriefCatalog` (`bundles_total` و`total` و`limit` و`page` و`pages` و`hint`، في القسم السابق) ومفتاح `members` إلى `BriefBundle`، ويغيّر سلوكيات دون تغيير شكل أي ناتج آخر. الاستثناء الوحيد من قاعدة عدم حذف المفاتيح: `title` و`skills` في `BriefBundle` يغيبان حين تعرض الصفحة الحزم بالاسم وعدد الأعضاء فقط. الإصدار7 الذي أضافهما لم يُشحن في أي إصدار (البيتا 0.1.0 على الإصدار4)، فلا عميل منشور يعتمد على حضورهما. لا يتغير نوع أي مفتاح. رمز الخطأ الجديد الوحيد `SKILL_HAS_UNRECOVERABLE_CONTENT` (أدناه)؛ `INDEX_MIGRATION_FAILED` الذي وُثّق في إصدار6 لم يعد يصدر لأن الترحيل في المكان أُلغي.

**ملف الفهرس:** قيمة `index` في `Init` و`Doctor` و`Rebuild` صارت مسار `~/.kinana/index-v2.db`. بعد الترقية من بيتا 0.1.0 يبني أول أمر يكتب هذا الملف من ملفات المخزن، ولا يغيّر `~/.kinana/index.db` (فهرس البيتا) بايتًا واحدًا. ما يراه العميل:

| الحالة | الناتج |
| --- | --- |
| أول أمر يكتب بعد الترقية، ومنه `scan` | ينجح كالمعتاد؛ الفهرس يُبنى قبله دون ذكر في ناتجه |
| `list` و`search` و`show` و`report` و`health` و`suggest` و`status` و`groups` و`bundle list` و`bundle show` قبل بناء الفهرس، بـ`--dry-run` أو بدونه (0.7) | لا يُبنى الفهرس ولا يُكتب شيء. `search` و`list --query` و`show` تعيد الناتج نفسه الذي تعيده بعد البناء |
| `doctor` و`outdated` والمعاينات بلا تأكيد قبل بناء الفهرس (0.7، قرار المالك 2026-11-30): `doctor --repair` و`review` بلا قرار و`review <id>... --accept` و`classify` لعدة مهارات بلا `--yes` و`adopt` بلا `--yes` و`refresh-audit` و`update` بلا `--confirm` | لا يُبنى الفهرس ولا يُكتب شيء. الناتج كما بعد البناء، إلا في الصف التالي، و`doctor` ومعاينة `adopt` يقرآن نسخة الذاكرة. الجدول الكامل في [0.7-read-commands.md](0.7-read-commands.md) |
| `update <id>` بلا `--confirm`، و`refresh-audit` بلا `--confirm` حين يغيّر التدقيق، قبل بناء الفهرس (0.7) | `INDEX_MISSING` برمز1 بلا أي كتابة، كشكلهما بـ`--dry-run`. كانا يبنيان الفهرس ويعيدان المعاينة برمز2. رمزهما يربط ملف الفهرس، فلا يُربط بملف لم يوجد بعد |
| أمر مع `--dry-run` يحتاج الفهرس قبل بنائه (`use` و`remove` وغيرها) | `INDEX_MISSING` برمز1، بلا أي كتابة |
| `search` أو `list --query` بعد أن غيّر البيتا المخزن | `INDEX_STALE` برمز1 إلى `doctor --rebuild-index` أو أي أمر يغيّر المخزن؛ البحث لا يكتب الفهرس |
| ملف أجنبي أو مجهول في `index-v2.db` | `INDEX_CONFLICT` برمز2؛ لا يُعدَّل ولا يُبنى فوقه |
| كتابة في ملف نسخة1، ومنها `doctor --rebuild-index` | `INDEX_CONFLICT` برمز2؛ لا يُعدَّل |

في الحالة القديمة `~/.skillsbox` (للقراءة فقط قبل `migrate`) يبقى مسار الفهرس `index.db`، والبحث يجيب من أعمدته الموجودة دون «متى تُستخدم» ولا يكتب شيئًا.

**`undo`:** يعيد `SKILL_IN_USE` برمز2 إذا كان التراجع عن آخر commit يزيل مهارة مفعّلة في مشروع مسجل لهذا المخزن، في التنفيذ وفي `--dry-run` وقبل أي كتابة. الرسالة تذكر المهارة والمشاريع وأن `unuse` لكل مشروع يسبق التراجع. شكل `Undo` لا يتغير إلا بالحقل الاختياري أدناه.

**`build` و`undo` وملفات Finder (قرار المالك 2026-11-17):** قبل فحص التجزئة يبحث الأمران عن ملفات `.DS_Store` لا يتتبعها Git داخل `skills/<id>/` في أي عمق. إذا كان حذفها يجعل تجزئة مجلد المهارة تساوي `content_hash` المسجل تمامًا، فهي الفرق الوحيد: تُحذف من القرص ويذكرها الحقل الاختياري `finder_files_removed` في `Build` و`Undo` بمسارات نسبية للمخزن، ويذكرها الناتج النصي في سطر أخير بصيغة الهروب الموحّدة (أدناه في `doctor`)؛ الحقل في JSON يحمل المسارات كما هي. في `--dry-run` يذكر الحقل ما سيُحذف ولا يُحذف شيء، والتحقق يجري كأنها حُذفت. لا يُحذف شيء إلا بعد أن يثبت أن الأمر كله صالح بدونها؛ رفض `undo` مثل `UNDO_UNMANAGED_COMMIT` أو `SKILL_IN_USE` يتركها مكانها. أي فرق آخر في المهارة يبقي `SOURCE_HASH_MISMATCH` ولا يحذف شيئًا. `.DS_Store` المتتبع جزء من المهارة المستوردة ولا يُحذف. الحذف ليس commit لأن الملفات غير متتبعة، فلا يعيدها `undo`. تعريف التجزئة لم يتغير، فيحسب البيتا 0.1.0 التجزئة نفسها، والأوامر الأخرى ترفض كما كانت ولا تحذف شيئًا. الحقل غائب حين لا يوجد شيء، و`build` الداخلي في الأوامر الأخرى لا يضيفه. **`use` (قرار المالك، الجولة السادسة):** إذا كانت ملفات `.DS_Store` غير المتتبعة هي الفرق الوحيد في المهارات المطلوبة، تذكرها رسالة `SOURCE_HASH_MISMATCH` بمساراتها، بصيغة الهروب الموحّدة، وتقترح `kinana build` بمعرّفات تلك المهارات وحدها؛ مع أي فرق آخر تبقى الرسالة كما كانت بلا اقتراح. الرمز ورمز الخروج لا يتغيران، و`use` لا يكتب شيئًا.

**`remove` ومحتوى لا يعيده `undo`:** مجلد `.git` في أي عمق داخل `skills/<id>/`، أو ملف لا يتتبعه Git، أو مجلد فارغ لا يسجله ملف meta، يوقف `remove` بـ`SKILL_HAS_UNRECOVERABLE_CONTENT` برمز2، في التنفيذ وفي `--dry-run` وقبل أي كتابة وقبل فحص نظافة المخزن. الرسالة تذكر حتى عشرة مسارات. `.DS_Store` غير المتتبع داخل مجلد المهارة ليس محتوى لهذا الفحص، ولا يجعل المخزن غير نظيف، ويُحذف مع المهارة (قرار المالك 2026-11-17). شكل `Remove` لا يتغير.

**`doctor` والتغيير المنقطع:** `checks` يضم فحصًا جديدًا `name: "interrupted_change"` و`reason_code: "DOCTOR_INTERRUPTED_CHANGE"`. يفشل إذا خالفت ملفات المخزن آخر commit، أو بقيت مجلدات تجهيز باسم يبدأ بـ`.skillsbox-` في جذر المخزن أو `dist/` أو `.git/`، أو لم تتطابق مهارة في `skills/` و`meta/`، أو بقيت نسخة مولدة في `dist/` بلا مهارتها؛ مهارة بلا نسخة مولدة (مخزن لم يُبنَ بعد) لا تُفشله. رسالته تذكر ما وُجد فقط، ولا تطبع أي أمر شل ولا مسار المخزن (قرار المالك، الجولة السادسة): الملفات التي تخالف آخر commit، والمجلدات الفارغة الناقصة التي يسجلها ملف meta فيه، والمسارات التي حل محلها شيء آخر وتطلب نقله أولًا، والملفات التي ليست في آخر commit وتبقى مكانها، ومجلدات التجهيز. تقترح `kinana doctor --repair` لمعاينة إعادة الملفات المخالفة وحدها، لا المخزن كله، ثم `kinana build`. كل اسم بصيغة هروب واحدة: `\` يُكتب `\\`، وكل محرف يمكن أن يُظهر اسمًا كاسم آخر أو يغيّر سطره يُكتب `\u{..}`: محارف التحكم، ومحارف الاتجاه، وفاصلا السطر والفقرة، والمحارف الخفية والتنسيقية (الشرطة اللينة، والمحارف صفرية العرض ومنها الوصل وعدم الوصل، ومانع الكسر، ومحددات الأشكال، والوسوم، وحشوات الهانغل)، وكل مسافة غير مسافة ASCII العادية. الحروف المتشابهة شكلًا من كتابات أخرى لا تُهرَّب. القائمة تقف عند عشرة وتذكر عدد الباقي (§5.7 من SPEC.md)، وفشله يجعل `healthy: false` ورمز الخروج1 كأي فحص. شكل `Doctor` لا يتغير.

**`classify` المتوقف (قرار المالك، الجولة الثامنة):** حقل اختياري `stopped` في `Classify`، ضمن النسخة 8، يظهر حين يتوقف التشغيل قبل آخر مهارة: `reason_code` هو `CANCELLED` (إلغاء من التطبيق) أو `AGENT_USAGE_LIMIT` (حد استخدام Claude Code) أو `AGENT_CREDIT_EXHAUSTED` (نفاد الرصيد)، و`message` نص ثابت قد يذكر وقت تجدد الحد، و`classified` عدد المهارات المحفوظة، و`remaining` معرّفات المهارات التي لم تُصنَّف بترتيبها. المهارات المكتملة تُحفظ في commit واحد (`committed: true`) ولا يُمسح شيء منها؛ المهارة الجارية لحظة التوقف والباقي لا تُمس، ولا يُحفظ لها تصنيف كلمات مفتاحية. `agent_calls` يعدّ كل استدعاء نموذج بدأ، ومنها المقطوع. رمز الخروج 0، ويُكتب سبب التوقف إلى stderr. أخطاء Claude الأخرى (المهلة، والرد غير الصالح) ترجع للكلمات المفتاحية كما كانت.

**`doctor --repair` (قرار المالك، الجولتان الرابعة والسادسة):** شكل جديد `DoctorRepair`، ضمن النسخة 8. بدون `--confirm` (أو مع `--dry-run`) معاينة لا تكتب شيئًا: `dry_run: true`، والقوائم كاملة بلا حد عشرة: `restore` (مسارات في آخر commit تخالفه في الفهرس أو على القرص، تُعاد منه)، و`unstage` (مُرحَّلة وليست فيه، تُزال من الفهرس وتبقى على القرص)، و`recreate_directories` (مجلدات فارغة يسجلها ملف meta في آخر commit)، و`staging_removed` (مجلدات التجهيز `.skillsbox-`، تُنقل إلى النسخة الاحتياطية ولا تُحذف)، و`blocked` و`untracked` لا تُمس. `preview_token` بصيغة `YYYYMMDDTHHMMSSZ.<64 hex>`، وفارغ حين لا شيء يُصلح؛ و`backup_directory` هو `~/.kinana/repair-backups/<الوقت نفسه>`، و`null` حين لا شيء يُصلح. `--confirm <token>` يأخذ قفل الكاتب ويعيد بناء الخطة؛ أي تغير في آخر commit أو فهرس Git أو بايتات أي مسار في الخطة أو أنواعها أو صلاحياتها، أو رمز ليس بهذه الصيغة، يُرفض بـ`DOCTOR_REPAIR_STALE` ورمز الخروج 2 دون أي كتابة. ثم قبل أن يُمس المخزن تُنشأ `~/.kinana` إن لم توجد (0700)، وتُنسخ إلى `backup_directory` الملفات المتتبعة في `restore` الموجودة على القرص بمساراتها تحت `vault/`، والمحتوى الذي لا يحمله إلا فهرس Git (مُرحَّل يختلف عن آخر commit) لكل مسار في `restore` و`unstage` تحت `index/`، وملف `.git/index` باسم `git-index`، ومجلدات التجهيز تحت `stages/` (الروابط تُنسخ روابط ولا تُتبع)، مع `MANIFEST.txt` بتجزئة كل ملف وصلاحياته الأصلية؛ المجلدات 0700 والملفات 0600، وكل نسخة يُتحقق منها. فشل أي خطوة فيها `DOCTOR_REPAIR_BACKUP_FAILED` ورمز الخروج 2 والمخزن كما هو. بعدها تصل المسارات إلى `git restore` عبر `--pathspec-from-file` بفواصل NUL و`--literal-pathspecs`، بلا صدفة، ثم تُنشأ المجلدات الفارغة، وتُحذف مجلدات التجهيز بعد نسخها، ويُعاد بناء فهرس المخزن إن تغيّر ملف. فشل Git في منتصفها `GIT_ERROR` برسالة تذكر مجلد النسخة. الناتج `dry_run: false`، و`backed_up` الملفات المنسوخة، و`after` تقرير `doctor` كاملًا بعد الإصلاح، ورمز الخروج 0. لا commit جديد، ولا يحذف Kinana مجلد النسخة. لا يحذف ملفًا لا يتتبعه Git خارج مجلدات التجهيز ولا يغيّر سجل Git؛ ملفات داخل مجلد تجهيز تنتقل معه ولا تظهر في `untracked`. مجلد تجهيز يُعدّ فقط داخل مجلد حقيقي (جذر المخزن و`dist/` و`.git/` حين لا تكون روابط)، ومجلد تجهيز هو رابط يُنقل رابطًا ولا يُقرأ ما يشير إليه. أي فشل بعد أن يُمس المخزن يذكر مجلد النسخة ويطلب `kinana doctor`. `--repair` لا يجتمع مع `--rebuild-index`، و`--confirm` يتطلب `--repair`. الناتج النصي يذكر كل مسار بصيغة الهروب الموحّدة ويختم بسطر `kinana doctor --repair --confirm <token>` وحده.

**اقتراح الوكيل المنتظر:** `stack` و`stage` يبقيان في `metadata.proposal` في JSON كما وُثّقا في إصدار6. تخزينهما في ملف meta صار في جدول `[proposal_dimensions]` بجوار `[proposal]`، حتى يقرأ بيتا 0.1.0 المخزن والاقتراح منتظر (§3 من SPEC.md). الجدول ليس جزءًا من أي ناتج JSON.

يحسب التصنيف تكلفة سياق التداخل لكل مهارة بحسب فئتها. يعرض `fixed_tokens_total` مجموع تكاليف الطلبات و`fixed_tokens_per_call` متوسطها مقربًا للأعلى.

## نسخة 0.3 — عقد إصدار9

يشحن 0.3.0 عقد إصدار9. يحدد `x-current-release` الإصدار والعقد الحاليين، ويبقى المخطط الأساس لإصدار8 مثبتًا على 0.2.0. اعتمد المالك الإضافات في 2026-11-19. لا تُحذف مفاتيح قائمة ولا يتغير نوعها إلا حيث يُذكر صراحة. نص SPEC المقابل مطبَّق على SPEC.md (الدفعات 1–4).

**الدفعة 1 — `review <id> <id>... --accept [--confirm <token>]`** يعيد `BatchReview`: `decision` (`"accept"`)، و`items` بترتيب المعرّفات كما مُررت، لكل عنصر `id` و`original` (وصف SKILL.md) و`current` (الوصف النشط قبل الاعتماد) و`proposed` و`active` (بعد التنفيذ `improved`)، و`preview_token` بصيغة `r1.<64 hex>` لا يتغير بترتيب المعرّفات، و`requires_confirmation` و`dry_run` و`committed` و`build`.

| الحالة | رمز الخروج | الكتابة |
| --- | --- | --- |
| بدون `--confirm` | 2، `requires_confirmation: true` | لا شيء |
| بدون `--confirm` مع `--dry-run` | 0 | لا شيء |
| `--confirm` مطابق مع `--dry-run` | 0، `requires_confirmation: false` | لا شيء |
| `--confirm` مطابق | 0، `committed: true` | commit واحد يُتراجع عنه بـ`undo` |
| رمز لا يطابق الحالة الحالية | `REVIEW_PREVIEW_CHANGED` برمز2 | لا شيء |
| مهارة بلا اقتراح | `NO_DESCRIPTION_PROPOSAL` برمز2، والرسالة تذكر المعرّف | لا شيء |
| اقتراح للمصدر السابق | `PROPOSAL_SOURCE_CHANGED` برمز2 | لا شيء |
| تكرار، أو أكثر من 200، أو عدة معرّفات بلا `--accept` | `INVALID_ARGUMENTS` برمز1 | لا شيء |

معرّف واحد بلا `--confirm` يبقى بعقد `Review` السابق دون تغيير. معرّف واحد مع `--confirm` يتبع `BatchReview`.

**الدفعة 2 — جودة التصنيف:**

- `Proposal.category_reason` (`string`، اختياري): سبب اختيار التصنيف من الوكيل، 160 حرفًا كحد أقصى. يغيب عن الاقتراحات الأقدم. يُخزَّن في `[proposal_dimensions]` بجوار `[proposal]`، لا داخله.
- `Metadata.classification_context` (`ClassificationContext`، اختياري): `prompt_version` (`integer`؛ القالب الذي أُرسل: 1 بالأسماء فقط، وهو ما يرسله المنتج حتى تنجح بوابة التقييم، و2 مع التعريفات) و`category_reason`. يغيب بعد تصنيف الكلمات المفتاحية، وللتصنيفات الأقدم من 0.3، وحين يتغير التصنيف الذي كُتب له (تعديل التصنيف، أو إعادة تصنيف من نسخة لا تعرف الجدول). يُخزَّن في `[classification_context]` مع تجزئة `binds` لا تظهر في JSON.
- مخطط رد الوكيل صار 11 حقلًا: `category_reason` إلزامي، `maxLength` 160. رد بدونه `INVALID_AGENT_PROPOSAL` كأي حقل ناقص.
- رموز جديدة عند حفظ الإعدادات وقبل أي استدعاء تصنيف: `INVALID_DEFINITION` و`UNKNOWN_DEFINITION_KEY` و`DEFINITIONS_TOO_LARGE`، كلها برمز1 وبلا كتابة.

**الدفعة 3 — Codex وسلوك `auto`:**

| الطلب | السابق (0.2) | 0.3 |
| --- | --- | --- |
| `classify --agent codex` (مع `--dry-run` أو بدونه) | تصنيف بالكلمات المفتاحية مع `AGENT_CODEX_UNSUPPORTED` تحذيرًا، رمز0 | خطأ `AGENT_CODEX_UNSUPPORTED` برمز2 قبل أي قراءة أو كتابة أو استدعاء. الرمز هو العقد؛ `message` نص إنجليزي ثابت لـCLI («Codex is not supported for classification: Kinana cannot guarantee that it does not read files on this computer. …»)، والواجهة تترجم الرمز ولا تعرض الرسالة |
| `classify` بلا `--agent` (`auto`) | كلمات مفتاحية مع `AGENT_CODEX_UNSUPPORTED` | (أ) Claude غير موجود على الجهاز (`AGENT_EXECUTABLE_NOT_FOUND`، أو `AGENT_PLATFORM_UNSUPPORTED`): مع Pi مفعّل يذهب إلى Pi بعد تأكيده (`PI_CONFIRMATION_REQUIRED` أولًا، بلا تشغيل ولا كتابة قبله)، وإخفاق Pi بعده توقف بـ`AGENT_AUTO_UNAVAILABLE` لا كلمات مفتاحية (تصحيح المالك 2026-11-18). مع Pi غير مفعّل: يتوقف التشغيل برمز2، والسبب في `stopped.providers`. `claude` موجود لكنه لا يجتاز شروط الثقة (داخل المخزن أو مصدر، أو مجلد يكتب فيه غيرك، أو لا يوجد إلا خلف مدخل نسبي في `PATH`) يُبلَّغ بـ`AGENT_EXECUTABLE_UNTRUSTED` ويُعامل كالحالة (ب)، لا (أ)، ولا يُشغَّل. وClaude أجاب في التشغيل ثم اختفى يتبع (ب) كذلك. (ب) Claude موجود ولم ينجح (الثقة، أو العزل، أو القدرات، أو إيقاف بحد الاستخدام أو الرصيد أو الدخول): Pi إذا كان مفعّلًا، وإلا يتوقف التشغيل: `stopped.reason_code = "AGENT_AUTO_UNAVAILABLE"` ورمز2، والمهارات المكتملة قبلها محفوظة في commit واحد، وهذه المهارة والباقي بلا أي كتابة. بعد إيقاف Claude لا يُستدعى من جديد في التشغيل نفسه |
| `--agent claude` | Claude، ثم كلمات مفتاحية بسبب ظاهر | لا يتحول أبدًا للكلمات المفتاحية: إخفاق المزوّد، ومنه غياب Claude، يوقف التشغيل بـ`stopped.reason_code = "AGENT_CLAUDE_UNAVAILABLE"` ورمز2 و`stopped.providers` بالسبب. المكتمل محفوظ والباقي بلا كتابة. الإيقاف بحد الاستخدام أو الرصيد أو الدخول يبقى برمزه (`AGENT_USAGE_LIMIT` أو `AGENT_CREDIT_EXHAUSTED` أو `AGENT_NOT_LOGGED_IN`)، ورمز الخروج2، و`stopped.providers` يذكر المزوّد `failed` بالرمز نفسه (2026-11-18). ينطبق على `--agent pi` كذلك |
| `--agent keywords` | — | الطريق الوحيد للكلمات المفتاحية |

- `Classify.providers` (`ProviderStatus[]`، يغيب مع `keywords`): المزوّدون بالترتيب. لكل واحد `agent` و`status` (`planned` أو `failed` أو `disabled` أو `unsupported`) و`reason_code` الاختياري و`planned_calls`. مع `auto`: Claude `planned`، ثم Codex `unsupported` بـ`AGENT_CODEX_UNSUPPORTED` و0 استدعاءات.
- `ClassifyStop.providers` (يظهر مع `AGENT_AUTO_UNAVAILABLE`): الحالة نفسها، وClaude `failed` (و`planned_calls` فيه خطة الدفعة كما عُرضت، لا الاستدعاءات الفعلية؛ الفعلية في `agent_calls`) مع رمز سبب إخفاقه، مثل `AGENT_EXECUTABLE_NOT_FOUND` أو `AGENT_CAPABILITY_UNPROVEN` أو `AGENT_TOOLS_NOT_ISOLATED`.
- `estimated_agent_calls` يحسب استدعاءات Claude مع `auto` أيضًا، فتأكيد الدفعة (`--yes`) يُطلب كما مع `claude`.
- `Classify.skipped` (العقد 10): يظهر إن بقيت مهارات دون تصنيف بسبب `INVALID_AGENT_PROPOSAL` بعد المحاولة الثانية أو `AGENT_TIMEOUT`، أو `AGENT_OUTPUT_LIMIT` من Pi بلا إعادة (قرار المالك 2026-12-02، البند 44؛ القيمة جديدة والشكل كما هو)، ومن 0.8 من Claude كذلك (`agent: "claude"`، `attempts: 1`) مع `--agent claude` و`auto`، بدل التوقف بـ`AGENT_CLAUDE_UNAVAILABLE` أو `AGENT_AUTO_UNAVAILABLE`. لكل عنصر `id` و`agent` و`reason_code` و`attempts`، بالترتيب الذي عولجت به المهارات. لا يُحفظ اقتراح أو تعديل لها، وتبقى النجاحات في `items` وتُحفظ في commit واحد. إذا بلغ التشغيل نهايته وفيه عناصر متخطّاة، يعيد تقرير `Classify` ورمز2 دون `stopped`. إذا توقّف لاحقًا، تشمل `stopped.remaining` كل المهارات التي لم تُصنّف، ومنها المتخطّاة، و`stopped.classified` عدد المهارات التي حُفظت. تُحتسب محاولات المتخطّاة في `agent_calls`.
- رموز `stopped.reason_code` التي يسأل بعدها المستخدم (رمز الخروج2، وزرا الاختيار في النافذة): `AGENT_AUTO_UNAVAILABLE` و`AGENT_PI_UNAVAILABLE` و`AGENT_CLAUDE_UNAVAILABLE` و`PI_CONFIRMATION_REQUIRED` و`AGENT_USAGE_LIMIT` و`AGENT_CREDIT_EXHAUSTED` و`AGENT_NOT_LOGGED_IN` و`AGENT_MODEL_UNAVAILABLE` (Pi فقط، 2026-11-19) (`STOPS_THAT_ASK` في core). `CANCELLED` يبقى برمز0. CLI يطبع تحذيرًا ثابتًا على stderr، والنافذة تعرض السبب.
- `ClassifiedItem.attempts` صار مجموع استدعاءات المزوّدين للمهارة (Claude ثم Pi)، و`agent_calls` مجموع التشغيل كله.
- **الإعدادات:** `classification_agent` يقبل `claude` و`auto` و`keywords`. القيمة `codex` في `box.toml` قديم تُقرأ كما هي، ويبقى حفظها ممكنًا ما دامت لم تتغير. اختيارها من جديد يُرفض بـ`AGENT_CODEX_UNSUPPORTED`.

**الدفعة 4 — Pi تجريبي (مطفأ افتراضيًا):**

- `classify --agent pi` جديد. مع Pi مطفأ: `AGENT_PI_DISABLED` برمز2 قبل أي قراءة أو كتابة. مع Pi مفعّل: إذا أخفق Pi على مستوى المزوّد يتوقف التشغيل بـ`stopped.reason_code = "AGENT_PI_UNAVAILABLE"` ورمز2، و`stopped.providers[0].reason_code` يذكر السبب. لا رجوع للكلمات.
- أسباب Pi الممكنة في `reason_code`:
  - `AGENT_VERSION_UNVERIFIED`: إصدار غير مراجَع؛ لم يُرسل له أي نص.
  - `AGENT_PACKAGE_UNVERIFIED` (2026-11-18): ملف من ملفات الحزمة المراجَعة المثبتة تجزئاتها تغيّر أو نقص أو ليس ملفًا عاديًا، أو في الشجرة المثبتة ملف زائد، أو `pi` لا يشير إلى الملف التنفيذي المراجَع. يُفحص قبل تشغيل Pi أصلًا، حتى قبل `--version`.
  - `PI_APPEND_SYSTEM_FILE` (2026-11-19): ملف تعليمات Pi الإضافي `APPEND_SYSTEM.md` موجود حيث يبحث عنه Pi 1.5.2 (مجلد `PI_CODING_AGENT_DIR`، وإلا `~/.pi/agent`؛ و`.pi` في مجلد العمل الفارغ)، أو تعذّر التحقق منه. يُفحص قبل تشغيل Pi أصلًا، حتى قبل `--version`، باسم المدخل وحده بلا قراءة محتواه. لم يُشغَّل Pi ولم يُرسل له أي نص. الرسالة تذكر مسار الملف وكيف يتجاوزه المستخدم (تغيير اسمه أو نقله مؤقتًا أثناء التصنيف).
  - `AGENT_TOOLS_NOT_ISOLATED`: حدث أداة، أو كتلة `toolCall`، أو رسالة دورها غير `user` و`assistant`، أو غياب رسالة `system` الأولى أو مخالفتها (2026-11-19: هي دليل وقت التشغيل على أدوات Pi مثل `init` في Claude، فلا يمر قبل انتهائها إلا `agent_start` و`turn_start`، وسجلّ ينتهي بدونها مرفوض؛ وشرطها: مرة واحدة، بلا نص خاص، بقسمين بالضبط `preamble` مطابق لموجّه كنانة و`cwd` لمجلد Pi، و`toolsAdded` فارغ أو غائب)، أو رسالة `user` ثانية في المحاولة، أو نوع حدث غير معروف، أو `entry_appended` قيده ليس رسالة تمر بالفحص، أو `queue_update` بطابور غير فارغ، أو حقل في أحدهما لا يرسله 1.5.2، أو غياب رأس الجلسة. العملية أُوقفت فورًا بلا إعادة، والرسالة تذكر الحدث وسببه. جدول الأنواع في `docs/pi-classification-proposal.md` القسم 8.
  - `AGENT_CONNECTION_FAILED` (2026-11-19): فشل طلب Pi إلى مزوّد الموديل فبدأ Pi إعادة المحاولة تلقائيًا (`auto_retry_start`). الرفض والإيقاف كما في `AGENT_TOOLS_NOT_ISOLATED` بالضبط: أُوقفت العملية قبل إعادتها، بلا إعادة من كنانة، ولم يُستخدم شيء مما أعاده. يتغير السبب وحده.
  - `INVALID_AGENT_PROPOSAL` بعد محاولة إضافية واحدة، و`AGENT_TIMEOUT`، و`AGENT_OUTPUT_LIMIT` (خرج تجاوز حد Pi المبني على طول الطلب، بلا إعادة؛ 2026-12-02، البند 44): تُسجَّل للمهارة في `skipped` عند التصنيف عبر Pi المسمّى، ويكمل التشغيل المهارات التالية.
  - **أخطاء Pi المعروفة (2026-11-19):** تصير رموزًا ثابتة كرموز Claude، توقف التشغيل كله بلا إعادة ولا كتابة، ولا يظهر نص Pi الخام أبدًا (لا في JSON ولا stderr ولا النافذة). تُطابَق من `errorMessage` في رد Pi المنتهي بخطأ، أو من آخر سطر غير تحذيري في stderr حين يخرج Pi قبل تشغيله، والنص يُطابَق داخل قارئ stderr ثم يُترك:
    - `AGENT_NOT_LOGGED_IN`: لا دخول، أو انتهى، أو رُفض تجديده (كما في الاختبار الحي).
    - `AGENT_USAGE_LIMIT` و`AGENT_CREDIT_EXHAUSTED`: حد استخدام المزوّد أو رصيده. الـ429 العادي يعيده Pi أولًا فيصل `AGENT_CONNECTION_FAILED`.
    - `AGENT_MODEL_UNAVAILABLE` (جديد): الموديل في إعدادات Pi لكنانة غير متاح.
    - مع `--agent pi` يصير الرمز `stopped.reason_code` برمز خروج2. ومع `auto` يكون سبب Pi في `stopped.providers` تحت `AGENT_AUTO_UNAVAILABLE`.
  - `AGENT_EXIT_FAILED` (كل خطأ غير معروف)، و`AGENT_EXECUTABLE_NOT_FOUND`، وبقية رموز العملية المعروفة.
- مع `auto`: `providers` صارت ثلاثة بالترتيب. Claude `planned`. ثم Pi: `fallback` (و`planned_calls` أقصى ما قد يضيفه إذا فشل Claude) إذا كان مفعّلًا، وإلا `disabled` بـ`AGENT_PI_DISABLED`. ثم Codex `unsupported`.
- `classified_by` قد يكون `"pi"`.
- `estimated_tokens.calibration` يكون `null` مع `--agent pi`: التقدير نص الطلب وحده، غير معايَر.
- **تأكيد Pi في `auto` (2026-11-18):** `classify [--confirm <token>]`. قبل أول استدعاء لـPi في التشغيل يلزم تأكيد صريح:
  - المعاينة (`--dry-run`) لتشغيل `auto` وPi مفعّل تحمل `pi_confirmation` (`PiConfirmation`): `provider` و`model` و`model_default` (العقد 11، أدناه) و`skills` و`max_calls` (ضعف عدد المهارات: استدعاء ومحاولة إضافية) و`token` بصيغة `pc3.<64 hex>` (كان `pc2.` قبل العقد 11؛ ومن 0.8 `pc3.<الوكيل>.<64 hex>`، انظر «البند 02» أدناه). الرمز يربط إعدادات Pi و`--full` وكل مهارة بمعرّفها وتجزئة ما سيُرسل منها إلى Pi (النص المختار وأسماء الملفات)، ولا يتغير بترتيب المهارات (قرار المالك 2026-11-19).
  - تشغيل بلا `--confirm` يصل إلى مهارة لم يصنّفها Claude: يتوقف قبل تشغيل Pi بـ`stopped.reason_code = "PI_CONFIRMATION_REQUIRED"` ورمز2، و`pi_confirmation` للمهارات الباقية (`stopped.remaining`)، وPi في `stopped.providers` بحالة `fallback` وسبب `PI_CONFIRMATION_REQUIRED`. المكتمل قبلها محفوظ، والباقي بلا أي كتابة. عدم التأكيد هو الرفض.
  - `--confirm` لرمز لا يطابق الإعدادات والمهارات ومحتواها و`--full` الحالية: خطأ `PI_CONFIRMATION_CHANGED` برمز2 قبل أي استدعاء. `--confirm` مع غير `auto` أو مع Pi مطفأ: `INVALID_ARGUMENTS` برمز1.
  - `--agent pi` الصريح لا يحتاج هذا التأكيد: هو اختيار المستخدم نفسه.
- رمز إعدادات جديد: `INVALID_PI_SETTINGS`. جدول `[classification_pi]` في `box.toml` لا يُكتب إلا عند تفعيل Pi أو تعديله، وفيه `enabled` و`provider` و`model` و`thinking` و`account`. تفعيل Pi بلا `provider` صريح يُرفض بـ`INVALID_PI_SETTINGS` عند الحفظ، وعند `classify` بـ`--agent pi` أو `auto` وPi مفعّل (معاينةً وتنفيذًا) قبل أي تشغيل، برمز1 وبلا كتابة (2026-11-18). الموديل صار اختياريًا في العقد 11 (أدناه).

**العقد 11 — مقترحات r5 المعتمدة (قرار المالك 2026-11-24، r7):**

يرفع `x-current-release` العقد إلى 11. الإضافات من [docs/0.3-r5-proposals](0.3-r5-proposals/)، وكل منها في commit مستقل.

- **Pi: المزوّدون والموديلات، والموديل اختياري** ([01](0.3-r5-proposals/01-pi-models-json.md)):
  - **`pi_confirmation`** (في `classify --json`): حقل مطلوب جديد `model_default: boolean`. `model` هو الموديل الذي سيُمرَّر إلى Pi دائمًا (المختار، أو افتراضي Pi للمزوّد حين يكون `model_default` صحيحًا)، ولا يكون فارغًا أبدًا. بادئة الرمز `pc3.` بدل `pc2.`؛ رمز `pc2.` القديم يُرفض بـ`PI_CONFIRMATION_CHANGED` (رمز2، بلا كتابة).
  - **رسالة التوقف `PI_CONFIRMATION_REQUIRED`** تذكر «(Pi's default for this provider)» بعد الموديل الافتراضي. الرمز والحقول الأخرى كما هي.
  - **`INVALID_PI_SETTINGS`:** لم يعد الموديل الفارغ وحده سببًا له. يبقى سببًا للمزوّد الفارغ مع التفعيل، وللموديل الفارغ لمزوّد بلا افتراضي في إصدار Pi المتحقق منه، وللصيغ غير المقبولة. صار `@` مقبولًا في الموديل.
  - **`box.toml` `[classification_pi]`:** `model` قد يكون فارغًا أو غائبًا مع `enabled = true`.
  - **سطح المكتب فقط (لا أمر CLI):** أمر جسر `pi_models` يعيد `{version, providers: [{id, models: [{id, context, max_out, thinking, images}], default_model: string|null, default_listed: boolean}], skipped_rows}`، أو خطأً برمز ثابت: رموز البوابة الحالية (`AGENT_EXECUTABLE_NOT_FOUND` و`AGENT_PACKAGE_UNVERIFIED` و`AGENT_VERSION_UNVERIFIED` و`PI_APPEND_SYSTEM_FILE` وغيرها) و`AGENT_TIMEOUT` و`AGENT_EXIT_FAILED` والجديد `PI_MODELS_UNREADABLE`.

- **اعتماد الأوصاف تلقائيًا** ([02](0.3-r5-proposals/02-auto-approve-json.md)؛ النطاق في SPEC §5.3 البند 4ب: المهارات غير مرتفعة المخاطر، r6):
  - **`classify --json`:** حقل اختياري جديد `auto_approved: {ids: string[], commit: string}`، يظهر فقط حين اعتُمد وصف واحد على الأقل. `ids` بترتيب التقرير، و`commit` هو commit الاعتماد (بعد commit التصنيف إن وُجد). قد تحمل `warnings` سطرًا يبدأ بـ`AUTO_APPROVAL_FAILED:`. باقي الحقول كما هي، و`committed` يخص commit التصنيف: قد يكون `false` مع `auto_approved` حين لم يغيّر التصنيف ملفًا (اقتراح مطابق للمنتظر). لم يعد CLI يكتب تنبيه `AUTO_APPROVED:`؛ الناتج النصي يذكر الاعتماد بسطر `Approved automatically: …`.
  - **إعادة تصنيف مهارة لها وصف معتمد (r6):** المقترح المطابق للوصف المختار لا يحتاج حقلًا جديدًا: `proposal_created = false` لمهارة صنّفها مزوّد (`classified_by` ليس `keywords`)، وفي `warnings` الخاصة بها `The proposed description matches the one you chose; nothing waits for review.`
  - **سلوك:** `classify` غير الجاف بمزوّد قد ينتهي بـcommit للاعتماد بعد commit التصنيف. `undo` بعده يتراجع عن الاعتماد وحده.
  - **`box.toml`:** مفتاح أعلى جديد `auto_approve_descriptions` (منطقي، افتراضي true، لا يُكتب إلا false). يقرأ بيتا 0.2 المخزن معه (اختبار التعايش)، ويحذفه إن حفظ إعداداته فيعود مفعّلًا. **منذ 2026-12-05 (KIN-27، قرار المالك):** الافتراضي false، ولا يُكتب إلا true. المخزن الذي لم يكتبه يصير مطفأً بعد التحديث. والإصدار الأقدم (0.7 وما قبله) يقرأ غيابه مفعّلًا (حد معروف، ينتظر المالك). **منذ 0.9 (قرار المالك 2026-12-05 بعد RC2، وأمر 0.9 في 2026-12-06):** يُكتب دائمًا بقيمته، و`false` منها: المخزن الجديد يُكتب فيه، والمخزن الذي كتبه إصدار أقدم بلا السطر يُضاف له `auto_approve_descriptions = false` في commit مستقل (`Record auto_approve_descriptions = false in box.toml`) قبل أول commit يكتبه 0.9، وإطفاؤه بعد تشغيله يكتب `false` بدل حذف السطر. عقد JSON لا يتغير. التفصيل في SPEC §5.3، والاختباران `auto_approval_explicit.rs` و`beta_auto_approval_explicit.rs`.
  - **حفظ الإعدادات (سطح المكتب):** `auto_approve_descriptions?: boolean` في فعل `save`؛ الغياب يبقي الحالي.
  - **سطح المكتب:** أمر جسر `undo_auto_approval(commit)` يتراجع فقط إذا كان `commit` هو HEAD، وإلا `AUTO_APPROVAL_NOT_LATEST`.

- **عرض أسباب الفحص: الأسماء والصيغ** ([04](0.3-r5-proposals/04-audit-forms-json.md)؛ النص في SPEC §8 بعد سجل النتيجة):
  - **كل سجل نتيجة فحص** (`AuditFinding`: `metadata.audit.details[]` في `show --json`، وتقارير المسح والاستيراد والتحديث التي تحمل الفحص): حقل اختياري جديد `forms: string[]`، لنتائج `secrets` فقط ويغيب حين يكون فارغًا. قيمتان ثابتتان تحلان محل قيمة حرفية: `literal secret value (hidden)` و`private key block (hidden)`.
  - **التخزين:** يُكتب في `[audit]` من `meta/<id>.toml` مع النتيجة. يقرؤه بيتا 0.2 ويتجاهله (لا `deny_unknown_fields` على السجل)، ويحذفه إن أعاد كتابة الفحص.
  - **لا تغيير** في `rules_version` ولا المستويات ولا `reason_code` ولا `excerpt`.

**تعديلات بعد المراجعة المستقلة للدفعتين 2 و3:**
- `classify --agent codex` يُرفض الآن قبل قفل الحالة وقبل أي بناء للفهرس.
- معاينة `auto` تعرض التصنيف الحالي لكل مهارة، كما في معاينة `claude`، لا تصنيف كلمات مفتاحية.
- رسالة `AGENT_AUTO_UNAVAILABLE` و`AGENT_PI_UNAVAILABLE` تطلب تصنيف المهارات المتبقية فقط (`stopped.remaining`).
- رد صالح الشكل يفشل التحقق الثاني يوقف `auto` وPi أيضًا، بدل الحفظ بالكلمات.
- `category_reason` من الوكيل لا يكون فارغًا (`minLength` 1).
- تعريف لقيمة لم تعد في قائمتها (يتركه 0.2) يُتجاهل في الطلب والمعاينة، ويُحذف عند أول حفظ، ولا يوقف التصنيف.
- `UNKNOWN_DEFINITION_KEY` يُرفض فقط لمفتاح ليس في القائمة القديمة ولا الجديدة.

**دقة التدقيق — قواعد الإصدار 3 (2026-11-20):**

- **`Audit.rules_version`:** يصير `3` للتدقيقات الجديدة. التدقيق المحفوظ بإصدار أقدم يبقى كما هو حتى إعادة فحص صريحة. القواعد في [المقترح](audit-rules-precision-proposal.md)، والنتائج في [0.3-audit-precision-results.md](0.3-audit-precision-results.md).
- **أمر جديد `refresh-audit [--confirm <token>]`** يعيد `RefreshAudit`:
  - `rules_version` و`older`: التدقيقات المحفوظة بقواعد أقدم، ومنها الإصدار 0.
  - `raised` ثم `lowered` (`LevelChange`: `id` و`from` و`to`)، مرتبة بالمعرّف، و`unchanged`.
  - `changed` و`preview_token` و`requires_confirmation` و`dry_run` و`committed`.

| الحالة | رمز الخروج | الكتابة |
| --- | --- | --- |
| بدون `--confirm`، ولا تدقيق يتغير | 0، `changed: false` | لا شيء |
| بدون `--confirm`، وتدقيقات تتغير | 2، `requires_confirmation: true` | لا شيء |
| `--confirm` مطابق مع `--dry-run` | 0، `committed: false` | لا شيء |
| `--confirm` مطابق | 0، `committed: true` | commit واحد بما تغيّر تدقيقه فقط، يُتراجع عنه بـ`undo` |
| رمز لا يطابق الحالة | `SETTINGS_PREVIEW_CHANGED` برمز 1 | لا شيء |

**دقة تدقيق البيئة — قواعد الإصدار 4 (مقترح r3، 2026-11-23؛ اعتماد المالك 2026-11-25):**

- **`Audit.rules_version`:** `4` للتدقيقات الجديدة منذ r3، ويبقى 4 بقرار المالك. التدقيق المحفوظ بإصدار أقدم يبقى كما هو حتى إعادة فحص صريحة (`refresh-audit`).
- **لا يتغيّر شكل `AuditFinding`.**
- **`reason_code` للحذف المتكرر القسري:** `AUDIT_RECURSIVE_DELETE_STRONG`، ضمن القاعدة `destructive`.
- `line` و`end_line` غائبا المعنى (null) لسبب لا يقع على سطر، و`excerpt` تكون null حين قد تحتوي معلومات حساسة.
- القواعد في SPEC §8 (سطر قاعدة الأسرار)، ونص العقد من [المقترح](0.3-r3-proposals/05-audit-json.md).

### A1 — سياسة المقتطفات (معتمدة 2026-11-26)

إصدار قواعد الفحص 5. يحتفظ التدقيق السابق بإصداره ومستواه وأسبابه ومواضعه وصيغه عند القراءة، وتعود مقتطفاته كلها بقيمة JSON null حتى إعادة فحص صريحة. التدقيق الحالي يُرجع null إذا حُجب المقتطف. يسري ذلك على كائن Audit المباشر والمتداخل في التفاصيل والمعاينات. شكل الحقول ورقم العقد ثابتان.

### A1 — قواعد الإصدار 6 (قرار المالك 2026-12-02، البندان 16 وN2 في 0.7)

`Audit.rules_version` يصير `6` للتدقيقات الجديدة، والقواعد في SPEC §8 («حجب المقتطفات»). شكل الحقول ورقم العقد ثابتان. مسار نتيجة مخزنة أو سطر في `findings` فيه شكل توكن أو شكل URL يحجبه N2 يُقرأ مساره فارغًا ويُسقط السطر، كما يُقرأ المسار الذي فيه اعتماد URL. التدقيق المحفوظ بالإصدار 5 أقدم: يعدّه `refresh-audit` في `older`، وتعود مقتطفاته null عند القراءة حتى إعادة فحص صريحة. يقرأ 0.6.1 المنشور تدقيقًا بالإصدار 6 بلا خطأ ولا كتابة (`crates/cli/tests/beta061_rules_version.rs`).

### البند 7 — قواعد الإصدار 7 (0.10، قرار المالك 2026-12-08)

`Audit.rules_version` يصير `7` للتدقيقات الجديدة. قاعدة جديدة في `AuditFinding.rule`: `dynamic_context`، نتيجة قوية فقط (`strength: "strong"`، `level: "risky"`، `reason_code: "AUDIT_DYNAMIC_CONTEXT_STRONG"`)، لأمر يشغّله Claude Code عند تحميل المهارة (`` !`…` `` و```` ```! ````؛ SPEC §8، «الفحص الثابت عند الاستيراد»). `rule` نص حر في المخطط، فلا يتغير شكل الحقول ولا رقم العقد (توصية المنفّذ، تنتظر المالك). تفاصيل `RISKY_ACTIVATION_REQUIRES_CONFIRMATION` (`activation_preview.risky[].details`) تحمل هذه القاعدة كبقية القواعد القوية. التدقيق المحفوظ بالإصدار 6 أقدم: يعدّه `refresh-audit` في `older`، وإعادة فحصه ترفع مستوى مهارة فيها هذا الأمر إلى `risky`. يقرأ 0.8.0 و0.9.0 المنشوران تدقيقًا بالإصدار 7 فيه هذه القاعدة بلا خطأ ولا كتابة، ويبقى CLI كل منهما يرفض تفعيل المهارة، ومعاينة `refresh-audit` فيهما لا تعدّه أقدم وتعرض خفضه إلى مستوى قواعدهما (`crates/cli/tests/beta_rules_version_7.rs`، متجاهل افتراضيًا).

### البند 10 — قواعد الإصدار 8 (0.11، أمر المالك 2026-12-09)

`Audit.rules_version` يصير `8` للتدقيقات الجديدة. شكل الحقول ورقم العقد ثابتان، وما فيه رمز ولا حقل جديد. القاعدة `dynamic_context` تبقى بنفس `reason_code` و`strength` و`level`؛ اللي تغيّر متى يُحسب المتغيّر (SPEC §8، صف `dynamic_context`): `` `$1! `` و```` ``$1! ```` ما يُحسبون. التدقيق المحفوظ بالإصدار 7 أقدم: يعدّه `refresh-audit` في `older`، وإعادة فحصه قد تنزّل مستوى مهارة إلى `clean` (تظهر في `lowered` قبل التأكيد). تقرأ 0.8.0 و0.9.0 و0.10.0 المنشورة تدقيقًا بالإصدار 8 بلا خطأ ولا كتابة، ويبقى CLI كل منها يرفض تفعيل المهارة اللي تدقيقها المحفوظ risky، ومعاينة `refresh-audit` فيها لا تعدّه أقدم وتعرض مستويات قواعدها (`crates/cli/tests/beta_rules_version_8.rs`، متجاهل افتراضيًا، ويحل محل `beta_rules_version_7.rs`).

### R03 — استئناف التراجع (معتمد 2026-11-26)

يبقى تقرير الترحيل في الإصدار 1 وشكل JSON ثابتًا. يميّز حقل الحالة الموجود بين restore وrestored في معاينة التراجع. يعيد المؤشر الموجود MIGRATION_INCOMPLETE للأوامر العادية. يصبح رمز المعاينة السابق غير صالح بعد تقدم الاستعادة. مؤشرات السجل داخلية.

### R20 — بيانات مصدر الإصدار (معتمدة 2026-11-26)

تضيف بيانات أدوات الإصدار source_provenance، وفيها revision وtree_sha256 لجرد المسارات وأنماط Git وتجزئات الملفات، وlocks لتجزئتي Cargo.lock وapp/package-lock.json. تتحقق كل مرحلة من البيان السابق وتحمل المصدر إلى بيانها. يبقى source_tree_sha256 في بيان تغليف DMG تجزئة شجرة التطبيق كما كان. عقد أوامر كنانة ثابت.


### A2 — عقد التطوير 12 (معتمد 2026-11-26)

يعيد use أو adopt أو معاينتهما رمز الخروج 2 عند طلب تفعيل خطر يتطلب تغييرًا. error.code هو RISKY_ACTIVATION_REQUIRES_CONFIRMATION، ويطلب من المستخدم فتح كنانة. قد يحوي error.activation_preview علامة requires_confirmation وأعضاء risky مع سبب وموضع مختصرين. لا يحوي رمز تأكيد أو مقتطفًا أو مسار نسخة مجهزة. يظل الرفض قائمًا لأي رمز وارد. تفعيل الخطر في الواجهة وحدها بعد إقرار الأسباب ورمز مطابق للخطة.

معاينة use العادية تعيد preview_token. إعادة استعمال الرمز اختيارية للحالة العادية، والرمز المقدم إذا تغيرت الخطة يرفض بـUSE_PREVIEW_CHANGED ورمز خروج 2. لا يتغير شكل قفل 0.3 أو ملفات الحزم. list --brief يحمل audit_level للمهارة ولكل عضو معروض، وrisky_members للحزمة حتى إن اختُصرت. bundle list وbundle show يعرضان العلامة لكل عضو والعدد، وsuggest يعرض العدد. يظل عقد الإصدار المنشور 11، ويحدد x-development-contract عقد 0.4 قيد التطوير.

### F1 — اعتماد وصف الاستيراد (0.4)

أوامر CLI وخروج JSON ثابتان. تضيف معاينة الاستيراد الخاصة بالجسر وصف المصدر، وتنقل مرحلة تأكيد سطح المكتب أوصافًا اختيارية مربوطة بمسارات النسخ المختارة وتجزئات المعاينة.

### F2 — اختيار وكيل الدفعة بعد المسح (0.4)

عقد CLI ثابت. يستعمل سطح المكتب اختيار الوكيل في طلبَي المعاينة والتشغيل الحاليين.

### F3-F4 — تأكيد التراجع عن الاعتماد التلقائي (0.4)

عقد CLI والجسر ثابتان. تستدعي الواجهة undo_auto_approval بعد التأكيد، مستخدمة معرّف commit نفسه.

### F5 — حفظ آخر سبب لتخطي مهارة (0.4)

يضيف جسر التفاصيل skipped_classification اختياريًا، بحقول agent وreason_code وskipped_at. تبقى أوامر CLI وشكل ملفات Git للمخزن ثابتة.

### F6 — توضيح حالة المشروع الخالي من التفعيلات (0.4)

عقد CLI والجسر ثابتان. التغيير يخص عرض حالة no_lock وقائمة التفعيلات الفارغة.

### F7-F8 — اختيار نسخ المجلد وترقيم نتائج المسح (0.4)

عقد CLI والجسر ثابتان. تتحول اختيارات المجلد إلى مسارات الاختيار والرئيسية الحالية.

### C15 — اختيار سجل Pi بالإصدار (0.4)

يعرض `pi_models.version` إصدار الحزمة الذي شغّل القائمة. يُقرأ افتراضي المزوّد من سجل الإصدار. تغيب `pi_confirmation` عندما يتعذر التحقق من الحزمة والموديل. يبقى الرمز `pc3.` ويرتبط بالإصدار والموديل المحسوم وطريقة اختياره. يُرفض الرمز المتقادم بـ`PI_CONFIRMATION_CHANGED` قبل بدء الوكلاء. إذا تبدّلت الحزمة بعد حسم الموديل، يرفض Pi إرسال النص ويظهر الرمز نفسه في أسباب توقف المزوّد.

### H1 — صحة المهارات (0.6)

يرتفع `x-development-contract` إلى 13 مع هذا القسم (مقترح JSON المعتمد في 2026-11-28، §0). يبقى عقد الإصدار المنشور 11.

`report <skill-id> --agent <claude|codex|cursor> --tried <text> --expected <text> --happened <text> [--fix <text>] [--outcome failed|partial|worked]` يعيد Report. المشروع أقرب مشروع مسجّل في `projects.toml` يحتوي مجلد العمل الحالي؛ لا يقبل الأمر مسارًا ولا ملفًا ولا مرفقًا، ولا يقرأ stdin. `recorded=true` بعد كتابة ذرية واحدة في `~/.kinana/skill-health-<blake3(جذر المخزن)>.json` (صلاحية 0600)، لا في المشروع ولا في المخزن ولا في Git. مع `--dry-run` يجري كل التحقق ويعيد التقرير كما سيُحفظ مع `recorded=false` بلا كتابة.

`report.id` يبدأ بـ`hr1.`. `skill_digest` بصمة محتوى المهارة المسجلة وقت التقرير، لا نصها. `project` مسار المشروع كما سُجّل. `outcome` افتراضيه `failed`. الحقل الذي قد يحوي قيمة سرية بمحدِّد A1 قيمته `null` واسمه في `withheld`؛ `fix` يغيب إذا لم يُرسل. `limits` تذكر 600 محرف للحقل، و3072 بايت UTF-8 لحقول التقرير معًا، و10 تقارير لمهارة ووكيل في 24 ساعة، و90 يومًا احتفاظ. يُحفظ 50 تقريرًا لكل مهارة (الأقدم يُحذف في الكتابة نفسها) و2000 لكل مخزن.

لا يستعمل `report` رمز الخروج 2. كل رفض لا يكتب شيئًا:

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| مجلد العمل خارج أي مشروع مسجّل، أو مستوى المشروع 0 لهذا الوكيل | `SKILL_HEALTH_OFF` | 1 |
| مهارة غير موجودة في المخزن | `SKILL_NOT_FOUND` | 1 |
| حقل فارغ، أو فيه محرف تحكم غير السطر الجديد، أو `--agent` أو `--outcome` بقيمة غير معروفة | `REPORT_FIELD_INVALID` | 1 |
| حقل فوق 600 محرف، أو حقول التقرير فوق 3 KiB | `REPORT_TOO_LARGE` | 1 |
| حد اليوم للمهارة والوكيل، أو 2000 تقرير للمخزن، أو 4 MiB لملف الحالة | `REPORT_LIMIT_REACHED` | 1 |
| ملف الحالة تالف؛ لا يُستبدل، والحل `kinana doctor` | `REPORT_STATE_UNREADABLE` | 1 |
| خيار مطلوب غائب أو خيار غير معروف (مثل `--file` أو `--project`) | `INVALID_ARGUMENTS` | 1 |

`kinana report --help` يحمل التعليمات التي يحيل إليها الموجّه: الحقول المطلوبة والاختيارية، و«Short facts only, never the request or file contents.»، والتوقف عند `SKILL_HEALTH_OFF`.

`health <skill-id> [--text]` يعيد Health، وهو قراءة فقط: لا يكتب شيئًا، ولا يبدأ عملية، ولا يعتمد على المستوى. `levels` فيها كل مشروع مسجّل ووكيل مستواه 1، ومستوى 0 فقط لمشروع ووكيل لهما تقارير محفوظة لهذه المهارة. `reports.total` و`by_outcome` لتقارير المهارة في مدة الاحتفاظ من المشاريع المسجّلة، و`items` حتى 10 تقارير، الأحدث أولًا. `same_skill_version` يقارن `skill_digest` وقت التقرير ببصمة المهارة الحالية. بلا `--text` لا تظهر `tried` و`expected` و`happened` و`fix`؛ ومعه تظهر بشكلها في Report. `agent_load` و`evals` و`eval_guide` تُقرأ من النسخة المبنية في `dist` إن وُجدت، وإلا من المصدر. الخطأ الجديد الوحيد `REPORT_STATE_UNREADABLE` (خروج 1)، والمهارة غير الموجودة `SKILL_NOT_FOUND`.

**0.9 (SPEC «0.9 — اقترح تحسينًا»):** `health` يضيف الحقل الاختياري `improvement`، ولا يتغير أي حقل قائم، ورقم العقد يبقى 13. الحقل يغيب إذا ما فيه جولة معتمدة في `[improvement]` من `meta/<id>.toml` ولا اقتراح منتظر. وهو قراءة فقط مثل باقي `health`، وما يشغّل أي عملية:
- `pending` حالة الاقتراح المنتظر في الحالة المحلية: `none`، أو `pending` (ينتظر المراجعة في التطبيق)، أو `stale` (انعمل على `SKILL.md` أو وصف أقدم، `IMPROVEMENT_SOURCE_CHANGED`، وما ينعتمد)، أو `unreadable` (ملف الاقتراحات ما ينقرأ، و`health` يجاوب مع ذلك).
- `rounds` عدد الجولات المعتمدة (قد يكون 0 مع اقتراح منتظر). والحقول التالية تظهر فقط إذا ما كان 0: `last_round` لآخر جولة: `approved_at` و`evidence` كما حُفظا (`report:<id>` أو `rule:<RULE-ID>`). و`commit` آخر اعتماد ما يظهر هنا لأنه من git و`health` ما يشغّل عملية؛ التطبيق يعرضه مع معاينة التراجع.
- `applies`: هل تنطبق الجولات كلها بترتيبها على متن `SKILL.md` المبني من الأصل والوصف النشط (كل `old` مرة وحدة بالضبط). ومع `false` يظهر `no_longer_applies`: `code` قيمته `IMPROVEMENT_NO_LONGER_APPLIES`، و`round` و`edit` (يبدآن من 0) لأول استبدال ما انطبق، و`reason` واحد من `empty` و`not_found` و`not_unique` و`unchanged` و`overlaps`، و(0.10، البند 5) `protected_line` إذا الاستبدال ما مر على قائمة السماح لما انعاد، ومعه `protected_reason` بكلمة قائمة السماح (`forbidden_character` أو `code_line` أو `nfkc_word` أو `new_word` أو `mixed_script` أو `new_symbol`). الجولات تنعاد هنا مثل البناء: على المصدر بالوصف النشط، وكل استبدال يمر على قائمة السماح من جديد. اسم القيمة والحقل توصية المنفّذ، تنتظر المالك. هذا تحذير، مو خطأ: الأمر يخرج بـ0.
- `follow_up`: المتابعة. `approved_at` لآخر جولة، و`window_seconds` طول كل نافذة (الأقصر من المدة منذ الاعتماد و30 يومًا)، و`before` و`after` لكل منهما `from` و`to` و`total` و`failed` و`partial` و`worked` من تقارير المهارة المحفوظة (`before` تنتهي قبل الاعتماد، و`after` تبدأ منه). `worse` يصير `true` إذا كانت تقارير `after` ثلاثة على الأقل ونسبة `failed` مع `partial` فيها أعلى من `before` (بلا تقارير قبل، النسبة قبل صفر). `stale_copies` المشاريع المسجّلة اللي فيها المهارة بالنسخ ولسا نسختها أقدم من dist، بـ`project` و`agent`؛ تقاريرها تبقى في العدد.
- أسماء الحقول وترقيم `round` و`edit` من 0، ونافذة `after` بعد 30 يومًا (أول 30 يومًا بعد الاعتماد)، ومعاملة غياب التقارير قبل، وقيمة `unreadable`، وغياب `commit`: توصية المنفّذ، تنتظر المالك.

### L1 — توافق التحميل (0.6)

`show` يضيف الحقل الاختياري `agent_load`، ولا يتغير أي حقل قائم. `agent_load` قائمة بالوكلاء الذين لهم نتيجة فقط، بالترتيب claude ثم codex ثم cursor ثم any، و`[]` تعني لا نتيجة. `status` لكل صف أشد أثر تحميل فيه، ونتائج `hint` لا ترفعه، وحالة صف `any` دائمًا `hint`. `source` و`read_on` لفئتي `docs` و`spec` فقط؛ والمصادر `code.claude.com/docs/en/skills` و`learn.chatgpt.com/docs/build-skills` و`cursor.com/docs/skills` و`agentskills.io/specification`. ولكل قاعدة تاريخ قراءتها في `read_on` (من 0.9، SPEC «C18»): CL-2 وCL-4 في 2026-12-06، والباقي في 2026-11-28. النتيجة تلميح: لا تغيّر `audit_level` ولا تمنع التفعيل. في `evals`، `id` نص دائمًا، والمعرّف العددي يُكتب بصيغته العشرية، ولا يُرجع نص الطلبات ولا التوقعات.

### C19 — Pi غير المراجَع معزولًا على macOS (0.7)

بقرار المالك في 2026-11-29 على `docs/0.7-pi-sandbox-proposal.md`، وتنفيذه في 2026-11-30. لا يتغير شكل JSON ولا رقم العقد: خيار جديد وثلاثة رموز سبب جديدة.

- **الخيار:** `classify --agent pi|auto --pi-unreviewed <VERSION>`. الإصدار بالضبط كما في رسالة التنبيه. بدونه، أو بإصدار آخر، يبقى إصدار Pi غير المراجَع مرفوضًا كما في 0.6.
- **الشروط الأربعة (كلها، وإلا الرفض القائم `AGENT_VERSION_UNVERIFIED` أو `AGENT_PACKAGE_UNVERIFIED`):**
  1. macOS، و`/usr/bin/sandbox-exec` موجود. وحزمة Pi بتخطيط الحزمة المنشورة (`pi` يشير إلى `dist/bundle/cli.js`)، وPi سكربت node، فيشغّل كنانة node نفسه مع `cli.js` داخل العزل.
  2. الفحص الذاتي: 31 مسبارًا (منها أن كتابة `auth.json` تُرفض، وبيئة Pi لا تحمل إلا القائمة الثابتة ومفتاح المزوّد) بملف node نفسه وملف العزل نفسه، على ملفات اصطناعية. يُحفظ النجاح في `pi-sandbox-check.json` بجانب الفهرس، بمفتاح من محتوى node وإصدار macOS والملف والمسابير.
  3. الوكيل: كل اتصال يمر بوكيل CONNECT في كنانة على 127.0.0.1، ولا يفتح نفقًا إلا إلى عناوين المزوّد في جدول كنانة على المنفذ 443.
  4. التأكيد: `--pi-unreviewed` بالإصدار نفسه.
- **رموز السبب الجديدة** في `stopped.providers[].reason_code` (ومع `--agent pi` توقف برمز خروج 2 تحت `AGENT_PI_UNAVAILABLE`). في كلها لم يُشغَّل Pi ولم يُرسل له نص:
  - `PI_UNREVIEWED_CONFIRMATION_REQUIRED`: الشروط تحققت، والتأكيد غائب أو لإصدار آخر. الرسالة تحمل نص التنبيه حرفيًا: «Pi <v> was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address.»، ثم الخيار المطلوب.
  - `PI_SANDBOX_CHECK_FAILED`: فشل الفحص الذاتي، أو تعذّر تجهيز العزل.
  - `PI_PROVIDER_NOT_IN_TABLE`: المزوّد ليس في جدول كنانة.
- **ما لا يتغير:** حارس الأحداث، وأعلام البوابة، وغياب `APPEND_SYSTEM.md`، ومطابقة `pi --version` لإصدار الحزمة. والحزمة تُبصم عند فتح البوابة، ويُرفض أي تغيّر فيها قبل كل تشغيل بـ`PI_CONFIRMATION_CHANGED`. والإصدارات المراجَعة تعمل كما في 0.6 بلا عزل.

### 25 — `undo` بعد فشل تحديث المشتقات (0.7)

بقرار المالك في 2026-12-02 (الخيار أ). لا يتغير شكل JSON ولا رقم العقد: رمز خطأ جديد واحد، بشكل `Error` المعتاد.

`undo` يسجّل commit التراجع ثم يحدّث `dist/` والفهرس. إذا فشل التحديث يعيد `DIST_REFRESH_FAILED` أو `INDEX_REFRESH_FAILED` برمز1 والتراجع مسجّل. كان `undo` التالي يعكس ذلك التراجع. الآن يُرفض ما دام commit التراجع هو آخر commit و`dist/` أو الفهرس لم يُحدَّثا (الفهرس كما يفحصه `search`)، في التنفيذ وفي `--dry-run` وقبل أي كتابة. الرسالة تطلب `kinana build` ثم `kinana doctor --rebuild-index`. بعدهما يعمل `undo` كما كان.

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| سُجّل commit التراجع ثم تعذر تحديث `dist/` | `DIST_REFRESH_FAILED` | 1 |
| `undo` بعد تراجع فشل تحديث مشتقاته، و`dist/` أو الفهرس لم يُحدَّثا بعد | `UNDO_REFRESH_INCOMPLETE` | 2 |

### 32 — أقراص الشبكة و`IO_UNSUPPORTED` (0.7)

بقرار المالك في 2026-12-02 (الخياران 1 و3، ومعهما إصلاح تسرب مجلدات التجهيز). لا يتغير شكل JSON ولا رقم العقد: رمز خطأ جديد ورمز سبب جديد، بشكل `Error` المعتاد.

- **قرص شبكة:** قبل أي كتابة في معاملة التفعيل (`use` و`unuse` و`remove` و`bundle delete` و`update`، ونسخ manual في `build`)، وفي `--dry-run` أيضًا، يُرفض الهدف أو مجلد تجهيزه إذا كان على نظام ملفات `smbfs` أو `afpfs` أو `nfs` أو `webdav` (ومعها `ftp` و`cifs`)، كما يقرؤه `statfs` على macOS. الرسالة تذكر المسار والنوع. لا يُكتب شيء ولا يبقى مجلد تجهيز.
- **عملية لا يدعمها نظام الملفات:** خطأ النظام ENOTSUP وما يشبهه (`Unsupported`) يبقى `code: IO_ERROR` برمز1، و`reason_code` صار `IO_UNSUPPORTED` بدل `IO_ERROR`. في معاملة التفعيل تذكر الرسالة العملية (مثل `fsync (F_FULLFSYNC)`) والمسار ورسالة النظام برقمها (`os error 45`). مجلد التجهيز الذي فشل تجهيزه قبل النشر يُحذف.

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| الهدف أو مجلد تجهيزه على قرص شبكة | `NETWORK_VOLUME_UNSUPPORTED` | 2 |
| نظام الملفات رفض العملية (ENOTSUP)؛ `reason_code` هو `IO_UNSUPPORTED` | `IO_ERROR` | 1 |

### KIN-28 — المشاريع على أقراص الشبكة (0.8، المرحلة 1)

بقرار المالك في 2026-12-04 (خطة 0.8، المرحلة 1). يحل محل رفض البند 32 للمشاريع وحدها؛ المخزن يبقى على قرص الجهاز ورفضه بـ`NETWORK_VOLUME_UNSUPPORTED` باقٍ. أمر جديد وخيار جديد ورمز خطأ جديد وحقل اختياري جديد `network` في تقرير `use` (يظهر لمشروع على قرص شبكة وحده)؛ لا يتغير حقل قائم ولا رقم العقد، كما في H19: الإضافة اختيارية، وقارئ 0.7 لا يراها في مشروع محلي.

- **الموافقة لكل مشروع:** مشروع على `smbfs` أو `afpfs` أو `nfs` أو `webdav` (ومعها `ftp` و`cifs`) يُكتب فيه بعد موافقة المستخدم لهذا المشروع، لأن الحفظ هناك أضعف من قرص الجهاز. بلا موافقة تُرفض `use` و`unuse` و`adopt`، ومعايناتها و`--dry-run` أيضًا، بـ`NETWORK_PROJECT_CONSENT_REQUIRED` ورمز2، والرسالة تذكر المسار ونوع القرص والخيار. لا يُكتب شيء.
- **الخيار `--accept-network-project`** على `use` و`unuse` و`adopt`: موافقة صريحة من سطر الأوامر. في أمر يكتب تُسجَّل الموافقة للمشروع بعد نجاح الأمر، فلا يحتاجها الأمر التالي، والأمر المرفوض لأي سبب لا يسجّل شيئًا (المراجعة الأمنية لـ0.8، P1-a)؛ في المعاينة (`--dry-run`، و`adopt` بلا `--yes`) يسمح بالمعاينة ولا يسجّل شيئًا. على مشروع محلي لا يفعل شيئًا. (توصية المنفّذ، تنتظر المالك: أن يسجّل الخيار الموافقة كما تسجّلها نافذة التطبيق. البديل: موافقة للأمر وحده، والتسجيل بـ`network-project --accept` فقط.)
- **`network-project --project <path>`** يعرض الحالة بلا كتابة؛ `--accept` يسجّل الموافقة، و`--revoke` يسحبها، و`--dry-run` يعرض النتيجة بلا كتابة. `network` هل المشروع على قرص شبكة، و`volume` نوعه أو null، و`consented` هل الموافقة مسجّلة، و`changed` هل غيّر الأمر شيئًا. الموافقة على مشروع محلي لا تُسجَّل. تُحفظ الموافقة في الحالة المحلية بجانب الفهرس، `network-projects-<blake3(جذر المخزن)>.json` بصلاحية 0600، لا في المشروع ولا في `projects.toml`.
- **الوضع (قرار المالك 2026-12-04):** `use` بلا `--mode` ينسخ (`copy`) في مشروع على قرص شبكة، ويربط (`link`) في غيره كما كان. `--mode link` مسموح على قرص الشبكة، مع تحذير في `warnings` يبدأ بـ`This project is on a network volume: a linked skill points to the vault on this Mac` لأن الرابط يشير إلى مخزن هذا الجهاز فيكون مكسورًا من أي جهاز آخر ومن الخادم نفسه. تقرير `use` (وتقرير التفعيل داخل `adopt`) لمشروع على قرص شبكة فيه `network`: `volume` نوع القرص، و`links_local_only` هل في التفعيل رابط. `adopt` يربط كما كان، فيحمل التحذير على قرص الشبكة (توصية المنفّذ، تنتظر المالك؛ البديل: أن ينسخ `adopt` على قرص الشبكة).
- **المخزن:** يبقى على قرص الجهاز. التفعيل (`use` و`adopt`) يُرفض إذا كان جذر المخزن على قرص شبكة، ولو كان المشروع محليًا أو موافقًا عليه، وتبقى كتابات المخزن في معاملة التفعيل (`remove` و`bundle delete` و`update` ونسخ manual في `build`) مرفوضة كما في البند 32.

- **الحفظ على قرص الشبكة:** القرص يرفض `F_FULLFSYNC` وإعادة التسمية الحصرية (ENOTSUP)، فيُستعمل `fsync` العادي ونشر نسبةً لواصفَي مجلدين فُتحا بلا اتباع رابط (الرابط الرمزي يُنشأ في مكانه، والملف بوصلة صلبة حيث يقبلها القرص، وإلا إعادة تسمية بعد التحقق أن الهدف فارغ)، ثم `fsync` للمجلد وقراءة كل عقدة منشورة مرة ثانية ومطابقتها بما كُتب. عدم التطابق `IO_ERROR` برمز1 و`reason_code` هو `IO_VERIFY_MISMATCH`، والرسالة تبدأ بـ`verify (re-read) failed for <path>`. أي فشل يرجّع ما كان ويحذف مجلدات التجهيز، ورسالة خطأ النظام فيها العملية (`fsync` أو `rename` أو `verify (re-read)`) والمسار ورقم الخطأ (`os error N`). بصمة `ownership` في القفل لمشروع على قرص شبكة تُحسب من الـinode والنوع والحجم (والرابط الرمزي من وجهته بدل الـinode، لأنه يُنشأ في مكانه)، وهوية المجلد المملوك `0:<inode>:0`؛ الشكل والأنواع لا تتغير. انقطاع الاتصال في الاختبارات **محاكاة** (`KINANA_TEST_NETWORK_FAULT` في نسخ التطوير وحدها، لا يُقرأ في نسخ الإصدار)، وشكل خطئه هو نفسه: `IO_ERROR` برمز1 والرسالة فيها العملية والمسار و`os error 57`. شيء يظهر في الهدف أثناء النشر، أو مجلد حاوٍ يُستبدل، يُرفض بـ`ACTIVATION_CONFLICT` برمز2 (الرسالة تبدأ بـ`Exclusive activation publication refused:`)، ولا يُستبدل ما يُكتشف في الهدف (تبقى نافذة قصيرة للملف على قرص يرفض الوصلات الصلبة، كما في SPEC)؛ والسباق في الاختبارات **محاكاة** (`KINANA_TEST_NETWORK_RACE` في نسخ التطوير وحدها).

| الحالة | `code` | رمز الخروج |
| --- | --- | --- |
| المشروع على قرص شبكة ولا موافقة له | `NETWORK_PROJECT_CONSENT_REQUIRED` | 2 |
| ما قُرئ بعد النشر على قرص الشبكة لا يطابق ما كُتب؛ `reason_code` هو `IO_VERIFY_MISMATCH` | `IO_ERROR` | 1 |

### البند 45 — مكان `evals.json` وحقله (0.8)

بقرار المالك (KIN-16 البند 1). يضيف `EvalsValid` و`EvalsInvalid` الحقلين `file` و`warnings`، ولا يتغير أي حقل قائم ولا رقم العقد. `file` هو `evals/evals.json` (الرسمي، يُقرأ أولًا) أو `evals.json` (الجذر، حين لا يوجد الرسمي). `warnings` قائمة رموز، مرتبة بلا تكرار، وقد تكون فارغة:

- `EVALS_ROOT_FILE`: قُرئ ملف الجذر لأن الرسمي غير موجود.
- `EVALS_BOTH_FILES`: الاثنان موجودان، وقُرئ الرسمي وحده. الرسمي غير الصالح لا يحل محله ملف الجذر.
- `EVALS_EXPECTATIONS_FIELD` (في `valid` وحدها): اختبار فيه `expectations` بلا `assertions`، فعُدّت.
- `EVALS_BOTH_FIELDS` (في `valid` وحدها): اختبار فيه الحقلان، فعُدّت `assertions` وحدها.

`EvalItem.expectations` يبقى باسمه، وهو عدد `assertions` أو `expectations` حين تغيب. `evals` الذي هو رابط رمزي `invalid` برمز `EVALS_SCHEMA` و`file: "evals/evals.json"`، ولا يُتبع.

### H19 — دليل الاختبارات `evals/EVAL.md` (0.8)

بقرار المالك في 2026-11-30. يضيف Health الحقل `eval_guide` بجانب `evals`، ولا يتغير أي حقل قائم ولا رقم العقد. يُقرأ `evals/EVAL.md` بهذا الاسم بالضبط كما يظهر في سرد المجلد، من النسخة نفسها التي يُقرأ منها `evals`، بلا تشغيل شيء ولا كتابة.

- `absent`: لا مجلد `evals`، أو لا `EVAL.md` فيه.
- `present`: `bytes` حجم الملف، و`lines` عدد أسطره، و`substantive` هل بقي فيه شيء غير العناوين والتعليقات، و`sections` عدد البنود تحت كل نوع من الأقسام (`questions` و`behaviors` و`negatives` و`notes`) بقواعد محلل NVIDIA SkillEvaluator 1.2.1.
- `invalid` برمز سبب: `EVAL_MD_TOO_LARGE` فوق 256 KiB، و`EVAL_MD_NOT_UTF8`، و`EVAL_MD_NOT_REGULAR` حين يكون `EVAL.md` أو `evals` رابطًا رمزيًا أو مجلدًا مكان ملف أو ملفًا مكان مجلد أو ملفًا خاصًا. الرابط لا يُتبع.

لا يُرجع نص الملف ولا عناوينه ولا بنوده؛ الأعداد فقط.

### البند 02 — رمز تأكيد Pi يسمّي الوكيل (0.8)

بقرار المالك في 2026-12-02 («02 في CLI: الرمز يحمل اسم الوكيل»). يتغير نص `pi_confirmation.token` وحده: لا حقل جديد ولا محذوف، ولا رقم العقد. يبقى الرمز قيمة مبهمة تُمرَّر كما هي إلى `--confirm`.

- رمز المعاينة (`--dry-run` لتشغيل `auto`) صيغته `pc3.auto.<64 hex>`: Pi إن لم يصنّف Claude. `classify --confirm` به يجرّب Claude أولًا لكل مهارة، كما في 0.7.
- رمز التوقف `PI_CONFIRMATION_REQUIRED` صيغته `pc3.pi.<64 hex>`: استئناف المهارات الباقية عبر Pi. `classify --confirm` به يرسلها إلى Pi مباشرة، ولا يُشغَّل Claude ولا يُبحث عنه، كاستئناف النافذة. فلا تظهر في عناصر النتيجة تحذيرات «claude did not classify»، وإجابة Pi غير الصالحة مرتين تتخطى المهارة باسمها في `skipped` (قاعدة Pi في 0.7) بدل `AGENT_AUTO_UNAVAILABLE`. و`providers` في هذا الاستئناف Pi وحده.
- الوكيل داخل التجزئة أيضًا: تغيير `pi` إلى `auto` في الرمز أو العكس يُرفض بـ`PI_CONFIRMATION_CHANGED` برمز2 قبل أي استدعاء. ورمز 0.7 (`pc3.<64 hex>` بلا وكيل) يُرفض كذلك.
- `estimated_tokens.direct_pi.token` (تشغيل `--agent pi` في النافذة) صيغته `pc3.pi.<64 hex>`، ويبقى للمقارنة بين المعاينة والبدء وحدها.

### KIN-27 — الوصف المقترح مرتبط بنص المهارة (0.8)

بقرار المالك في 2026-12-04. كل الحقول التالية إضافات اختيارية. لا يتغير أي حقل قائم، ولا يتغير `x-development-contract` (يبقى 13؛ هذا توصية المنفّذ، تنتظر المالك).

- **`Proposal.description_support`:** قائمة `SupportClaim`. كل عنصر فيه `sentence` و`file` و`quote`، وهي ما أرجعه الوكيل لكل جملة جديدة. تظهر حين لا تكون فارغة.
- **محارف اتجاه النص والمحارف المخفية (المراجعة الأمنية لـ0.8):** وصف مقترح أو جملة أو اقتباس فيه U+202A إلى U+202E أو U+2066 إلى U+2069 أو U+200E أو U+200F، أو محرف مخفي آخر بقاعدة الأسماء (U+200B وU+2060 وU+FEFF وغيرها، عدا فاصل السطر وTab وCR في الاقتباس)، يأخذ `DESCRIPTION_INVALID_TEXT`. لا رمز جديد.
- **`ClassifiedItem.auto_approval_refused` (`AutoApprovalRefusal`):** يظهر حين لم يُعتمد الوصف المقترح في هذا التشغيل تلقائيًا، والاعتماد التلقائي مفعّل. فيه:
  - `reason_code` من قائمة مغلقة: `PROPOSAL_SOURCE_CHANGED` و`ORIGINAL_DESCRIPTION_CHOSEN` و`AUDIT_RISKY` و`INVALID_AGENT_PROPOSAL` و`DESCRIPTION_INVALID_TEXT` و`DESCRIPTION_DOES_NOT_FIT` و`DESCRIPTION_UNSUPPORTED` و`DESCRIPTION_DROPS_ORIGINAL` (المراجعة الأمنية لـ0.8، I2، وإعادة المراجعة، N1: المقترح يحذف جملة من الوصف النشط، أيًّا كانت؛ توصية المنسّق، تنتظر المالك). إن اجتمع السببان يأتي `DESCRIPTION_UNSUPPORTED`. و`SKILL_MD_UNREADABLE` (المراجعة الأمنية لـ0.8: SKILL.md في المخزن لا يُقرأ بالقارئ المثبّت؛ توصية المنفّذ، تنتظر المالك).
  - `sentences` مع `DESCRIPTION_UNSUPPORTED` و`DESCRIPTION_DROPS_ORIGINAL` فقط: الجمل الجديدة ونتائج اقتباساتها، ثم كل جملة محذوفة من الوصف النشط: الذي اختاره المستخدم (التحسين المعتمد أو الأصل)، وإلا وصف SKILL.md، كل جملة مرة.
- **`Review.support`:** في معاينة `review <id>` لمهارة لها اقتراح منتظر. قائمة `SentenceSupport` لكل جملة في المقترح ليست واحدة من جمل وصف SKILL.md حرفيًا (جزء من جملة أصلية جملة جديدة)، ثم لكل جملة من الوصف النشط حذفها المقترح (`ORIGINAL_SENTENCE_DROPPED`). تغيب حين لا جملة جديدة.
- **`SentenceSupport`:**
  - `sentence` بعد توحيد المسافات، و`supported`.
  - `reason_code` حين لا تكون مدعومة: `QUOTE_MISSING` أو `QUOTE_FILE_NOT_ALLOWED` أو `QUOTE_TOO_SHORT` أو `QUOTE_NOT_FOUND` أو `QUOTE_UNRELATED` أو `QUOTE_NOT_WHOLE_SENTENCE`، أو `ORIGINAL_SENTENCE_DROPPED` لجملة من الأصل حذفها المقترح (بلا `file` ولا `quote`). قاعدة المالك (2026-12-05): الجملة الجديدة مدعومة فقط حين يكون اقتباسها هو الجملة نفسها حرفيًا وتكون جملة كاملة من الملف المذكور بعد توحيد المسافات فقط. `QUOTE_UNRELATED`: الاقتباس موجود في الملف لكنه ليس الجملة نفسها حرفيًا (قبل 2026-12-05 كان يعني أن كلمة من الجملة ليست في الاقتباس؛ السجلات القديمة تبقى برمزها). `QUOTE_NOT_WHOLE_SENTENCE`: الاقتباس هو الجملة وموجود حرفيًا، لكنه جزء من جملة أطول في الملف (بعد علامة قائمة `- ` أو بعد عنوان بلا علامة نهاية مثلًا). `NEGATION_NEEDS_REVIEW` لا يُعطى منذ 2026-12-05، ويبقى في القائمة لأن السجلات الأقدم قد تحمله. `QUOTE_NOT_FOUND` يشمل اقتباسًا لا يوجد إلا في الواجهة الأمامية لـ SKILL.md: يُبحث في متنه وحده.
  - `hints` (اختياري، يغيب حين يكون فارغًا؛ المالك 2026-12-05): تلميحات «إظهار الفروق» عن الجملة نفسها، بالترتيب: `NEGATION` (كلمة نفي أو علامة ❌ ✗ ✘ 🚫 ⛔)، `RESTRICTION` (كلمة نهي)، `CONDITION` (كلمة شرط)، `UNUSUAL_CHARACTERS` (محرف لا يقرؤه Kinana قراءة عادية قد يخفي كلمة). لا تقرر الاعتماد أبدًا.
  - `file`: اسم الملف الذي ذكره الوكيل حين يكون `SKILL.md` أو مسارًا تحت `references/`، و`null` لغير ذلك، ومنه اسم فيه محرف اتجاه نص (المراجعة الأمنية لـ0.8).
  - `quote`: اقتباس الوكيل بعد توحيد المسافات، و`null` حين يكون فارغًا.
  - لا يُرجع شيء مما قُرئ من ملفات المهارة.
- **`list --state auto_unreviewed`:** المهارات التي وصفها النشط اعتُمد تلقائيًا ولم يُراجع بعد، كما في SPEC §5.3 4ب. شكل الناتج لا يتغير.
- **`review <id> --keep`:** قرار `keep`. شكله شكل `Review` نفسه، مع `decision: "keep"`.
  - بلا وصف محسّن معتمد يُرفض بـ`NO_APPROVED_DESCRIPTION` (رمز خروج 2).
  - يكتب، فيلزمه مخزن نظيف كبقية القرارات.

### KIN-29 — التثبيت من رابط GitHub (0.11، المرحلة 1)

بأمر المالك في 2026-12-09 (البنود 1 و2 و3 و6 و7). لا يتغير أي حقل ولا شكل، ولا يتغير `x-development-contract` (توصية المنفّذ، تنتظر المالك). أخطاء الجلب كلها Error برمز خروج 1، ولا يُكتب شي في المخزن، ويُحذف المجلد المؤقت.

- **حدود الجلب (البند 1):** نفس أرقام ZIP، وتنطبق على `add <رابط>` وعلى معاينة التطبيق، وعلى جلب `outdated` و`update` لأنه نفس الجلب.
  - `SOURCE_DOWNLOAD_TOO_LARGE`: اللي كتبه git في المجلد المؤقت أثناء الـclone أو الـfetch (الحزمة وبيانات `.git`) تعدّى 128 MiB. يُقاس أثناء التنزيل كل 100 ms ومرة بعده، ويوقف مجموعة عمليات git كلها.
  - `SOURCE_CHECKOUT_TOO_LARGE`: ملفات الـcheckout (بدون `.git`) تتعدى 256 MiB. يُفحص قبل الكتابة من أحجام الـblobs (`git ls-tree`)، وأثناء الـcheckout، ومرة بعده. من 0.11 (المراجعة sec1-2) يكتب Kinana قبل الـcheckout ملف `.git/info/attributes` فيه `* -text -ident -filter !eol !working-tree-encoding`، فسمات `.gitattributes` اللي في المستودع (`eol` و`ident` و`working-tree-encoding` وغيرها) ما تغيّر الملفات، والمكتوب هو الـblobs نفسها بايت ببايت. الفحص بعد الـcheckout باقٍ. (قراءة المنفّذ، تنتظر المالك.)
  - `SOURCE_TOO_MANY_FILES`: أكثر من 10,000 مدخل بعد الـcheckout. من 0.11 (المراجعة sec1-3) المدخل هو الملف (الـblob والرابط الرمزي) والمجلد ومدخل الـsubmodule (gitlink، ينحسب ولو ما ينجلب). قبل الكتابة من `git ls-tree -r -t`، وأثناء الـcheckout وبعده بعدّ الملفات والمجلدات. (قراءة المنفّذ، تنتظر المالك.)
  - `SOURCE_PATH_TOO_DEEP` (جديد في 0.11، المراجعة sec1-3): مسار في شجرة الـcommit أعمق من 64 جزءًا أو أطول من 1024 بايت، وهما حدّا ZIP (`MAX_MEMBER_DEPTH` و`MAX_MEMBER_PATH_BYTES`). يُفحص من `git ls-tree` قبل كتابة أي ملف، فما ينكتب شي ويُحذف المجلد المؤقت. ZIP يرفض نفس المسار بـ`INVALID_ARCHIVE` العام، وما له رمز خاص، فهذا رمز جديد. (قراءة المنفّذ، تنتظر المالك.)
  - `SOURCE_FETCH_TIMEOUT`: الجلب كامل (clone أو fetch، والقراءة، والـcheckout) تعدّى 120 ثانية.
  - `CANCELLED` كما هو: الإلغاء من الواجهة يوقف مجموعة عمليات git ويحذف المجلد المؤقت.
  - انتهاء Kinana بدون إلغاء (Ctrl-C على `kinana add <رابط>`، أو إغلاق التطبيق، أو SIGKILL) من 0.11 (المراجعة sec1-1): لكل مجلد مؤقت من GitHub مراقب (`/bin/sh` في مجموعة عمليات خاصة) يقرأ من أنبوب ما يكتب فيه إلا Kinana. إذا انقفل الأنبوب بدون إشارة الانتهاء العادي، يوقف المراقب مجموعة git اللي Kinana شغّلها وسمّاها له (STOP ثم KILL، وينتظرها 5 ثواني بالكثير) ويحذف المجلد المؤقت. وأي جلب لاحق يحذف مجلدات `source-<pid>-*` اللي عمليتها انتهت (مو مجلد العملية نفسها، ومو الروابط الرمزية). ما في رمز ولا حقل جديد. (قراءة المنفّذ، تنتظر المالك: الـCLI ما يركّب معالج Ctrl-C؛ المراقب يغطيه.)
- **صيغ الرابط (البند 3):** الجدول في SPEC §5.2. صيغ `blob/<ref أو sha>/<مسار>/SKILL.md` الجديدة تعطي نفس الناتج اللي يعطيه `tree/<ref أو sha>/<مسار>`: `source.subpath` هو مجلد المهارة، و`tracking_ref` و`tracking_kind` من الـref.
  - `SOURCE_REF_HAS_SLASH`: ref فيه `/` مرمّز (`%2F` أو `%2f`) بعد `tree/` أو `blob/`. كان `INVALID_SOURCE_URL` قبل 0.11. يُرفض قبل أي تنزيل، ومع `add --dry-run` كذلك، والرسالة تقترح `tree/<commit-sha>/<path>`.
  - `SOURCE_REF_NOT_FOUND`: الجزء الأول بعد `tree/` أو `blob/` ما هو فرع ولا tag في المستودع (رسالة git «not found in upstream»). كان `SOURCE_GIT_ERROR`. الرسالة تقترح الـcommit sha. (قراءة المنفّذ، تنتظر المالك.)
  - `INVALID_SOURCE_URL` كما هو لباقي الصيغ المرفوضة، ومنها `blob/` لملف غير `SKILL.md`.
  - `SYMLINK_PATH`: المسار اللي يسمّيه الرابط (`tree/…/<مسار>` أو `blob/…/<مسار>/SKILL.md`) أو جزء منه رابط رمزي في المستودع. يُرفض بعد الـcheckout وقبل قراءة أي مهارة، والرسالة تسمّي المسار حتى الرابط. نفس رمز المجلد المحلي اللي يمر برابط. كان `SYMLINK_REJECTED` قبل 0.11 (المراجعة xr1، X8).
- **مؤشرات Git LFS (البند 6):** الـclone يطفي فلاتر LFS، فملف LFS يوصل كمؤشر نصي (أقل من 1024 بايت، أوله `version https://git-lfs.github.com/spec/v1`، وفيه سطر `oid sha256:` وسطر `size `). قبل 0.11 كان يظهر في المعاينة كملف عادي: المهارة `new`، والفحص `review` بسبب «external network access string» (الرابط في السطر الأول)، ولملفات `.bin` في الاختبار كمان «executable or script file requires review»، وبلا تنبيه ولا رمز.
  - في 0.11: لكل مهارة فيها مؤشرات، `warnings` في Import فيه سطر واحد يبدأ بـ`Git LFS files arrived as text pointers` ويسمّي المهارة وملفاتها (مسارات نسبية للمهارة، مرتبة، بصيغة الهروب الموحّدة). لا حقل جديد في عقد CLI، ولا يتغير مستوى الفحص ولا حالة المهارة.
  - تقرير التطبيق (ليس جزءًا من عقد CLI): رمز `SOURCE_LFS_POINTER` في `diagnostic_codes`، وحقل اختياري `lfs_pointers` في عنصر المهارة بنفس المسارات. `SOURCE_INSPECTION_NOTICE` يظهر بس إذا فيه تحذير ثاني غير تحذيرات LFS. (أسماء الرمز والحقل توصية المنفّذ، تنتظر المالك.)
