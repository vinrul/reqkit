#include <stdint.h>

char * _Nullable reqkit_start(const char * _Nonnull path);
void reqkit_stop(void);
int32_t reqkit_draw(int32_t width, int32_t height, float scale);
void reqkit_input(int32_t kind, float x, float y, const char * _Nullable text);
char * _Nullable reqkit_clipboard(void);
void reqkit_free(char * _Nullable ptr);
