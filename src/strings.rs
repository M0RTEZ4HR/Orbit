use crate::{engine::Notice, model::Error};
pub fn status(s: Notice, fa: bool) -> String {
    let (en, ir) = match s {
        Notice::Ready => ("Ready", "آماده"),
        Notice::Working => ("Saving changes…", "در حال ثبت تغییرات…"),
        Notice::Browser => (
            "Finish sign-in in your browser",
            "ورود را در مرورگر کامل کنید",
        ),
        Notice::Saved => ("Saved on this PC", "روی این دستگاه ذخیره شد"),
        Notice::Switched => ("Account switched", "حساب فعال تغییر کرد"),
        Notice::Removed => ("Saved profile removed", "حساب از فهرست حذف شد"),
        Notice::Refreshed => ("Usage updated", "سهمیه‌ها به‌روز شدند"),
        Notice::Refreshing => ("Refreshing usage…", "در حال تازه‌سازی سهمیه…"),
        Notice::Reopen => (
            "Switched. Open Codex again.",
            "حساب تغییر کرد. کدکس را دوباره باز کنید",
        ),
        Notice::Progress(i, n) => {
            return if fa {
                format!("بررسی حساب {i} از {n}")
            } else {
                format!("Checking profile {i} of {n}")
            };
        }
        Notice::Imported(n, k) => {
            return if fa {
                format!("{n} حساب وارد شد، {k} مورد رد شد")
            } else {
                format!("Imported {n} profiles · skipped {k}")
            };
        }
        Notice::Waiting => ("Closing Codex Desktop…", "در حال بستن کدکس…"),
        Notice::Opening => (
            "Opening Codex with this account…",
            "در حال باز کردن کدکس با حساب جدید…",
        ),
        Notice::Demo => ("Demo · sample profiles only", "پیش‌نمایش با دادهٔ نمونه"),
        Notice::Failed(e) => match e {
            Error::Privacy => (
                "Check file permissions or Windows user",
                "دسترسی فایل و کاربر ویندوز را بررسی کنید",
            ),
            Error::Invalid => (
                "Invalid login or damaged profile file",
                "فایل ورود یا اطلاعات حساب معتبر نیست",
            ),
            Error::Storage => (
                "Could not read or save local files",
                "خواندن یا ذخیرهٔ فایل ممکن نیست",
            ),
            Error::Missing => (
                "No local login found. Sign in first.",
                "ابتدا وارد حساب شوید",
            ),
            Error::NoCli => (
                "CLI not found. Check installation.",
                "ابزار خط فرمان پیدا نشد",
            ),
            Error::Login => (
                "Sign in again to refresh this account",
                "برای این حساب دوباره وارد شوید",
            ),
            Error::Timeout => (
                "Timed out. Try again.",
                "زمان انتظار تمام شد. دوباره تلاش کنید",
            ),
            Error::Quota => (
                "Usage unavailable. Check connection.",
                "سهمیه دریافت نشد. اتصال را بررسی کنید",
            ),
            Error::Mismatch => (
                "Account identity changed. Check login.",
                "هویت حساب تغییر کرده است",
            ),
            Error::Unmanaged => (
                "Save your current login before switching",
                "ابتدا حساب فعلی را ذخیره کنید",
            ),
            Error::Active => (
                "This profile is already active",
                "این حساب هم‌اکنون فعال است",
            ),
            Error::Desktop => (
                "Could not restart Codex. Retry switch.",
                "اجرای دوبارهٔ کدکس ناموفق بود. دوباره تلاش کنید",
            ),
            Error::Recovery => (
                "Check the active login before continuing",
                "پیش از ادامه، ورود فعال را بررسی کنید",
            ),
            Error::Busy => (
                "The worker is unavailable. Restart Orbit.",
                "اوربیت را دوباره اجرا کنید",
            ),
            Error::Cancelled => ("Cancelled", "لغو شد"),
            Error::Conflict => (
                "Conflicting login. Use a separate sign-in.",
                "تداخل نشست‌ها، جداگانه وارد حساب شوید",
            ),
            Error::EmptyImport => (
                "No new compatible profiles found",
                "حساب سازگار جدیدی پیدا نشد",
            ),
            Error::Unsupported => (
                "Requires a file-based ChatGPT login",
                "ورود با حساب ChatGPT و فایل لازم است",
            ),
            Error::Reverted => (
                "Workspace changed. Sign in again.",
                "فضای کاری تغییر کرده، دوباره وارد شوید",
            ),
        },
    };
    if fa { ir } else { en }.into()
}
