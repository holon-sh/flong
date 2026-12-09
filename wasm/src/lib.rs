use std::mem::MaybeUninit;
use std::slice;

const OK: u32 = 0;
const REFUSED: u32 = 1;

/// 12 bytes, three little-endian u32s. The host reads this layout directly.
#[repr(C)]
pub struct Outcome {
    text: u32,   // offset of the UTF-8 bytes in linear memory
    len: u32,    // their length
    status: u32, // OK or REFUSED
}

/// Reserve `size` bytes and return the offset. The caller owns the region
/// and must hand it back to `dealloc`.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(size: u32) -> *mut u8 {
    if size == 0 {
        return std::ptr::null_mut();
    }
    let mut vec: Vec<MaybeUninit<u8>> = Vec::with_capacity(size as usize);
    let ptr = vec.as_mut_ptr() as *mut u8;
    std::mem::forget(vec);
    ptr
}

/// Release a region returned by `alloc`, or either region reachable from `run`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, size: u32) {
    if ptr.is_null() || size == 0 {
        return;
    }
    drop(unsafe { Vec::from_raw_parts(ptr, 0, size as usize) });
}

/// Run one flong request. `ptr`/`len` describe JSON already written into
/// linear memory; this copies it, so the host still owns that region.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(ptr: *const u8, len: u32) -> *mut Outcome {
    let request = if len == 0 || ptr.is_null() {
        Vec::new()
    } else {
        unsafe { slice::from_raw_parts(ptr, len as usize) }.to_vec()
    };

    let (text, status) = match flong::run(request) {
        Ok(text) => (text, OK),
        Err(text) => (text, REFUSED),
    };

    let bytes = text.into_bytes().into_boxed_slice();
    let len = bytes.len() as u32;
    let text = Box::into_raw(bytes) as *mut u8 as u32;

    Box::into_raw(Box::new(Outcome { text, len, status }))
}