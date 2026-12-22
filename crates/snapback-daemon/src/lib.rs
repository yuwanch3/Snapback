//! Snapback local daemon library: IPC transport, server, and client helpers.

pub mod client;
pub mod paths;
pub mod server;

pub use client::{ensure_daemon_running, request_auto, request_once, IpcError};
pub use paths::{acquire_daemon_lock, ipc_endpoint};
#[cfg(unix)]
pub use paths::socket_path;
pub use server::{run_daemon, Daemon, InternalMsg, ProjectState};
