use std::any::Any;
use std::ptr::slice_from_raw_parts_mut;
use std::slice;
use std::thread;

#[cfg(not(panic = "unwind"))]
compile_error!("a panic must unwind to become an outcome");

const STACK: usize = 8 << 20;

const ANSWERED: i32 = 0;
const REFUSED: i32 = 1;
const FAILED: i32 = 2;

fn reason(panic: &(dyn Any + Send)) -> &str {
    match panic.downcast_ref::<String>() {
        Some(text) => text,
        None => panic.downcast_ref::<&str>().unwrap_or(&"no reason"),
    }
}

#[repr(C)]
struct Outcome {
    text: *mut u8,
    length: usize,
    status: i32,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn flong_run(request: *const u8, length: usize) -> Outcome {
    let request = match length {
        0 => Vec::new(),
        _ => unsafe { slice::from_raw_parts(request, length) }.to_vec(),
    };
    let ran = thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| flong::run(request))
        .map(|running| running.join());
    let (status, text) = match ran {
        Ok(Ok(Ok(answer))) => (ANSWERED, answer),
        Ok(Ok(Err(refusal))) => (REFUSED, refusal),
        Ok(Err(panic)) => (FAILED, format!("panicked: {}", reason(&*panic))),
        Err(error) => (FAILED, format!("starting a thread: {error}")),
    };
    let text = Box::leak(text.into_bytes().into_boxed_slice());
    Outcome {
        text: text.as_mut_ptr(),
        length: text.len(),
        status,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn flong_free(outcome: Outcome) {
    drop(unsafe { Box::from_raw(slice_from_raw_parts_mut(outcome.text, outcome.length)) });
}
