#![allow(non_upper_case_globals)]
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]

include!(concat!(env!("OUT_DIR"), "/bindings.rs"));

// The prebuilt bindings do not cover ggml-vulkan.h.
#[cfg(feature = "vulkan")]
extern "C" {
    pub fn ggml_backend_vk_get_device_count() -> ::std::os::raw::c_int;
    pub fn ggml_backend_vk_get_device_description(device: ::std::os::raw::c_int, description: *mut ::std::os::raw::c_char, description_size: usize);
    pub fn ggml_backend_vk_get_device_memory(device: ::std::os::raw::c_int, free: *mut usize, total: *mut usize);
    pub fn ggml_backend_vk_buffer_type(dev_num: usize) -> ggml_backend_buffer_type_t;
}
