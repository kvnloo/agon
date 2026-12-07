//! Zero-dependency NVIDIA CUDA runtime PTX JIT compute backend (`libnvrtc` + `libcuda`).
//!
//! Dynamically loads `libcuda.so.1` and `libnvrtc.so` at runtime on NVIDIA Linux hosts,
//! compiles [`crate::shaders::AGON_BATCH_CUDA`] directly to PTX without requiring offline `nvcc`,
//! and launches `agon_batch_step` on the active CUDA device.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

#[cfg(target_os = "linux")]
mod linux_cuda {
    use core::ffi::{CStr, c_char, c_int, c_void};
    use core::mem::{size_of, transmute};
    use core::ptr::{null, null_mut};
    use std::ffi::CString;
    use std::time::Instant;

    use crate::shaders::AGON_BATCH_CUDA;
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    const RTLD_LAZY: c_int = 1;
    type CUresult = c_int;
    type CUdevice = c_int;
    type CUcontext = *mut c_void;
    type CUmodule = *mut c_void;
    type CUfunction = *mut c_void;
    type CUdeviceptr = u64;
    type nvrtcProgram = *mut c_void;

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    macro_rules! load_sym {
        ($lib:expr, $name:literal) => {{
            let sym = dlsym($lib, concat!($name, "\0").as_ptr() as *const c_char);
            if sym.is_null() {
                return Err(format!("CUDA/NVRTC symbol `{}` missing", $name));
            }
            transmute(sym)
        }};
    }

    pub struct CudaBackend {
        cuda_lib: *mut c_void,
        nvrtc_lib: *mut c_void,
        ctx: CUcontext,
        module: CUmodule,
        func: CUfunction,
        device_name: String,

        cuCtxDestroy: unsafe extern "C" fn(CUcontext) -> CUresult,
        cuModuleUnload: unsafe extern "C" fn(CUmodule) -> CUresult,
        cuMemAlloc: unsafe extern "C" fn(*mut CUdeviceptr, usize) -> CUresult,
        cuMemFree: unsafe extern "C" fn(CUdeviceptr) -> CUresult,
        cuMemcpyHtoD: unsafe extern "C" fn(CUdeviceptr, *const c_void, usize) -> CUresult,
        cuMemcpyDtoH: unsafe extern "C" fn(*mut c_void, CUdeviceptr, usize) -> CUresult,
        cuLaunchKernel: unsafe extern "C" fn(
            CUfunction,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            *mut c_void,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> CUresult,
        cuCtxSynchronize: unsafe extern "C" fn() -> CUresult,
    }

    unsafe impl Send for CudaBackend {}
    unsafe impl Sync for CudaBackend {}

    impl CudaBackend {
        pub fn try_init() -> Result<Self, String> {
            unsafe {
                let cuda_lib = dlopen(c"libcuda.so.1".as_ptr(), RTLD_LAZY);
                if cuda_lib.is_null() {
                    return Err("libcuda.so.1 not available on host".to_string());
                }
                let nvrtc_candidates = [
                    c"libnvrtc.so".as_ptr(),
                    c"libnvrtc.so.12".as_ptr(),
                    c"libnvrtc.so.11.2".as_ptr(),
                ];
                let mut nvrtc_lib = null_mut();
                for &c in &nvrtc_candidates {
                    let h = dlopen(c, RTLD_LAZY);
                    if !h.is_null() {
                        nvrtc_lib = h;
                        break;
                    }
                }
                if nvrtc_lib.is_null() {
                    dlclose(cuda_lib);
                    return Err("libnvrtc.so not available on host".to_string());
                }

                let cuInit: unsafe extern "C" fn(u32) -> CUresult = load_sym!(cuda_lib, "cuInit");
                let cuDeviceGet: unsafe extern "C" fn(*mut CUdevice, c_int) -> CUresult =
                    load_sym!(cuda_lib, "cuDeviceGet");
                let cuDeviceGetName: unsafe extern "C" fn(*mut c_char, c_int, CUdevice) -> CUresult =
                    load_sym!(cuda_lib, "cuDeviceGetName");
                let cuCtxCreate: unsafe extern "C" fn(*mut CUcontext, u32, CUdevice) -> CUresult =
                    load_sym!(cuda_lib, "cuCtxCreate_v2");
                let cuCtxDestroy: unsafe extern "C" fn(CUcontext) -> CUresult =
                    load_sym!(cuda_lib, "cuCtxDestroy_v2");
                let cuModuleLoadData: unsafe extern "C" fn(*mut CUmodule, *const c_void) -> CUresult =
                    load_sym!(cuda_lib, "cuModuleLoadData");
                let cuModuleUnload: unsafe extern "C" fn(CUmodule) -> CUresult =
                    load_sym!(cuda_lib, "cuModuleUnload");
                let cuModuleGetFunction: unsafe extern "C" fn(
                    *mut CUfunction,
                    CUmodule,
                    *const c_char,
                ) -> CUresult = load_sym!(cuda_lib, "cuModuleGetFunction");

                let nvrtcCreateProgram: unsafe extern "C" fn(
                    *mut nvrtcProgram,
                    *const c_char,
                    *const c_char,
                    c_int,
                    *const *const c_char,
                    *const *const c_char,
                ) -> c_int = load_sym!(nvrtc_lib, "nvrtcCreateProgram");
                let nvrtcCompileProgram: unsafe extern "C" fn(
                    nvrtcProgram,
                    c_int,
                    *const *const c_char,
                ) -> c_int = load_sym!(nvrtc_lib, "nvrtcCompileProgram");
                let nvrtcGetPTXSize: unsafe extern "C" fn(nvrtcProgram, *mut usize) -> c_int =
                    load_sym!(nvrtc_lib, "nvrtcGetPTXSize");
                let nvrtcGetPTX: unsafe extern "C" fn(nvrtcProgram, *mut c_char) -> c_int =
                    load_sym!(nvrtc_lib, "nvrtcGetPTX");
                let nvrtcDestroyProgram: unsafe extern "C" fn(*mut nvrtcProgram) -> c_int =
                    load_sym!(nvrtc_lib, "nvrtcDestroyProgram");

                if cuInit(0) != 0 {
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("cuInit failed".to_string());
                }
                let mut dev: CUdevice = 0;
                if cuDeviceGet(&mut dev, 0) != 0 {
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("cuDeviceGet(0) failed".to_string());
                }
                let mut name_buf = [0 as c_char; 256];
                let _ = cuDeviceGetName(name_buf.as_mut_ptr(), 256, dev);
                let device_name = CStr::from_ptr(name_buf.as_ptr())
                    .to_string_lossy()
                    .into_owned();

                let mut ctx: CUcontext = null_mut();
                if cuCtxCreate(&mut ctx, 0, dev) != 0 {
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("cuCtxCreate_v2 failed".to_string());
                }

                let src_c = CString::new(AGON_BATCH_CUDA).map_err(|_| "CUDA source has NUL")?;
                let mut prog: nvrtcProgram = null_mut();
                if nvrtcCreateProgram(
                    &mut prog,
                    src_c.as_ptr(),
                    c"agon_batch.cu".as_ptr(),
                    0,
                    null(),
                    null(),
                ) != 0
                {
                    cuCtxDestroy(ctx);
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("nvrtcCreateProgram failed".to_string());
                }

                let compile_rc = nvrtcCompileProgram(prog, 0, null());
                if compile_rc != 0 {
                    nvrtcDestroyProgram(&mut prog);
                    cuCtxDestroy(ctx);
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err(format!("nvrtcCompileProgram failed (code={compile_rc})"));
                }

                let mut ptx_size = 0usize;
                let _ = nvrtcGetPTXSize(prog, &mut ptx_size);
                let mut ptx = vec![0u8; ptx_size.max(1)];
                let _ = nvrtcGetPTX(prog, ptx.as_mut_ptr() as *mut c_char);
                nvrtcDestroyProgram(&mut prog);

                let mut module: CUmodule = null_mut();
                if cuModuleLoadData(&mut module, ptx.as_ptr() as *const c_void) != 0 {
                    cuCtxDestroy(ctx);
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("cuModuleLoadData failed".to_string());
                }
                let mut func: CUfunction = null_mut();
                if cuModuleGetFunction(&mut func, module, c"agon_batch_step".as_ptr()) != 0 {
                    cuModuleUnload(module);
                    cuCtxDestroy(ctx);
                    dlclose(nvrtc_lib);
                    dlclose(cuda_lib);
                    return Err("cuModuleGetFunction(agon_batch_step) failed".to_string());
                }

                Ok(Self {
                    cuda_lib,
                    nvrtc_lib,
                    ctx,
                    module,
                    func,
                    device_name,
                    cuCtxDestroy,
                    cuModuleUnload,
                    cuMemAlloc: load_sym!(cuda_lib, "cuMemAlloc_v2"),
                    cuMemFree: load_sym!(cuda_lib, "cuMemFree_v2"),
                    cuMemcpyHtoD: load_sym!(cuda_lib, "cuMemcpyHtoD_v2"),
                    cuMemcpyDtoH: load_sym!(cuda_lib, "cuMemcpyDtoH_v2"),
                    cuLaunchKernel: load_sym!(cuda_lib, "cuLaunchKernel"),
                    cuCtxSynchronize: load_sym!(cuda_lib, "cuCtxSynchronize"),
                })
            }
        }

        pub fn device_name(&self) -> &str {
            &self.device_name
        }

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
            let p_bytes = size_of::<GpuSportParams>();
            let w_bytes = n * size_of::<GpuWorldState>();
            unsafe {
                let mut d_params: CUdeviceptr = 0;
                let mut d_worlds: CUdeviceptr = 0;
                if (self.cuMemAlloc)(&mut d_params, p_bytes) != 0 {
                    return Err("cuMemAlloc(params) failed".to_string());
                }
                if (self.cuMemAlloc)(&mut d_worlds, w_bytes) != 0 {
                    (self.cuMemFree)(d_params);
                    return Err("cuMemAlloc(worlds) failed".to_string());
                }
                let _ = (self.cuMemcpyHtoD)(
                    d_params,
                    params as *const GpuSportParams as *const c_void,
                    p_bytes,
                );
                let _ = (self.cuMemcpyHtoD)(d_worlds, states.as_ptr() as *const c_void, w_bytes);

                let block = 256u32;
                let grid = (n as u32).div_ceil(block);
                let mut arg_p = d_params;
                let mut arg_w = d_worlds;
                let mut args: [*mut c_void; 2] = [
                    (&mut arg_p as *mut CUdeviceptr) as *mut c_void,
                    (&mut arg_w as *mut CUdeviceptr) as *mut c_void,
                ];
                let launch_rc = (self.cuLaunchKernel)(
                    self.func,
                    grid,
                    1,
                    1,
                    block,
                    1,
                    1,
                    0,
                    null_mut(),
                    args.as_mut_ptr(),
                    null_mut(),
                );
                let sync_rc = (self.cuCtxSynchronize)();
                if launch_rc == 0 && sync_rc == 0 {
                    let _ = (self.cuMemcpyDtoH)(states.as_mut_ptr() as *mut c_void, d_worlds, w_bytes);
                }
                (self.cuMemFree)(d_worlds);
                (self.cuMemFree)(d_params);
                if launch_rc != 0 || sync_rc != 0 {
                    return Err(format!(
                        "CUDA kernel launch/sync failed (launch={launch_rc}, sync={sync_rc})"
                    ));
                }
            }
            Ok(GpuDispatchTiming {
                worlds: n as u32,
                steps_per_world: params.steps_per_dispatch,
                wall_seconds: t0.elapsed().as_secs_f64(),
                gpu_kernel_seconds: None,
            })
        }
    }

    impl Drop for CudaBackend {
        fn drop(&mut self) {
            unsafe {
                (self.cuModuleUnload)(self.module);
                (self.cuCtxDestroy)(self.ctx);
                dlclose(self.nvrtc_lib);
                dlclose(self.cuda_lib);
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux_cuda::CudaBackend;

#[cfg(not(target_os = "linux"))]
mod stub_cuda {
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    pub struct CudaBackend;
    impl CudaBackend {
        pub fn try_init() -> Result<Self, String> {
            Err("NVIDIA CUDA runtime backend is only available on Linux hosts with libcuda+libnvrtc".to_string())
        }
        pub fn device_name(&self) -> &str {
            ""
        }
        pub fn step_batch(
            &self,
            _params: &GpuSportParams,
            _states: &mut [GpuWorldState],
        ) -> Result<GpuDispatchTiming, String> {
            Err("CUDA unavailable".to_string())
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub use stub_cuda::CudaBackend;
