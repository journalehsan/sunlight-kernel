#include <stdio.h>
#include <string.h>
#include <wayland-client.h>

static void global(void *data, struct wl_registry *registry, uint32_t name,
                   const char *interface, uint32_t version)
{
    (void)registry;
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

int main(void)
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
    if (registry)
        wl_registry_destroy(registry);
    wl_display_disconnect(display);
    fprintf(stderr, "roundtrip=%d globals_mask=%u\n", dispatched, seen);
    return dispatched < 0 || seen != 7;
}
