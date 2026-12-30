//! See Cargo.toml. The two files are the workspace's own.
#![allow(dead_code, unused_imports, unexpected_cfgs)]
#[path = "../../../../../crates/winmac-gpu/src/pager.rs"]
pub mod pager;
#[path = "../../../../../crates/winmac-gpu/src/pool_budget.rs"]
pub mod pool_budget;
#[cfg(test)]
#[path = "../../../../../crates/winmac-gpu/src/pool_budget_sessions.rs"]
mod pool_budget_sessions;

mod alias {
    pub struct MetalPhysicalHeap;
    impl MetalPhysicalHeap {
        pub fn new(_: usize) -> Option<Self> {
            None
        }
        pub unsafe fn alias_view(&self, _: usize, _: usize, _: usize) -> bool {
            false
        }
        pub fn slice(&self, _: usize) -> (u64, u64, u64) {
            (0, 0, 0)
        }
    }
    pub unsafe fn metal_detach_view(_: usize, _: usize) -> bool {
        true
    }
}
mod watch {
    pub fn title_memory_remapped(_: usize, _: usize) {}
    pub fn title_memory_aliased_many(_: &[(usize, Vec<usize>)]) {}
}
mod metal {
    pub mod rt {
        pub fn released(_: usize, _: usize) {}
    }
    pub mod memory {
        pub fn unwrap_deferred(_: usize, _: usize) -> bool {
            true
        }
        pub fn wrap_slice(_: usize, _: usize, _: u64, _: u64, _: u64) {}
        pub fn wrap_step(_: usize, _: usize, _: bool) {}
        pub fn step_waits(_: usize) -> bool {
            false
        }
        pub fn translate_root_view(at: u64) -> u64 {
            at
        }
    }
}
fn metal_memory_unmapping(_: usize, _: usize) {}
