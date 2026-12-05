#define _GNU_SOURCE
#include <errno.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include "xdg-shell-client.h"

#if defined(SUNLIGHT_SHM_LIFECYCLE) || defined(SUNLIGHT_SHM_EXHAUST_POOL) || \
    defined(SUNLIGHT_SHM_EXHAUST_BUFFER) || defined(SUNLIGHT_SHM_DISCONNECT) || \
    defined(SUNLIGHT_SHM_SMOKE)
#define SUNLIGHT_SHM_FOCUSED 1
#endif

enum { WIDTH = 256, HEIGHT = 160, STRIDE = WIDTH * 4, OFFSET = 4096,
       FRAME_BYTES = STRIDE * HEIGHT };

#ifdef SUNLIGHT_CANVAS
extern bool sunlight_wayland_paint(uint32_t *, uint32_t, uint32_t, uint32_t,
                                  uint32_t, uint32_t *);
enum { POOL = OFFSET + 2 * FRAME_BYTES };
#else
enum { POOL = 170509 };
#endif

static struct wl_compositor *compositor;
static struct wl_shm *shm;
static struct xdg_wm_base *shell;
static int synced, configured, done;
#ifdef SUNLIGHT_SHM_FOCUSED
static int32_t pending_width = WIDTH, pending_height = HEIGHT;
static int configured_width = WIDTH, configured_height = HEIGHT;
static int active_width = WIDTH, active_height = HEIGHT;
static int initial_configure_done, resize_pending, closing;
static unsigned release_events, frame_completions;
static struct wl_display *shm_display;
#endif

#ifdef SUNLIGHT_CANVAS_INPUT
extern bool sunlight_wayland_button(int32_t, int32_t, uint32_t, uint32_t, uint32_t *);
static struct wl_seat *seat;
static struct wl_pointer *pointer;
static struct wl_surface *pointer_target;
static uint32_t enter_serial, counter;
static wl_fixed_t pointer_x, pointer_y;
static int clicked;

static void pointer_enter(void *data, struct wl_pointer *object, uint32_t serial,
                          struct wl_surface *surface, wl_fixed_t x, wl_fixed_t y)
{
    (void)data;
    (void)object;
    enter_serial = surface == pointer_target ? serial : 0;
    pointer_x = x;
    pointer_y = y;
    if (enter_serial)
        fprintf(stderr, "[WL-INPUT] enter surface=%u x_fixed=%d y_fixed=%d serial=%u\n",
                wl_proxy_get_id((struct wl_proxy *)surface), x, y, serial);
}

static void pointer_leave(void *data, struct wl_pointer *object, uint32_t serial,
                          struct wl_surface *surface)
{
    (void)data;
    (void)object;
    (void)serial;
    (void)surface;
    enter_serial = 0;
}

static void pointer_motion(void *data, struct wl_pointer *object, uint32_t time,
                           wl_fixed_t x, wl_fixed_t y)
{
    (void)time;
    (void)x;
    (void)y;
    pointer_leave(data, object, 0, NULL);
}

static void pointer_button(void *data, struct wl_pointer *object, uint32_t serial,
                           uint32_t time, uint32_t button, uint32_t state)
{
    (void)data;
    (void)object;
    (void)time;
    if (enter_serial != 2 || serial != 3 || clicked)
        return;
    if (!sunlight_wayland_button(pointer_x, pointer_y, button, state, &counter))
        return;
    clicked = 1;
    char message[128];
    int bytes = snprintf(message, sizeof message,
                         "[WL-INPUT] hit surface=%u x_fixed=%d y_fixed=%d button=%u state=%u serial=%u counter=%u\n",
                         wl_proxy_get_id((struct wl_proxy *)pointer_target),
                         pointer_x, pointer_y, button, state, serial, counter);
    if (bytes > 0 && (size_t)bytes < sizeof message)
        (void)write(STDERR_FILENO, message, (size_t)bytes);
}

static void pointer_axis(void *data, struct wl_pointer *object, uint32_t time,
                         uint32_t axis, wl_fixed_t value)
{
    (void)data;
    (void)object;
    (void)time;
    (void)axis;
    (void)value;
}

static void seat_capabilities(void *data, struct wl_seat *object, uint32_t capabilities)
{
    (void)data;
    static const struct wl_pointer_listener listener = {
        .enter = pointer_enter, .leave = pointer_leave, .motion = pointer_motion,
        .button = pointer_button, .axis = pointer_axis,
    };
    if (!(capabilities & WL_SEAT_CAPABILITY_POINTER))
        enter_serial = 0;
    else if (!pointer) {
        pointer = wl_seat_get_pointer(object);
        if (pointer)
            wl_pointer_add_listener(pointer, &listener, NULL);
    }
}

static const struct wl_seat_listener seat_listener = {.capabilities = seat_capabilities};
#endif

static long capture_native(long number, long arg0, long arg1)
{
    long result;
    __asm__ volatile("syscall" : "=a"(result)
                     : "a"((1UL << 63) | number), "D"(arg0), "S"(arg1)
                     : "rcx", "r11", "memory");
    return result;
}

static void capture_log(const char *message)
{
    capture_native(99, (long)message, strlen(message));
}

#ifdef SUNLIGHT_SHM_FOCUSED
static void shm_trace(const char *format, ...)
{
    char message[512];
    va_list args;
    va_start(args, format);
    int length = vsnprintf(message, sizeof message, format, args);
    va_end(args);
    if (length > 0 && length < (int)sizeof message)
        capture_log(message);
}
#define SHM_TRACE(...) shm_trace(__VA_ARGS__)
#else
#define SHM_TRACE(...) fprintf(stderr, __VA_ARGS__)
#endif

static void require(int ok, const char *stage)
{
    if (!ok) {
        SHM_TRACE("[WL-CLIENT] FAIL %s (errno=%d)\n", stage, errno);
        exit(1);
    }
}

#ifdef SUNLIGHT_CANVAS_INPUT
static void hold_for_capture(void)
{
    struct timespec start, now;
    const struct timespec pause = {.tv_nsec = 100000000};
    require(clock_gettime(CLOCK_MONOTONIC, &start) == 0, "capture start");
    do {
        require(nanosleep(&pause, NULL) == 0, "capture hold");
        require(clock_gettime(CLOCK_MONOTONIC, &now) == 0, "capture clock");
    } while ((now.tv_sec - start.tv_sec) * INT64_C(1000000000)
             + now.tv_nsec - start.tv_nsec < INT64_C(5000000000));
}
#elif !defined(SUNLIGHT_SHM_FOCUSED)
static void capture_pause(void)
{
    const struct timespec pause = {.tv_nsec = 10000000};
    require(nanosleep(&pause, NULL) == 0, "capture acknowledgement poll");
}

#include "helios-capture-ack.h"
#endif

static void global(void *data, struct wl_registry *registry, uint32_t name,
                   const char *interface, uint32_t version)
{
    (void)data;
    (void)version;
    if (!strcmp(interface, wl_compositor_interface.name))
        compositor = wl_registry_bind(registry, name, &wl_compositor_interface, 1);
    else if (!strcmp(interface, wl_shm_interface.name))
        shm = wl_registry_bind(registry, name, &wl_shm_interface, 1);
    else if (!strcmp(interface, xdg_wm_base_interface.name))
        shell = wl_registry_bind(registry, name, &xdg_wm_base_interface, 1);
#ifdef SUNLIGHT_CANVAS_INPUT
    else if (!strcmp(interface, wl_seat_interface.name)) {
        seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
        if (seat)
            wl_seat_add_listener(seat, &seat_listener, NULL);
    }
#endif
}

static void global_remove(void *data, struct wl_registry *registry, uint32_t name)
{
    (void)data;
    (void)registry;
    (void)name;
}

static void configure(void *data, struct xdg_surface *surface, uint32_t serial)
{
    (void)data;
    xdg_surface_ack_configure(surface, serial);
#ifdef SUNLIGHT_SHM_FOCUSED
    configured_width = pending_width > 0 ? pending_width : WIDTH;
    configured_height = pending_height > 0 ? pending_height : HEIGHT;
    if (initial_configure_done
        && (configured_width != active_width || configured_height != active_height))
        resize_pending = 1;
    initial_configure_done = 1;
    SHM_TRACE( "[WL-SHM] configure serial=%u size=%dx%d resize=%d\n",
            serial, configured_width, configured_height, resize_pending);
#endif
    configured = 1;
}

static void toplevel_configure(void *data, struct xdg_toplevel *toplevel,
                               int32_t width, int32_t height, struct wl_array *states)
{
    (void)data;
    (void)toplevel;
    (void)states;
#ifdef SUNLIGHT_SHM_FOCUSED
    pending_width = width > 0 ? width : WIDTH;
    pending_height = height > 0 ? height : HEIGHT;
#else
    (void)width;
    (void)height;
#endif
}

static void toplevel_close(void *data, struct xdg_toplevel *toplevel)
{
    (void)data;
    (void)toplevel;
#ifdef SUNLIGHT_SHM_FOCUSED
    closing = 1;
    SHM_TRACE( "[WL-SHM] close received\n");
#else
    require(0, "unexpected toplevel close");
#endif
}

static void release(void *data, struct wl_buffer *buffer)
{
    (void)buffer;
    *(int *)data = 1;
#ifdef SUNLIGHT_SHM_FOCUSED
    ++release_events;
#endif
}

static void frame_done(void *data, struct wl_callback *callback, uint32_t timestamp)
{
    (void)data;
    (void)timestamp;
    wl_callback_destroy(callback);
    done = 1;
#ifdef SUNLIGHT_SHM_FOCUSED
    ++frame_completions;
#endif
}

static void sync_done(void *data, struct wl_callback *callback, uint32_t serial)
{
    (void)data;
    (void)serial;
    wl_callback_destroy(callback);
    synced = 1;
}

static void dispatch(struct wl_display *display, const char *stage)
{
    const struct timespec timeout = {.tv_nsec = 100000000};
    if (wl_display_dispatch_timeout(display, &timeout) < 0) {
        int error = errno;
        const struct wl_interface *interface = NULL;
        uint32_t object = 0;
        uint32_t code = wl_display_get_protocol_error(display, &interface, &object);
        SHM_TRACE("[WL-CLIENT] dispatch failed stage=%s errno=%d display_error=%d protocol=%u object=%u interface=%s\n",
                  stage, error, wl_display_get_error(display), code, object,
                  interface ? interface->name : "-");
        errno = error;
        require(0, stage);
    }
}

static void wait_for(struct wl_display *display, const int *ready,
                     const int *also_ready, const char *stage)
{
    for (unsigned attempt = 0; attempt < 150; ++attempt) {
        if (*ready && (!also_ready || *also_ready))
            return;
        dispatch(display, stage);
    }
    if (!*ready || (also_ready && !*also_ready)) {
        SHM_TRACE("[WL-CLIENT] wait budget exhausted stage=%s primary=%d secondary=%d\n",
                  stage, *ready, also_ready ? *also_ready : -1);
        errno = ETIMEDOUT;
        require(0, stage);
    }
}

#ifdef SUNLIGHT_SHM_FOCUSED
#ifndef SUNLIGHT_SHM_CYCLES
#define SUNLIGHT_SHM_CYCLES 104
#endif
enum { SLOT_COUNT = 4, LIFECYCLE_POOL_BYTES = 331560, CYCLES = SUNLIGHT_SHM_CYCLES };

struct lifecycle_slot {
    struct wl_shm_pool *pool;
    struct wl_buffer *buffer;
    void *map;
    size_t pool_bytes;
    int fd;
    unsigned width, height, sequence, index;
    int released;
};

static uint32_t pattern_hash(const struct lifecycle_slot *slot)
{
    const uint32_t *pixels = slot->map;
    uint32_t hash = 2166136261u;
    for (unsigned row = 0; row < slot->height; ++row)
        for (unsigned col = 0; col < slot->width; ++col) {
            uint32_t pixel = pixels[(OFFSET / 4) + row * slot->width + col];
            hash = (hash ^ pixel) * 16777619u;
        }
    return hash;
}

static uint32_t fill_pattern(struct lifecycle_slot *slot, unsigned sequence,
                             unsigned width, unsigned height)
{
    uint32_t *pixels = (uint32_t *)((char *)slot->map + OFFSET);
    uint32_t marker = 0xff000000u | (((sequence + 1) * 0x2a3b4cu) & 0xffffffu);
    uint32_t body = 0xff000000u | (((sequence + 1) * 0x010307u) & 0xffffffu);
    for (unsigned row = 0; row < height; ++row) {
        for (unsigned col = 0; col < width; ++col) {
            uint32_t pixel;
            if (row < 32 && col < 32)
                pixel = marker;
            else if (row >= height - 32 && col >= width - 32)
                pixel = 0xff000000u | ((marker ^ 0x00ffffffu) & 0xffffffu);
            else
                pixel = body ^ (((row / 16 + col / 16) & 1) ? 0xe0a050u : 0x1070b0u);
            pixels[row * width + col] = pixel;
        }
    }
    slot->width = width;
    slot->height = height;
    slot->sequence = sequence;
    return marker;
}

static void destroy_slot_memory(struct lifecycle_slot *slot)
{
    if (slot->map) {
        require(munmap(slot->map, slot->pool_bytes) == 0, "lifecycle munmap");
        slot->map = NULL;
    }
    if (slot->fd >= 0) {
        require(close(slot->fd) == 0, "lifecycle close memfd");
        slot->fd = -1;
    }
}

static void destroy_buffer_only(struct lifecycle_slot *slot)
{
    if (!slot->buffer)
        return;
    unsigned id = wl_proxy_get_id((struct wl_proxy *)slot->buffer);
    wl_buffer_destroy(slot->buffer);
    SHM_TRACE( "[WL-SHM] buffer-destroyed slot=%u seq=%u id=%u\n",
            slot->index, slot->sequence, id);
    slot->buffer = NULL;
    slot->released = 0;
}

static void destroy_pool_only(struct lifecycle_slot *slot)
{
    if (!slot->pool)
        return;
    unsigned id = wl_proxy_get_id((struct wl_proxy *)slot->pool);
    wl_shm_pool_destroy(slot->pool);
    SHM_TRACE( "[WL-SHM] pool-destroyed slot=%u seq=%u id=%u live-buffer=%d\n",
            slot->index, slot->sequence, id, slot->buffer != NULL);
    slot->pool = NULL;
}

static void destroy_slot(struct lifecycle_slot *slot)
{
    destroy_buffer_only(slot);
    destroy_pool_only(slot);
    destroy_slot_memory(slot);
}

static void make_buffer_only(struct lifecycle_slot *slot, unsigned sequence)
{
    require(slot->pool && slot->map, "buffer replacement backing");
    uint32_t marker = fill_pattern(slot, sequence, slot->width, slot->height);
    slot->buffer = wl_shm_pool_create_buffer(slot->pool, OFFSET, slot->width,
                                            slot->height, slot->width * 4,
                                            WL_SHM_FORMAT_XRGB8888);
    static const struct wl_buffer_listener listener = {release};
    require(slot->buffer && wl_buffer_add_listener(slot->buffer, &listener,
                                                  &slot->released) == 0,
            "lifecycle create replacement buffer");
    slot->released = 0;
    SHM_TRACE(
            "[WL-SHM] buffer-created slot=%u seq=%u id=%u size=%ux%u marker=%08x hash=%08x\n",
            slot->index, sequence,
            wl_proxy_get_id((struct wl_proxy *)slot->buffer), slot->width,
            slot->height, marker, pattern_hash(slot));
}

static void make_slot(struct lifecycle_slot *slot, unsigned sequence,
                      unsigned width, unsigned height)
{
    destroy_slot(slot);
    size_t bytes = OFFSET + (size_t)width * height * 4;
    if (bytes < LIFECYCLE_POOL_BYTES)
        bytes = LIFECYCLE_POOL_BYTES;
    bytes = (bytes + 4095) & ~(size_t)4095;
    slot->fd = memfd_create("wl-lifecycle", MFD_CLOEXEC);
    require(slot->fd >= 0 && ftruncate(slot->fd, bytes) == 0, "lifecycle memfd");
    slot->pool_bytes = bytes;
    slot->map = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, slot->fd, 0);
    require(slot->map != MAP_FAILED, "lifecycle mmap");
    uint32_t marker = fill_pattern(slot, sequence, width, height);
    slot->pool = wl_shm_create_pool(shm, slot->fd, bytes);
    require(slot->pool != NULL, "lifecycle create pool");
    require(wl_display_roundtrip(shm_display) >= 0, "lifecycle pool roundtrip");
    SHM_TRACE(
            "[WL-SHM] pool-created slot=%u seq=%u id=%u fd=%d bytes=%zu size=%ux%u\n",
            slot->index, sequence,
            wl_proxy_get_id((struct wl_proxy *)slot->pool), slot->fd, bytes,
            width, height);
    make_buffer_only(slot, sequence);
    SHM_TRACE( "[WL-SHM] slot-ready slot=%u seq=%u marker=%08x\n",
            slot->index, sequence, marker);
}

static void client_census(struct lifecycle_slot *slots, const char *label,
                          unsigned sequence)
{
    unsigned pools = 0, buffers = 0, fds = 0, maps = 0;
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        pools += slots[index].pool != NULL;
        buffers += slots[index].buffer != NULL;
        fds += slots[index].fd >= 0;
        maps += slots[index].map != NULL;
    }
    SHM_TRACE(
            "[WL-SHM] census %s seq=%u pools=%u buffers=%u fds=%u maps=%u releases=%u frames=%u\n",
            label, sequence, pools, buffers, fds, maps, release_events,
            frame_completions);
}

static void commit_slot(struct wl_display *display, struct wl_surface *surface,
                        struct lifecycle_slot *slot,
                        struct lifecycle_slot *superseded, const char *label,
                        unsigned hold_seconds)
{
    static const struct wl_callback_listener listener = {frame_done};
    require(slot->buffer != NULL, "commit buffer");
    slot->released = done = 0;
    if (superseded && superseded->buffer) {
        superseded->released = 0;
        wl_surface_attach(surface, superseded->buffer, 0, 0);
    }
    wl_surface_attach(surface, slot->buffer, 0, 0);
    wl_surface_damage(surface, 0, 0, slot->width, slot->height);
    struct wl_callback *callback = wl_surface_frame(surface);
    require(callback && wl_callback_add_listener(callback, &listener, NULL) == 0,
            "lifecycle frame listener");
    wl_surface_commit(surface);
    wait_for(display, &slot->released, &done, label);
    if (superseded)
        require(!superseded->released, "uncommitted attachment release");
    SHM_TRACE(
            "[WL-SHM] frame label=%s seq=%u slot=%u buffer=%u size=%ux%u releases=%u frames=%u\n",
            label, slot->sequence, slot->index,
            wl_proxy_get_id((struct wl_proxy *)slot->buffer), slot->width,
            slot->height, release_events, frame_completions);
    if (hold_seconds) {
        struct timespec hold = {.tv_sec = hold_seconds};
        require(nanosleep(&hold, NULL) == 0, "capture hold");
    }
}

static void pending_destroy_test(struct wl_display *display,
                                 struct wl_surface *surface,
                                 struct lifecycle_slot *slot, unsigned sequence)
{
    static const struct wl_callback_listener listener = {frame_done};
    static const struct wl_buffer_listener buffer_listener = {release};
    destroy_buffer_only(slot);
    int temp_released = 0;
    struct wl_buffer *temp = wl_shm_pool_create_buffer(
        slot->pool, OFFSET, slot->width, slot->height, slot->width * 4,
        WL_SHM_FORMAT_XRGB8888);
    require(temp && wl_buffer_add_listener(temp, &buffer_listener, &temp_released) == 0,
            "pending destroy buffer");
    wl_surface_attach(surface, temp, 0, 0);
    wl_buffer_destroy(temp);
    unsigned before = release_events;
    done = 0;
    struct wl_callback *callback = wl_surface_frame(surface);
    require(callback && wl_callback_add_listener(callback, &listener, NULL) == 0,
            "pending destroy frame listener");
    wl_surface_commit(surface);
    wait_for(display, &done, NULL, "pending destroy completion");
    require(release_events == before && !temp_released,
            "destroyed pending buffer received release");
    SHM_TRACE( "[WL-SHM] pending-destroy seq=%u temp-id-destroyed releases=%u\n",
            sequence, release_events);
    make_buffer_only(slot, sequence);
    commit_slot(display, surface, slot, NULL, "after-pending-destroy", 0);
}

static void replace_backing_store(struct wl_display *display,
                                  struct wl_surface *surface,
                                  struct lifecycle_slot *slots)
{
    unsigned old_width = active_width, old_height = active_height;
    active_width = configured_width;
    active_height = configured_height;
    SHM_TRACE( "[WL-SHM] resize begin old=%ux%u new=%ux%u\n",
            old_width, old_height, active_width, active_height);
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        destroy_slot(&slots[index]);
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        make_slot(&slots[index], 1000 + index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "resize four-pair sync");
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        commit_slot(display, surface, &slots[index], NULL, "resized",
                    index == 0 ? 3 : 0);
    SHM_TRACE( "[WL-SHM] resized frames=%u size=%ux%u\n",
            SLOT_COUNT, active_width, active_height);
    resize_pending = 0;
}

static void __attribute__((unused))
lifecycle(struct wl_display *display, struct wl_surface *surface)
{
    struct lifecycle_slot slots[SLOT_COUNT] = {0};
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        slots[index].fd = -1;
        slots[index].index = index;
    }
    const char *mode = getenv("SUNLIGHT_SHM_MODE");
    require(!mode || strcmp(mode, "reuse") == 0 || strcmp(mode, "buffers") == 0 ||
            strcmp(mode, "pools") == 0 || strcmp(mode, "callbacks") == 0 ||
            strcmp(mode, "slots") == 0, "SHM workload mode");
    unsigned pair_count = !mode || strcmp(mode, "slots") == 0 ? SLOT_COUNT : 1;
    active_width = configured_width;
    active_height = configured_height;
    for (unsigned index = 0; index < pair_count; ++index)
        make_slot(&slots[index], index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "initial pairs sync");
    SHM_TRACE("[WL-SHM] initial pairs admitted count=%u mode=%s\n",
              pair_count, mode ? mode : "mixed");
    client_census(slots, "initial", 0);
    for (unsigned index = 0; index < pair_count; ++index)
        commit_slot(display, surface, &slots[index],
                    pair_count > 1 ? &slots[(index + 1) % pair_count] : NULL,
                    "initial", 2);
    if (!mode && getenv("SUNLIGHT_SHM_REQUIRE_RESIZE")) {
        SHM_TRACE("[WL-SHM] awaiting resize\n");
        wait_for(display, &resize_pending, NULL, "native resize configure");
    }
    unsigned sequence = 0;
    for (; sequence < CYCLES && !closing; ++sequence) {
        if (!mode && resize_pending)
            replace_backing_store(display, surface, slots);
        require(wl_display_roundtrip(display) >= 0, "before-cycle census sync");
        client_census(slots, "before", sequence);
        struct lifecycle_slot *slot = &slots[sequence % pair_count];
        if (mode) {
            if (strcmp(mode, "buffers") == 0) {
                destroy_buffer_only(slot);
                make_buffer_only(slot, sequence);
            } else if (strcmp(mode, "pools") == 0 || strcmp(mode, "slots") == 0) {
                make_slot(slot, sequence, active_width, active_height);
            } else if (strcmp(mode, "callbacks") != 0) {
                fill_pattern(slot, sequence, slot->width, slot->height);
            }
            if (strcmp(mode, "callbacks") == 0) {
                static const struct wl_callback_listener listener = {frame_done};
                done = 0;
                struct wl_callback *callback = wl_surface_frame(surface);
                require(callback && wl_callback_add_listener(callback, &listener, NULL) == 0,
                        "callback-only listener");
                wl_surface_commit(surface);
                wait_for(display, &done, NULL, "callback-only completion");
            } else {
                commit_slot(display, surface, slot, NULL, "isolated",
                            sequence == 28 || sequence == 34 ? 2 : 0);
            }
        } else if (sequence == 3) {
            destroy_pool_only(slot);
            SHM_TRACE( "[WL-SHM] pool-destroyed-live-buffer slot=3 seq=%u\n",
                    sequence);
            commit_slot(display, surface, slot, NULL, "pool-destroy-live-buffer", 0);
        } else if (sequence == 4) {
            destroy_buffer_only(slot);
            make_buffer_only(slot, sequence);
            SHM_TRACE( "[WL-SHM] buffer-replaced slot=0 seq=%u\n", sequence);
            commit_slot(display, surface, slot, &slots[1],
                        "pending-replacement", 0);
        } else if (sequence == 5) {
            commit_slot(display, surface, slot, NULL, "reuse-first", 0);
            commit_slot(display, surface, slot, NULL, "reuse-second", 0);
        } else if (sequence == 6) {
            pending_destroy_test(display, surface, slot, sequence);
        } else if (sequence == 7) {
            require(slot->pool == NULL, "destroyed pool unexpectedly live");
            make_slot(slot, sequence, active_width, active_height);
            SHM_TRACE( "[WL-SHM] pool-slot-reclaimed slot=3 seq=%u\n", sequence);
            commit_slot(display, surface, slot, NULL, "pool-reused", 0);
        } else {
            if (sequence >= 8 && sequence % 16 == 8) {
                destroy_slot(slot);
                make_slot(slot, sequence, active_width, active_height);
                SHM_TRACE( "[WL-SHM] pool-replaced slot=0 seq=%u\n", sequence);
            } else if (sequence >= SLOT_COUNT) {
                destroy_buffer_only(slot);
                make_buffer_only(slot, sequence);
                SHM_TRACE( "[WL-SHM] buffer-replaced slot=%u seq=%u\n",
                        sequence % SLOT_COUNT, sequence);
            }
            commit_slot(display, surface, slot, NULL, "cycle",
                        sequence == 50 ? 3 : 0);
        }
        require(wl_display_roundtrip(display) >= 0, "after-cycle census sync");
        client_census(slots, "cycle", sequence + 1);
    }
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        destroy_slot(&slots[index]);
    require(wl_display_roundtrip(display) >= 0, "final destroy sync");
    require(sequence == CYCLES, "requested cycle count");
    client_census(slots, "final", sequence);
    SHM_TRACE(
            "[WL-SHM] lifecycle complete cycles=%u releases=%u frames=%u client_pools=0 client_buffers=0\n",
            sequence, release_events, frame_completions);
}

static void __attribute__((unused))
smoke(struct wl_display *display, struct wl_surface *surface)
{
    struct lifecycle_slot slots[SLOT_COUNT] = {0};
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        slots[index].fd = -1;
        slots[index].index = index;
    }
    active_width = configured_width;
    active_height = configured_height;
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        make_slot(&slots[index], index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "smoke four-pair sync");
    SHM_TRACE( "[WL-SHM] smoke four pairs admitted\n");
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        commit_slot(display, surface, &slots[index],
                    &slots[(index + 1) % SLOT_COUNT], "smoke",
                    index == 0 ? 1 : 0);
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        destroy_slot(&slots[index]);
    require(wl_display_roundtrip(display) >= 0, "smoke destroy sync");
    SHM_TRACE( "[WL-SHM] smoke complete releases=%u frames=%u\n",
            release_events, frame_completions);
}

static void expect_disconnect(struct wl_display *display, const char *label)
{
    for (unsigned attempt = 0; attempt < 20; ++attempt) {
        int flushed = wl_display_flush(display);
        if (flushed < 0 && errno != EAGAIN) {
            SHM_TRACE("[WL-SHM] %s expected disconnect errno=%d\n", label, errno);
            _exit(0);
        }
        struct timespec timeout = {.tv_sec = 1};
        int result = wl_display_dispatch_timeout(display, &timeout);
        if (result < 0) {
            SHM_TRACE( "[WL-SHM] %s expected disconnect errno=%d\n",
                    label, errno);
            _exit(0);
        }
    }
    require(0, label);
}

static void __attribute__((unused))
exhaust_pool(struct wl_display *display, struct wl_surface *surface)
{
    (void)surface;
    struct lifecycle_slot slots[SLOT_COUNT] = {0};
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        slots[index].fd = -1;
        slots[index].index = index;
    }
    active_width = configured_width;
    active_height = configured_height;
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        make_slot(&slots[index], index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "exhaust-pool four-pair sync");
    SHM_TRACE( "[WL-SHM] exhaust-pool four pairs admitted\n");
    int fd = memfd_create("wl-exhaust-pool", MFD_CLOEXEC);
    require(fd >= 0 && ftruncate(fd, LIFECYCLE_POOL_BYTES) == 0,
            "exhaust-pool memfd");
    struct wl_shm_pool *fifth = wl_shm_create_pool(shm, fd, LIFECYCLE_POOL_BYTES);
    require(fifth != NULL, "exhaust-pool fifth pool");
    SHM_TRACE( "[WL-SHM] exhaust-pool fifth pool submitted\n");
    expect_disconnect(display, "exhaust-pool");
}

static void __attribute__((unused))
exhaust_buffer(struct wl_display *display, struct wl_surface *surface)
{
    (void)surface;
    struct lifecycle_slot slots[SLOT_COUNT] = {0};
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        slots[index].fd = -1;
        slots[index].index = index;
    }
    active_width = configured_width;
    active_height = configured_height;
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        make_slot(&slots[index], index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "exhaust-buffer four-pair sync");
    SHM_TRACE( "[WL-SHM] exhaust-buffer four pairs admitted\n");
    struct wl_buffer *fifth = wl_shm_pool_create_buffer(
        slots[0].pool, OFFSET, active_width, active_height, active_width * 4,
        WL_SHM_FORMAT_XRGB8888);
    require(fifth != NULL, "exhaust-buffer fifth buffer");
    SHM_TRACE( "[WL-SHM] exhaust-buffer fifth buffer submitted\n");
    expect_disconnect(display, "exhaust-buffer");
}

static void __attribute__((unused))
disconnect_outstanding(struct wl_display *display, struct wl_surface *surface)
{
    struct lifecycle_slot slots[SLOT_COUNT] = {0};
    for (unsigned index = 0; index < SLOT_COUNT; ++index) {
        slots[index].fd = -1;
        slots[index].index = index;
    }
    active_width = configured_width;
    active_height = configured_height;
    for (unsigned index = 0; index < SLOT_COUNT; ++index)
        make_slot(&slots[index], index, active_width, active_height);
    require(wl_display_roundtrip(display) >= 0, "disconnect four-pair sync");
    wl_surface_attach(surface, slots[0].buffer, 0, 0);
    wl_surface_damage(surface, 0, 0, active_width, active_height);
    wl_surface_commit(surface);
    require(wl_display_roundtrip(display) >= 0, "disconnect roundtrip");
    SHM_TRACE(
            "[WL-SHM] disconnect outstanding pools=4 buffers=4 fds=4 maps=4\n");
    struct timespec pause = {.tv_sec = 1};
    require(nanosleep(&pause, NULL) == 0, "disconnect pause");
    _exit(0);
}
#endif

int main(void)
{
#ifndef SUNLIGHT_SHM_FOCUSED
    static const struct sockaddr_un address = {
        .sun_family = AF_UNIX, .sun_path = "/sunlight/native-unix/wayland-fixture"
    };
#endif
    static const struct wl_registry_listener registry_listener = {global, global_remove};
    static const struct xdg_surface_listener surface_listener = {configure};
    static const struct xdg_toplevel_listener toplevel_listener = {
        .configure = toplevel_configure, .close = toplevel_close
    };
#ifndef SUNLIGHT_SHM_FOCUSED
    static const struct wl_buffer_listener buffer_listener = {release};
    static const struct wl_callback_listener callback_listener = {frame_done};
#endif
    static const struct wl_callback_listener sync_listener = {sync_done};
#ifdef SUNLIGHT_CANVAS
    enum { BUFFER_COUNT = 2 };
#elif !defined(SUNLIGHT_SHM_FOCUSED)
    enum { BUFFER_COUNT = 1 };
    static const uint32_t colors[][2] = {{0x28dcff, 0x125dd4}, {0xffcb32, 0xd42409}};
#endif
    SHM_TRACE( "[WL-LIB] entered main\n");
#ifdef SUNLIGHT_SHM_FOCUSED
    struct wl_display *display = wl_display_connect(NULL);
    require(display != NULL, "authenticated Wayland connect");
    shm_display = display;
#else
    static const struct timespec retry = {.tv_nsec = 100000000};
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    require(fd >= 0, "socket");
    int status = -1;
    for (unsigned attempt = 0; attempt < 150 && status != 0; ++attempt) {
        status = connect(fd, (const struct sockaddr *)&address, sizeof address);
        if (status != 0)
            nanosleep(&retry, NULL);
    }
    require(status == 0, "connect");
    struct wl_display *display = wl_display_connect_to_fd(fd);
    require(display != NULL, "wl_display_connect_to_fd");
#endif
    struct wl_registry *registry = wl_display_get_registry(display);
    require(registry && wl_registry_add_listener(registry, &registry_listener, NULL) == 0,
            "registry listener");
    struct wl_callback *sync = wl_display_sync(display);
    require(sync && wl_callback_add_listener(sync, &sync_listener, NULL) == 0, "registry sync");
    wait_for(display, &synced, NULL, "registry dispatch");
    require(compositor && shm && shell, "registry");
    SHM_TRACE( "[WL-LIB] discovered compositor, shm and xdg-shell\n");

    struct wl_surface *surface = wl_compositor_create_surface(compositor);
    require(surface != NULL, "create surface");
#ifdef SUNLIGHT_CANVAS_INPUT
    require(seat != NULL, "missing wl_seat global");
    pointer_target = surface;
#endif
    struct xdg_surface *xdg = xdg_wm_base_get_xdg_surface(shell, surface);
    require(xdg && xdg_surface_add_listener(xdg, &surface_listener, NULL) == 0,
            "xdg surface");
    struct xdg_toplevel *toplevel = xdg_surface_get_toplevel(xdg);
    require(toplevel && xdg_toplevel_add_listener(toplevel, &toplevel_listener, NULL) == 0,
            "xdg toplevel");
    wl_surface_commit(surface);
    wait_for(display, &configured, NULL, "initial configure");
#ifdef SUNLIGHT_CANVAS_INPUT
    require(pointer != NULL, "missing wl_pointer");
#endif
    require(wl_display_flush(display) >= 0, "flush ack");
    SHM_TRACE( "[WL-LIB] acknowledged configure\n");

#ifdef SUNLIGHT_SHM_LIFECYCLE
    lifecycle(display, surface);
#elif defined(SUNLIGHT_SHM_SMOKE)
    smoke(display, surface);
#elif defined(SUNLIGHT_SHM_EXHAUST_POOL)
    exhaust_pool(display, surface);
#elif defined(SUNLIGHT_SHM_EXHAUST_BUFFER)
    exhaust_buffer(display, surface);
#elif defined(SUNLIGHT_SHM_DISCONNECT)
    disconnect_outstanding(display, surface);
#endif
#if defined(SUNLIGHT_SHM_LIFECYCLE) || defined(SUNLIGHT_SHM_SMOKE)
    xdg_toplevel_destroy(toplevel);
    xdg_surface_destroy(xdg);
    wl_surface_destroy(surface);
    require(wl_display_roundtrip(display) >= 0, "normal window closure");
    wl_display_disconnect(display);
#elif defined(SUNLIGHT_SHM_FOCUSED)
    require(0, "focused variant returned");
#else
    fd = memfd_create("wl-lib-probe", MFD_CLOEXEC);
    require(fd >= 0 && ftruncate(fd, POOL) == 0, "memfd size");
    void *map = mmap(NULL, POOL, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    require(map != MAP_FAILED, "mmap");
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, POOL);
    require(pool && wl_display_flush(display) >= 0, "create_pool flush");
    close(fd);
    struct wl_buffer *buffers[BUFFER_COUNT];
    int released[BUFFER_COUNT];
    for (unsigned slot = 0; slot < BUFFER_COUNT; ++slot) {
        released[slot] = 1;
        buffers[slot] = wl_shm_pool_create_buffer(
            pool, OFFSET + slot * FRAME_BYTES, WIDTH, HEIGHT, STRIDE, WL_SHM_FORMAT_XRGB8888);
        require(buffers[slot] && wl_buffer_add_listener(buffers[slot], &buffer_listener,
                                                       &released[slot]) == 0,
                "buffer listener");
    }
    for (unsigned frame = 0; frame < 2; ++frame) {
        unsigned slot = frame % BUFFER_COUNT;
        require(released[slot], "buffer available for paint");
        uint32_t *pixels = (uint32_t *)((char *)map + OFFSET + slot * FRAME_BYTES);
#ifdef SUNLIGHT_CANVAS
        uint32_t checksum;
#ifdef SUNLIGHT_CANVAS_INPUT
        unsigned paint = 2 + counter;
#else
        unsigned paint = frame;
#endif
        require(sunlight_wayland_paint(pixels, WIDTH, HEIGHT, STRIDE / 4, paint, &checksum),
                "Canvas XRGB8888 layout");
        SHM_TRACE( "[WL-CANVAS] frame=%u buffer=%u hash=%08x stride=%u XRGB8888\n",
                frame + 1, wl_proxy_get_id((struct wl_proxy *)buffers[slot]), checksum, STRIDE);
#else
        for (unsigned y = 0; y < HEIGHT; ++y)
            for (unsigned x = 0; x < WIDTH; ++x)
                pixels[y * WIDTH + x] = x >= 104 && x < 152 && y >= 60 && y < 100
                    ? 0xffffff : colors[frame][((frame ? y : x) / 16) % 2];
#endif
        released[slot] = done = 0;
        wl_surface_attach(surface, buffers[slot], 0, 0);
        wl_surface_damage(surface, 0, 0, WIDTH, HEIGHT);
        struct wl_callback *callback = wl_surface_frame(surface);
        require(callback && wl_callback_add_listener(callback, &callback_listener, NULL) == 0,
                "frame listener");
        wl_surface_commit(surface);
        wait_for(display, &released[slot], &done, "frame dispatch");
        SHM_TRACE( "[WL-LIB] frame %u released and callback completed\n", frame + 1);
#ifdef SUNLIGHT_CANVAS_INPUT
        hold_for_capture();
        if (frame == 0) {
            synced = 0;
            sync = wl_display_sync(display);
            require(sync && wl_callback_add_listener(sync, &sync_listener, NULL) == 0,
                    "pointer fixture sync listener");
            wait_for(display, &clicked, &synced, "pointer button dispatch / hit test");
        }
#else
        capture_ack(frame + 1);
#endif
    }
#ifdef SUNLIGHT_CANVAS_INPUT
    wl_pointer_destroy(pointer);
    wl_seat_destroy(seat);
#endif
    wl_display_disconnect(display);
#ifndef SUNLIGHT_CANVAS_INPUT
    capture_ack(3);
#endif
    munmap(map, POOL);
#endif
    return 0;
}
