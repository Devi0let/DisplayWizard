use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    English,
    Russian,
}

thread_local! { static RUSSIAN: Cell<bool> = const { Cell::new(false) }; }

impl Language {
    pub fn activate(self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let russian = match self {
            Self::Russian => true,
            Self::English => false,
            Self::System => (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == 0x19,
        };
        RUSSIAN.set(russian);
    }
}

pub fn tr<'a>(en: &'a str, ru: &'a str) -> &'a str {
    if RUSSIAN.get() {
        ru
    } else {
        en
    }
}
