//! Memoria compartida para wl_shm: memfd + ftruncate + mmap, declarados a mano contra la libc
//! (como en sys.rs) para no sumar dependencias al binario estático.

use core::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd};

extern "C" {
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
    fn ftruncate(fd: c_int, len: c_long) -> c_int;
    fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: c_long) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
}

const MFD_CLOEXEC: c_uint = 1;
const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const MAP_SHARED: c_int = 1;

/// Un archivo en memoria mapeado de lectura y escritura.
pub struct Shm {
    fd: OwnedFd,
    ptr: *mut u8,
    len: usize,
}

impl Shm {
    pub fn new(len: usize) -> io::Result<Shm> {
        if len == 0 || len > i32::MAX as usize {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "tamaño de búfer no válido"));
        }
        // SAFETY: memfd_create recibe una cadena C terminada en NUL y devuelve un descriptor nuevo o -1.
        let raw = unsafe { memfd_create(c"screensaver-fx".as_ptr(), MFD_CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` es un descriptor válido que nadie más posee.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: ftruncate sobre un descriptor propio.
        if unsafe { ftruncate(raw, len as c_long) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: se mapea el archivo recién dimensionado a `len` bytes; el resultado se comprueba.
        let ptr = unsafe { mmap(core::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED, raw, 0) };
        if ptr as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(Shm { fd, ptr: ptr.cast(), len })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` apunta a `len` bytes mapeados que viven mientras viva `self`, y `&mut self`
        // garantiza que no hay otra referencia desde este proceso.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        // SAFETY: se desmapea exactamente lo que se mapeó en `new`.
        unsafe { munmap(self.ptr.cast(), self.len) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_writable_zeroed_memory() {
        let mut s = Shm::new(4096 * 3).unwrap();
        assert!(s.bytes().iter().all(|b| *b == 0));
        s.bytes()[4096 * 3 - 1] = 7;
        assert_eq!(s.bytes()[4096 * 3 - 1], 7);
        assert!(Shm::new(0).is_err());
    }
}
