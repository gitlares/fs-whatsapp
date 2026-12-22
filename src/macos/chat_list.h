// The chat list's rows as Rust describes them. The Rust mirror lives in
// chat_list.rs: keep both in step. Every pointer is valid for the call only.
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint8_t *ptr;
    size_t len;
} FSStr;

// weight: 0 regular, 1 medium, 2 semibold. Sizes are fixed by the line.
typedef struct {
    FSStr text;
    uint8_t weight;
    uint8_t rgba[4];
} FSRun;

enum {
    FSRowDisappearing = 1,
    FSRowNameBold = 2,
    FSRowBadgeMuted = 4,
    FSRowMention = 8,
    FSRowMuted = 16,
    FSRowPinned = 32,
    FSRowTickSlot = 64,
    FSRowCommunity = 128,
};

// A label the chat wears, drawn as a dot with its name in a tooltip.
typedef struct {
    FSStr name;
    uint8_t rgba[4];
} FSDot;

typedef struct {
    FSStr id, title, stamp, tooltip, access, picture, initials, badge_text, community;
    const FSRun *runs;
    size_t run_count;
    const FSDot *dots;
    size_t dot_count;
    uint8_t avatar_fill[4], name_rgba[4], stamp_rgba[4], community_rgba[4], tick_rgba[4];
    // 0 initials, 1 group icon, 2 person icon.
    uint8_t placeholder;
    uint8_t flags;
    // 0 none, 1 count, 2 empty dot.
    uint8_t badge;
    // 0 none, 1 clock, 2 sent, 3 two ticks, 4 failed.
    uint8_t tick;
    // Page rows (Calls, Updates, Communities). `button_tip` is the tooltip of the
    // trailing button, `tail` the end of the line that is kept whole when the
    // line is cut. `ring` is the avatar ring's colour and the bell's.
    FSStr voice_tip, button_tip, tail;
    uint8_t ring[4], glyph_rgba[4], tail_rgba[4], button_rgba[4], button_hover_rgba[4];
    // kind: 0 chat row, 1 divider, 2 link row, 3 heading, 4 new-call contact. glyph and button: 0 none, else
    // the icon's index plus one.
    uint8_t kind, extra, glyph, button;
    FSStr account_picture, account_name;
    uint8_t account_fill[4];
} FSRow;

enum {
    FSExtraRing = 1,
    FSExtraNameMedium = 2,
    FSExtraNameLarge = 4,
    FSExtraChevron = 8,
};
// Icons: users, user, timer, volume-x, pin, phone-missed, phone-outgoing,
// phone-incoming, phone, video, chevron-right, bell, link.
#define FSIconCount 13

typedef struct {
    uint8_t accent[4], on_accent[4], dim[4], text[4], surface[4];
    uint8_t selected_fill[4], hover_fill[4], selected_edge[4], hover_edge[4], shadow[4];
    uint8_t vibrant;
} FSStyle;

typedef struct {
    double x, y, w, h, ppp;
    // Keep the current rows while a modal covers the list.
    uint8_t hidden;
    uint8_t focus;
    uint8_t set_offset;
    double offset;
    // The rows from row_start on; rows is NULL when nothing changed.
    const FSRow *rows;
    size_t row_count;
    size_t row_start;
    size_t total;
    FSStr selected;
    FSStyle style;
    // Users, user, timer, volume-x, pin: SVG sources, drawn tinted.
    FSStr icons[FSIconCount];
    FSStr label;
    // One-based indices preserve short section heights outside the rendered window.
    size_t headings[3];
} FSListFrame;

typedef struct {
    double offset;
    int64_t first;
    int64_t count;
    uint8_t responder;
    uint8_t exists;
} FSListState;

// kind: 1 open, 2 context menu (a, b: pointer), 3 step (a: rows), 4 home, 5 end,
// 6 page (a: -1 or 1), 7 enter, 8 text, 11 focus gained,
// 12 focus lost, 13 the rows shown left the loaded ones (a: first, b: count),
// 14 escape, 15 trailing button (video on contacts), 16 contact voice call.
typedef void (*FSListEvent)(int kind, const uint8_t *text, size_t len, double a, double b);
