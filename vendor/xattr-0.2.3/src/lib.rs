// zed-async-tar 0.5.0-zed only calls set. Upstream 0.2.3 uses libc::ENOATTR,
// which no longer exists on Linux. Use the maintained implementation instead.
pub use current::set;
