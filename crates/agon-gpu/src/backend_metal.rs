//! Zero-dependency Apple Metal compute backend (`Metal.framework` runtime MSL compiler).
//!
//! Compiles [`crate::shaders::AGON_BATCH_MSL`] directly at runtime via
//! `MTLDevice::newLibraryWithSource:options:error:` — requiring **zero** offline `xcrun metal`
//! and **zero** third-party crates. Uses `MTLResourceStorageModeShared` for zero-copy unified
//! memory access on Apple Silicon (M1–M5 Max / A-series) and reads hardware `GPUStartTime` /
//! `GPUEndTime` timestamps from each completed `MTLCommandBuffer`.

#![allow(clippy::missing_safety_doc)]

#[cfg(target_vendor = "apple")]
mod apple_impl {
    use core::ffi::{CStr, c_char, c_void};
    use core::mem::{size_of, transmute};
    use std::ffi::CString;
    use std::ptr::null_mut;
    use std::time::Instant;

    use crate::shaders::AGON_BATCH_MSL;
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    type Id = *mut c_void;
    type Sel = *mut c_void;

    const MTL_RESOURCE_STORAGE_MODE_SHARED: usize = 0;
    const MTL_COMMAND_BUFFER_STATUS_COMPLETED: usize = 4;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct MtlSize {
        width: usize,
        height: usize,
        depth: usize,
    }

    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> Id;
    }

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    struct AutoreleasePool(*mut c_void);
    impl AutoreleasePool {
        #[inline]
        fn push() -> Self {
            Self(unsafe { objc_autoreleasePoolPush() })
        }
    }
    impl Drop for AutoreleasePool {
        #[inline]
        fn drop(&mut self) {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    #[inline]
    unsafe fn sel(name: &CStr) -> Sel {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    #[inline]
    unsafe fn msg_id_0(obj: Id, s: Sel) -> Id {
        let f: unsafe extern "C" fn(Id, Sel) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[inline]
    unsafe fn msg_void_0(obj: Id, s: Sel) {
        let f: unsafe extern "C" fn(Id, Sel) = unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) };
    }

    #[inline]
    unsafe fn msg_usize_0(obj: Id, s: Sel) -> usize {
        let f: unsafe extern "C" fn(Id, Sel) -> usize =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[inline]
    unsafe fn msg_f64_0(obj: Id, s: Sel) -> f64 {
        let f: unsafe extern "C" fn(Id, Sel) -> f64 =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[inline]
    unsafe fn msg_cstr_0(obj: Id, s: Sel) -> *const c_char {
        let f: unsafe extern "C" fn(Id, Sel) -> *const c_char =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[inline]
    unsafe fn msg_id_cstr(obj: Id, s: Sel, cstr: *const c_char) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, cstr) }
    }

    #[inline]
    unsafe fn msg_id_id(obj: Id, s: Sel, a: Id) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a) }
    }

    #[inline]
    unsafe fn msg_id_id_err(obj: Id, s: Sel, a: Id, err: *mut Id) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, Id, *mut Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a, err) }
    }

    #[inline]
    unsafe fn msg_id_id_id_err(obj: Id, s: Sel, a: Id, b: Id, err: *mut Id) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, Id, Id, *mut Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a, b, err) }
    }

    #[inline]
    unsafe fn msg_id_usize_usize(obj: Id, s: Sel, a: usize, b: usize) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, usize, usize) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a, b) }
    }

    #[inline]
    unsafe fn msg_void_id(obj: Id, s: Sel, a: Id) {
        let f: unsafe extern "C" fn(Id, Sel, Id) = unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a) };
    }

    #[inline]
    unsafe fn msg_void_ptr_usize_usize(obj: Id, s: Sel, p: *const c_void, len: usize, idx: usize) {
        let f: unsafe extern "C" fn(Id, Sel, *const c_void, usize, usize) =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, p, len, idx) };
    }

    #[inline]
    unsafe fn msg_void_id_usize_usize(obj: Id, s: Sel, buf: Id, off: usize, idx: usize) {
        let f: unsafe extern "C" fn(Id, Sel, Id, usize, usize) =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, buf, off, idx) };
    }

    #[inline]
    unsafe fn msg_void_size_size(obj: Id, s: Sel, grid: MtlSize, tg: MtlSize) {
        let f: unsafe extern "C" fn(Id, Sel, MtlSize, MtlSize) =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, grid, tg) };
    }

    #[inline]
    unsafe fn release(obj: Id) {
        if !obj.is_null() {
            unsafe { msg_void_0(obj, sel(c"release")) };
        }
    }

    unsafe fn nsstring_to_string(ns: Id) -> String {
        if ns.is_null() {
            return String::new();
        }
        let ptr = unsafe { msg_cstr_0(ns, sel(c"UTF8String")) };
        if ptr.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }

    unsafe fn error_to_string(err: Id) -> String {
        if err.is_null() {
            return "unknown Metal error".to_string();
        }
        let desc = unsafe { msg_id_0(err, sel(c"localizedDescription")) };
        unsafe { nsstring_to_string(desc) }
    }

    /// Compiled Apple Metal compute runtime holding device, queue, and pipeline state.
    pub struct MetalBackend {
        device: Id,
        queue: Id,
        pipeline: Id,
        device_name: String,
        max_threads_per_tg: usize,
        simd_width: usize,
    }

    // SAFETY: Apple documents MTLDevice, MTLCommandQueue, and MTLComputePipelineState as thread-safe.
    unsafe impl Send for MetalBackend {}
    unsafe impl Sync for MetalBackend {}

    impl MetalBackend {
        pub fn try_init() -> Result<Self, String> {
            let _pool = AutoreleasePool::push();
            unsafe {
                let device = MTLCreateSystemDefaultDevice();
                if device.is_null() {
                    return Err("MTLCreateSystemDefaultDevice returned null".to_string());
                }

                let name_ns = msg_id_0(device, sel(c"name"));
                let device_name = nsstring_to_string(name_ns);

                let queue = msg_id_0(device, sel(c"newCommandQueue"));
                if queue.is_null() {
                    release(device);
                    return Err("Metal newCommandQueue failed".to_string());
                }

                let nsstring_cls = objc_getClass(c"NSString".as_ptr());
                let src_c = CString::new(AGON_BATCH_MSL).map_err(|_| "MSL contains NUL")?;
                let ns_src = msg_id_cstr(
                    nsstring_cls,
                    sel(c"stringWithUTF8String:"),
                    src_c.as_ptr(),
                );
                if ns_src.is_null() {
                    release(queue);
                    release(device);
                    return Err("NSString creation failed for MSL source".to_string());
                }

                // Disable fastMathEnabled to preserve strict IEEE-754 finite/passivity behavior.
                let opts_cls = objc_getClass(c"MTLCompileOptions".as_ptr());
                let opts = msg_id_0(opts_cls, sel(c"new"));
                if !opts.is_null() {
                    let set_bool: unsafe extern "C" fn(Id, Sel, i8) =
                        transmute(objc_msgSend as *const ());
                    set_bool(opts, sel(c"setFastMathEnabled:"), 0);
                }

                let mut err: Id = null_mut();
                let lib = msg_id_id_id_err(
                    device,
                    sel(c"newLibraryWithSource:options:error:"),
                    ns_src,
                    opts,
                    &mut err,
                );
                release(opts);
                if lib.is_null() {
                    let msg = error_to_string(err);
                    release(queue);
                    release(device);
                    return Err(format!("Metal runtime MSL compile failed: {msg}"));
                }

                let fn_name = msg_id_cstr(
                    nsstring_cls,
                    sel(c"stringWithUTF8String:"),
                    c"agon_batch_step".as_ptr(),
                );
                let kfn = msg_id_id(lib, sel(c"newFunctionWithName:"), fn_name);
                release(lib);
                if kfn.is_null() {
                    release(queue);
                    release(device);
                    return Err("Metal kernel function `agon_batch_step` not found".to_string());
                }

                err = null_mut();
                let pipeline = msg_id_id_err(
                    device,
                    sel(c"newComputePipelineStateWithFunction:error:"),
                    kfn,
                    &mut err,
                );
                release(kfn);
                if pipeline.is_null() {
                    let msg = error_to_string(err);
                    release(queue);
                    release(device);
                    return Err(format!("Metal compute pipeline creation failed: {msg}"));
                }

                let max_threads_per_tg =
                    msg_usize_0(pipeline, sel(c"maxTotalThreadsPerThreadgroup")).max(32);
                let simd_width = msg_usize_0(pipeline, sel(c"threadExecutionWidth")).max(1);

                Ok(Self {
                    device,
                    queue,
                    pipeline,
                    device_name,
                    max_threads_per_tg,
                    simd_width,
                })
            }
        }

        pub fn device_name(&self) -> &str {
            &self.device_name
        }

        pub fn max_threads_per_threadgroup(&self) -> usize {
            self.max_threads_per_tg
        }

        pub fn simd_width(&self) -> usize {
            self.simd_width
        }

        /// Allocate a zero-copy unified-memory `MTLBuffer` holding `world_count` worlds.
        pub fn alloc_shared_buffer(&self, world_count: usize) -> Result<MetalSharedBuffer, String> {
            let n = world_count.max(1);
            let byte_len = n
                .checked_mul(size_of::<GpuWorldState>())
                .ok_or_else(|| "buffer byte size overflow".to_string())?;
            let _pool = AutoreleasePool::push();
            unsafe {
                let buf = msg_id_usize_usize(
                    self.device,
                    sel(c"newBufferWithLength:options:"),
                    byte_len,
                    MTL_RESOURCE_STORAGE_MODE_SHARED,
                );
                if buf.is_null() {
                    return Err(format!("Metal newBufferWithLength({byte_len}) returned null"));
                }
                let ptr = msg_id_0(buf, sel(c"contents")) as *mut GpuWorldState;
                if ptr.is_null() {
                    release(buf);
                    return Err("Metal shared buffer contents() returned null".to_string());
                }
                // Zero-initialize so padding/fields are always well-defined.
                core::ptr::write_bytes(ptr, 0, n);
                Ok(MetalSharedBuffer { buf, ptr, len: n })
            }
        }

        /// Dispatch `agon_batch_step` in-place on a GPU-resident `MetalSharedBuffer`.
        pub fn dispatch_buffer(
            &self,
            params: &GpuSportParams,
            buffer: &mut MetalSharedBuffer,
        ) -> Result<GpuDispatchTiming, String> {
            let n = (params.world_count as usize).min(buffer.len);
            if n == 0 || params.steps_per_dispatch == 0 {
                return Ok(GpuDispatchTiming::default());
            }

            let t0 = Instant::now();
            let _pool = AutoreleasePool::push();
            unsafe {
                let cmd = msg_id_0(self.queue, sel(c"commandBuffer"));
                if cmd.is_null() {
                    return Err("Metal commandBuffer returned null".to_string());
                }
                let enc = msg_id_0(cmd, sel(c"computeCommandEncoder"));
                if enc.is_null() {
                    return Err("Metal computeCommandEncoder returned null".to_string());
                }

                msg_void_id(enc, sel(c"setComputePipelineState:"), self.pipeline);
                msg_void_ptr_usize_usize(
                    enc,
                    sel(c"setBytes:length:atIndex:"),
                    (params as *const GpuSportParams) as *const c_void,
                    size_of::<GpuSportParams>(),
                    0,
                );
                msg_void_id_usize_usize(enc, sel(c"setBuffer:offset:atIndex:"), buffer.buf, 0, 1);

                let tg_w = 256usize.min(self.max_threads_per_tg).min(n).max(1);
                msg_void_size_size(
                    enc,
                    sel(c"dispatchThreads:threadsPerThreadgroup:"),
                    MtlSize {
                        width: n,
                        height: 1,
                        depth: 1,
                    },
                    MtlSize {
                        width: tg_w,
                        height: 1,
                        depth: 1,
                    },
                );

                msg_void_0(enc, sel(c"endEncoding"));
                msg_void_0(cmd, sel(c"commit"));
                msg_void_0(cmd, sel(c"waitUntilCompleted"));

                let status = msg_usize_0(cmd, sel(c"status"));
                if status != MTL_COMMAND_BUFFER_STATUS_COMPLETED {
                    let err = msg_id_0(cmd, sel(c"error"));
                    return Err(format!(
                        "Metal command buffer failed (status={status}): {}",
                        error_to_string(err)
                    ));
                }

                let gpu_start = msg_f64_0(cmd, sel(c"GPUStartTime"));
                let gpu_end = msg_f64_0(cmd, sel(c"GPUEndTime"));
                let gpu_kernel_seconds =
                    if gpu_start > 0.0 && gpu_end > gpu_start && (gpu_end - gpu_start).is_finite() {
                        Some(gpu_end - gpu_start)
                    } else {
                        None
                    };

                Ok(GpuDispatchTiming {
                    worlds: n as u32,
                    steps_per_world: params.steps_per_dispatch,
                    wall_seconds: t0.elapsed().as_secs_f64(),
                    gpu_kernel_seconds,
                })
            }
        }

        /// Convenience one-shot batch dispatch copying `states` in and out of a shared buffer.
        pub fn step_batch(
            &self,
            params: &GpuSportParams,
            states: &mut [GpuWorldState],
        ) -> Result<GpuDispatchTiming, String> {
            let n = (params.world_count as usize).min(states.len());
            if n == 0 || params.steps_per_dispatch == 0 {
                return Ok(GpuDispatchTiming::default());
            }
            let t0 = Instant::now();
            let mut buf = self.alloc_shared_buffer(n)?;
            buf.as_mut_slice()[..n].copy_from_slice(&states[..n]);
            let mut timing = self.dispatch_buffer(params, &mut buf)?;
            states[..n].copy_from_slice(&buf.as_slice()[..n]);
            timing.wall_seconds = t0.elapsed().as_secs_f64();
            Ok(timing)
        }
    }

    impl Drop for MetalBackend {
        fn drop(&mut self) {
            unsafe {
                release(self.pipeline);
                release(self.queue);
                release(self.device);
            }
        }
    }

    /// Persistent unified-memory (`MTLResourceStorageModeShared`) buffer on Apple Silicon.
    pub struct MetalSharedBuffer {
        buf: Id,
        ptr: *mut GpuWorldState,
        len: usize,
    }

    // SAFETY: Exclusively mutated through `&mut MetalSharedBuffer` after GPU `waitUntilCompleted`.
    unsafe impl Send for MetalSharedBuffer {}

    impl MetalSharedBuffer {
        #[inline]
        pub fn len(&self) -> usize {
            self.len
        }

        #[inline]
        pub fn is_empty(&self) -> bool {
            self.len == 0
        }

        #[inline]
        pub fn as_slice(&self) -> &[GpuWorldState] {
            unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
        }

        #[inline]
        pub fn as_mut_slice(&mut self) -> &mut [GpuWorldState] {
            unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
        }
    }

    impl Drop for MetalSharedBuffer {
        fn drop(&mut self) {
            unsafe { release(self.buf) };
        }
    }
}

#[cfg(target_vendor = "apple")]
pub use apple_impl::{MetalBackend, MetalSharedBuffer};

#[cfg(not(target_vendor = "apple"))]
#[allow(dead_code)]
mod stub_impl {
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    pub struct MetalBackend;
    pub struct MetalSharedBuffer;

    impl MetalBackend {
        pub fn try_init() -> Result<Self, String> {
            Err("Apple Metal backend is only available on macOS/iOS hosts".to_string())
        }
        pub fn device_name(&self) -> &str {
            ""
        }
        pub fn max_threads_per_threadgroup(&self) -> usize {
            0
        }
        pub fn simd_width(&self) -> usize {
            0
        }
        pub fn alloc_shared_buffer(&self, _world_count: usize) -> Result<MetalSharedBuffer, String> {
            Err("Metal unavailable".to_string())
        }
        pub fn dispatch_buffer(
            &self,
            _params: &GpuSportParams,
            _buffer: &mut MetalSharedBuffer,
        ) -> Result<GpuDispatchTiming, String> {
            Err("Metal unavailable".to_string())
        }
        pub fn step_batch(
            &self,
            _params: &GpuSportParams,
            _states: &mut [GpuWorldState],
        ) -> Result<GpuDispatchTiming, String> {
            Err("Metal unavailable".to_string())
        }
    }

    impl MetalSharedBuffer {
        pub fn len(&self) -> usize {
            0
        }
        pub fn is_empty(&self) -> bool {
            true
        }
        pub fn as_slice(&self) -> &[GpuWorldState] {
            &[]
        }
        pub fn as_mut_slice(&mut self) -> &mut [GpuWorldState] {
            &mut []
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
pub use stub_impl::{MetalBackend, MetalSharedBuffer};
