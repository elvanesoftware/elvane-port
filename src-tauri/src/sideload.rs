use std::sync::Mutex;

use crate::{
    device::{DeviceInfoMutex, DeviceInfoWithPairing, get_provider},
    error::AppError,
    operation::Operation,
};
use isideload::{
    sideload::{application::SpecialApp, sideloader::Sideloader},
    util::callbacks::{ExtensionsBehaviorCallbackBox, MaxCertsCallbackBox},
};
use tauri::{State, Window};

pub type SideloaderMutex =
    Mutex<Option<Sideloader<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>>>;

/// Who is signed in, kept apart from the sideloader: `SideloaderGuard::take`
/// moves the sideloader out of its mutex for a whole install, but the user is
/// still signed in during that time.
static SESSION_EMAIL: Mutex<Option<String>> = Mutex::new(None);

pub fn session_set(email: &str) {
    *SESSION_EMAIL.lock().unwrap() = Some(email.to_string());
}

pub fn session_get() -> Option<String> {
    SESSION_EMAIL.lock().unwrap().clone()
}

pub fn session_clear() {
    *SESSION_EMAIL.lock().unwrap() = None;
}

pub struct SideloaderGuard<'a> {
    state: &'a SideloaderMutex,
    sideloader: Option<Sideloader<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>>,
}

impl<'a> SideloaderGuard<'a> {
    pub fn take(state: &'a SideloaderMutex) -> Result<Self, AppError> {
        let mut guard = state.lock().unwrap();
        let sideloader = guard.take().ok_or(AppError::NotLoggedIn)?;
        Ok(Self {
            state,
            sideloader: Some(sideloader),
        })
    }

    pub fn get_mut(
        &mut self,
    ) -> &mut Sideloader<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox> {
        self.sideloader
            .as_mut()
            .expect("Sideloader should be present")
    }
}

impl Drop for SideloaderGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap();
        *guard = self.sideloader.take();
    }
}

pub async fn sideload(
    device_state: State<'_, DeviceInfoMutex>,
    sideloader_state: State<'_, SideloaderMutex>,
    app_path: String,
) -> Result<Option<SpecialApp>, AppError> {
    let device = {
        let device_lock = device_state.lock().unwrap();
        match &*device_lock {
            Some(d) => d.clone(),
            None => return Err(AppError::NoDeviceSelected),
        }
    };
    sideload_to(device, sideloader_state, app_path).await
}

/// Same as `sideload` but for an explicit phone (not the selected one).
pub async fn sideload_to(
    device: DeviceInfoWithPairing,
    sideloader_state: State<'_, SideloaderMutex>,
    app_path: String,
) -> Result<Option<SpecialApp>, AppError> {
    let provider = get_provider(&device.info).await?;

    let mut sideloader = SideloaderGuard::take(&sideloader_state)?;

    let special = sideloader
        .get_mut()
        .install_app(
            &provider,
            app_path.into(),
            true,
            None::<fn(f32) -> std::future::Ready<()>>,
            Some(&device.pairing),
        )
        .await?;

    Ok(special)
}

#[tauri::command]
pub async fn sideload_operation(
    window: Window,
    device_state: State<'_, DeviceInfoMutex>,
    sideloader_state: State<'_, SideloaderMutex>,
    app_path: String,
) -> Result<(), AppError> {
    let op = Operation::new("sideload".to_string(), &window);
    op.start("install")?;
    op.fail_if_err(
        "install",
        sideload(device_state, sideloader_state, app_path).await,
    )?;
    op.complete("install")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_survives_sideloader_take_and_restore() {
        let state: SideloaderMutex = Mutex::new(None);
        session_set("a@b.c");
        // The sideloader is "checked out" (mutex empty, as during an install):
        assert!(state.lock().unwrap().is_none());
        assert_eq!(session_get().as_deref(), Some("a@b.c"));
        // A failed take does not touch the session either.
        assert!(SideloaderGuard::take(&state).is_err());
        assert_eq!(session_get().as_deref(), Some("a@b.c"));
        session_clear();
        assert_eq!(session_get(), None);
    }
}