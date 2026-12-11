// 0.11 items 4 and 5 (owner, 2026-12-09): «ثبّت من رابط GitHub» and the
// result shown after a GitHub install.
export const importMessages={
 ar:{
  installGithub:"ثبّت من رابط GitHub",
  githubPlaceholder:"https://github.com/owner/repo",
  preview:"معاينة",
  githubNote:"لا يُنزَّل شيء قبل «معاينة». المعاينة تنسخ المستودع إلى مجلد مؤقت في ~/.kinana/imports وتفحصه بلا تشغيل أي ملف، ولا يتغيّر المخزن قبل «تأكيد الإضافة».",
  installedTitle:"أُضيفت إلى المخزن",
  installedIntro:"كل مهارة أُضيفت بانتظار التصنيف.",
  descriptionReview:"الوصف ينتظر المراجعة (الاعتماد التلقائي مطفأ): يبقى الوصف الأصلي، والوصف المقترح بعد التصنيف لا يُستخدم قبل أن تراجعه وتعتمده.",
  descriptionAutomatic:"الاعتماد التلقائي مشغّل: بعد التصنيف يُعتمد الوصف المقترح تلقائيًا إذا اجتاز شروطه، ومنها ألّا تكون المهارة مرتفعة المخاطر وأن تكون كل جملة جديدة فيه منقولة من نص المهارة، ويظهر عليها «اعتُمد تلقائيًا ولم يُراجع».",
  descriptionUnknown:"تعذّرت قراءة إعداد الاعتماد التلقائي، فحالة الوصف المقترح بعد التصنيف تتبع هذا الإعداد في «الإعدادات».",
  lfsSkill:"ملفات Git LFS التي وصلت كمؤشر نصي في «{name}»: {count} ({files})",
  lfsMore:"و{n} غيرها",
  follow:"تابع التحديثات",
  pinned:"مثبّتة على commit محدد، فما لها تحديثات",
  followNote:"مصدر GitHub والـcommit محفوظان مع المهارة، ولا يُحدَّث شيء تلقائيًا. «تابع التحديثات» يفتح المهارة ومصدرها وزر «مراجعة تحديث المصدر»، و«فحص تحديثات المصدر» في شريط المخزن يقارنها بآخر نسخة.",
  done:"تم",
 },
 en:{
  installGithub:"Install from GitHub URL",
  githubPlaceholder:"https://github.com/owner/repo",
  preview:"Preview",
  githubNote:"Nothing is downloaded before Preview. Preview copies the repository into a temporary folder in ~/.kinana/imports and audits it without running any file. The vault stays unchanged until you confirm the import.",
  installedTitle:"Added to the vault",
  installedIntro:"Each added skill is awaiting classification.",
  descriptionReview:"The description waits for review (automatic approval is off): the original description stays, and a description proposed after classification is not used until you review and approve it.",
  descriptionAutomatic:"Automatic approval is on: after classification a proposed description is approved automatically when it passes its checks, among them that the skill is not high risk and that every new sentence in it is copied from the skill's text, and it is marked “Approved automatically, not reviewed”.",
  descriptionUnknown:"The automatic approval setting could not be read, so the state of a description proposed after classification follows that setting in Settings.",
  lfsSkill:"Git LFS files that arrived as text pointers in “{name}”: {count} ({files})",
  lfsMore:"and {n} more",
  follow:"Follow updates",
  pinned:"Pinned to a specific commit, so it has no updates",
  followNote:"The GitHub source and commit are recorded with the skill, and nothing updates on its own. Follow updates opens the skill, its source and Review source update; Check source updates in the vault toolbar compares it with the latest version.",
  done:"Done",
 },
};
export type ImportText=typeof importMessages.ar;
