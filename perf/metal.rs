use anyhow::Result;
use serde_json::{Value, json};
use std::{
    ffi::{c_char, c_void},
    thread,
    time::Duration,
};

type Id = *mut c_void;

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    fn MTLCreateSystemDefaultDevice() -> Id;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn sel_registerName(name: *const c_char) -> Id;
    #[link_name = "objc_msgSend"]
    fn allocated_bytes(device: Id, selector: Id) -> usize;
    fn objc_release(object: Id);
}

// Separate untimed readback so polling cannot inflate the frame measurements.
pub fn sample(render: impl FnOnce() -> Result<Vec<u8>> + Send) -> Result<Value> {
    // SAFETY: the retained MTLDevice stays on this thread and lives until release.
    // currentAllocatedSize takes no explicit arguments and returns NSUInteger.
    let device = unsafe { MTLCreateSystemDefaultDevice() };
    if device.is_null() {
        return Ok(Value::Null);
    }
    let selector = unsafe { sel_registerName(c"currentAllocatedSize".as_ptr()) };
    let read = || unsafe { allocated_bytes(device, selector) };
    let baseline = read();
    let mut peak = baseline;
    let mut samples = 0;
    let frame = thread::scope(|scope| {
        let worker = scope.spawn(render);
        while !worker.is_finished() {
            peak = peak.max(read());
            samples += 1;
            thread::sleep(Duration::from_micros(100));
        }
        worker.join().unwrap()
    });
    unsafe { objc_release(device) };
    frame?;
    if peak == baseline {
        return Ok(Value::Null);
    }
    Ok(json!({"baseline_bytes":baseline,"sampled_peak_bytes":peak,"samples":samples}))
}
