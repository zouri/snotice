//! Notification-only adapters; no session state or approval decisions.
mod event;
pub mod managed;
mod policy;
pub use event::{AgentEvent, AgentId, EventKind};
pub use policy::delivery_policy;
