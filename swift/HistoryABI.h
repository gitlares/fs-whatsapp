#pragma once
#include <stdint.h>
#include <stddef.h>

// Matches src/macos/history.rs. All input buffers are borrowed for one call.
typedef struct { const uint8_t *ptr; size_t len; } FSHStr;
// link is an opaque token resolved against the current Rust message window.
typedef struct { FSHStr text; uint64_t link; uint8_t flags; } FSHSpan;
typedef struct {
    uint8_t kind, state;
    uint32_t width, height;
    FSHStr title, detail, path, domain;
    const uint8_t *data;
    size_t len;
    uint8_t auxiliary; // 0 none, 1 remote, 2 loading, 3 failed, 4 local
    FSHStr clip;
} FSHMedia;
typedef struct {
    // 11 contact, 12 map, 13 sticker pack, 14 phone, 15 unknown, 16 phone map.
    // These headings use hint for the secondary line, followed by an optional
    // 17 note, 18 Chat, 19 Add or 20 inline link. Codes are scoped to this row.
    FSHStr label, hint;
    uint8_t kind, enabled, selected;
    size_t count, voters;
    int32_t code;
} FSHChoice;
typedef struct {
    const FSHSpan *spans; size_t span_count;
    const FSHChoice *buttons; size_t button_count;
    FSHMedia image;
    int32_t picture;
    FSHStr picture_label, previous, next;
} FSHSlide;
typedef struct {
    uint64_t key;
    uint8_t kind, own, tick, flags;
    int64_t ts;
    FSHStr text, name, quote, reactions, footer, header;
    uint8_t name_rgba[4];
    const FSHSpan *spans; size_t span_count;
    const FSHMedia *media;
    // flags: 4 forwarded, 8 own reaction, 16 call, 32 video call, 64 unsuccessful, 128 continues run.
    // quote is the display name. Quoted spans have no live link destinations.
    const FSHSpan *quote_spans; size_t quote_count;
    uint8_t tint[4];
    FSHStr forwarded, call_detail;
    uint8_t album_len, selectable;
    const FSHChoice *choices; size_t choice_count;
    const FSHSlide *slides; size_t slide_count;
} FSHItem;
typedef struct {
    uint64_t key, serial;
    const void *surface;
    const uint8_t *rgba;
    uint32_t width, height;
    float progress, speed;
    uint8_t playing, muted;
} FSHMovie;
typedef struct {
    uint8_t shown;
    double glass[4], avatar[4], radius;
    FSHStr title, subtitle, picture, initials;
    uint8_t fill[4], text[4], sub[4], on_avatar[4];
    uint8_t badge;
    uint8_t dots[3][4];
    size_t dot_count;
} FSHChip;
typedef struct { uint8_t shown; double rect[4], ease; uint8_t veil[4]; } FSHBand;
typedef struct { uint8_t shown; double row[4], close[4], keys[4]; FSHStr text; uint8_t color[4]; } FSHHint;
typedef struct {
    double x, y, w, h, ppp, inset_top, inset_bottom;
    uint8_t hidden;
    FSHChip chip;
    FSHBand band, bottom_band;
    FSHHint hint;
    uint8_t mode;
    const FSHItem *items; size_t item_count;
    size_t reuse_start, reuse_count;
    uint8_t scroll_bottom; uint64_t scroll_key; int8_t page;
    uint8_t background[4], bubble_in[4], bubble_out[4], text[4], dim[4], pill[4], pill_text[4];
    uint8_t link[4], mention[4];
    uint64_t audio_key;
    float progress, speed;
    uint8_t playing;
    FSHMovie movie;
    FSHStr save_all, download_all;
    uint64_t motion_key;
    uint32_t elapsed;
    const uint64_t *selected;
    size_t selected_count;
    const double *cutouts; // x, y, width, height in host points
    size_t cutout_count;
    uint8_t selecting, blocked, same_chat, auto_download;
    uint8_t shade[4];
    uint64_t highlight, cursor;
    FSHStr status, drop_title, drop_chat, list_label;
    FSHStr newest; // the return button's name
    uint32_t unread;
    uint8_t tail; // the rows reach the chat's newest message
} FSHFrame;
typedef struct {
    double offset, max_offset;
    int64_t messages;
    uint8_t at_bottom, exists;
    uint64_t top_key, bottom_key;
    uint8_t video_visible;
} FSHState;
typedef void (*FSHNotify)(int32_t kind, int64_t value);

// Full-window media viewer. All buffers are borrowed for a single call.
typedef struct {
    uint64_t key;
    FSHStr path;
    const uint8_t *bytes;
    size_t len;
    uint8_t video;
} FSPhotoTile;
typedef struct {
    uint64_t token;
    FSHStr path, title;
    const FSHStr *labels;
    uint8_t background[4], ink[4], secondary[4], accent[4];
    double lights, scale;
    float zoom;
    uint8_t fit, markup;
    size_t selected, count, first, length;
    const FSPhotoTile *tiles;
    FSHMovie movie;
    FSHStr time, error, motion_hint;
    uint8_t clip, motion, downloading, unreadable;
    uint64_t row; // the transcript's message, zero without one
    int32_t card; // its carousel card, or -1
} FSPhotoFrame;
typedef void (*FSPhotoNotify)(uint64_t token, int32_t kind, uint64_t value, double factor);

// Attachment review, sticker viewer and cropper. Every pointer is borrowed for one call.
typedef struct {
    uint64_t id;
    FSHStr path;
    const uint8_t *pixels;
    size_t width, height;
    uint8_t kind, straight;
} FSReviewItem;
typedef struct {
    uint64_t token, selected;
    const FSReviewItem *items;
    size_t count;
    const FSHStr *labels;
    float stage[4], strip[4], scale;
    uint32_t width, height, crop[4];
    uint8_t mode, turns, sound, favorite;
    uint8_t background[4], accent[4], ink[4], dim[4], shadow[4];
} FSReview;
typedef void (*FSReviewEvent)(uint64_t token, int32_t kind, uint64_t id, double dx, double dy);
