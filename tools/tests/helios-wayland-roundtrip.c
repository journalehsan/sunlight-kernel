#define _GNU_SOURCE
#include <sys/mman.h>
#include <unistd.h>
#include <time.h>
#include "xdg-shell-client-protocol.h"
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <wayland-client.h>

static struct wl_compositor *compositor;
static int exercise;
static struct xdg_wm_base *shell;
static int sizes;
static struct wl_shm *shm;

static void global(void *data, struct wl_registry *registry, uint32_t name,
                   const char *interface, uint32_t version)
{
    (void)registry;
    if (exercise && !strcmp(interface, "wl_compositor"))
        compositor = wl_registry_bind(registry, name, &wl_compositor_interface, 1);
    if (sizes >= 2 && !strcmp(interface, "wl_shm"))
        shm = wl_registry_bind(registry, name, &wl_shm_interface, 1);
    if (sizes && !strcmp(interface, "xdg_wm_base"))
        shell = wl_registry_bind(registry, name, &xdg_wm_base_interface, 1);
    unsigned *seen = data;
    static const char *const required[] = {"wl_compositor", "wl_shm", "xdg_wm_base"};
    for (unsigned index = 0; index < 3; ++index)
        if (version && !strcmp(required[index], interface))
            *seen |= 1u << index;
    fprintf(stderr, "global %u %s %u\n", name, interface, version);
}

static void removed(void *data, struct wl_registry *registry, uint32_t name)
{
    (void)data;
    (void)registry;
    (void)name;
}

struct observed {
    int width, height;
    uint32_t serial;
};

static void configure(void *data, struct xdg_toplevel *top, int32_t width,
                      int32_t height, struct wl_array *states)
{
    (void)top;
    (void)states;
    struct observed *obs = data;
    obs->width = width;
    obs->height = height;
}

static void serial(void *data, struct xdg_surface *surface, uint32_t value)
{
    ((struct observed *)data)->serial = value;
    xdg_surface_ack_configure(surface, value);
}

static int constraints(struct wl_display *display, int mode)
{
    static const struct xdg_toplevel_listener tl = {.configure = configure};
    static const struct xdg_surface_listener sl = {.configure = serial};
    struct wl_surface *surface[2];
    struct xdg_surface *xdg[2];
    struct xdg_toplevel *top[2];
    struct observed obs[2] = {0};
    for (int i = 0; i < 2; i++) {
        surface[i] = wl_compositor_create_surface(compositor);
        xdg[i] = xdg_wm_base_get_xdg_surface(shell, surface[i]);
        top[i] = xdg_surface_get_toplevel(xdg[i]);
        xdg_surface_add_listener(xdg[i], &sl, &obs[i]);
        xdg_toplevel_add_listener(top[i], &tl, &obs[i]);
    }
    uint32_t expected_id = wl_proxy_get_id((struct wl_proxy *)top[0]);
    xdg_toplevel_set_min_size(top[0], 378, 291);
    xdg_toplevel_set_max_size(top[0], 500, 400);
    xdg_toplevel_set_min_size(top[1], 0, 320);
    xdg_toplevel_set_max_size(top[1], 210, 0);
    int ok = wl_display_roundtrip(display) >= 0 && !obs[0].serial && !obs[1].serial;
    if (mode == 5) xdg_toplevel_set_min_size(top[0], -1, 0);
    if (mode == 6) xdg_toplevel_set_max_size(top[0], 0, -1);
    if (mode == 7) xdg_toplevel_set_max_size(top[0], 377, 0);
    if (mode == 8) xdg_toplevel_set_min_size(top[0], 0, 401);
    wl_surface_commit(surface[0]);
    if (mode == 4) wl_surface_commit(surface[0]);
    wl_surface_commit(surface[1]);
    int result = wl_display_roundtrip(display);
    if (mode != 4) {
        const struct wl_interface *iface = NULL;
        uint32_t id = 0;
        uint32_t code = wl_display_get_protocol_error(display, &iface, &id);
        ok &= result < 0 && wl_display_get_error(display) == EPROTO &&
              iface == &xdg_toplevel_interface && id == expected_id &&
              code == XDG_TOPLEVEL_ERROR_INVALID_SIZE;
    } else {
        ok &= result >= 0 && obs[0].serial && obs[1].serial &&
              obs[0].serial != obs[1].serial && obs[0].width == 378 &&
              obs[0].height == 291 && obs[1].width == 210 && obs[1].height == 320;
        xdg_toplevel_set_min_size(top[0], 0, 291);
        xdg_toplevel_set_max_size(top[0], 500, 0);
        wl_surface_commit(surface[0]);
        xdg_toplevel_set_min_size(top[0], 378, 0);
        xdg_toplevel_set_max_size(top[0], 0, 400);
        wl_surface_commit(surface[0]);
    }
    for (int i = 0; i < 2; i++) {
        if (mode == 4) {
            struct wl_callback *pending = wl_surface_frame(surface[i]);
            xdg_toplevel_destroy(top[i]);
            xdg_surface_destroy(xdg[i]);
            wl_surface_destroy(surface[i]);
            wl_callback_destroy(pending);
        } else {
            wl_proxy_destroy((struct wl_proxy *)top[i]);
            wl_proxy_destroy((struct wl_proxy *)xdg[i]);
            wl_proxy_destroy((struct wl_proxy *)surface[i]);
        }
    }
    wl_proxy_destroy((struct wl_proxy *)shell);
    wl_compositor_destroy(compositor);
    compositor = NULL;
    shell = NULL;
    if (mode == 4) ok &= wl_display_roundtrip(display) >= 0;
    return ok ? 0 : -1;
}

static void released(void *data, struct wl_buffer *buffer)
{
    (void)buffer;
    ++*(unsigned *)data;
}

static int drag(struct wl_display *display, int mode)
{
    static const struct xdg_toplevel_listener tl = {.configure = configure};
    static const struct xdg_surface_listener sl = {.configure = serial};
    struct observed obs = {0};
    struct wl_surface *surface = wl_compositor_create_surface(compositor);
    struct xdg_surface *xdg = xdg_wm_base_get_xdg_surface(shell, surface);
    struct xdg_toplevel *top = xdg_surface_get_toplevel(xdg);
    xdg_toplevel_add_listener(top, &tl, &obs);
    xdg_surface_add_listener(xdg, &sl, &obs);
    xdg_toplevel_set_title(top, "Size fixture");
    xdg_toplevel_set_min_size(top, 220, 120);
    xdg_toplevel_set_max_size(top, 256, 160);
    wl_surface_commit(surface);
    if (wl_display_roundtrip(display) < 0 || !obs.serial || obs.width != 256 || obs.height != 160)
        return -1;
    if (mode == 13) {
        wl_surface_attach(surface, NULL, 0, 0);
        wl_surface_commit(surface);
        if (wl_display_roundtrip(display) < 0) return -1;
    }
    if (mode == 14) {
        wl_surface_attach(surface, (struct wl_buffer *)top, 0, 0);
        int result = wl_display_roundtrip(display);
        return result < 0 ? 0 : -1;
    }
    if (mode == 11 || mode == 12) {
        uint32_t expected_id = wl_proxy_get_id((struct wl_proxy *)xdg);
        xdg_surface_set_window_geometry(xdg, -8, -4, mode == 11 ? 0 : -1, 160);
        int result = wl_display_roundtrip(display);
        const struct wl_interface *iface = NULL;
        uint32_t id = 0;
        uint32_t code = wl_display_get_protocol_error(display, &iface, &id);
        wl_proxy_destroy((struct wl_proxy *)top);
        wl_proxy_destroy((struct wl_proxy *)xdg);
        wl_proxy_destroy((struct wl_proxy *)surface);
        wl_proxy_destroy((struct wl_proxy *)shell);
        wl_shm_destroy(shm);
        wl_compositor_destroy(compositor);
        return result < 0 && wl_display_get_error(display) == EPROTO &&
               iface == &xdg_surface_interface && id == expected_id &&
               code == XDG_SURFACE_ERROR_INVALID_SIZE ? 0 : -1;
    }
    if (wl_display_flush(display) < 0) { perror("flush configure ack"); return -1; }
    const size_t bytes = 256 * 160 * sizeof(uint32_t);
    int fd = memfd_create("size-drag", MFD_CLOEXEC);
    if (fd < 0 || ftruncate(fd, bytes) < 0) return -1;
    uint32_t *pixels = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED) return -1;
    for (size_t index = 0; index < bytes / sizeof(*pixels); index++) pixels[index] = 0xffda17ac;
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, bytes);
    if (!pool || wl_display_flush(display) < 0) { perror("flush shm pool"); return -1; }
    struct wl_buffer *buffer = wl_shm_pool_create_buffer(pool, 0, 256, 160, 1024, WL_SHM_FORMAT_XRGB8888);
    unsigned releases = 0;
    static const struct wl_buffer_listener listener = {.release = released};
    if (mode == 13) wl_buffer_add_listener(buffer, &listener, &releases);
    wl_surface_attach(surface, buffer, 0, 0);
    wl_surface_damage(surface, 0, 0, 256, 160);
    wl_surface_commit(surface);
    int result = wl_display_roundtrip(display);
    if (mode == 13) {
        if (result < 0 || releases != 1) return -1;
        wl_surface_commit(surface);
        wl_surface_attach(surface, buffer, 0, 0);
        wl_surface_attach(surface, NULL, 0, 0);
        wl_surface_attach(surface, NULL, 0, 0);
        if (wl_display_roundtrip(display) < 0 || releases != 1) return -1;
        uint32_t previous = obs.serial;
        wl_surface_commit(surface);
        if (wl_display_roundtrip(display) < 0 || obs.serial != previous) return -1;
        wl_surface_commit(surface);
        if (wl_display_roundtrip(display) < 0 || obs.serial == previous) return -1;
        wl_surface_attach(surface, NULL, 0, 0);
        wl_surface_attach(surface, buffer, 0, 0);
        wl_surface_commit(surface);
        if (wl_display_roundtrip(display) < 0 || releases != 2) return -1;
    }
    if (mode == 10 && result >= 0) {
        xdg_surface_set_window_geometry(xdg, -8, -4, 256, 160);
        result = wl_display_roundtrip(display);
        if (result >= 0) {
            xdg_surface_set_window_geometry(xdg, 8, 4, 240, 150);
            wl_surface_commit(surface);
            result = wl_display_roundtrip(display);
        }
        if (result >= 0) {
            xdg_surface_set_window_geometry(xdg, -8, -4, 256, 160);
            wl_surface_commit(surface);
            result = wl_display_roundtrip(display);
        }
        if (result >= 0) {
            struct wl_buffer *replacement = wl_shm_pool_create_buffer(
                pool, 0, 256, 160, 1024, WL_SHM_FORMAT_XRGB8888);
            wl_surface_attach(surface, replacement, 0, 0);
            wl_surface_commit(surface);
            result = wl_display_roundtrip(display);
            wl_proxy_destroy((struct wl_proxy *)replacement);
        }
    }
    struct timespec start, now, interval = {.tv_nsec = 20000000};
    if (mode == 10 && result >= 0) {
        struct observed other_obs = {0};
        struct wl_surface *other = wl_compositor_create_surface(compositor);
        struct xdg_surface *other_xdg = xdg_wm_base_get_xdg_surface(shell, other);
        struct xdg_toplevel *other_top = xdg_surface_get_toplevel(other_xdg);
        xdg_toplevel_add_listener(other_top, &tl, &other_obs);
        xdg_surface_add_listener(other_xdg, &sl, &other_obs);
        wl_surface_commit(other);
        if (wl_display_roundtrip(display) < 0 || !other_obs.serial) return -1;
        xdg_surface_set_window_geometry(other_xdg, 12, 9, 180, 110);
        wl_surface_attach(other, buffer, 0, 0);
        wl_surface_damage(other, 0, 0, 256, 160);
        wl_surface_commit(other);
        if (wl_display_roundtrip(display) < 0) return -1;
        wl_surface_attach(surface, buffer, 0, 0);
        wl_surface_commit(surface);
        if (wl_display_roundtrip(display) < 0) return -1;
        xdg_toplevel_destroy(other_top);
        xdg_surface_destroy(other_xdg);
        wl_surface_destroy(other);
        result = wl_display_roundtrip(display);
    }
    if (clock_gettime(CLOCK_MONOTONIC, &start)) return -1;
    do {
        nanosleep(&interval, NULL);
        if (clock_gettime(CLOCK_MONOTONIC, &now)) return -1;
    } while (mode == 9 && result >= 0 && now.tv_sec - start.tv_sec < 75);
    xdg_toplevel_destroy(top);
    xdg_surface_destroy(xdg);
    wl_surface_destroy(surface);
    if (wl_display_roundtrip(display) < 0) result = -1;
    wl_proxy_destroy((struct wl_proxy *)buffer);
    wl_proxy_destroy((struct wl_proxy *)pool);
    wl_proxy_destroy((struct wl_proxy *)shell);
    wl_shm_destroy(shm);
    wl_compositor_destroy(compositor);
    munmap(pixels, bytes);
    close(fd);
    return result;
}

static int run(int mode)
{
    unsigned seen = 0;
    static const struct wl_registry_listener listener = {global, removed};
    struct wl_display *display = wl_display_connect(NULL);
    if (!display) {
        perror("wl_display_connect");
        return 1;
    }
    struct wl_registry *registry = wl_display_get_registry(display);
    int dispatched = -1;
    if (registry && wl_registry_add_listener(registry, &listener, &seen) == 0)
        dispatched = wl_display_roundtrip(display);
    if (dispatched >= 0 && sizes >= 2 && shm && shell && compositor) dispatched = drag(display, mode);
    else if (dispatched >= 0 && sizes == 1 && shell && compositor) dispatched = constraints(display, mode);
    else if (dispatched >= 0 && mode && compositor && !sizes) {
        struct wl_surface *first = wl_compositor_create_surface(compositor);
        struct wl_surface *second = wl_compositor_create_surface(compositor);
        struct wl_region *region = wl_compositor_create_region(compositor);
        if (mode == 1) {
            wl_surface_set_input_region(first, region);
            wl_surface_commit(first);
            wl_region_add(region, -4, -4, 12, 12);
            wl_region_add(region, 4, 4, 8, 8);
            wl_region_subtract(region, 1, 1, 3, 4);
            wl_surface_set_input_region(first, region);
            wl_surface_set_opaque_region(second, region);
            wl_region_subtract(region, -4, -4, 16, 16);
            wl_region_destroy(region);
            wl_surface_commit(first);
            wl_surface_commit(second);
            wl_surface_set_input_region(first, NULL);
            wl_surface_set_opaque_region(second, NULL);
            wl_surface_commit(first);
            wl_surface_commit(second);
            wl_surface_destroy(first);
            wl_surface_destroy(second);
        } else if (mode == 2) {
            wl_surface_set_input_region(first, (struct wl_region *)second);
        } else {
            for (int index = 0; index <= 64; ++index)
                wl_region_add(region, index * 2, 0, 1, 1);
        }
        dispatched = wl_display_roundtrip(display);
        if (mode != 1) dispatched = dispatched < 0 ? 0 : -1;
        if (mode != 1) {
            wl_proxy_destroy((struct wl_proxy *)region);
            wl_proxy_destroy((struct wl_proxy *)first);
            wl_proxy_destroy((struct wl_proxy *)second);
        }
        wl_compositor_destroy(compositor);
        compositor = NULL;
    } else if (mode) dispatched = -1;
    if (registry)
        wl_registry_destroy(registry);
    wl_display_disconnect(display);
    fprintf(stderr, "roundtrip=%d globals_mask=%u\n", dispatched, seen);
    return dispatched < 0 || seen != 7;
}

int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "unknown")) {
        exercise = 1;
        sizes = 3;
        return run(14);
    }
    if (argc == 2 && !strcmp(argv[1], "attach")) {
        exercise = 1;
        sizes = 3;
        return run(13);
    }
    if (argc == 2 && !strcmp(argv[1], "drag")) {
        exercise = 1;
        sizes = 2;
        return run(9);
    }
    if (argc == 2 && !strcmp(argv[1], "geometry")) {
        exercise = 1;
        sizes = 3;
        return run(10) || run(11) || run(12);
    }
    sizes = argc == 2 && !strcmp(argv[1], "sizes");
    if (sizes) {
        exercise = 1;
        return run(4) || run(5) || run(6) || run(7) || run(8) || run(4);
    }
    exercise = argc == 2 && !strcmp(argv[1], "regions");
    if (!exercise) return run(0);
    return run(1) || run(2) || run(3) || run(1);
}
