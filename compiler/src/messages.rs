use crate::Locale;
use std::cell::Cell;

thread_local! {
    static LOCALE: Cell<Locale> = const { Cell::new(Locale::English) };
}

pub(crate) fn current() -> Locale {
    LOCALE.get()
}

pub(crate) fn with_locale<T>(locale: Locale, f: impl FnOnce() -> T) -> T {
    struct Restore(Locale);
    impl Drop for Restore {
        fn drop(&mut self) {
            LOCALE.set(self.0);
        }
    }
    let _restore = Restore(LOCALE.replace(locale));
    f()
}

// Format only the requested language. Call sites supply values explicitly so
// translated templates can reorder them without inspecting rendered text.
macro_rules! render_message {
    ($template:literal) => { $template.to_owned() };
    ($template:literal, $($arg:expr),+) => { format!($template, $($arg),+) };
}

macro_rules! message_catalog {
    ($d:tt, $name:ident { $( $key:ident => ($en:literal, $zh:literal) ),* $(,)? }) => {
        macro_rules! $name {
            $(($key $d(, $d arg:expr)* $d(,)?) => {
                match $crate::messages::current() {
                    $crate::Locale::English => render_message!($en $d(, $d arg)*),
                    $crate::Locale::Chinese => render_message!($zh $d(, $d arg)*),
                }
            };)*
        }
    };
}

#[macro_use]
mod core;
#[macro_use]
mod cpp;
