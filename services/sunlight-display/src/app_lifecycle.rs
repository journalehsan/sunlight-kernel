use alloc::string::String;
use alloc::vec::Vec;
use sunlight_ipc::{debug_log, kill, process_is_alive};

const ZOMBIE_SWEEP_INTERVAL_MS: u64 = 1000;
const TERMINATE_GRACE_PERIOD_MS: u64 = 500;
const SIGKILL: u32 = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum LifecyclePolicy {
    ExitOnLastWindowClosed,
    KeepAlive,
    BackgroundAllowed,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum AppState {
    Launching,
    Running,
    Closing,
    Background,
    IdleNoWindows,
    Exited,
    Crashed,
}

pub struct AppInstance {
    app_name: String,
    pid: u64,
    windows: Vec<u64>,
    policy: LifecyclePolicy,
    state: AppState,
    last_window_close_time_ms: u64,
    close_grace_ms: u64,
}

pub enum AppAction {
    None,
    Terminate(u64),
    SystemProtected,
}

pub struct SweepResult {
    pub pids_killed: Vec<u64>,
    pub window_ids_to_cleanup: Vec<u64>,
}

pub struct AppTracker {
    apps: Vec<AppInstance>,
    pub next_zombie_sweep_ms: u64,
}

impl AppTracker {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            next_zombie_sweep_ms: 0,
        }
    }

    pub fn register_window(&mut self, pid: u64, win_id: u64, app_name: &str, system_owner: bool) {
        if let Some(app) = self.apps.iter_mut().find(|a| a.pid == pid) {
            app.windows.push(win_id);
            app.state = AppState::Running;
            debug_log(&alloc::format!(
                "[APP_LIFECYCLE] app_window_attached pid={} win_id={} app_name={}\n",
                pid,
                win_id,
                app_name
            ));
            return;
        }

        let policy = lifecycle_policy(app_name, system_owner, pid);

        let mut app = AppInstance {
            app_name: String::from(app_name),
            pid,
            windows: Vec::new(),
            policy,
            state: AppState::Running,
            last_window_close_time_ms: 0,
            close_grace_ms: 0,
        };
        app.windows.push(win_id);

        debug_log(&alloc::format!(
            "[APP_LIFECYCLE] app_instance_created pid={} name={} policy={:?}\n",
            pid,
            app_name,
            policy
        ));
        debug_log(&alloc::format!(
            "[APP_LIFECYCLE] app_window_attached pid={} win_id={}\n",
            pid,
            win_id
        ));
        debug_log(&alloc::format!(
            "[APP_LIFECYCLE] app_lifecycle_policy pid={} policy={:?}\n",
            pid,
            policy
        ));

        self.apps.push(app);
    }

    pub fn set_close_grace(&mut self, pid: u64, win_id: u64, milliseconds: u64) -> bool {
        if let Some(app) = self
            .apps
            .iter_mut()
            .find(|app| app.pid == pid && app.windows.contains(&win_id))
        {
            app.close_grace_ms = milliseconds.min(6000);
            true
        } else {
            false
        }
    }

    pub fn update_window_title(&mut self, win_id: u64, app_name: &str) {
        let Some(app) = self
            .apps
            .iter_mut()
            .find(|app| app.windows.contains(&win_id))
        else {
            return;
        };
        app.app_name.clear();
        app.app_name.push_str(app_name);
        if app.policy != LifecyclePolicy::System {
            app.policy = lifecycle_policy(app_name, false, app.pid);
        }
    }

    pub fn unregister_window(&mut self, win_id: u64, now_ms: u64) -> AppAction {
        let Some(app) = self.apps.iter_mut().find(|a| a.windows.contains(&win_id)) else {
            return AppAction::None;
        };

        app.windows.retain(|&id| id != win_id);

        debug_log(&alloc::format!(
            "[APP_LIFECYCLE] app_window_detached pid={} win_id={} remaining={}\n",
            app.pid,
            win_id,
            app.windows.len()
        ));

        if !app.windows.is_empty() {
            return AppAction::None;
        }

        debug_log(&alloc::format!(
            "[APP_LIFECYCLE] app_last_window_closed pid={} name={} policy={:?}\n",
            app.pid,
            app.app_name,
            app.policy
        ));

        match app.policy {
            LifecyclePolicy::ExitOnLastWindowClosed | LifecyclePolicy::BackgroundAllowed => {
                app.state = AppState::Closing;
                app.last_window_close_time_ms = now_ms;
                if app.close_grace_ms != 0 {
                    // EVENT_POLL reports the removed window to the owner. It
                    // may release resources before exit; the sweep bounds it.
                    return AppAction::None;
                }
                debug_log(&alloc::format!(
                    "[APP_LIFECYCLE] app_terminate_requested pid={} name={} signal=SIGTERM\n",
                    app.pid,
                    app.app_name
                ));
                AppAction::Terminate(app.pid)
            }
            LifecyclePolicy::KeepAlive => {
                app.state = AppState::IdleNoWindows;
                AppAction::None
            }
            LifecyclePolicy::System => AppAction::SystemProtected,
        }
    }

    /// Remove any AppInstance for a pid that has exited (called on detection).
    /// Emits app_instance_removed.
    pub fn remove_instance_for_pid(&mut self, pid: u64) -> bool {
        let before = self.apps.len();
        self.apps.retain(|a| {
            if a.pid == pid {
                debug_log(&alloc::format!(
                    "[APP_LIFECYCLE] app_instance_removed pid={} name={}\n",
                    pid,
                    a.app_name
                ));
                false
            } else {
                true
            }
        });
        self.apps.len() != before
    }

    pub fn sweep_zombies(&mut self, now_ms: u64) -> SweepResult {
        let mut pids_killed = Vec::new();
        let mut window_ids = Vec::new();

        let mut i = 0;
        while i < self.apps.len() {
            let app = &self.apps[i];
            let should_cleanup = match app.state {
                AppState::Closing => {
                    app.last_window_close_time_ms
                        .saturating_add(app.close_grace_ms.max(TERMINATE_GRACE_PERIOD_MS))
                        <= now_ms
                }
                AppState::Running | AppState::Launching => {
                    app.windows.is_empty() && app.policy != LifecyclePolicy::System
                }
                _ => false,
            };

            if should_cleanup {
                let alive = process_is_alive(app.pid);
                if alive {
                    let _ = kill(app.pid, SIGKILL);
                    pids_killed.push(app.pid);
                    debug_log(&alloc::format!(
                        "[APP_LIFECYCLE] app_terminate_forced pid={} name={} signal=SIGKILL\n",
                        app.pid,
                        app.app_name
                    ));
                }

                window_ids.extend(app.windows.iter().cloned());

                debug_log(&alloc::format!(
                    "[APP_LIFECYCLE] zombie_app_reaped pid={} name={} windows_cleaned={}\n",
                    app.pid,
                    app.app_name,
                    app.windows.len()
                ));

                debug_log(&alloc::format!(
                    "[APP_LIFECYCLE] app_exited pid={} name={}\n",
                    app.pid,
                    app.app_name
                ));

                // Record display windows reaped for this process exit.
                if !app.windows.is_empty() {
                    debug_log(&alloc::format!(
                        "[DISPLAY] display_windows_reaped_for_process pid={} count={}\n",
                        app.pid,
                        app.windows.len()
                    ));
                }

                debug_log(&alloc::format!(
                    "[APP_LIFECYCLE] app_instance_removed pid={} name={}\n",
                    app.pid,
                    app.app_name
                ));
                self.apps.remove(i);
            } else {
                let alive = process_is_alive(app.pid);
                if !alive && app.policy != LifecyclePolicy::System {
                    window_ids.extend(app.windows.iter().cloned());
                    if !app.windows.is_empty() {
                        debug_log(&alloc::format!(
                            "[DISPLAY] display_windows_reaped_for_process pid={} count={}\n",
                            app.pid,
                            app.windows.len()
                        ));
                    }
                    debug_log(&alloc::format!(
                        "[APP_LIFECYCLE] app_exited pid={} name={} (detected_dead)\n",
                        app.pid,
                        app.app_name
                    ));
                    debug_log(&alloc::format!(
                        "[APP_LIFECYCLE] app_instance_removed pid={} name={}\n",
                        app.pid,
                        app.app_name
                    ));
                    self.apps.remove(i);
                } else {
                    i += 1;
                }
            }
        }

        self.next_zombie_sweep_ms = now_ms.saturating_add(ZOMBIE_SWEEP_INTERVAL_MS);

        SweepResult {
            pids_killed,
            window_ids_to_cleanup: window_ids,
        }
    }
}

fn lifecycle_policy(app_name: &str, is_desktop: bool, pid: u64) -> LifecyclePolicy {
    if is_desktop || pid <= 1 {
        LifecyclePolicy::System
    } else if app_name == "Sunlight Dialog" {
        LifecyclePolicy::KeepAlive
    } else {
        LifecyclePolicy::ExitOnLastWindowClosed
    }
}

#[cfg(test)]
mod tests {
    use super::{AppTracker, LifecyclePolicy};

    #[test]
    fn generic_sunlight_prefix_is_not_treated_as_a_background_service() {
        let mut tracker = AppTracker::new();
        tracker.register_window(26, 2, "Sunlight", false);

        assert_eq!(
            tracker.apps[0].policy,
            LifecyclePolicy::ExitOnLastWindowClosed
        );
        tracker.update_window_title(2, "Sunlight Mines");
        assert_eq!(tracker.apps[0].app_name, "Sunlight Mines");
        assert_eq!(
            tracker.apps[0].policy,
            LifecyclePolicy::ExitOnLastWindowClosed
        );
    }

    #[test]
    fn graceful_close_is_owner_only_and_bounded() {
        let mut tracker = AppTracker::new();
        tracker.register_window(42, 7, "Recorder", false);
        assert!(!tracker.set_close_grace(43, 7, 6000));
        assert!(tracker.set_close_grace(42, 7, 99999));
        assert_eq!(tracker.apps[0].close_grace_ms, 6000);
        assert!(matches!(
            tracker.unregister_window(7, 100),
            super::AppAction::None
        ));
        assert_eq!(tracker.apps[0].state, super::AppState::Closing);
        assert!(!tracker.set_close_grace(42, 7, 100));
    }

    #[test]
    fn dialog_and_desktop_policies_remain_special() {
        assert_eq!(
            super::lifecycle_policy("Sunlight Dialog", false, 42),
            LifecyclePolicy::KeepAlive
        );
        assert_eq!(
            super::lifecycle_policy("Vortex Shell", true, 25),
            LifecyclePolicy::System
        );
    }
}
