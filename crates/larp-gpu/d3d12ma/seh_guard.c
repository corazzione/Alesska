// AMD compiler guard adapted from iceboerg00/larp-amd fdfe2bd (GPL-3.0)
// via VGLALALA/vodka-rdna bbd26617. Keep the complete SEH frame in C:
// an exception must never unwind through a Rust callback.
#define COBJMACROS
#include <windows.h>
#include <d3d12.h>
#include <stdint.h>

typedef struct LarpCompilerFault {
    uintptr_t instruction;
    uintptr_t module_base;
    uintptr_t read_address;
} LarpCompilerFault;

// Also exercised with synthetic records by Rust tests. Only the known
// amdxc64 near-null read (e.g. 0x8) qualifies. Leave writes, execution,
// noncontinuable exceptions and faults in application code to Windows.
int larp_compiler_filter(const EXCEPTION_RECORD *record, HMODULE compiler, LarpCompilerFault *fault) {
    MEMORY_BASIC_INFORMATION region;
    if (!compiler || !record || record->ExceptionCode != EXCEPTION_ACCESS_VIOLATION ||
        record->ExceptionFlags != 0 || record->NumberParameters < 2 ||
        record->ExceptionInformation[0] != 0 || record->ExceptionInformation[1] >= 0x10000 ||
        !VirtualQuery(record->ExceptionAddress, &region, sizeof(region)) ||
        region.Type != MEM_IMAGE || region.AllocationBase != (void *)compiler) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    fault->instruction = (uintptr_t)record->ExceptionAddress;
    fault->module_base = (uintptr_t)compiler;
    fault->read_address = record->ExceptionInformation[1];
    return EXCEPTION_EXECUTE_HANDLER;
}

// Resolve the DLL only on a fault. The driver may load it lazily inside
// the first creation. Do not load a DLL or change its reference count.
static int filter(EXCEPTION_POINTERS *ep, LarpCompilerFault *fault) {
    if (ep->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION)
        return EXCEPTION_CONTINUE_SEARCH;
    return larp_compiler_filter(ep->ExceptionRecord, GetModuleHandleW(L"amdxc64.dll"), fault);
}

// Only the COM call is protected. Descriptors, cache and error handling
// stay in the caller. A fault may leave a partially initialized output.
#define GUARDED_CREATE(name, device_type, desc_type, method)                     \
    HRESULT name(device_type *device, const desc_type *desc, REFIID iid,        \
                 void **out, LarpCompilerFault *fault) {                        \
        __try {                                                                \
            return method(device, desc, iid, out);                             \
        } __except (filter(GetExceptionInformation(), fault)) {               \
            *out = NULL;                                                       \
            return E_FAIL;                                                     \
        }                                                                      \
    }

GUARDED_CREATE(larp_guard_compute, ID3D12Device, D3D12_COMPUTE_PIPELINE_STATE_DESC,
               ID3D12Device_CreateComputePipelineState)
GUARDED_CREATE(larp_guard_graphics, ID3D12Device, D3D12_GRAPHICS_PIPELINE_STATE_DESC,
               ID3D12Device_CreateGraphicsPipelineState)
GUARDED_CREATE(larp_guard_stream, ID3D12Device2, D3D12_PIPELINE_STATE_STREAM_DESC,
               ID3D12Device2_CreatePipelineState)

typedef struct LarpSehFault {
    uint32_t code;
    uint32_t access_kind;
    uint64_t address;
    uint64_t access_address;
} LarpSehFault;

static int is_seh_fault(unsigned int code) {
    switch (code) {
        case EXCEPTION_ACCESS_VIOLATION:
        case EXCEPTION_IN_PAGE_ERROR:
        case EXCEPTION_ILLEGAL_INSTRUCTION:
        case EXCEPTION_PRIV_INSTRUCTION:
        case EXCEPTION_INT_DIVIDE_BY_ZERO:
        case EXCEPTION_ARRAY_BOUNDS_EXCEEDED:
        case EXCEPTION_DATATYPE_MISALIGNMENT:
        case 0xE06D7363u:
            return 1;
        default:
            return 0;
    }
}

static int filter_seh(unsigned int code, PEXCEPTION_POINTERS ep, LarpSehFault* out) {
    if (!is_seh_fault(code)) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if (out) {
        out->code = code;
        out->address = (ep && ep->ExceptionRecord)
            ? (uint64_t)(uintptr_t)ep->ExceptionRecord->ExceptionAddress
            : 0;
        if ((code == EXCEPTION_ACCESS_VIOLATION || code == EXCEPTION_IN_PAGE_ERROR)
            && ep && ep->ExceptionRecord && ep->ExceptionRecord->NumberParameters >= 2) {
            out->access_kind = (uint32_t)ep->ExceptionRecord->ExceptionInformation[0];
            out->access_address = (uint64_t)ep->ExceptionRecord->ExceptionInformation[1];
        } else {
            out->access_kind = 0;
            out->access_address = 0;
        }
    }
    return EXCEPTION_EXECUTE_HANDLER;
}

int larp_seh_call(void (*fn)(void*), void* ctx, LarpSehFault* fault) {
#if defined(_MSC_VER)
    __try {
        fn(ctx);
        return 1;
    } __except (filter_seh(GetExceptionCode(), GetExceptionInformation(), fault)) {
        return 0;
    }
#else
    (void)filter_seh;
    (void)fault;
    fn(ctx);
    return 1;
#endif
}
