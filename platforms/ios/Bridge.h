#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

char * _Nullable reqkit_start(const char * _Nonnull path);
void reqkit_stop(void);
int32_t reqkit_draw(int32_t width, int32_t height, float scale);
void reqkit_input(int32_t kind, float x, float y, const char * _Nullable text);
char * _Nullable reqkit_clipboard(void);
char * _Nullable reqkit_editor(void);
char * _Nullable reqkit_format_json(const char * _Nonnull raw);
void reqkit_picked(
    const char * _Nullable name,
    const char * _Nullable mime,
    const uint8_t * _Nullable data,
    size_t len
);
void reqkit_read_document(const uint8_t * _Nullable data, size_t len, bool folder);
bool reqkit_take_export(
    char * _Nullable * _Nonnull out_name,
    uint8_t * _Nullable * _Nonnull out_data,
    size_t * _Nonnull out_len
);
void reqkit_free(char * _Nullable ptr);
void reqkit_free_bytes(uint8_t * _Nullable ptr, size_t len);
