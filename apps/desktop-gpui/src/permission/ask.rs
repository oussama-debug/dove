use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use dove_contract::app::Permission;

use crate::compose::log;
use crate::permission::{Asked, Step, page_after, step};

/// How permissions are asked for. Asking may wait for the person, so it never runs on the main
/// thread.
pub struct Permissions {
    /// The person's answer; `None` when it cannot be read.
    pub ask: Box<dyn Fn(Permission) -> Option<bool> + Send + Sync>,
    /// Opens the permission's own page of System Settings; false when it did not open.
    pub open_page: Box<dyn Fn(Permission) -> bool + Send + Sync>,
}

impl fmt::Debug for Permissions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Permissions")
    }
}

/// Asks for each permission as [`step`] says, and remembers what was asked in this launch.
#[derive(Debug)]
pub struct Asker {
    permissions: Permissions,
    asked: Mutex<Vec<Permission>>,
}

impl Asker {
    pub fn new(permissions: Permissions) -> Self {
        Self {
            permissions,
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn ask(self: &Arc<Self>, permission: Permission, asked: Asked) {
        let before = {
            let mut list = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            let before = list.contains(&permission);
            if !before {
                list.push(permission);
            }
            before
        };
        match step(permission, asked, before) {
            Step::Nothing => {}
            Step::OpenPage => self.open_page(permission),
            Step::Ask => {
                let asker = Arc::clone(self);
                let spawned = std::thread::Builder::new()
                    .name("dove-ask".to_owned())
                    .spawn(move || {
                        if page_after(permission, (asker.permissions.ask)(permission)) {
                            asker.open_page(permission);
                        }
                    });
                if let Err(e) = spawned {
                    log(&format!("permission not asked: {e}"));
                }
            }
        }
    }

    fn open_page(&self, permission: Permission) {
        if !(self.permissions.open_page)(permission) {
            log("a permission page did not open");
        }
    }
}
