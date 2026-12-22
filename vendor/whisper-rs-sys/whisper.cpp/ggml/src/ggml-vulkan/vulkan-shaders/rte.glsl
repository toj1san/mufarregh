
#if RTE16 && !defined(RTE16_ONCE) // included twice by set_rows; newer SPIRV-Tools rejects the duplicate
#define RTE16_ONCE
#extension GL_EXT_spirv_intrinsics : enable
spirv_execution_mode(capabilities = [4467], 4462, 16); // RoundingModeRTE, 16 bits
#endif // RTE16
