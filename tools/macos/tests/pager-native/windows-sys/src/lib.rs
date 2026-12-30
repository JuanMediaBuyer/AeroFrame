//! Stands in for the two calls the allocator makes; its tests count steps instead of committing them.
#[allow(non_snake_case)]
pub mod Win32 {
    pub mod System {
        pub mod Memory {
            pub const MEM_COMMIT: u32 = 0x1000;
            pub const MEM_DECOMMIT: u32 = 0x4000;
            pub const PAGE_READWRITE: u32 = 4;
            /// # Safety
            /// Never called by the tests.
            pub unsafe fn VirtualAlloc(_: *const core::ffi::c_void, _: usize, _: u32, _: u32) -> *mut core::ffi::c_void {
                unreachable!("the tests commit nothing")
            }
            /// # Safety
            /// Never called by the tests.
            pub unsafe fn VirtualFree(_: *mut core::ffi::c_void, _: usize, _: u32) -> i32 {
                unreachable!("the tests decommit nothing")
            }
        }
    }
}
