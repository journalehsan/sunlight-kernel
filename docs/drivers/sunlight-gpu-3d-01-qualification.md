# SUNLIGHT-GPU-3D-01 · Native VirtIO GPU foundation

## EXISTING-GRAPHICS-ARCHITECTURE

The path starts in [kernel boot](../../kernel/src/main.rs) with modern PCI
discovery, BAR mappings, boot-owned DMA pages and two split virtqueues.
[Display](../../services/sunlight-display/src/main.rs) maps window SHM
capabilities, composites in Ring 3 and presents its page-aligned back buffer
through [GPU proxy calls 119–124](../../ipc/src/lib.rs). The
[kernel proxy](../../kernel/src/arch/x86_64/syscall.rs) assigns desktop 1,
cursor 2 and native TTY 3. It translates backing and serializes device access.
Desktop presentation uses TRANSFER_TO_HOST_2D and RESOURCE_FLUSH. Cursor
commands use a separate queue. No change to client IPC, SHM access, session
switching, Limine or SVGA ownership.

Display chooses whether to run the experiment. Only the authenticated
Display image may use nonzero selectors of call 119. Selector zero still
returns dimensions for both existing owners. No arbitrary command, resource
ID, physical address, shader or client context can be passed through the
[extension](../../ipc/src/gpu_3d.rs). The kernel needs the existing MMIO,
DMA and queue lock for the entire transaction so a caller cannot leave a
live handle between calls.

## BACKEND-AVAILABILITY

Arch QEMU 11.1.4-1 offers virtio-vga-gl and virtio-gpu-gl-pci with
virglrenderer 1.3.0-2. The VGA variant preserves firmware display.
See the [QEMU GPU guide](https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html),
installed virgl/virglrenderer.h (cap set, context and submit interfaces)
and [Mesa VirGL protocol](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/virtio/virtio-gpu/virgl_protocol.h).

The GL run used EGL headless on /dev/dri/renderD128. GBM eglinfo -B
identified Mesa Intel Iris Xe Graphics (ADL GT2). In the final GL OVMF VNC run the
QEMU process's fdinfo showed drm-driver i915, PCI 0000:00:02.0 and
drm-engine-render 42,546,088 ns. This is hardware-backed host rendering.
The counter covers the process and cannot time the triangle alone. KVM
is separate CPU acceleration. No software renderer was forced.

## FEATURE-NEGOTIATION

Following [VirtIO 1.4 §§3.1, 4.1 and 5.7](https://docs.oasis-open.org/virtio/virtio/v1.4/cs01/virtio-v1.4-cs01.html),
the driver requires VERSION_1, accepts only offered VIRGL on page zero
and checks FEATURES_OK. Previously it masked VIRGL and echoed other low
bits. CONTEXT_INIT, blobs, packed queues, Venus and native contexts are
outside this path. Legacy context_init remains zero.

## CAPABILITY-DISCOVERY

Read num_capsets at device-config offset 12 when the PCI capability covers
16 bytes. Display bounds enumeration to 64 and queries GET_CAPSET_INFO by
index. Only VirGL ID 1 version 1 is fetched via GET_CAPSET. Other IDs are
metadata only. Missing support skips the experiment. No GL version is
inferred from a capset version.

| Device | VIRGL | num_capsets | GET_CAPSET_INFO (ID, max version, max bytes) |
| --- | --- | --- | --- |
| virtio-vga | false | 0 | none |
| virtio-vga-gl | true | 2 | VirGL (1, 1, 308) and VirGL2 (2, 2, 1408) |

## CONTEXT-LIFECYCLE

The [driver transaction](../../sunlight-virtio/src/gpu/probe.rs) uses context
1 (debug name sun3) and temporary resource 4. Context IDs and resource IDs
occupy separate namespaces. Display requests a control clear and a fresh
draw transaction, reusing the same IDs. Each creates a 16×16 BGRA8 render
target, attaches the last 1024 bytes of the existing command page, attaches
the resource to the context and submits a fixed VirGL packet. A fenced
TRANSFER_FROM_HOST_3D precedes CPU readback. The driver checks response
type, used descriptor, length and returned fence.

## FIRST-3D-RENDER

The control clears to opaque red. The draw adds a vertex-ID TGSI vertex
shader and constant green fragment shader. The projected vertices are
(2,2), (14,2), (2,14). No CPU paint or desktop overlay supplies the result.
The readback digest starts at 0x811c9dc5. For each of 256 row-major u32
pixels, XOR the word then multiply by 0x01000193 modulo 2³². Display also
receives pixels (0,0) and (5,5).

Native serial evidence matches the red-only control and the green
triangle covering 66 pixel centers (x ≥ 2, y ≥ 2, x + y < 15).
QEMU traced 76 and 648 bytes of SUBMIT_3D data respectively. This is an
offscreen render. It is independent of the desktop scanout and does not
expose an application graphics API.

```text
[GPU3D] draw=false hash=b5cfd1c5 corner=ffff0000 inside=ffff0000 released
[GPU3D] draw=true hash=b4ff81c5 corner=ffff0000 inside=ff00ff00 released
```

## RESOURCE-SETTLEMENT

Detach from the context, detach backing, unref the target and destroy the
context. A command error unwinds completed stages. Unconfirmed teardown
blocks another probe. A timeout retires the device to avoid late DMA into
reused scratch. There is no automatic reset or recovery in this case.
The probe allocates no new PMM pages or persistent SHM mappings. This
qualifies command-level settlement on the success path. It does not measure
host allocator reclamation or inject a lost completion.

## 2D-COMPATIBILITY

Both devices presented 1280×800 desktop resource 1, flushed 2D damage
after pointer input and restored TTY resource 3 on Ctrl+F1. The ordinary
desktop was captured by QMP. EGL headless returned “no surface” from
screendump even with VNC enabled. Reading the raw 1280×800 framebuffer
from the local QEMU VNC Unix socket showed the graphical desktop and Home
icon. That capture verifies 2D presentation only.

The [relative-pointer regression](../GUI/VM_DISPLAY_POLICY.md) remains
relevant. The host can hide its sprite while grabbed. Display keeps
cursor_mode=software by default. A separate throwaway build enabled
hw_cursor_active in the successful scanout branch, called the existing
upload_hw_cursor_if_needed and move_hw_cursor(640, 400), then exercised
pointer input. The change was removed before the final build. Both
ordinary SeaBIOS and GL OVMF returned uploaded=true moved=true, traced
the following commands and reached guest S5. This demonstrates queue
operation only. Visibility under a host grab remains unqualified.

```text
virtio_gpu_update_cursor scanout 0, x 0, y 0, update, res 0x2
virtio_gpu_update_cursor scanout 0, x 640, y 400, move, res 0x0
```

## NATIVE-QUALIFICATION

2026-12-16. Diskless KVM, host CPU, 2 vCPUs, 4096 MiB, no NIC.
The [gate](../../tools/test_gpu_3d.py) reuses the desktop/TTY test harness.
It checks the installed backend's capset tuple, both readbacks and ordered
QEMU trace events. It logs in, switches to the desktop and back, issues
shutdown from the native shell and requires the guest ACPI S5 marker and
QMP shutdown state before terminating the stopped VM.

```sh
mkdir -p target/g3
cargo build -p sunlight-kernel
tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/g3/final.iso
python3 tools/test_gpu_3d.py target/g3/final.iso --out target/gpu-3d-bios
python3 tools/test_gpu_3d.py target/g3/final.iso --ovmf --out target/gpu-3d-q35
```

Final ISO SHA-256
`7895d5978c3b535d8b6ae8eb9eaab237d698a8510100f62b1d0b83287c616b39`.

SeaBIOS and Q35 OVMF each passed both variants on the final image. The GL OVMF capture
also passed on the default PC machine. Evidence remains local under
target/gpu-3d-bios/{ordinary,virgl} and target/gpu-3d-q35/{ordinary,virgl} (command.json, serial.log, gpu.trace,
qemu.log, desktop.ppm or drm.txt), target/g3/gl7 (VNC capture and DRM
sample), target/g3/flat6b and target/g3/gl6 (cursor runs).

The remaining exception concerns ordinary OVMF on the default PC machine. It initially
booted a clear-only build, then intermittently failed before kernel entry.
On the final ISO it reported DVD “Not Found” and “No bootable option or
device was found.” The guest login wait timed out. The same ISO on Q35
with explicit DVD boot order reached the ordinary desktop and guest S5.
The Q35 repeat took over a minute to leave firmware but completed within the gate timeout. The gate uses those two settings together for OVMF. Neither the root
cause nor an isolated fix for the original firmware path is established.
