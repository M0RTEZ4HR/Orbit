use crate::{
    engine::Notice,
    model::{Error, Locale},
};
pub fn status(s: Notice, locale: Locale) -> String {
    let (en, ir, ar) = match s {
        Notice::Ready => ("Ready", "آماده", "جاهز"),
        Notice::Working => (
            "Saving changes…",
            "در حال ثبت تغییرات…",
            "جارٍ حفظ التغييرات…",
        ),
        Notice::Browser => (
            "Finish sign-in in your browser",
            "ورود را در مرورگر کامل کنید",
            "أكمل تسجيل الدخول في المتصفح",
        ),
        Notice::Saved => (
            "Saved on this PC",
            "روی این دستگاه ذخیره شد",
            "تم الحفظ على هذا الجهاز",
        ),
        Notice::Switched => ("Account switched", "حساب فعال تغییر کرد", "تم تبديل الحساب"),
        Notice::Removed => (
            "Saved profile removed",
            "حساب از فهرست حذف شد",
            "تم حذف الحساب المحفوظ",
        ),
        Notice::Refreshed => ("Usage updated", "سهمیه‌ها به‌روز شدند", "تم تحديث الاستخدام"),
        Notice::Refreshing => (
            "Refreshing usage…",
            "در حال تازه‌سازی سهمیه…",
            "جارٍ تحديث الاستخدام…",
        ),
        Notice::Reopen => (
            "Switched. Open Codex again.",
            "حساب تغییر کرد. کدکس را دوباره باز کنید",
            "تم التبديل. افتح Codex مجددًا.",
        ),
        Notice::Progress(i, n) => {
            return match locale {
                Locale::Ar => format!("جارٍ فحص الحساب {i} من {n}"),
                Locale::Fa => format!("بررسی حساب {i} از {n}"),
                Locale::En => format!("Checking profile {i} of {n}"),
            };
        }
        Notice::Imported(n, k) => {
            return match locale {
                Locale::Ar => format!("تم الاستيراد: {n} · تم التخطي: {k}"),
                Locale::Fa => format!("{n} حساب وارد شد، {k} مورد رد شد"),
                Locale::En => format!("Imported {n} profiles · skipped {k}"),
            };
        }
        Notice::Waiting => (
            "Closing Codex Desktop…",
            "در حال بستن کدکس…",
            "جارٍ إغلاق تطبيق Codex…",
        ),
        Notice::Opening => (
            "Opening Codex with this account…",
            "در حال باز کردن کدکس با حساب جدید…",
            "جارٍ فتح Codex بالحساب الجديد…",
        ),
        Notice::Demo => (
            "Demo · sample profiles only",
            "پیش‌نمایش با دادهٔ نمونه",
            "معاينة بحسابات تجريبية",
        ),
        Notice::Failed(e) => match e {
            Error::Privacy => (
                "Check file permissions or Windows user",
                "دسترسی فایل و کاربر ویندوز را بررسی کنید",
                "تحقق من أذونات الملف وحساب ويندوز",
            ),
            Error::Invalid => (
                "Invalid login or damaged profile file",
                "فایل ورود یا اطلاعات حساب معتبر نیست",
                "بيانات الدخول غير صالحة أو ملف الحساب تالف",
            ),
            Error::Storage => (
                "Could not read or save local files",
                "خواندن یا ذخیرهٔ فایل ممکن نیست",
                "تعذرت قراءة الملفات المحلية أو حفظها",
            ),
            Error::Missing => (
                "No local login found. Sign in first.",
                "ابتدا وارد حساب شوید",
                "سجّل الدخول أولًا على هذا الجهاز",
            ),
            Error::NoCli => (
                "CLI not found. Check installation.",
                "ابزار خط فرمان پیدا نشد",
                "أداة سطر الأوامر غير مثبتة",
            ),
            Error::Login => (
                "Sign in again to refresh this account",
                "برای این حساب دوباره وارد شوید",
                "سجّل الدخول مجددًا لتحديث هذا الحساب",
            ),
            Error::Timeout => (
                "Timed out. Try again.",
                "زمان انتظار تمام شد. دوباره تلاش کنید",
                "انتهت المهلة. حاول مجددًا.",
            ),
            Error::Quota => (
                "Usage unavailable. Check connection.",
                "سهمیه دریافت نشد. اتصال را بررسی کنید",
                "تعذر جلب الاستخدام. تحقق من الاتصال.",
            ),
            Error::Mismatch => (
                "Account identity changed. Check login.",
                "هویت حساب تغییر کرده است",
                "تغيّرت هوية الحساب. تحقق من تسجيل الدخول.",
            ),
            Error::Unmanaged => (
                "Save your current login before switching",
                "ابتدا حساب فعلی را ذخیره کنید",
                "احفظ حسابك الحالي قبل التبديل",
            ),
            Error::Active => (
                "This profile is already active",
                "این حساب هم‌اکنون فعال است",
                "هذا الحساب نشط بالفعل",
            ),
            Error::Desktop => (
                "Could not restart Codex. Retry switch.",
                "اجرای دوبارهٔ کدکس ناموفق بود. دوباره تلاش کنید",
                "تعذرت إعادة تشغيل Codex. أعد المحاولة.",
            ),
            Error::Recovery => (
                "Check the active login before continuing",
                "پیش از ادامه، ورود فعال را بررسی کنید",
                "تحقق من الحساب النشط قبل المتابعة",
            ),
            Error::Busy => (
                "The worker is unavailable. Restart Orbit.",
                "اوربیت را دوباره اجرا کنید",
                "أعد تشغيل Orbit لاستعادة الخدمة",
            ),
            Error::Cancelled => ("Cancelled", "لغو شد", "تم الإلغاء"),
            Error::Conflict => (
                "Conflicting login. Use a separate sign-in.",
                "تداخل نشست‌ها، جداگانه وارد حساب شوید",
                "تعارض في الجلسات. سجّل الدخول بشكل منفصل.",
            ),
            Error::EmptyImport => (
                "No new compatible profiles found",
                "حساب سازگار جدیدی پیدا نشد",
                "لا توجد حسابات جديدة متوافقة",
            ),
            Error::Unsupported => (
                "Requires a file-based ChatGPT login",
                "ورود با حساب ChatGPT و فایل لازم است",
                "يلزم ملف تسجيل دخول بحساب ChatGPT",
            ),
            Error::Reverted => (
                "Workspace changed. Sign in again.",
                "فضای کاری تغییر کرده، دوباره وارد شوید",
                "تغيّرت مساحة العمل. سجّل الدخول مجددًا.",
            ),
        },
    };
    locale.pick(en, ir, ar).into()
}
