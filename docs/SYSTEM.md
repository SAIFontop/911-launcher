# 911 Launcher — مواصفات النظام

> هذا الملف هو **المرجع الهندسي**: كيف يشتغل كل جزء من الداخل، خطوة بخطوة. أي جلسة تبني قسم تتبع القسم حقه هنا حرفياً.
>
> **علامة ⚑** = معلومة عن صيغة FiveM لازم الجلسة **تتحقق منها على ملفات جهاز المستخدم الحقيقية (قراءة فقط)** قبل ما تعتمد عليها، وتكتب النتيجة في `docs/findings/<section>.md`.

---

# الجزء 1: النظام المشترك (`l911-core`)

## 1.1 دورة حياة البرنامج
```
تشغيل
 ├─ single-instance: إذا فيه نسخة شغالة → يرسل لها الوسائط (مثل رابط 911://) ويطلع
 ├─ تحميل الإعدادات (settings/app.json)
 ├─ اكتشاف المسارات (1.2)  ── فشل → شاشة "حدد مكان FiveM"
 ├─ فتح قواعد البيانات + تطبيق migrations لكل قسم
 ├─ تشغيل الخدمات الخلفية بالترتيب:
 │    GameWatcher → LogTailer → FileWatcher → ServerPoller → CrashWatcher
 ├─ فتح النافذة (الواجهة تطلب البيانات بعد ما تجهز)
 └─ فحص سريع صامت (Repair: الفحوصات الخفيفة بس) → النتيجة في لوحة READY
إغلاق
 ├─ إيقاف الخدمات (مهلة 3 ثواني)
 ├─ إذا فيه تعديلات مؤقتة مفعلة (مودات معطلة مؤقتاً، tweaks مؤقتة) → ترجيعها
 └─ حفظ الحالة
```
- البرنامج يقدر يشتغل بالخلفية في شريط المهام (Tray) عشان يراقب اللعبة ويسجل الجلسات والكراشات.
  - **مؤكد (wave 3):** أيقونة Tray دايم موجودة: ضغطة يسار = إظهار النافذة، والقائمة: فتح / خروج. إذا `run_in_tray = true` في `settings/app.json`، زر الإغلاق يخفي النافذة بدل ما يقفل البرنامج؛ "خروج" من القائمة يقفل فعلاً (مع خطوات الإغلاق تحت).

## 1.2 اكتشاف المسارات
| المسار | الطريقة |
|---|---|
| `FiveM.app` | `%LOCALAPPDATA%\FiveM\FiveM.app` ← إذا مو موجود: يقرأ `HKCU\Software\Classes\FiveM.ProtocolHandler` ويطلع المسار منه (مؤكد، `findings/core.md`) |
| `FiveM.exe` | **جنب** `FiveM.app` مو داخله: `%LOCALAPPDATA%\FiveM\FiveM.exe` (مؤكد) |
| `CitizenFX` | `%APPDATA%\CitizenFX` |
| GTA V | `CitizenFX.ini` → `[Game] IVPath` ← يتحقق من وجود `GTA5.exe` و`x64a.rpf` |
| GTA V الثانية | `CitizenFX.ini` → `PathCL2` (إذا موجود) |
| الـ builds المدعومة | ملفات `FiveM.app\CitizenFX_SubProcess_game_<build>_aslr.bin` = الـ builds اللي FiveM يدعمها ويشحنها مع كل تحديث، **مو** اللي نزلت فعلاً (مؤكد) |
| قناة التحديث | `CitizenFX.ini` → `UpdateChannel` |

- المستخدم يقدر يعدل أي مسار يدوياً من الإعدادات.
- `FiveMPaths` تتبنى من جذرين بس، عشان الاختبارات تشتغل على مجلد مؤقت.

## 1.3 مراقبة اللعبة (`GameWatcher`)
- كل **1 ثانية** يفحص العمليات (`sysinfo`):
  - **اللانشر**: `FiveM.exe`.
  - **اللعبة**: اسم يبدأ بـ `FiveM` وينتهي بـ `GTAProcess`، مثل `FiveM_b3258_GTAProcess.exe` و`FiveM_cl2_b3889_GTAProcess.exe` (من الملفات، ولسا ما انشاف والعبة شغالة ⚑).
- يطلع منه: رقم الـ build من اسم العملية، والـ PID، ووقت البداية.
- الحالات: `Idle → Launching → Running → Exited`.
- ينشر `GameStarted { pid, build }` و`GameExited { pid, code, duration }`.
- `is_running()` = اللانشر أو اللعبة شغالين. **أي كتابة على ملفات FiveM ترفض إذا true.**

## 1.4 التشغيل والدخول
- **دخول سيرفر:** `fivem://connect/<target>`، والـ target يكون `host:port` أو `[ipv6]:port` أو `cfx.re/join/<code>`.
  - تحقق صارم قبل التشغيل: أحرف مسموحة بس `[A-Za-z0-9.:/_\-\[\]]`، عشان ما يمر أي شي للـ shell.
- **تشغيل بدون دخول:** `FiveM.exe` من المسار.
- **قبل التشغيل** دايم يمر على **خط التجهيز** (1.5).

## 1.5 خط التجهيز قبل الدخول (Preflight Pipeline)
هذا اللي يصير لما تضغط PLAY. كل خطوة مستقلة، وتقدر تفشل بأمان.

| # | الخطوة | يسوي | إذا فشل |
|---|---|---|---|
| 1 | التحقق من اللعبة | `is_running()` = false | يسألك: تدخل السيرفر من اللعبة الشغالة؟ |
| 2 | جلب حالة السيرفر | `info.json` + `dynamic.json` (مهلة 3 ثواني) | يكمل بآخر بيانات محفوظة |
| 3 | الـ build | المطلوب موجود في 1.2؟ | تنبيه: FiveM بينزله، وياخذ وقت |
| 4 | توافق المودات | `ModsService::compat(pure_level)` | يعطّل الممنوع **مؤقتاً** (نقل لمجلد مؤقت مع نسخة) |
| 5 | البروفايل | تطبيق بروفايل السيرفر | يرجع ويكمل بدون البروفايل |
| 6 | الكاش | إذا تعدى الحد → تنظيف خفيف | يتخطاه |
| 7 | الأداء | تطبيق tweaks الجلسة (خطة الطاقة، إغلاق البرامج) | يتخطاه |
| 8 | التشغيل | `fivem://connect/...` | خطأ واضح |
| 9 | المتابعة | انتظار `GameStarted` خلال 60 ثانية | تنبيه |

- **بعد `GameExited`**: يرجع كل شي مؤقت (المودات المعطلة، tweaks الجلسة) **تلقائياً**، ويحفظ سجل الجلسة.
- كل خطوة تنشر حالتها للواجهة (`preflight://step`)، والزر يعرض التقدم.
  - **مؤكد (wave 3):** الواجهة تربط خطوات الـ backend بالخطوات التسع حسب **رقم الـ order** (10 اللعبة، 20 السيرفر، 30 الـ build، 40 المودات، 50 البروفايل، 60 الكاش، 70 الأداء، 80 التشغيل، 90 المتابعة)، فأي قسم يضيف خطوة بدون تعديل الواجهة. خطوة ما لها مسجّل تنعرض "تخطى".
- **الإلغاء (مؤكد، wave 3):** `core_preflight_cancel(session_id?)` يوقف التشغيل **قبل خطوة التشغيل (80) بس**: الخطوة الجارية تنقطع، وهي وكل الخطوات اللي خلصت ترجع بالعكس (`rolled_back`)، والتقرير يرجع بخطأ `core.preflight_cancelled`. بعد ما تبدأ خطوة التشغيل الإلغاء يرجع `false` (FiveM قاعد يشتغل).
- **اللعبة شغالة (مؤكد، wave 3):** خطوة 1 تفشل بـ `core.game_running` ← الواجهة تسأل ← إذا وافقت ينعاد التشغيل بـ `allow_running = true` والخطوات اللي تكتب على ملفات اللعبة تتخطى.
- **سجل استرجاع (Journal):** كل تغيير مؤقت ينكتب في `journal.json` قبل ما يصير. إذا البرنامج انقفل فجأة، أول ما يفتح يقرأ الـ journal ويرجع كل شي.

## 1.6 النسخ الاحتياطي (`BackupStore`)
**التخزين:**
```
backups/
├─ objects/ab/abcdef0123…   ← محتوى كل ملف مرة وحدة، باسم بصمته (BLAKE3)
└─ manifests/<id>.json      ← { id, created_at, reason, source, entries:[{path, hash|null, size, mtime}] }
```
- `hash = null` يعني الملف **ما كان موجود**، فالاسترجاع يحذفه.

**`capture(paths, reason)`:**
1. يوسع المجلدات لملفات.
2. لكل ملف: يحسب البصمة بالتدفق (بدون ما يحمل الملف كامل في الرام)، وإذا الـ object مو موجود ينسخه.
3. يكتب الـ manifest بشكل ذري (ملف مؤقت ← `rename`).
4. ينشر `BackupCreated`.

**`restore(backup, only?)`:**
1. يتأكد إن اللعبة مقفلة.
2. **يسوي نسخة من الحالة الحالية أول** (عشان الاسترجاع نفسه يقدر يرجع).
3. لكل ملف: إذا البصمة نفسها يتخطاه، وإذا لا يكتبه ذرياً، وإذا `null` يحذفه.
4. يتحقق من البصمات بعد الكتابة.

**التنظيف:** `gc()` يحذف الـ objects اللي ما يشير لها أي manifest. يحفظ آخر 50 نسخة أو 30 يوم (قابل للتعديل)، والنسخ المرتبطة بمود مركب أو بروفايل **ما تنحذف**.

**الأداء:** البصمة بـ BLAKE3 متعدد الخيوط. الملفات الكبيرة جداً (RPF بالـ GB) تنحفظ مرة وحدة وتنعاد استخدامها.

## 1.7 الأحداث (`EventBus`)
- `tokio::sync::broadcast` بسعة 1024.
- كل حدث ينرسل للأقسام في Rust **وللواجهة** كحدث Tauri `l911://event` مع النوع والبيانات.
- الأحداث المهمة تنحفظ في `stats.db` (سجل كامل).

| الحدث | الحقول |
|---|---|
| `GameStarted` | `pid, build, at` |
| `GameExited` | `pid, exit_code, duration_s, at` |
| `ServerConnected` | `endpoint, endpoint_kind, server_key?, server_name?, build?, pure_level?, at` |
| `ServerDisconnected` | `endpoint, reason?, at` |
| `JoinRequested` | `target` |
| `PreflightStep` | `step, status, detail?` |
| `CrashDetected` | `crash_id, signature, module?, summary, confidence, at` |
| `ModChanged` | `mod_id, kind, backup_id?` |
| `ProfileActivated` | `profile_id` |
| `TweakChanged` | `tweak_id, applied, fps_before?, fps_after?` |
| `BackupCreated` | `backup_id, reason, files` |
| `GameFileChanged` | `path, kind, by_process?` |
| `RepairCompleted` | `fix_id, ok, detail?` |
| `PerfSample` | `fps, low1, frametime_ms, gpu_temp, cpu_temp, vram_mb, vram_total_mb?, ram_mb, ping_ms?, at` |
| `FiveMUpdated` | `old_version?, new_version` |
| `Notify` | `level, title, message` |

- **`Notify` المعروفة (مؤكد، wave 3):** `title` = نوع التنبيه، و`message` = نص أو JSON:
  - `server_change` (السيرفرات، للمفضلة بس): `{"key","name","changes":[{"field","old","new"}]}`، والحقول: `pure_level`، `enforce_build`، `endpoint`، `server_version`، `resources`.
  - `slot_free` (الطابور التلقائي): `{"key","state"}`، و`state` = `joined` أو `failed`.
  - `journal_recovered` / `journal_recovery_incomplete` / `session_revert_incomplete` (core): نص.
- **`PerfSample` (wave 4):** `vram_total_mb` من NVML (perf)، و`ping_ms` = الـ ping للسيرفر المتصل فيه. السيرفرات تقيسه وتكتبه في `core.ping` (`LivePing`)، وperf يقرأه وقت ما ينشر العينة، فما فيه اعتماد مباشر بين القسمين. القيمة تنعرض بس إذا عمرها أقل من 60 ثانية، وتنمسح أول ما ينقطع الاتصال.
- **`GameStarted.at` = وقت بداية العملية الحقيقي** حتى لو اللانشر انعاد تشغيله واللعبة شغالة (نفس الـ `pid`). الإحصائيات تعتمد عليه عشان تكمل الجلسة المفتوحة (اختبار `restart_reannounces_running_game_with_process_start_time`).
- `CrashDetected` ينرسل للكراشات اللي تنمسك **وقت حدوثها** بس، مو للمسح الأولي (90 يوم)، عشان ما تطلع تنبيهات قديمة كل تشغيل.

## 1.8 مراقبة تحديث FiveM
FiveM يرجع ملفات `citizen\` الأصلية لما يتحدث، فأي تعديل جرافيكس فيها **ينمسح**.
- يحفظ بصمة لكل ملفات `*.dll` في `FiveM.app` + `components.json` + `citizen\version.txt` (مؤكد: التحديث يغيرها كلها).
- إذا تغيرت بعد ما FiveM يقفل → `FiveMUpdated`.
- المودات تسمع الحدث وتعيد تطبيق تعديلات `citizen\` تلقائياً، وتنبهك.

## 1.9 الإعدادات
- ملف JSON لكل قسم في `settings/`، وكتابة ذرية.
- كل قسم يعرف `struct` إعداداته مع قيم افتراضية، والإصدار مكتوب داخل الملف عشان التحديثات.

## 1.10 الأخطاء والسجلات
- Rust: `thiserror` لكل crate، وكل خطأ يوصل الواجهة بـ `{ code, message_key, detail }`. الواجهة تعرض الرسالة من ملف الترجمة.
- `tracing` → ملف يومي في `logs/`، ويحتفظ بـ 14 يوم.
- أي `panic` في خدمة خلفية ينمسك، وينسجل، وتعيد الخدمة تشغيل نفسها (بحد أقصى 3 مرات في الدقيقة).

## 1.11 الصلاحيات
- البرنامج يشتغل **بصلاحية مستخدم عادي**.
- **`l911-helper.exe`**: عملية مساعدة صغيرة (Rust) تشتغل بصلاحية المدير **عند الحاجة بس**، وتتكلم مع البرنامج عن طريق named pipe محمي بـ ACL للمستخدم الحالي.
- تقبل **قائمة أوامر ثابتة** بس، بدون أي أمر حر:
  - `set_power_plan(guid)` / `restore_power_plan`
  - `purge_standby_list`
  - `set_process_priority(pid, level)`
  - `start_presentmon(process_name)` / `stop_presentmon`
  - `set_nvidia_profile(settings)` / `restore_nvidia_profile`
- تطلع تلقائياً بعد 10 دقائق بدون استخدام.

## 1.12 التحديث الذاتي
`tauri-plugin-updater` مع توقيع. يفحص عند التشغيل وكل 6 ساعات، ويحمّل بالخلفية، ويطبق عند الإغلاق. **ما يتحدث واللعبة شغالة.**

---

# الجزء 2: الأقسام

## 2.1 السيرفرات (`l911-servers`)

### المصادر
| المصدر | الشكل | التكرار |
|---|---|---|
| `https://frontend.cfx-services.net/api/servers/streamRedir/` (مؤكد: العنوان القديم `servers-frontend.fivem.net` يرجع 404) | `302` ← `/stream/<ts>/`، gzip، وكل رسالة `master.Server` قبلها طول **u32 little-endian** (مؤكد) | عند الطلب + كل 10 دقائق بالخلفية |
| `https://frontend.cfx-services.net/api/servers/single/<code>` | JSON `{ EndPoint, Data }` | عند فتح سيرفر + كل 60 ثانية للمفضلة |
| `http://<endpoint>/info.json` | الموارد والـ vars والنسخة | عند فتح سيرفر |
| `http://<endpoint>/dynamic.json` | `clients`، `sv_maxclients`، `hostname` | كل 10 ثواني للمفتوح، 60 للمفضلة |
| `http://<endpoint>/players.json` | اللاعبين | عند فتح تبويب اللاعبين (سيرفرات كثيرة تقفله) |

- **ملف `.proto`** يتكتب من التحقق الفعلي على الرد (مؤكد: `crates/l911-servers/proto/master.proto`)، وتتولد منه الأنواع بـ `prost`.
- **مؤكد — اللي ما يجي في التدفق:** ما فيه `resources` ولا `players` ولا `iconVersion` ولا `sv_pureLevel` / `onesync` / `discord`. فالإطار والحماية والـ pureLevel تنعرف من `single/` أو `info.json` لما ينفتح السيرفر أو ينضاف للمفضلة أو تدخله؛ وقبلها الإطار `Unknown` (أو من الوسوم كاحتياط ضعيف: `framework_source: "tags"`). الأيقونة من `vars.icon_url`.
- **حدود الطلبات:** بحد أقصى 4 طلبات متوازية للـ API، مع backoff عند 429.
- **الكاش:** القائمة الكاملة تنحفظ مضغوطة في `cache/servers.bin`، فالبرنامج يفتح بقائمة فورية ويحدثها بالخلفية.

### نموذج السيرفر
```rust
struct Server {
    key: String,                 // كود cfx.re
    name_raw: String,            // مع أكواد الألوان ^1 ^2
    name_plain: String,
    project_name: Option<String>,  // vars.sv_projectName
    description: Option<String>,   // vars.sv_projectDesc
    clients: u32, max_clients: u32,
    gametype: String, mapname: String,
    locale: Option<String>, country: Option<String>,
    tags: Vec<String>,
    resources: Vec<String>,
    server_version: Option<String>,
    enforce_build: Option<u32>,    // vars.sv_enforceGameBuild
    pure_level: Option<u8>,        // vars.sv_pureLevel
    onesync: Option<bool>,
    framework: Framework,          // يكتشف من الموارد
    anticheat: Vec<String>,        // يكتشف من الموارد
    banner_url: Option<String>,    // vars.banner_detail / banner_connecting
    icon_version: Option<u32>,
    discord: Option<String>,
    connect_endpoints: Vec<String>,
    endpoint: Option<Endpoint>,    // أفضل عنوان معروف (2.1.3)
    owner_name: Option<String>,
    upvote_power: u32,
    last_seen: DateTime,
}
```

### اكتشاف الإطار والحماية
قواعد من ملف بيانات `rules/frameworks.json` (تتحدث بدون تحديث البرنامج):
| الإطار | الموارد الدالة |
|---|---|
| QBCore | `qb-core` |
| Qbox | `qbx_core` |
| ESX | `es_extended` |
| vRP | `vrp` |
| ND | `ND_Core` |
| Standalone | ما فيه شي من فوق |

نفس الطريقة لأسماء موارد الحماية المعروفة.

### 2.1.3 الـ IP
**ثلاث طبقات، بالترتيب:**
1. **`connect_endpoints` من الـ API**: إذا فيه عنوان `IP:PORT` صريح.
2. **سجل FiveM بعد الدخول**:
   - `LogTailer` يتابع أحدث ملف في `logs\` (يقرأ من آخر موضع، ويكتشف لما ينفتح ملف جديد).
   - أنماط الاتصال تكون في ملف بيانات `rules/log_patterns.json`، مستخرجة من سجلات حقيقية (مؤكد).
   - **مؤكد:** السجل ما فيه سطر "اتصلت" صريح. العنوان يطلع بس من سطر `hello from "...FiveM.exe" ... "fivem://connect/<target>"`، و`ServerConnected` ينرسل على `Server feature policy is …` (السيرفر قبل اللاعب). الـ build من `-b<build>` أو `Switching … to build N`، والـ pureLevel من الـ API مو من السجل.
   - الانقطاع (`ServerDisconnected`): `OnConnectionError` (السبب = النص)، أو `GameExited`، أو بداية ملف سجل جديد.
   - الـ tailer هو خدمة `servers_log_tailer` داخل `l911-servers`.
   - ينشر `ServerConnected` ويحفظ العنوان مع السيرفر.
3. **آخر عنوان محفوظ** من دخول سابق.

**تصنيف العنوان (`endpoint_kind`):**
- `direct`: IP عام عادي.
- `relay`: نطاق cfx.re أو proxy معروف.
- `cdn_proxy`: ضمن نطاقات Cloudflare أو مزودات الحماية المعروفة (قائمة نطاقات في `rules/proxies.json`).
- `private`: عنوان داخلي (LAN).

**الدولة والمزود:** قاعدة **DB-IP Lite** (country + ASN، رخصة CC BY 4.0) مدمجة بصيغة mmdb وتتحدث شهرياً. **ما فيه أي طلب خارجي عن الـ IP.**

> **ممنوع:** أي محاولة لكشف عنوان مخفي خلف relay أو proxy. البرنامج يعرض بس اللي السيرفر أعلنه أو اللي جهاز المستخدم اتصل فيه.

### الـ ping
- **TCP connect** على منفذ السيرفر (3 محاولات، المتوسط)، لأن ICMP غالباً مقفول.
- ينعرض مع لون: أخضر < 60، أصفر < 120، أحمر ≥ 120.
- **وقت الاتصال (wave 4):** كل 10 ثواني محاولتين TCP على العنوان اللي اتصل عليه العميل (من السجل)، وإذا كان `cfx.re/join` فعلى عنوان السيرفر المعلن أو الـ proxy. النتيجة تروح لـ `core.ping` (ومنه `PerfSample.ping_ms`)، ولـ `ConnectionInfo.ping_ms` مع حدث `servers://connection`، ولكاش الـ ping حق السيرفر.
- **`latency(key)`:** القياس الحي إذا اللعبة متصلة بهذا السيرفر، وإلا ping جديد. شاشة Play تستخدمه للسيرفر المختار (كل 30 ثانية).

### التاريخ
- لكل سيرفر في المفضلة: عينة كل 5 دقائق (`clients`، `ping`).
- العينات أقدم من 7 أيام تتجمع لمتوسط كل ساعة، وأقدم من 90 يوم تنحذف.
- **أوقات الذروة:** متوسط العدد لكل ساعة من الأسبوع (7×24).

### كشف التغييرات
عند كل تحديث يقارن: `enforce_build`، `pure_level`، `server_version`، `resources` (إضافة وحذف)، `endpoint`. أي فرق → صف في `server_changes` + تنبيه إذا السيرفر في المفضلة.

### الطابور التلقائي
1. تضغط "انتظر مكان" على سيرفر ممتلئ.
2. يفحص `dynamic.json` كل 5 ثواني.
3. أول ما `clients < max_clients` → خط التجهيز → الدخول.
4. يوقف بعد 30 دقيقة أو إذا ألغيته.
- **ترتيب الأحداث (مؤكد من الكود، wave 4):** `servers://queue` بحالة `joining` **قبل** استدعاء `join` ← خطوات `preflight://step` للتشغيل ← `servers://queue` بحالة `joined` أو `failed` (مع `detail` = كود الخطأ) لما يرجع `join` ← `Notify` `slot_free`.
- **Play يتبنى التشغيل:** الواجهة تسمع `joining`، وتختار السيرفر، وزر PLAY وتقدم التجهيز يتبعون التشغيل كأنه انضغط من Play. الخطوات اللي وصلت قبل التبني تنعاد من مخزن صغير (آخر 64 خطوة) عشان ما يضيع شي.

### البحث
- فهرس داخلي في الذاكرة على: الاسم، الوسوم، الموارد، الكود، العنوان.
- بحث ضبابي (fuzzy) مع ترتيب حسب التطابق والعدد.
- الفلاتر تنحسب على القائمة كاملة بأقل من 50ms (حوالي 30 ألف سيرفر).
- البحث باسم لاعب: **غير ممكن على كل القائمة** (مؤكد: التدفق ما فيه لاعبين)؛ بس على السيرفرات اللي انجابت تفاصيلها، وما يطلب `players.json` من كل السيرفرات.
- بعض السيرفرات تنشر قائمة لاعبين وهمية (كل الصفوف `id 0`، `"Player"`، ping 0) ← تنعرض "مخفية" (مؤكد).

### الأوامر (`plugin:servers|…`)
| الأمر | الوصف |
|---|---|
| `list(query, filters, sort, page)` | القائمة مع البحث والفلترة |
| `get(key)` | التفاصيل الكاملة |
| `live(key)` | `dynamic.json` + ping |
| `players(key)` | اللاعبين |
| `resources(key)` | الموارد مصنفة |
| `history(key, range)` | العينات |
| `changes(key)` | سجل التغييرات |
| `favorites()` / `favorite_add(key)` / `favorite_remove(key)` / `favorite_reorder(keys)` | المفضلة |
| `queue_start(key)` / `queue_cancel()` | الطابور |
| `join(key)` | خط التجهيز ثم الدخول |
| `compare(a, b)` | المقارنة |
| `refresh_all()` | تحديث القائمة |
| `connection()` | الاتصال الحالي من السجل (مع `ping_ms`) |
| `connections(since, until)` | **تاريخ الاتصالات** (wave 4، عام للأقسام): كل فترة على سيرفر فيها `connected_at` و`disconnected_at` والعنوان واسم السيرفر والـ build والمصدر (`live` أو `log`) |
| `latency(key)` | الـ ping (الحي وقت الاتصال، وإلا قياس جديد) |

### الجداول (`servers.db`)
```sql
servers(key PK, name_plain, data_json, endpoint, endpoint_kind, country, asn, framework, pure_level, enforce_build, updated_at)
favorites(key PK, position, profile_id, added_at)
server_samples(key, at, clients, ping_ms)        -- index(key, at)
server_changes(key, at, field, old, new)
known_endpoints(key, endpoint, source, first_seen, last_seen)  -- source: api|log
-- v2 (wave 4)
connections(id PK, connected_at, disconnected_at, last_seen_at, reason, endpoint, endpoint_kind,
            server_key, server_name, build, source)   -- source: live|log, index(connected_at)
log_imports(file PK, imported_at, added)
```
- **`connections`:** صف لكل فترة على سيرفر. المصدر `live` ينكتب وقت الاتصال مع نبضة `last_seen_at` كل 30 ثانية؛ إذا انقفل اللانشر وهو متصل، الصف ينقفل عند آخر نبضة بسبب `lost`. ونفس الاتصال إذا انعلن مرة ثانية بعد إعادة تشغيل اللانشر يكمل نفس الصف.
- **استيراد السجلات (مرة لكل ملف، قراءة فقط):** بعد التشغيل بـ 5 ثواني يقرأ ملفات `CitizenFX_log_<UTC>.log` القديمة. اسم الملف = وقت إنشائه بالـ UTC، وبادئة كل سطر `[ms]` = الملي ثانية من إنشاء الملف (مؤكد على هذا الجهاز: اسم الملف + آخر `ms` = وقت آخر تعديل). أي فترة تتقاطع مع صف موجود تنتجاهل، فما يصير تكرار مع الصفوف الحية. الملف اللي اللعبة تكتب فيه الحين ينترك للمتابعة الحية.

### الاختبارات
- تفكيك protobuf من عينة رد حقيقية محفوظة.
- تفكيك أسطر سجلات حقيقية (مجهولة البيانات) → `ServerConnected` صحيح.
- تصنيف العناوين.
- اكتشاف الإطار.
- كشف التغييرات بين نسختين.
- البحث والفلترة على 30 ألف سيرفر وهمي < 50ms.

---

## 2.2 الملفات (`l911-files` + sidecar `gtaformats`)

### الفهرس
- عند التشغيل: يمشي على المجلدات (1.2) ويبني فهرس: `path, size, mtime, hash?`.
- البصمة تنحسب **عند الحاجة** بس (عند فتح الملف، أو الفحص، أو النسخ)، ما يحسب بصمة ملفات GTA الضخمة كل مرة.

### حالة الملف
| الحالة | الشرط |
|---|---|
| `original` | البصمة = بصمة الأساس |
| `modified` | البصمة ≠ الأساس |
| `missing` | موجود في الأساس، مو موجود الحين |
| `foreign` | مو في الأساس ولا من مود مركب |
| `corrupt` | حجم صفر **وكان مو صفر في الأساس** (مؤكد: FiveM يشحن ملفات فاضية)، وبس لأنواع البيانات (XML/META/INI/CFG/visualsettings/JSON/RPF)؛ أو XML/INI ما ينقرى، أو RPF رأسه غلط. مخازن LevelDB (`kvs\`، `kvs_cl2\`) تتخطى |
| `managed` | ركبه قسم المودات (يربطه بالمود) |

**الأساس (Baseline):** لقطة بصمات لـ `citizen\` و`FiveM.app` (بدون `data\` و`logs\` و`crashes\`، وبدون `CitizenFX.ini` و`cef_console.txt` و`desktop.ini` و`*.log` لأنها تنكتب كل تشغيل — مؤكد):
- أول تشغيل → يسألك: "FiveM نظيف الحين؟" → يحفظ الأساس.
- بعد `FiveMUpdated` → يحدث الأساس تلقائياً.

### المراقبة الحية
- `notify` على المجلدات، مع تجميع الأحداث خلال 500ms.
- يحاول يعرف **مين العملية** اللي غيرت الملف (Windows: يقارن العمليات اللي فاتحة الملف وقتها، إذا متاح) ⚑. إذا ما عرف، يكتب "غير معروف".
- ينشر `GameFileChanged`.

### المحرر
- القراءة: أي ملف نصي ≤ 20 MB.
- **التحقق قبل الحفظ:**
  - XML و META: تفكيك كامل بـ `quick-xml`، وأي خطأ يرجع بالسطر والعمود.
  - INI و CFG: تفكيك بسيط، ويكشف الأسطر المكررة والمفاتيح المجهولة.
  - `visualsettings.dat`: كل سطر `key value(s)`، ويتحقق إن الأرقام أرقام.
- **الحفظ:** `BackupStore::capture` ← كتابة ذرية ← تحقق.

### المحررات البصرية
| الملف | الطريقة |
|---|---|
| `gta5_settings.xml` | تعريف كل مفتاح في `schemas/gta5_settings.json`: النوع، المدى، الوصف، الأثر على الأداء |
| `visualsettings.dat` | `schemas/visualsettings.json`: لكل مفتاح المدى الآمن والوصف، والقيم المجهولة تنعرض كنص. **مؤكد:** الملف مو موجود في `citizen\` افتراضياً؛ أصله داخل `update.rpf`، وينسوى كـ override في `citizen\common\data` عند الطلب |
| `fivem.cfg` | قائمة binds و convars، تنعرض جدول |
| `CitizenFX.ini` | المسارات، الـ build، القناة |

- المحرر البصري ما يعيد كتابة الملف كامل: **يغير القيم بمكانها** ويحافظ على التعليقات والترتيب.

### sidecar `gtaformats` (.NET 10 + CodeWalker.Core)
- برنامج سطر أوامر، يستقبل طلبات JSON سطر بسطر على stdin، ويرد على stdout.
- يشتغل عند الحاجة، ويطلع بعد دقيقة بدون طلبات.
- يحتاج مفاتيح GTA (من `GTA5.exe` عن طريق CodeWalker) ⚑.

| الطلب | الوصف |
|---|---|
| `rpf.list(path)` | محتويات RPF (مع الـ RPF الداخلية) |
| `rpf.extract(path, entry, out)` | استخراج ملف |
| `rpf.replace(path, entry, file)` | استبدال ملف داخل RPF (على نسخة) |
| `rpf.create(out, files[])` | بناء RPF جديد |
| `rpf.validate(path)` | فحص سلامة |
| `meta.to_xml(file)` / `meta.from_xml(xml)` | تحويل META |
| `ytd.list(file)` / `ytd.export(file, tex, png)` | التكسشرات |
| `ydr.to_gltf(file)` | تحويل موديل لمعاينة ثلاثية الأبعاد |
| `oiv.read(file)` | قراءة `assembly.xml` |

### الأوامر (`plugin:files|…`)
`tree(root)`، `status(path)`، `read(path)`، `validate(path, content)`، `write(path, content)`، `visual_get(file)`، `visual_set(file, changes)`، `backups(path?)`، `diff(backup_id, path)`، `restore(backup_id, paths?)`، `baseline_create()`، `rpf_list(path)`، `rpf_extract(...)`، `watch_events(since)`.

### الاختبارات
- الحالات الست على مجلد وهمي.
- التحقق يكشف XML مكسور بالسطر الصحيح.
- المحرر البصري يغير قيمة ويحافظ على باقي الملف حرفياً.
- الحفظ ← الاسترجاع ← نفس البصمة.
- sidecar: قراءة وبناء RPF تجريبي.

---

## 2.3 المودات (`l911-mods`)

### خط التركيب (معاملة كاملة: يا ينجح كله يا يرجع كله)
```
1. الاستيراد    → فك الأرشيف لمجلد معزول (staging) مع حماية Zip Slip والحجم
2. التعرف       → كل ModDetector يجرب، وأعلى ثقة يفوز (2.3.2)
3. الفحص        → الأمان (2.3.4) + التوافق مع pureLevel (2.3.5) + التعارضات (2.3.6)
4. الخطة        → قائمة عمليات: نسخ، استبدال داخل RPF، دمج XML، كل وحدة بمصدرها وهدفها
5. العرض        → الواجهة توريك الخطة: الملفات الجديدة، المستبدلة، المدمجة، والتحذيرات
6. الموافقة     → منك
7. النسخ        → BackupStore::capture لكل الأهداف
8. التنفيذ      → العمليات بالترتيب، وكل عملية تنكتب في journal
9. التحقق       → بصمة كل هدف = المتوقع؛ RPF الناتجة تنفحص بـ sidecar
10. التسجيل     → mods + mod_files + ModChanged
فشل في 8 أو 9 → استرجاع النسخة كاملة + رسالة بالسبب
```

### 2.3.2 التعرف
| الكاشف | يتعرف على | الثقة |
|---|---|---|
| `Pkg911Detector` | `manifest.json` بصيغتنا | 1.0 |
| `OivDetector` | `assembly.xml` | 0.95 |
| `RpfDetector` | ملفات `.rpf` | 0.9 |
| `VisualDataDetector` | `visualsettings.dat`، `timecycle*.xml`، `weather*.xml` | 0.85 |
| `LooseAssetDetector` | `ydr/ytd/yft/ymt/meta/awc` | 0.7 (يحتاج يعرف الهدف: من أسماء الملفات أو يسألك) |
| `SettingsDetector` | `gta5_settings.xml` | 0.8 |
| `PluginDetector` | `.asi`، `.dll` | تحذير دايم |

### تحويل OIV
1. قراءة `assembly.xml` (عن طريق sidecar أو مباشرة).
2. لكل `<archive path="update/update.rpf">`: يحدد الـ RPF الأصلي في مجلد GTA.
3. **ينسخ الأصلي لمجلد `mods\` بنفس المسار** (إذا مو موجود هناك من قبل).
4. ينفذ `<add>` و`<delete>` داخل النسخة عن طريق sidecar.
5. `<xml>` تعديلات: يطبقها على الملف المستخرج ويرجعه.
6. ملاحظة: **ما يلمس مجلد GTA الأصلي أبداً**، كل شي في `mods\` و`citizen\`.

### 2.3.4 الأمان
- أي `.exe`، `.bat`، `.ps1`، `.vbs`، `.scr` → **رفض**.
- `.dll` و`.asi` → تحذير أحمر وموافقة صريحة، وFiveM غالباً يمنعها.
- مسار يطلع برا staging (`..`، مسار مطلق) → رفض.
- حجم بعد الفك > 20 GB أو نسبة ضغط مشبوهة → رفض.
- كل ملف ينحسب له بصمة.

### 2.3.5 التوافق مع pureLevel ⚑
| المستوى | المسموح (تقريبي، يتأكد بالاختبار) |
|---|---|
| 0 | كل شي |
| 1 | الصوت والجرافيكس (تكسشرات، بيانات بصرية) |
| 2 | ولا شي |

- كل مود يتصنف: `audio`، `graphics`، `models`، `gameplay_data`، `scripts`، `plugin`.
- `compat(pure_level)` يرجع المودات المسموحة والممنوعة.
- التصنيف في `rules/pure_level.json` عشان يتعدل بعد الاختبار.

### 2.3.6 التعارضات
- **خريطة الملكية:** لكل هدف (ملف أو entry داخل RPF) مين من المودات يعدله.
- تعارض = مودين لهم نفس الهدف.
- الحل:
  - **ترتيب التحميل**: الأعلى يفوز.
  - **دمج**: لملفات XML و`visualsettings` بس (دمج قيمة بقيمة)، والتعارض في نفس القيمة تختاره أنت.

### البروفايلات
```rust
struct Profile { id, name, kind: Play|Photo|Performance|Custom, mods: Vec<ModId>, settings_overrides: Vec<XmlChange>, visual_overrides: Vec<VisualChange> }
```
- **التفعيل** = معاملة: نسخة ← تعطيل مودات البروفايل الحالي اللي مو في الجديد ← تفعيل الجديد ← تطبيق التعديلات ← تحقق.
- كل سيرفر يقدر يربط بروفايل (من `favorites.profile_id`).

### الأسلحة
- **مكتبة الأسلحة:** من `weapons.meta` الأصلي (من `update.rpf` عن طريق sidecar): الاسم، الموديل، الأصوات.
- **تعديل الشكل:** استبدال `ydr/ytd` للسلاح، ومعاينة عن طريق `ydr.to_gltf` ← `react-three-fiber`.
- **تعديل الأرقام (`weapons.meta`)** مقفل: يشتغل بس إذا السيرفر المختار مضاف كـ **"سيرفري الخاص"** في الإعدادات، أو للعب المحلي.

### محررات الجرافيكس
- **`visualsettings.dat`**: كل مفتاح بشريط مع المدى الآمن، وتجميع حسب الفئة (السماء، الأضواء، الضباب، المطر، الليل…).
- **`timecycle`**: ملف XML لكل طقس فيه قيم لكل ساعة؛ المحرر يعرضها كمنحنيات (محور الوقت × القيمة) وتقدر تسحب النقاط.
- **المعاينة قبل/بعد:** بعد كل دخول، يلتقط صورة الشاشة إذا فعّلتها (زر اختصار)، ويخزنها مع البروفايل. المقارنة تكون بين صور حقيقية من اللعبة، مو محاكاة.

### الأوامر (`plugin:mods|…`)
`import(path)` → `staging_id`، `plan(staging_id)`، `install(staging_id, options)`، `uninstall(mod_id)`، `toggle(mod_id, on)`، `list()`، `conflicts()`، `set_load_order(ids)`، `compat(pure_level)`، `profiles()`، `profile_save(...)`، `profile_activate(id)`، `weapons()`، `weapon_preview(id)`، `visual_schema()`، `visual_apply(changes)`.

### الجداول (`mods.db`)
```sql
mods(id PK, name, version, kind, category, source_hash, installed_at, enabled, load_order, backup_id)
mod_files(mod_id, target, target_kind, hash, op)      -- target_kind: file|rpf_entry|xml_value
profiles(id PK, name, kind, data_json)
profile_items(profile_id, mod_id)
```

### الاختبارات
- تركيب وإزالة 10 أنواع مختلفة ← بصمات المجلدات ترجع مثل قبل **بالضبط**.
- فشل مفتعل في منتصف التركيب ← استرجاع كامل.
- أرشيف خبيث (Zip Slip، exe، قنبلة ضغط) ← رفض.
- تعارض بين مودين ← يكتشفه ويطبق الترتيب.
- OIV تجريبي ← RPF في `mods\` صحيح.

---

## 2.4 الإصلاح (`l911-repair`)

### محرك الفحص
- كل فحص `HealthCheck` مستقل، وله: `id`، `category`، `cost` (خفيف/ثقيل)، `requires_game_closed`.
- **الفحص الخفيف** يشتغل عند التشغيل وقبل كل دخول (< 1 ثانية). **الشامل** عند الطلب.
- الفحوصات تشتغل بالتوازي، وكل وحدة لها مهلة.

### الفحوصات
| ID | الفحص | الطريقة | الإصلاح |
|---|---|---|---|
| `fivem.installed` | FiveM موجود | المسارات | رابط تحميل FiveM الرسمي |
| `fivem.integrity` | ملفات FiveM سليمة | مقارنة بالأساس (2.2)، حجم صفر | استرجاع من النسخة، أو حذفها عشان FiveM ينزلها ⚑ |
| `fivem.ini` | `CitizenFX.ini` سليم | تفكيك + المسار موجود | إصلاح المسار |
| `gta.path` | GTA موجودة | `GTA5.exe` + الأرشيفات الأساسية | فتح اختيار المسار |
| `gta.builds` | builds المفضلة موجودة | 1.2 | تنبيه (FiveM ينزلها) |
| `config.gta5_settings` | الإعدادات سليمة | XML + القيم في المدى | رجوع لآخر نسخة سليمة، أو القيم الافتراضية |
| `config.fivem_cfg` | `fivem.cfg` سليم | تفكيك | رجوع |
| `mods.broken` | المودات سليمة | `rpf.validate` + بصمات | تعطيل المود المكسور |
| `mods.conflicts` | ما فيه تعارض بدون حل | من المودات | فتح صفحة التعارضات |
| `cache.size` | الكاش | الحجم | تنظيف خفيف |
| `cache.corrupt` | الكاش تالف | ملفات حجمها صفر أو فهرس مكسور ⚑ | تنظيف كامل |
| `sys.disk` | المساحة | مساحة القرص | تنبيه + تنظيف |
| `sys.ram` | الرامات وملف الصفحات | `sysinfo` + WMI | تنبيه (ملف الصفحات < 16 GB) |
| `sys.gpu_driver` | تعريف كرت الشاشة | NVML / DXGI | تنبيه إذا قديم جداً |
| `sys.vcredist` | Visual C++ 2015-2022 x64 | الريجستري `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64` | رابط التحميل الرسمي |
| `sys.conflicting_software` | برامج معروفة بالمشاكل | العمليات + `rules/conflicting_software.json` | تنبيه مع السبب |
| `net.dns` | DNS يحل أسماء Cfx.re | استعلام | تنبيه |
| `net.cfx` | الوصول لخدمات Cfx.re | HTTP | تنبيه |
| `net.loss` | فقد الحزم | TCP لسيرفر مختار | تنبيه |

### تنظيف الكاش
- **خفيف:** `data\cache` و`data\server-cache` (+ `-cl2`).
- **كامل:** + `data\server-cache-priv` (+ `-cl2`) و`nui-storage`.
- **ما ينلمس أبداً:** `data\game-storage` (فيها ملفات الـ builds، حذفها يعني تنزيل GBs من جديد) ⚑.
- الكاش **ما ينحفظ في نسخة احتياطية** (يتولد من جديد)، بس ينعرض حجمه قبل الحذف.

### إعادة الضبط الكاملة
1. نسخة احتياطية **كاملة** لكل شي في `FiveM.app` (بدون الكاش و`game-storage`) و`CitizenFX`.
2. إزالة كل المودات المسجلة.
3. استرجاع ملفات `citizen\` للأساس.
4. تنظيف كامل للكاش.
5. النتيجة: FiveM نظيف، وتقدر ترجع كل شي بضغطة.

### الإصلاح بعد الكراش
- يسمع `CrashDetected`، وإذا التوقيع له حل في قاعدة المعرفة (2.5) → ينبهك: "سبب الكراش X، تبي أصلحه؟".

### الأوامر (`plugin:repair|…`)
`quick_scan()`، `full_scan()`، `fix(fix_id)`، `fix_all()`، `cache_info()`، `cache_clean(level)`، `reset_everything()`.

### الاختبارات
- 10 أعطال مفتعلة على مجلد وهمي ← كل وحدة تنكشف وتنصلح.
- تنظيف الكاش ما يلمس `game-storage`.
- إعادة الضبط ← الاسترجاع يرجع كل شي بنفس البصمات.

---

## 2.5 الكراش (`l911-crash`)

### الاكتشاف
- مراقبة `crashes\` بـ `notify`. ملف `.dmp` جديد → ينتظر لين يثبت حجمه (ثانيتين بدون تغيير) → تحليل.
- مسح أولي للملفات القديمة عند أول تشغيل (آخر 90 يوم).

### الملفات ⚑
| الملف | المحتوى المتوقع |
|---|---|
| `crashes\<uuid>.dmp` | minidump (Breakpad) — مؤكد. FiveM يحتفظ بآخر 10 بس، والتقرير يبقى في `crash.db` بعد ما ينحذف الـ dump |
| `crashes\<uuid>.dmp.gamelog` | مؤكد: مو سجل؛ معلومات GTA وقت الكراش (الذاكرة، الـ build، PACK/STREAMING). **ما فيه JSON لكل كراش** |
| `citizen\crash-data.json`، `data\cache\crashometry`، `data\cache\error-pickup` | مؤكد: بيانات FiveM عن الكراش (أسماء الكراش المعروفة، اسم كرت الشاشة، رسالة الخطأ). يُقرأ منها حقول محددة بس (خصوصية) |
| `logs\CitizenFX_log_*.log` | آخر 200 سطر قبل وقت الكراش. مؤكد: الأسماء وسطر BEGIN بتوقيت **UTC**، والسجلات تتدوّر، فالكراشات الأقدم من أسبوعين تقريباً ما لها سجل |
| سجل أحداث ويندوز | `Application` (Event 1000/1001) و`System` (TDR: Display 4101) في نفس الوقت ±2 دقيقة |

### التحليل
1. **قراءة الـ dump** (`minidump` + `minidump-processor`):
   - `exception_code`، `exception_address`.
   - الموديول اللي فيه العنوان، والـ offset داخله.
   - الـ stack للـ thread اللي كرّش (بدون رموز: موديول + offset).
   - قائمة الموديولات المحملة (تكشف DLL غريبة: overlays، حقن).
   - معلومات الذاكرة إذا موجودة.
2. **التوقيع:** `exception_code | module | offset(مقرب لـ 0x10) | build`، وبعدها بصمة قصيرة.
3. **قاعدة المعرفة** (`rules/crash_kb.json`):
   ```json
   { "id": "gpu-oom", "match": { "module": ["nvwgf2umx.dll"], "log_contains": ["out of memory", "ERR_GFX"] },
     "cause_key": "crash.gpu_oom.cause", "fix_ids": ["perf.lower_textures", "repair.cache_clean_light"], "confidence": "likely" }
   ```
   - قواعد مطابقة: موديول، كود استثناء، نص في السجل، اسم FiveM للكراش، DLL محملة.
   - تبدأ بالأسباب الشائعة (ذاكرة كرت الشاشة، تعريف كرت الشاشة، مودات تالفة، overlays، كاش تالف، build ناقص) وتكبر.
4. **الربط:** السيرفر من آخر `ServerConnected`، والبروفايل والمودات المفعلة وقتها، وآخر `PerfSample` (الـ VRAM).
5. **الأنماط:** لكل عامل (مود، سيرفر، بروفايل، build) يحسب نسبة الكراشات معه مقارنة بالجلسات معه. إذا فرق كبير ومع 3 كراشات على الأقل → "نمط".
6. **الثقة:**
   - `confirmed`: قاعدة مطابقة بأكثر من دليل.
   - `likely`: قاعدة مطابقة بدليل واحد، أو نمط قوي.
   - `unknown`: ما فيه مطابقة → يعرض الدليل الخام.

### التقرير
- السبب والشرح، والدليل (سطور، موديول، حالة الذاكرة)، وأزرار الإصلاح، والثقة.
- **تصدير:** ملف zip فيه التقرير (Markdown) + آخر سطور السجل + ملخص الـ dump **بدون** الـ dump الكامل (فيه بيانات من الذاكرة). الـ dump الكامل خيار منفصل بتحذير.

### الأوامر (`plugin:crash|…`)
`list(range)`، `get(id)`، `reanalyze(id)`، `patterns()`، `export(id, include_dump)`.

### الجداول (`crash.db`)
```sql
crashes(id PK, at, dump_path, signature, short_signature, exception_code, module, offset, build, fivem_name,
        server_key, server_name, profile_id, vram_mb, kb_id, confidence, summary, report_json, analyzer_version)
crash_mods(crash_id, mod_id)
sessions(...), session_mods(...), state(...)   -- مؤكد (wave 2): الأنماط = كراشات ÷ جلسات لكل عامل
```

### الاختبارات
- dumps حقيقية من جهاز المستخدم (نسخ، ما تتعدل) ← توقيع ثابت وموديول صحيح.
- قاعدة معرفة ← المطابقة والثقة.
- الأنماط على بيانات وهمية.

---

## 2.6 الأداء (`l911-perf`)

### القياس
- **PresentMon** (sidecar، عن طريق `l911-helper` لأنه يحتاج صلاحية ETW) — مؤكد:
  - يتابع عملية اللعبة، ويطلع CSV على stdout.
  - **مسار البيانات:** اللانشر يفتح `\\.\pipe\l911-presentmon-<launcher pid>`، والـ helper (مدير) يتصل فيه كعميل ويتحقق إن صاحب الـ pipe هو العملية الأم، ويمرر أسطر CSV. PresentMon يشتغل بـ `--session_name L911PresentMon` داخل Job object ينقفل مع الـ helper، ومن ملف مفتوح للقراءة بس بعد فحص البصمة.
  - **الصلاحية:** الالتقاط الحي يحتاج مدير أو عضوية *Performance Log Users*: نافذة UAC وحدة لكل جلسة لانشر؛ الـ helper يبقى حي بـ ping كل 120 ثانية وقت الالتقاط.
  - يحسب كل ثانية: متوسط FPS، 1% low، 0.1% low، frame time.
- **الحساسات:**
  - NVIDIA: `nvml-wrapper` (حرارة، VRAM، استهلاك، ساعة).
  - المعالج والرامات: `sysinfo`.
- ينشر `PerfSample` كل ثانية.

### الاختبار المعياري (Benchmark)
1. تدخل السيرفر وتوقف في مكان ثابت (أو مشهد ثابت تختاره).
2. تضغط اختصار → يقيس **60 ثانية**.
3. النتيجة: المتوسط، 1%، 0.1%، والانحراف.
4. **مقارنة عادلة:** نفس المكان، ونفس الوقت تقريباً، ونفس السيرفر. والفرق أقل من 3% يعتبر "ما فيه فرق".

### التعديلات (`Tweak`)
| ID | المستوى | يحتاج مدير | ينرجع |
|---|---|---|---|
| `game.preset_*` | `gta5_settings.xml` (قيم محسوبة حسب كرتك) | لا | نسخة احتياطية |
| `game.vram_guard` | تخفيض التكسشرات إذا الـ VRAM المتوقعة > 90% | لا | نسخة |
| `data.light_effects` | تخفيف تأثيرات ثقيلة في `visualsettings` | لا | نسخة |
| `win.power_plan` | خطة "أداء عالي" أثناء اللعب. مؤكد: أجهزة Modern Standby (S0) تخفي High/Ultimate، و Balanced + "Best performance" يعتبر مطبق (ما يتغير شي) | نعم | يرجع الخطة السابقة |
| `win.game_mode` | Game Mode | لا (HKCU) | يرجع القيمة |
| `win.hags` | Hardware-accelerated GPU scheduling | نعم + إعادة تشغيل | تنبيه فقط، ما يغيره تلقائياً |
| `win.standby_purge` | تنظيف Standby Memory كل 5 دقائق أثناء اللعب | نعم | يوقف |
| `proc.priority` | أولوية عالية للعبة | نعم | ينتهي مع العملية |
| `proc.close_apps` | إغلاق برامج تحددها | لا | يعيد تشغيلها بعد اللعب (اختياري) |
| `nv.profile` | بروفايل NVIDIA للعبة: Low Latency، Power Max، shader cache. **مؤكد: معطل في هالنسخة** (`core.not_implemented`): كتابة NvAPI DRS تمر على دوال غير موثقة وما فيه طريقة أكيدة نقرأ ونرجع القيم السابقة | نعم | — |

- **حساب الـ VRAM:** جدول تقديري لكل إعداد في `schemas/gta5_settings.json` (مثل جدول GTA نفسها)، مع المقارنة بقراءة NVML الفعلية أثناء اللعب، ويتعلم من الفرق.

### الضبط التلقائي
1. يبدأ من بروفايل مناسب لكرتك (جدول حسب VRAM والفئة).
2. يقيس.
3. يغير **إعداد واحد** (الأثقل حسب الجدول) ← يقيس.
4. يكمل لين يوصل الهدف (مثلاً 1% low ≥ 60) أو يخلص الإعدادات.
5. يختار أعلى جودة توصل الهدف، ويحفظها كبروفايل "Auto".
- كل خطوة تحتاج دخول للعبة، فالعملية **موجهة**: البرنامج يقول لك "ادخل وقف هنا واضغط الاختصار".

### الشريط فوق اللعبة
- نافذة Tauri ثانية: شفافة، فوق كل شي، ما تاخذ الماوس (click-through)، وبدون تركيز.
- تشتغل مع وضع **Borderless / Windowed** بس (في Fullscreen الحقيقي ما تبين، وهذا حد معروف بدون حقن).
- تعرض: FPS، 1% low، حرارة GPU وCPU، VRAM، الرامات، الـ ping.
- اختصار لإظهارها وإخفائها.

### الأوامر (`plugin:perf|…`)
`live_start()` / `live_stop()`، `benchmark_start(label)` / `benchmark_result(id)`، `tweaks()`، `tweak_apply(id)` / `tweak_revert(id)`، `autotune_start()` / `autotune_next()` / `autotune_cancel()`، `overlay_toggle()`، `gpu_info()`، `revert_all()`.

### الجداول (`perf.db`)
```sql
benchmarks(id PK, at, label, server_key, profile_id, avg_fps, low1, low01, frametime_p99, samples_json)
tweaks_log(id PK, at, tweak_id, applied, before_json, after_json, benchmark_before, benchmark_after, kept)
vram_samples(id, at, estimate_mb, observed_mb)   -- مؤكد (wave 2): معامل تعلم الـ VRAM
```
- **مؤكد:** HAGS تنبيه بس (يحتاج إعادة تشغيل). حرارة المعالج `null` (ويندوز ما يعطيها بدون تعريف حساسات). المقارنة العادلة = نفس المشهد ونفس السيرفر خلال 120 دقيقة و≥ 600 frame لكل واحد.

### الاختبارات
- تفكيك CSV من PresentMon (عينة حقيقية) ← أرقام صحيحة.
- كل tweak: تطبيق ← رجوع ← الحالة مثل قبل.
- الضبط التلقائي على قياسات وهمية ← يختار الصح.

---

## 2.7 الإحصائيات (`l911-stats`)
- **جلسة لعب** = من `GameStarted` لـ `GameExited`، ومربوطة بآخر `ServerConnected`. إذا دخلت أكثر من سيرفر في نفس الجلسة، تنقسم.
- يحسب لكل جلسة: المدة، السيرفر، البروفايل، متوسط FPS والـ ping (من `PerfSample`)، الكراش إذا صار.
- **سجل الأحداث:** كل حدث من 1.7 ينحفظ (بدون `PerfSample` اللي يتجمع لمتوسطات).
- **الرسوم:** ساعات لكل سيرفر، لكل يوم، الكراشات لكل سيرفر وبروفايل ومود، FPS والـ ping مع الوقت.

### قاعدة الجلسة (كما انبنت، wave 3)
- سيرفر جديد في نفس تشغيل اللعبة يقسم الجلسة (`server_change`).
- إعادة الاتصال بنفس السيرفر ما تقسمها.
- الوقت في القائمة بعد الخروج من سيرفر يصير جلسة بدون سيرفر؛ وإذا كان أقل من 60 ثانية وبعدها انقفلت اللعبة، ينضم للجلسة اللي قبله.
- **إعادة تشغيل اللانشر:** الجلسة المفتوحة تكمل إذا جا `GameStarted` بنفس الـ `pid` (و`at` = بداية العملية، انظر 1.7)، وإلا تنقفل عند `last_seen_at` بسبب `lost`.
- **الـ ping (wave 4):** متوسط `PerfSample.ping_ms` بعداد خاص (`ping_n`)، وبس وقت ما الجلسة على سيرفر؛ عينات القائمة ما تنحسب.
- **استيراد الكراشات:** من `plugin:crash|list("all")` عن طريق الواجهة، مرة لكل تشغيل وكل ما يوصل `crash://updated`. ما يرجع شي قبل `state.cleared_at`.
- **استرجاع تاريخ اللعب (wave 4):** الواجهة تقرأ `plugin:servers|connections(0, now)` (الإحصائيات ما تقرأ `servers.db` مباشرة) وترسل الفترات المنتهية لـ `import_connections`. كل فترة = جلسة منتهية (`log_end`/`game_exited` ← `exit`، `lost` ← `lost`، `reconnect` ← `server_change`، غيرها ← `disconnect`). أي فترة تتقاطع مع جلسة مسجلة تنتجاهل، فالتكرار ما يضيف شي، والفترات قبل المسح ما ترجع. الكراشات المستوردة بدون جلسة وتقع داخل الفترة تنربط فيها. يشتغل كل ما تنفتح صفحة الإحصائيات، وقبل استيراد الكراشات.

### الأوامر (`plugin:stats|…`)
`summary(range)`، `sessions(range)`، `by_server(range)`، `crashes_breakdown(range)`، `events(filter, page)`.
- **إضافية (wave 3–4):** `status()`، `by_period(range, bucket)`، `by_build(range)`، `perf_trend(range)`، `import_crashes(items)`، `import_connections(items)` (wave 4)، `export(format, range)`، `reveal_export(path)`، `clear()`.

### الجداول (`stats.db`)
```sql
play_sessions(id PK, game_id, started_at, ended_at, server_key, server_name, endpoint, profile_id, build, pid,
              avg_fps, low1, avg_ping, perf_n, ping_n, crashed, end_reason, mods_json, last_seen_at)
events_log(id PK, at, kind, payload_json)
crashes(crash_id PK, at, session_id, server_key, server_name, profile_id, build, mods_json, signature, source)  -- source: live|import
state(key PK, value)   -- active_mods، profile_id، cleared_at
```
- `game_id` يربط أجزاء نفس تشغيل اللعبة، و`last_seen_at` نبضة كل 30 ثانية لاسترجاع الجلسة بعد إعادة التشغيل.
- `crashes` يربط الكراش بجلسته مع السيرفر والبروفايل والمودات والـ build. `state` يحفظ البروفايل والمودات المفعلة بين التشغيلات.
- الجلسات المسترجعة من السيرفرات تاخذ `game_id` خاص فيها، و`pid` فاضي، وبدون FPS/ping.

### الواجهة
- الرسوم على `Chart` من نظام التصميم (wave 4): أعمدة للساعات، ونقاط للأيام اللي فيها كراش، وتسميات تواريخ على المحور.
- متوسط الـ ping ينعرض في لوحة الأداء، وفي صف كل جلسة، وتحت كل سيرفر في أعلى السيرفرات.

---

# الجزء 3: ملفات القواعد (تتحدث بدون تحديث البرنامج)
```
rules/
├─ frameworks.json            ← اكتشاف الإطار والحماية
├─ log_patterns.json          ← أنماط سجل FiveM للاتصال ⚑
├─ proxies.json               ← نطاقات relay/proxy المعروفة
├─ pure_level.json            ← تصنيف المودات للـ pureLevel ⚑
├─ conflicting_software.json  ← البرامج المعروفة بالمشاكل
└─ crash_kb.json              ← قاعدة معرفة الكراش
schemas/
├─ gta5_settings.json         ← كل مفتاح: النوع، المدى، الوصف، الأثر، تكلفة VRAM
└─ visualsettings.json        ← كل مفتاح: الفئة، المدى الآمن، الوصف
```
- تنشحن مع البرنامج، وتتحدث من مصدر موقّع مع التحديث الذاتي.

---

# الجزء 4: الأداء والحدود
| المؤشر | الهدف |
|---|---|
| فتح البرنامج | < 1.5 ثانية لين تظهر الرئيسية ببيانات محفوظة |
| الرام بالخلفية | < 150 MB |
| المعالج بالخلفية | < 1% (اللعبة مقفلة)، < 2% (اللعبة شغالة مع القياس) |
| البحث في السيرفرات | < 50ms على 30 ألف |
| حجم المثبت | < 25 MB (بدون sidecars)، < 60 MB معهم |
| أثر البرنامج على FPS اللعبة | < 1% |

---

# الجزء 5: ترتيب الاعتماد بين الأجزاء
```
l911-core ─┬─► servers ──────────────┐
           ├─► files ─► (gtaformats) ├─► mods ─┐
           ├─► crash ────────────────┤         ├─► repair
           ├─► perf ─► (helper)      │         │
           └─► stats ◄── events من الكل ◄──────┘
```
- `mods` تحتاج sidecar `gtaformats` من `files`.
- `repair` تستخدم فحوصات من `mods` و`crash` عن طريق الأحداث والأوامر العامة، بدون اعتماد مباشر بين crates.
- `stats` تسمع بس.
