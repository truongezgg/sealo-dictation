// What app/src/mac/lib.rs offers. Text it returns goes back to sealo_free.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// What a click leaves for the Swift side.
enum { TODO_NOTHING, TODO_KEY, TODO_MIC, TODO_PLACE, TODO_LOGIN, TODO_DOWNLOAD, TODO_ADD, TODO_FILL, TODO_BULK, TODO_SAVE_BULK, TODO_LOOK };

void sealo_start(const char *data, const char *programs, bool vietnamese, void (*symbol)(const char *name, float points, uint8_t *out, int32_t side));
void sealo_stop(void);
void sealo_free(char *text);
bool sealo_ready(void);
bool sealo_flag(int32_t which);
int32_t sealo_theme(void);
uint32_t sealo_color(int32_t which);
bool sealo_place(int32_t *x, int32_t *y);
void sealo_set_place(int32_t x, int32_t y);
uint32_t sealo_key(void);
bool sealo_only_modifiers(void);
bool sealo_is_modifier(uint16_t key);
void sealo_seen(uint32_t mods);
bool sealo_set_key(uint16_t key, uint32_t mods, bool cancel);
char *sealo_get(int32_t which);
void sealo_set(int32_t which, const char *text);
bool sealo_add(const char *heard, const char *right);
bool sealo_save_all(const char *text);
void sealo_page(uint32_t *px, int32_t w, int32_t h, float scale, bool at_login);
int32_t sealo_click(float x, float y);
void sealo_show_page(int32_t page);
void sealo_scroll(int32_t by);
bool sealo_box(int32_t i, float *out);
void sealo_sizes(float *out);
void sealo_bar(uint32_t *px, int32_t w, int32_t h, float scale, int32_t mode, const char *why, float t, float level, uint32_t seconds, int32_t cross);
bool sealo_on_cross(float x, float y);
void sealo_line(uint32_t *px, int32_t w, int32_t h, float scale, const char *text);
void sealo_icon(uint32_t *px, int32_t side);
char *sealo_download(void (*progress)(void));
void sealo_warm(void);
char *sealo_transcribe(const int16_t *pcm, size_t count, bool *ok);
void *sealo_live(int32_t clip, void (*show)(int32_t clip, const char *text));
void sealo_live_feed(void *feed, const int16_t *pcm, size_t count);
void sealo_live_end(void *feed);
