pub mod audio;
pub mod config;
pub mod ffi;
pub mod format;
pub mod ui;

#[cfg(all(windows, target_env = "gnu"))]
mod mingw_fortify_stub {
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __memcpy_chk(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        _dstlen: usize,
    ) -> *mut u8 {
        unsafe { std::ptr::copy_nonoverlapping(src, dst, len) };
        dst
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn __memset_chk(
        dst: *mut u8,
        val: i32,
        len: usize,
        _dstlen: usize,
    ) -> *mut u8 {
        unsafe { std::ptr::write_bytes(dst, val as u8, len) };
        dst
    }
}
