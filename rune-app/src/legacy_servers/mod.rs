use std::path::Path;

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple;

pub(crate) fn import(path: &Path) {
    #[cfg(any(target_os = "android", target_os = "ios", target_os = "macos"))]
    {
        use crate::model::{
            app_id, legacy_servers,
            servers::{KeychainVault, ServerList},
        };
        if app_id::app_id() != app_id::FINAL_APP_ID {
            return;
        }
        let list = match std::fs::read(path) {
            Ok(raw) => match serde_json::from_slice::<ServerList>(&raw) {
                Ok(list) => list,
                Err(_) => return,
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => ServerList::default(),
            Err(_) => return,
        };
        if !legacy_servers::needed(app_id::app_id(), &list) {
            return;
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let Some((raw, selected)) = apple::list() else {
            return;
        };
        #[cfg(target_os = "android")]
        let Some(android::Snapshot(raw, selected, mut credentials)) = android::snapshot() else {
            return;
        };

        let path = path.to_owned();
        let _ = std::thread::spawn(move || {
            let entries = legacy_servers::parse(raw.as_deref().unwrap_or_default());
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            let _ = legacy_servers::apply(
                app_id::app_id(),
                &path,
                list,
                &entries,
                selected.as_deref(),
                &KeychainVault::system(),
                |account, _row| {
                    #[cfg(any(target_os = "macos", target_os = "ios"))]
                    {
                        apple::credential(account, deadline, &path, _row)
                    }
                    #[cfg(target_os = "android")]
                    {
                        credentials.remove(account).map_or(
                            legacy_servers::Credential::Retry,
                            |value| {
                                value.map_or(legacy_servers::Credential::Missing, |secret| {
                                    legacy_servers::Credential::Found(
                                        crate::model::servers::Token::new(secret),
                                    )
                                })
                            },
                        )
                    }
                },
            );
        })
        .join();
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_os = "macos")))]
    let _ = path;
}
