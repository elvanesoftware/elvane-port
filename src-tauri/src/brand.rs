//! Single source for every name the app shows to Apple, the OS or the iPhone.

// Used by the About screen and window title wiring in later tasks.
#[allow(dead_code)]
pub const APP_NAME: &str = "Elvane Port";
pub const KEYRING_SERVICE: &str = "Elvane Port";
pub const MACHINE_NAME: &str = "Elvane Port";
pub const USBMUXD_LABEL: &str = "elvane-port";
pub const LOG_FILE_PREFIX: &str = "elvane-port";
pub const HOST_LABEL_PREFIX: &str = "elvane-port-";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_constants_have_no_old_brand() {
        for c in [
            APP_NAME,
            KEYRING_SERVICE,
            MACHINE_NAME,
            USBMUXD_LABEL,
            HOST_LABEL_PREFIX,
            LOG_FILE_PREFIX,
        ] {
            assert!(!c.to_lowercase().contains(concat!("ilo", "ader")), "{c}");
        }
        assert_eq!(KEYRING_SERVICE, "Elvane Port");
    }
}
