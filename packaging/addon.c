#include "flong.h"

#define NODE extern __attribute__((weak))
typedef struct value *value;
NODE int napi_get_cb_info(void *env, void *info, size_t *count, value *arguments, value *self, void **data);
NODE int napi_get_buffer_info(void *env, value buffer, void **data, size_t *length);
NODE int napi_create_string_utf8(void *env, const char *text, size_t length, value *result);
NODE int napi_create_int32(void *env, int32_t number, value *result);
NODE int napi_create_array(void *env, value *result);
NODE int napi_set_element(void *env, value array, uint32_t index, value element);
NODE int napi_create_function(void *env, const char *name, size_t length, value (*call)(void *, void *), void *data, value *result);

static value run(void *env, void *info) {
    size_t count = 1, length = 0;
    void *request = NULL;
    value argument, status, text, result;
    napi_get_cb_info(env, info, &count, &argument, NULL, NULL);
    napi_get_buffer_info(env, argument, &request, &length);
    flong_outcome outcome = flong_run(request, length);
    if (napi_create_string_utf8(env, outcome.text, outcome.length, &text) != 0) {
        outcome.status = FLONG_FAILED;
        napi_create_string_utf8(env, "the answer is too large for a JavaScript string", SIZE_MAX, &text);
    }
    napi_create_int32(env, outcome.status, &status);
    flong_free(outcome);
    napi_create_array(env, &result);
    napi_set_element(env, result, 0, status);
    napi_set_element(env, result, 1, text);
    return result;
}

value napi_register_module_v1(void *env, value exports) {
    napi_create_function(env, "run", 3, run, NULL, &exports);
    return exports;
}
