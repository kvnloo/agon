//! Zero-dependency Vulkan 1.0 SPIR-V compute backend (`dlopen("libvulkan.so.1" | "libMoltenVK.dylib")`).
//!
//! Dynamically loads the Vulkan loader at runtime (requiring zero link-time SDK dependencies)
//! and dispatches the pre-compiled [`crate::shaders::AGON_BATCH_SPIRV_BYTES`] compute shader
//! (`local_size_x = 128`) on any Vulkan 1.0+ GPU (Linux/Android/Windows/MoltenVK/Lavapipe).

#![allow(non_camel_case_types, non_snake_case, dead_code)]

#[cfg(unix)]
mod unix_vulkan {
    use core::ffi::{CStr, c_char, c_void};
    use core::mem::{size_of, transmute};
    use core::ptr::{null, null_mut};
    use std::time::Instant;

    use crate::shaders::spirv_words;
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    const RTLD_LAZY: i32 = 1;
    const VK_SUCCESS: i32 = 0;

    const VK_STRUCTURE_TYPE_APPLICATION_INFO: u32 = 0;
    const VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO: u32 = 1;
    const VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO: u32 = 2;
    const VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO: u32 = 3;
    const VK_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
    const VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO: u32 = 5;
    const VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO: u32 = 12;
    const VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO: u32 = 16;
    const VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO: u32 = 18;
    const VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO: u32 = 29;
    const VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO: u32 = 30;
    const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
    const VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO: u32 = 33;
    const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO: u32 = 34;
    const VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET: u32 = 35;
    const VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO: u32 = 39;
    const VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
    const VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;

    const VK_QUEUE_COMPUTE_BIT: u32 = 0x0000_0002;
    const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;
    const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER: u32 = 7;
    const VK_BUFFER_USAGE_STORAGE_BUFFER_BIT: u32 = 0x0000_0020;
    const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
    const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x0000_0002;
    const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 0x0000_0004;
    const VK_PIPELINE_BIND_POINT_COMPUTE: u32 = 1;
    const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
    const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT: u32 = 0x0000_0001;
    const VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT: u32 = 0x0000_0002;

    type VkInstance = *mut c_void;
    type VkPhysicalDevice = *mut c_void;
    type VkDevice = *mut c_void;
    type VkQueue = *mut c_void;
    type VkCommandBuffer = *mut c_void;
    type VkBuffer = u64;
    type VkDeviceMemory = u64;
    type VkShaderModule = u64;
    type VkDescriptorSetLayout = u64;
    type VkPipelineLayout = u64;
    type VkPipeline = u64;
    type VkDescriptorPool = u64;
    type VkDescriptorSet = u64;
    type VkCommandPool = u64;
    type VkDeviceSize = u64;

    #[cfg(target_os = "linux")]
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    #[cfg(not(target_os = "linux"))]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct VkApplicationInfo {
        sType: u32,
        pNext: *const c_void,
        pApplicationName: *const c_char,
        applicationVersion: u32,
        pEngineName: *const c_char,
        engineVersion: u32,
        apiVersion: u32,
    }

    #[repr(C)]
    struct VkInstanceCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        pApplicationInfo: *const VkApplicationInfo,
        enabledLayerCount: u32,
        ppEnabledLayerNames: *const *const c_char,
        enabledExtensionCount: u32,
        ppEnabledExtensionNames: *const *const c_char,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct VkExtent3D {
        width: u32,
        height: u32,
        depth: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct VkQueueFamilyProperties {
        queueFlags: u32,
        queueCount: u32,
        timestampValidBits: u32,
        minImageTransferGranularity: VkExtent3D,
    }

    #[repr(C)]
    struct VkDeviceQueueCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        queueFamilyIndex: u32,
        queueCount: u32,
        pQueuePriorities: *const f32,
    }

    #[repr(C)]
    struct VkDeviceCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        queueCreateInfoCount: u32,
        pQueueCreateInfos: *const VkDeviceQueueCreateInfo,
        enabledLayerCount: u32,
        ppEnabledLayerNames: *const *const c_char,
        enabledExtensionCount: u32,
        ppEnabledExtensionNames: *const *const c_char,
        pEnabledFeatures: *const c_void,
    }

    #[repr(C)]
    struct VkPhysicalDevicePropertiesHead {
        apiVersion: u32,
        driverVersion: u32,
        vendorID: u32,
        deviceID: u32,
        deviceType: u32,
        deviceName: [c_char; 256],
        _rest: [u8; 768],
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct VkMemoryType {
        propertyFlags: u32,
        heapIndex: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct VkMemoryHeap {
        size: VkDeviceSize,
        flags: u32,
        _pad: u32,
    }

    #[repr(C)]
    struct VkPhysicalDeviceMemoryProperties {
        memoryTypeCount: u32,
        memoryTypes: [VkMemoryType; 32],
        memoryHeapCount: u32,
        memoryHeaps: [VkMemoryHeap; 16],
    }

    #[repr(C)]
    struct VkShaderModuleCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        codeSize: usize,
        pCode: *const u32,
    }

    #[repr(C)]
    struct VkDescriptorSetLayoutBinding {
        binding: u32,
        descriptorType: u32,
        descriptorCount: u32,
        stageFlags: u32,
        pImmutableSamplers: *const u64,
    }

    #[repr(C)]
    struct VkDescriptorSetLayoutCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        bindingCount: u32,
        pBindings: *const VkDescriptorSetLayoutBinding,
    }

    #[repr(C)]
    struct VkPipelineLayoutCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        setLayoutCount: u32,
        pSetLayouts: *const VkDescriptorSetLayout,
        pushConstantRangeCount: u32,
        pPushConstantRanges: *const c_void,
    }

    #[repr(C)]
    struct VkPipelineShaderStageCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        stage: u32,
        module: VkShaderModule,
        pName: *const c_char,
        pSpecializationInfo: *const c_void,
    }

    #[repr(C)]
    struct VkComputePipelineCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        stage: VkPipelineShaderStageCreateInfo,
        layout: VkPipelineLayout,
        basePipelineHandle: VkPipeline,
        basePipelineIndex: i32,
    }

    #[repr(C)]
    struct VkBufferCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        size: VkDeviceSize,
        usage: u32,
        sharingMode: u32,
        queueFamilyIndexCount: u32,
        pQueueFamilyIndices: *const u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct VkMemoryRequirements {
        size: VkDeviceSize,
        alignment: VkDeviceSize,
        memoryTypeBits: u32,
    }

    #[repr(C)]
    struct VkMemoryAllocateInfo {
        sType: u32,
        pNext: *const c_void,
        allocationSize: VkDeviceSize,
        memoryTypeIndex: u32,
    }

    #[repr(C)]
    struct VkDescriptorPoolSize {
        ty: u32,
        descriptorCount: u32,
    }

    #[repr(C)]
    struct VkDescriptorPoolCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        maxSets: u32,
        poolSizeCount: u32,
        pPoolSizes: *const VkDescriptorPoolSize,
    }

    #[repr(C)]
    struct VkDescriptorSetAllocateInfo {
        sType: u32,
        pNext: *const c_void,
        descriptorPool: VkDescriptorPool,
        descriptorSetCount: u32,
        pSetLayouts: *const VkDescriptorSetLayout,
    }

    #[repr(C)]
    struct VkDescriptorBufferInfo {
        buffer: VkBuffer,
        offset: VkDeviceSize,
        range: VkDeviceSize,
    }

    #[repr(C)]
    struct VkWriteDescriptorSet {
        sType: u32,
        pNext: *const c_void,
        dstSet: VkDescriptorSet,
        dstBinding: u32,
        dstArrayElement: u32,
        descriptorCount: u32,
        descriptorType: u32,
        pImageInfo: *const c_void,
        pBufferInfo: *const VkDescriptorBufferInfo,
        pTexelBufferView: *const u64,
    }

    #[repr(C)]
    struct VkCommandPoolCreateInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        queueFamilyIndex: u32,
    }

    #[repr(C)]
    struct VkCommandBufferAllocateInfo {
        sType: u32,
        pNext: *const c_void,
        commandPool: VkCommandPool,
        level: u32,
        commandBufferCount: u32,
    }

    #[repr(C)]
    struct VkCommandBufferBeginInfo {
        sType: u32,
        pNext: *const c_void,
        flags: u32,
        pInheritanceInfo: *const c_void,
    }

    #[repr(C)]
    struct VkSubmitInfo {
        sType: u32,
        pNext: *const c_void,
        waitSemaphoreCount: u32,
        pWaitSemaphores: *const u64,
        pWaitDstStageMask: *const u32,
        commandBufferCount: u32,
        pCommandBuffers: *const VkCommandBuffer,
        signalSemaphoreCount: u32,
        pSignalSemaphores: *const u64,
    }

    macro_rules! load_vk {
        ($lib:expr, $name:literal, $ty:ty) => {{
            let sym = dlsym($lib, concat!($name, "\0").as_ptr() as *const c_char);
            if sym.is_null() {
                return Err(format!("Vulkan symbol `{}` missing", $name));
            }
            transmute::<*mut c_void, $ty>(sym)
        }};
    }

    /// Dynamically loaded Vulkan 1.0 SPIR-V compute backend.
    pub struct VulkanBackend {
        lib: *mut c_void,
        instance: VkInstance,
        device: VkDevice,
        queue: VkQueue,
        mem_props: VkPhysicalDeviceMemoryProperties,
        shader_module: VkShaderModule,
        desc_set_layout: VkDescriptorSetLayout,
        pipeline_layout: VkPipelineLayout,
        pipeline: VkPipeline,
        cmd_pool: VkCommandPool,
        device_name: String,

        vkDestroyInstance: unsafe extern "C" fn(VkInstance, *const c_void),
        vkDestroyDevice: unsafe extern "C" fn(VkDevice, *const c_void),
        vkDestroyShaderModule: unsafe extern "C" fn(VkDevice, VkShaderModule, *const c_void),
        vkDestroyDescriptorSetLayout:
            unsafe extern "C" fn(VkDevice, VkDescriptorSetLayout, *const c_void),
        vkDestroyPipelineLayout: unsafe extern "C" fn(VkDevice, VkPipelineLayout, *const c_void),
        vkDestroyPipeline: unsafe extern "C" fn(VkDevice, VkPipeline, *const c_void),
        vkDestroyCommandPool: unsafe extern "C" fn(VkDevice, VkCommandPool, *const c_void),
        vkCreateBuffer: unsafe extern "C" fn(
            VkDevice,
            *const VkBufferCreateInfo,
            *const c_void,
            *mut VkBuffer,
        ) -> i32,
        vkDestroyBuffer: unsafe extern "C" fn(VkDevice, VkBuffer, *const c_void),
        vkGetBufferMemoryRequirements:
            unsafe extern "C" fn(VkDevice, VkBuffer, *mut VkMemoryRequirements),
        vkAllocateMemory: unsafe extern "C" fn(
            VkDevice,
            *const VkMemoryAllocateInfo,
            *const c_void,
            *mut VkDeviceMemory,
        ) -> i32,
        vkFreeMemory: unsafe extern "C" fn(VkDevice, VkDeviceMemory, *const c_void),
        vkBindBufferMemory:
            unsafe extern "C" fn(VkDevice, VkBuffer, VkDeviceMemory, VkDeviceSize) -> i32,
        vkMapMemory: unsafe extern "C" fn(
            VkDevice,
            VkDeviceMemory,
            VkDeviceSize,
            VkDeviceSize,
            u32,
            *mut *mut c_void,
        ) -> i32,
        vkUnmapMemory: unsafe extern "C" fn(VkDevice, VkDeviceMemory),
        vkCreateDescriptorPool: unsafe extern "C" fn(
            VkDevice,
            *const VkDescriptorPoolCreateInfo,
            *const c_void,
            *mut VkDescriptorPool,
        ) -> i32,
        vkDestroyDescriptorPool: unsafe extern "C" fn(VkDevice, VkDescriptorPool, *const c_void),
        vkAllocateDescriptorSets: unsafe extern "C" fn(
            VkDevice,
            *const VkDescriptorSetAllocateInfo,
            *mut VkDescriptorSet,
        ) -> i32,
        vkUpdateDescriptorSets: unsafe extern "C" fn(
            VkDevice,
            u32,
            *const VkWriteDescriptorSet,
            u32,
            *const c_void,
        ),
        vkAllocateCommandBuffers: unsafe extern "C" fn(
            VkDevice,
            *const VkCommandBufferAllocateInfo,
            *mut VkCommandBuffer,
        ) -> i32,
        vkFreeCommandBuffers:
            unsafe extern "C" fn(VkDevice, VkCommandPool, u32, *const VkCommandBuffer),
        vkBeginCommandBuffer:
            unsafe extern "C" fn(VkCommandBuffer, *const VkCommandBufferBeginInfo) -> i32,
        vkEndCommandBuffer: unsafe extern "C" fn(VkCommandBuffer) -> i32,
        vkCmdBindPipeline: unsafe extern "C" fn(VkCommandBuffer, u32, VkPipeline),
        vkCmdBindDescriptorSets: unsafe extern "C" fn(
            VkCommandBuffer,
            u32,
            VkPipelineLayout,
            u32,
            u32,
            *const VkDescriptorSet,
            u32,
            *const u32,
        ),
        vkCmdDispatch: unsafe extern "C" fn(VkCommandBuffer, u32, u32, u32),
        vkQueueSubmit: unsafe extern "C" fn(VkQueue, u32, *const VkSubmitInfo, u64) -> i32,
        vkQueueWaitIdle: unsafe extern "C" fn(VkQueue) -> i32,
    }

    // SAFETY: Vulkan device + immutable pipeline objects; queue submission is guarded by `&self` single-dispatch waitIdle.
    unsafe impl Send for VulkanBackend {}
    unsafe impl Sync for VulkanBackend {}

    impl VulkanBackend {
        pub fn try_init() -> Result<Self, String> {
            let candidates = [
                c"libvulkan.so.1".as_ptr(),
                c"libvulkan.so".as_ptr(),
                c"libvulkan.1.dylib".as_ptr(),
                c"libMoltenVK.dylib".as_ptr(),
            ];
            let mut lib = null_mut();
            for &name in &candidates {
                let h = unsafe { dlopen(name, RTLD_LAZY) };
                if !h.is_null() {
                    lib = h;
                    break;
                }
            }
            if lib.is_null() {
                return Err("Vulkan loader library not found on host".to_string());
            }

            unsafe {
                let vkCreateInstance: unsafe extern "C" fn(
                    *const VkInstanceCreateInfo,
                    *const c_void,
                    *mut VkInstance,
                ) -> i32 = load_vk!(lib, "vkCreateInstance", _);
                let vkDestroyInstance: unsafe extern "C" fn(VkInstance, *const c_void) =
                    load_vk!(lib, "vkDestroyInstance", _);
                let vkEnumeratePhysicalDevices: unsafe extern "C" fn(
                    VkInstance,
                    *mut u32,
                    *mut VkPhysicalDevice,
                ) -> i32 = load_vk!(lib, "vkEnumeratePhysicalDevices", _);
                let vkGetPhysicalDeviceProperties: unsafe extern "C" fn(
                    VkPhysicalDevice,
                    *mut VkPhysicalDevicePropertiesHead,
                ) = load_vk!(lib, "vkGetPhysicalDeviceProperties", _);
                let vkGetPhysicalDeviceQueueFamilyProperties: unsafe extern "C" fn(
                    VkPhysicalDevice,
                    *mut u32,
                    *mut VkQueueFamilyProperties,
                ) = load_vk!(lib, "vkGetPhysicalDeviceQueueFamilyProperties", _);
                let vkGetPhysicalDeviceMemoryProperties: unsafe extern "C" fn(
                    VkPhysicalDevice,
                    *mut VkPhysicalDeviceMemoryProperties,
                ) = load_vk!(lib, "vkGetPhysicalDeviceMemoryProperties", _);
                let vkCreateDevice: unsafe extern "C" fn(
                    VkPhysicalDevice,
                    *const VkDeviceCreateInfo,
                    *const c_void,
                    *mut VkDevice,
                ) -> i32 = load_vk!(lib, "vkCreateDevice", _);
                let vkDestroyDevice: unsafe extern "C" fn(VkDevice, *const c_void) =
                    load_vk!(lib, "vkDestroyDevice", _);
                let vkGetDeviceQueue: unsafe extern "C" fn(VkDevice, u32, u32, *mut VkQueue) =
                    load_vk!(lib, "vkGetDeviceQueue", _);
                let vkCreateShaderModule: unsafe extern "C" fn(
                    VkDevice,
                    *const VkShaderModuleCreateInfo,
                    *const c_void,
                    *mut VkShaderModule,
                ) -> i32 = load_vk!(lib, "vkCreateShaderModule", _);
                let vkDestroyShaderModule: unsafe extern "C" fn(
                    VkDevice,
                    VkShaderModule,
                    *const c_void,
                ) = load_vk!(lib, "vkDestroyShaderModule", _);
                let vkCreateDescriptorSetLayout: unsafe extern "C" fn(
                    VkDevice,
                    *const VkDescriptorSetLayoutCreateInfo,
                    *const c_void,
                    *mut VkDescriptorSetLayout,
                ) -> i32 = load_vk!(lib, "vkCreateDescriptorSetLayout", _);
                let vkDestroyDescriptorSetLayout: unsafe extern "C" fn(
                    VkDevice,
                    VkDescriptorSetLayout,
                    *const c_void,
                ) = load_vk!(lib, "vkDestroyDescriptorSetLayout", _);
                let vkCreatePipelineLayout: unsafe extern "C" fn(
                    VkDevice,
                    *const VkPipelineLayoutCreateInfo,
                    *const c_void,
                    *mut VkPipelineLayout,
                ) -> i32 = load_vk!(lib, "vkCreatePipelineLayout", _);
                let vkDestroyPipelineLayout: unsafe extern "C" fn(
                    VkDevice,
                    VkPipelineLayout,
                    *const c_void,
                ) = load_vk!(lib, "vkDestroyPipelineLayout", _);
                let vkCreateComputePipelines: unsafe extern "C" fn(
                    VkDevice,
                    u64,
                    u32,
                    *const VkComputePipelineCreateInfo,
                    *const c_void,
                    *mut VkPipeline,
                ) -> i32 = load_vk!(lib, "vkCreateComputePipelines", _);
                let vkDestroyPipeline: unsafe extern "C" fn(VkDevice, VkPipeline, *const c_void) =
                    load_vk!(lib, "vkDestroyPipeline", _);
                let vkCreateCommandPool: unsafe extern "C" fn(
                    VkDevice,
                    *const VkCommandPoolCreateInfo,
                    *const c_void,
                    *mut VkCommandPool,
                ) -> i32 = load_vk!(lib, "vkCreateCommandPool", _);
                let vkDestroyCommandPool: unsafe extern "C" fn(
                    VkDevice,
                    VkCommandPool,
                    *const c_void,
                ) = load_vk!(lib, "vkDestroyCommandPool", _);

                let app_info = VkApplicationInfo {
                    sType: VK_STRUCTURE_TYPE_APPLICATION_INFO,
                    pNext: null(),
                    pApplicationName: c"agon-gpu".as_ptr(),
                    applicationVersion: 1,
                    pEngineName: c"agon".as_ptr(),
                    engineVersion: 1,
                    apiVersion: 1 << 22, // Vulkan 1.0
                };
                let inst_ci = VkInstanceCreateInfo {
                    sType: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    pApplicationInfo: &app_info,
                    enabledLayerCount: 0,
                    ppEnabledLayerNames: null(),
                    enabledExtensionCount: 0,
                    ppEnabledExtensionNames: null(),
                };
                let mut instance: VkInstance = null_mut();
                if vkCreateInstance(&inst_ci, null(), &mut instance) != VK_SUCCESS {
                    dlclose(lib);
                    return Err("vkCreateInstance failed".to_string());
                }

                let mut dev_count = 0u32;
                let _ = vkEnumeratePhysicalDevices(instance, &mut dev_count, null_mut());
                if dev_count == 0 {
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("No Vulkan physical devices found".to_string());
                }
                let mut devs = vec![null_mut(); dev_count as usize];
                if vkEnumeratePhysicalDevices(instance, &mut dev_count, devs.as_mut_ptr())
                    != VK_SUCCESS
                {
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkEnumeratePhysicalDevices failed".to_string());
                }

                // Prefer discrete/integrated hardware GPUs over CPU/llvmpipe if multiple exist.
                let mut chosen_dev = null_mut();
                let mut chosen_qf = 0u32;
                let mut chosen_name = String::new();
                let mut best_score = 0u32;
                for &pd in &devs {
                    let mut props: VkPhysicalDevicePropertiesHead = core::mem::zeroed();
                    vkGetPhysicalDeviceProperties(pd, &mut props);
                    let mut qf_count = 0u32;
                    vkGetPhysicalDeviceQueueFamilyProperties(pd, &mut qf_count, null_mut());
                    let mut qfs = vec![VkQueueFamilyProperties::default(); qf_count as usize];
                    vkGetPhysicalDeviceQueueFamilyProperties(pd, &mut qf_count, qfs.as_mut_ptr());
                    let Some(qf_idx) = qfs
                        .iter()
                        .position(|q| (q.queueFlags & VK_QUEUE_COMPUTE_BIT) != 0 && q.queueCount > 0)
                    else {
                        continue;
                    };
                    // deviceType: 2=discrete, 1=integrated, 3=virtual, 4=cpu
                    let score = match props.deviceType {
                        2 => 40,
                        1 => 30,
                        3 => 20,
                        4 => 10,
                        _ => 5,
                    };
                    if score > best_score {
                        best_score = score;
                        chosen_dev = pd;
                        chosen_qf = qf_idx as u32;
                        chosen_name = CStr::from_ptr(props.deviceName.as_ptr())
                            .to_string_lossy()
                            .into_owned();
                    }
                }
                if chosen_dev.is_null() {
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("No Vulkan compute-capable queue family found".to_string());
                }

                let mut mem_props: VkPhysicalDeviceMemoryProperties = core::mem::zeroed();
                vkGetPhysicalDeviceMemoryProperties(chosen_dev, &mut mem_props);

                let prio = 1.0_f32;
                let q_ci = VkDeviceQueueCreateInfo {
                    sType: VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    queueFamilyIndex: chosen_qf,
                    queueCount: 1,
                    pQueuePriorities: &prio,
                };
                let dev_ci = VkDeviceCreateInfo {
                    sType: VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    queueCreateInfoCount: 1,
                    pQueueCreateInfos: &q_ci,
                    enabledLayerCount: 0,
                    ppEnabledLayerNames: null(),
                    enabledExtensionCount: 0,
                    ppEnabledExtensionNames: null(),
                    pEnabledFeatures: null(),
                };
                let mut device: VkDevice = null_mut();
                if vkCreateDevice(chosen_dev, &dev_ci, null(), &mut device) != VK_SUCCESS {
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreateDevice failed".to_string());
                }
                let mut queue: VkQueue = null_mut();
                vkGetDeviceQueue(device, chosen_qf, 0, &mut queue);

                let words = spirv_words();
                let sm_ci = VkShaderModuleCreateInfo {
                    sType: VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    codeSize: words.len() * 4,
                    pCode: words.as_ptr(),
                };
                let mut shader_module = 0u64;
                if vkCreateShaderModule(device, &sm_ci, null(), &mut shader_module) != VK_SUCCESS {
                    vkDestroyDevice(device, null());
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreateShaderModule failed".to_string());
                }

                let bindings = [
                    VkDescriptorSetLayoutBinding {
                        binding: 0,
                        descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                        descriptorCount: 1,
                        stageFlags: VK_SHADER_STAGE_COMPUTE_BIT,
                        pImmutableSamplers: null(),
                    },
                    VkDescriptorSetLayoutBinding {
                        binding: 1,
                        descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                        descriptorCount: 1,
                        stageFlags: VK_SHADER_STAGE_COMPUTE_BIT,
                        pImmutableSamplers: null(),
                    },
                ];
                let dsl_ci = VkDescriptorSetLayoutCreateInfo {
                    sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    bindingCount: 2,
                    pBindings: bindings.as_ptr(),
                };
                let mut desc_set_layout = 0u64;
                if vkCreateDescriptorSetLayout(device, &dsl_ci, null(), &mut desc_set_layout)
                    != VK_SUCCESS
                {
                    vkDestroyShaderModule(device, shader_module, null());
                    vkDestroyDevice(device, null());
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreateDescriptorSetLayout failed".to_string());
                }

                let pl_ci = VkPipelineLayoutCreateInfo {
                    sType: VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    setLayoutCount: 1,
                    pSetLayouts: &desc_set_layout,
                    pushConstantRangeCount: 0,
                    pPushConstantRanges: null(),
                };
                let mut pipeline_layout = 0u64;
                if vkCreatePipelineLayout(device, &pl_ci, null(), &mut pipeline_layout) != VK_SUCCESS
                {
                    vkDestroyDescriptorSetLayout(device, desc_set_layout, null());
                    vkDestroyShaderModule(device, shader_module, null());
                    vkDestroyDevice(device, null());
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreatePipelineLayout failed".to_string());
                }

                let cp_ci = VkComputePipelineCreateInfo {
                    sType: VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    stage: VkPipelineShaderStageCreateInfo {
                        sType: VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                        pNext: null(),
                        flags: 0,
                        stage: VK_SHADER_STAGE_COMPUTE_BIT,
                        module: shader_module,
                        pName: c"main".as_ptr(),
                        pSpecializationInfo: null(),
                    },
                    layout: pipeline_layout,
                    basePipelineHandle: 0,
                    basePipelineIndex: -1,
                };
                let mut pipeline = 0u64;
                if vkCreateComputePipelines(device, 0, 1, &cp_ci, null(), &mut pipeline)
                    != VK_SUCCESS
                {
                    vkDestroyPipelineLayout(device, pipeline_layout, null());
                    vkDestroyDescriptorSetLayout(device, desc_set_layout, null());
                    vkDestroyShaderModule(device, shader_module, null());
                    vkDestroyDevice(device, null());
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreateComputePipelines failed".to_string());
                }

                let cp_pool_ci = VkCommandPoolCreateInfo {
                    sType: VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
                    pNext: null(),
                    flags: VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT,
                    queueFamilyIndex: chosen_qf,
                };
                let mut cmd_pool = 0u64;
                if vkCreateCommandPool(device, &cp_pool_ci, null(), &mut cmd_pool) != VK_SUCCESS {
                    vkDestroyPipeline(device, pipeline, null());
                    vkDestroyPipelineLayout(device, pipeline_layout, null());
                    vkDestroyDescriptorSetLayout(device, desc_set_layout, null());
                    vkDestroyShaderModule(device, shader_module, null());
                    vkDestroyDevice(device, null());
                    vkDestroyInstance(instance, null());
                    dlclose(lib);
                    return Err("vkCreateCommandPool failed".to_string());
                }

                Ok(Self {
                    lib,
                    instance,
                    device,
                    queue,
                    mem_props,
                    shader_module,
                    desc_set_layout,
                    pipeline_layout,
                    pipeline,
                    cmd_pool,
                    device_name: chosen_name,
                    vkDestroyInstance,
                    vkDestroyDevice,
                    vkDestroyShaderModule,
                    vkDestroyDescriptorSetLayout,
                    vkDestroyPipelineLayout,
                    vkDestroyPipeline,
                    vkDestroyCommandPool,
                    vkCreateBuffer: load_vk!(lib, "vkCreateBuffer", _),
                    vkDestroyBuffer: load_vk!(lib, "vkDestroyBuffer", _),
                    vkGetBufferMemoryRequirements: load_vk!(
                        lib,
                        "vkGetBufferMemoryRequirements",
                        _
                    ),
                    vkAllocateMemory: load_vk!(lib, "vkAllocateMemory", _),
                    vkFreeMemory: load_vk!(lib, "vkFreeMemory", _),
                    vkBindBufferMemory: load_vk!(lib, "vkBindBufferMemory", _),
                    vkMapMemory: load_vk!(lib, "vkMapMemory", _),
                    vkUnmapMemory: load_vk!(lib, "vkUnmapMemory", _),
                    vkCreateDescriptorPool: load_vk!(lib, "vkCreateDescriptorPool", _),
                    vkDestroyDescriptorPool: load_vk!(lib, "vkDestroyDescriptorPool", _),
                    vkAllocateDescriptorSets: load_vk!(lib, "vkAllocateDescriptorSets", _),
                    vkUpdateDescriptorSets: load_vk!(lib, "vkUpdateDescriptorSets", _),
                    vkAllocateCommandBuffers: load_vk!(lib, "vkAllocateCommandBuffers", _),
                    vkFreeCommandBuffers: load_vk!(lib, "vkFreeCommandBuffers", _),
                    vkBeginCommandBuffer: load_vk!(lib, "vkBeginCommandBuffer", _),
                    vkEndCommandBuffer: load_vk!(lib, "vkEndCommandBuffer", _),
                    vkCmdBindPipeline: load_vk!(lib, "vkCmdBindPipeline", _),
                    vkCmdBindDescriptorSets: load_vk!(lib, "vkCmdBindDescriptorSets", _),
                    vkCmdDispatch: load_vk!(lib, "vkCmdDispatch", _),
                    vkQueueSubmit: load_vk!(lib, "vkQueueSubmit", _),
                    vkQueueWaitIdle: load_vk!(lib, "vkQueueWaitIdle", _),
                })
            }
        }

        pub fn device_name(&self) -> &str {
            &self.device_name
        }

        fn find_host_mem_type(&self, type_bits: u32) -> Result<u32, String> {
            let wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
            for i in 0..self.mem_props.memoryTypeCount {
                if (type_bits & (1u32 << i)) != 0
                    && (self.mem_props.memoryTypes[i as usize].propertyFlags & wanted) == wanted
                {
                    return Ok(i);
                }
            }
            Err("No Vulkan HOST_VISIBLE|HOST_COHERENT memory type found".to_string())
        }

        unsafe fn alloc_storage_buffer(&self, bytes: u64) -> Result<(VkBuffer, VkDeviceMemory), String> {
            let ci = VkBufferCreateInfo {
                sType: VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                pNext: null(),
                flags: 0,
                size: bytes,
                usage: VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
                sharingMode: VK_SHARING_MODE_EXCLUSIVE,
                queueFamilyIndexCount: 0,
                pQueueFamilyIndices: null(),
            };
            let mut buf = 0u64;
            if unsafe { (self.vkCreateBuffer)(self.device, &ci, null(), &mut buf) } != VK_SUCCESS {
                return Err("vkCreateBuffer failed".to_string());
            }
            let mut req = VkMemoryRequirements::default();
            unsafe { (self.vkGetBufferMemoryRequirements)(self.device, buf, &mut req) };
            let mem_idx = match self.find_host_mem_type(req.memoryTypeBits) {
                Ok(idx) => idx,
                Err(e) => {
                    unsafe { (self.vkDestroyBuffer)(self.device, buf, null()) };
                    return Err(e);
                }
            };
            let ai = VkMemoryAllocateInfo {
                sType: VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
                pNext: null(),
                allocationSize: req.size,
                memoryTypeIndex: mem_idx,
            };
            let mut mem = 0u64;
            if unsafe { (self.vkAllocateMemory)(self.device, &ai, null(), &mut mem) } != VK_SUCCESS
            {
                unsafe { (self.vkDestroyBuffer)(self.device, buf, null()) };
                return Err("vkAllocateMemory failed".to_string());
            }
            if unsafe { (self.vkBindBufferMemory)(self.device, buf, mem, 0) } != VK_SUCCESS {
                unsafe {
                    (self.vkFreeMemory)(self.device, mem, null());
                    (self.vkDestroyBuffer)(self.device, buf, null());
                }
                return Err("vkBindBufferMemory failed".to_string());
            }
            Ok((buf, mem))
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
            let params_bytes = size_of::<GpuSportParams>() as u64;
            let worlds_bytes = (n * size_of::<GpuWorldState>()) as u64;

            unsafe {
                let (p_buf, p_mem) = self.alloc_storage_buffer(params_bytes)?;
                let (w_buf, w_mem) = match self.alloc_storage_buffer(worlds_bytes) {
                    Ok(v) => v,
                    Err(e) => {
                        (self.vkFreeMemory)(self.device, p_mem, null());
                        (self.vkDestroyBuffer)(self.device, p_buf, null());
                        return Err(e);
                    }
                };

                // Upload params & worlds
                let mut mapped: *mut c_void = null_mut();
                if (self.vkMapMemory)(self.device, p_mem, 0, params_bytes, 0, &mut mapped)
                    == VK_SUCCESS
                {
                    core::ptr::copy_nonoverlapping(
                        params as *const GpuSportParams as *const u8,
                        mapped as *mut u8,
                        params_bytes as usize,
                    );
                    (self.vkUnmapMemory)(self.device, p_mem);
                }
                mapped = null_mut();
                if (self.vkMapMemory)(self.device, w_mem, 0, worlds_bytes, 0, &mut mapped)
                    == VK_SUCCESS
                {
                    core::ptr::copy_nonoverlapping(
                        states.as_ptr() as *const u8,
                        mapped as *mut u8,
                        worlds_bytes as usize,
                    );
                    (self.vkUnmapMemory)(self.device, w_mem);
                }

                let pool_size = VkDescriptorPoolSize {
                    ty: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                    descriptorCount: 2,
                };
                let dp_ci = VkDescriptorPoolCreateInfo {
                    sType: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
                    pNext: null(),
                    flags: 0,
                    maxSets: 1,
                    poolSizeCount: 1,
                    pPoolSizes: &pool_size,
                };
                let mut desc_pool = 0u64;
                let mut res = Ok(());
                if (self.vkCreateDescriptorPool)(self.device, &dp_ci, null(), &mut desc_pool)
                    != VK_SUCCESS
                {
                    res = Err("vkCreateDescriptorPool failed".to_string());
                }

                let mut desc_set = 0u64;
                if res.is_ok() {
                    let dsa = VkDescriptorSetAllocateInfo {
                        sType: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
                        pNext: null(),
                        descriptorPool: desc_pool,
                        descriptorSetCount: 1,
                        pSetLayouts: &self.desc_set_layout,
                    };
                    if (self.vkAllocateDescriptorSets)(self.device, &dsa, &mut desc_set)
                        != VK_SUCCESS
                    {
                        res = Err("vkAllocateDescriptorSets failed".to_string());
                    }
                }

                if res.is_ok() {
                    let p_info = VkDescriptorBufferInfo {
                        buffer: p_buf,
                        offset: 0,
                        range: params_bytes,
                    };
                    let w_info = VkDescriptorBufferInfo {
                        buffer: w_buf,
                        offset: 0,
                        range: worlds_bytes,
                    };
                    let writes = [
                        VkWriteDescriptorSet {
                            sType: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                            pNext: null(),
                            dstSet: desc_set,
                            dstBinding: 0,
                            dstArrayElement: 0,
                            descriptorCount: 1,
                            descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                            pImageInfo: null(),
                            pBufferInfo: &p_info,
                            pTexelBufferView: null(),
                        },
                        VkWriteDescriptorSet {
                            sType: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                            pNext: null(),
                            dstSet: desc_set,
                            dstBinding: 1,
                            dstArrayElement: 0,
                            descriptorCount: 1,
                            descriptorType: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                            pImageInfo: null(),
                            pBufferInfo: &w_info,
                            pTexelBufferView: null(),
                        },
                    ];
                    (self.vkUpdateDescriptorSets)(self.device, 2, writes.as_ptr(), 0, null());

                    let cba = VkCommandBufferAllocateInfo {
                        sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
                        pNext: null(),
                        commandPool: self.cmd_pool,
                        level: VK_COMMAND_BUFFER_LEVEL_PRIMARY,
                        commandBufferCount: 1,
                    };
                    let mut cmd: VkCommandBuffer = null_mut();
                    if (self.vkAllocateCommandBuffers)(self.device, &cba, &mut cmd) == VK_SUCCESS {
                        let bi = VkCommandBufferBeginInfo {
                            sType: VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
                            pNext: null(),
                            flags: VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
                            pInheritanceInfo: null(),
                        };
                        let _ = (self.vkBeginCommandBuffer)(cmd, &bi);
                        (self.vkCmdBindPipeline)(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, self.pipeline);
                        (self.vkCmdBindDescriptorSets)(
                            cmd,
                            VK_PIPELINE_BIND_POINT_COMPUTE,
                            self.pipeline_layout,
                            0,
                            1,
                            &desc_set,
                            0,
                            null(),
                        );
                        let groups = (n as u32).div_ceil(128);
                        (self.vkCmdDispatch)(cmd, groups, 1, 1);
                        let _ = (self.vkEndCommandBuffer)(cmd);

                        let si = VkSubmitInfo {
                            sType: VK_STRUCTURE_TYPE_SUBMIT_INFO,
                            pNext: null(),
                            waitSemaphoreCount: 0,
                            pWaitSemaphores: null(),
                            pWaitDstStageMask: null(),
                            commandBufferCount: 1,
                            pCommandBuffers: &cmd,
                            signalSemaphoreCount: 0,
                            pSignalSemaphores: null(),
                        };
                        if (self.vkQueueSubmit)(self.queue, 1, &si, 0) != VK_SUCCESS
                            || (self.vkQueueWaitIdle)(self.queue) != VK_SUCCESS
                        {
                            res = Err("Vulkan compute queue submit/wait failed".to_string());
                        }
                        (self.vkFreeCommandBuffers)(self.device, self.cmd_pool, 1, &cmd);
                    } else {
                        res = Err("vkAllocateCommandBuffers failed".to_string());
                    }
                }

                if res.is_ok() {
                    mapped = null_mut();
                    if (self.vkMapMemory)(self.device, w_mem, 0, worlds_bytes, 0, &mut mapped)
                        == VK_SUCCESS
                    {
                        core::ptr::copy_nonoverlapping(
                            mapped as *const u8,
                            states.as_mut_ptr() as *mut u8,
                            worlds_bytes as usize,
                        );
                        (self.vkUnmapMemory)(self.device, w_mem);
                    }
                }

                if desc_pool != 0 {
                    (self.vkDestroyDescriptorPool)(self.device, desc_pool, null());
                }
                (self.vkFreeMemory)(self.device, w_mem, null());
                (self.vkDestroyBuffer)(self.device, w_buf, null());
                (self.vkFreeMemory)(self.device, p_mem, null());
                (self.vkDestroyBuffer)(self.device, p_buf, null());

                res?;
            }

            Ok(GpuDispatchTiming {
                worlds: n as u32,
                steps_per_world: params.steps_per_dispatch,
                wall_seconds: t0.elapsed().as_secs_f64(),
                gpu_kernel_seconds: None,
            })
        }
    }

    impl Drop for VulkanBackend {
        fn drop(&mut self) {
            unsafe {
                (self.vkDestroyCommandPool)(self.device, self.cmd_pool, null());
                (self.vkDestroyPipeline)(self.device, self.pipeline, null());
                (self.vkDestroyPipelineLayout)(self.device, self.pipeline_layout, null());
                (self.vkDestroyDescriptorSetLayout)(self.device, self.desc_set_layout, null());
                (self.vkDestroyShaderModule)(self.device, self.shader_module, null());
                (self.vkDestroyDevice)(self.device, null());
                (self.vkDestroyInstance)(self.instance, null());
                dlclose(self.lib);
            }
        }
    }
}

#[cfg(unix)]
pub use unix_vulkan::VulkanBackend;

#[cfg(not(unix))]
mod stub_vulkan {
    use crate::types::{GpuDispatchTiming, GpuSportParams, GpuWorldState};

    pub struct VulkanBackend;
    impl VulkanBackend {
        pub fn try_init() -> Result<Self, String> {
            Err("Vulkan dynamic loader is only enabled on Unix hosts in v0.1".to_string())
        }
        pub fn device_name(&self) -> &str {
            ""
        }
        pub fn step_batch(
            &self,
            _params: &GpuSportParams,
            _states: &mut [GpuWorldState],
        ) -> Result<GpuDispatchTiming, String> {
            Err("Vulkan unavailable".to_string())
        }
    }
}

#[cfg(not(unix))]
pub use stub_vulkan::VulkanBackend;
