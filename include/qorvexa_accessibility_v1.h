#ifndef QORVEXA_ACCESSIBILITY_V1_H
#define QORVEXA_ACCESSIBILITY_V1_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define QX_NATIVE_ACCESSIBILITY_ABI_VERSION 1u

#define QX_NATIVE_EVENT_FOCUSED 1u
#define QX_NATIVE_EVENT_FOCUS_CLEARED 2u
#define QX_NATIVE_EVENT_ACTIVATED 3u
#define QX_NATIVE_EVENT_VALUE_CHANGED 4u


#define QX_NATIVE_ACTION_FOCUS 1u
#define QX_NATIVE_ACTION_CLEAR_FOCUS 2u
#define QX_NATIVE_ACTION_ACTIVATE 3u
#define QX_NATIVE_ACTION_SET_TEXT 4u
#define QX_NATIVE_ACTION_SET_CHECKED 5u

/* Native-to-Qorvexa action. All pointers are borrowed for the call duration. */
typedef struct QxNativeAccessibilityActionV1 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint32_t kind;
    const uint64_t *path;
    size_t path_len;
    const uint8_t *text_utf8;
    size_t text_len;
    uint8_t checked;
} QxNativeAccessibilityActionV1;

/*
 * Pointers are borrowed for the duration of the callback only.
 * Text fields contain UTF-8 bytes and are not NUL-terminated.
 * A null pointer with a zero length represents an absent field.
 */
typedef struct QxNativeAccessibilityEventV1 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint32_t kind;
    const uint64_t *path;
    size_t path_len;
    const uint8_t *label_utf8;
    size_t label_len;
    const uint8_t *value_utf8;
    size_t value_len;
} QxNativeAccessibilityEventV1;

/* Return zero for success; nonzero causes the Qorvexa event to be retried. */
typedef int32_t (*QxNativeAccessibilityCallback)(
    void *user_data,
    const QxNativeAccessibilityEventV1 *event
);

#ifdef __cplusplus
}
#endif

#endif /* QORVEXA_ACCESSIBILITY_V1_H */
