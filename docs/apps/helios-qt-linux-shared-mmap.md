# HELIOS-QT-30: Linux immutable shared file mappings

The release musl fixture completes Linux syscall 9 with a null hint, length
18,664, PROT_READ, MAP_SHARED, fd 4 and offset zero. The second view starts
at file offset 4,096. These are original physical frames of the sealed VFS
generation. Neither view is an eager private copy.

**Implementation.** Linux dispatch selects the service-backed descriptor before
private-file population. First admission checks descriptor read rights, flags,
protection, alignment, length and the transport batch limit. On syscall replay
the pending publication supplies its original token and registration epoch.
VFS validates the description and sealed inode range. The existing QT-29
installer checks the tail, installs the leaves and transfers lifetime to the VM
ledger. Failed installation queues release. Writable shared file admission is
denied; the VFS declines mutable backing. The memfd path is separate.

**Guest qualification.** In the authenticated login run, the musl fixture
compared every byte, checked zeroes to the end of the last page, closed its
descriptors, split the original mapping, and verified the surviving views.
Both writable mmap and mprotect escalation returned EACCES. A disposable
process then stored to 0x300000000: the hardware reported a present-page
write protection violation from user mode. PID 38 exited 139 and was reaped
(691 frames, 14 page tables). Another process replaced its image with
/bin/hello-linux while views were live. Both storage leases settled, both
parents were vacant with no unresolved obligations, and QEMU exited 0 after S5.

In the separate one-vCPU turnover run, two musl processes retained different
generations across replacement and retirement. For each generation the four
offset-view frames equalled the last four of the full view. The generations
had disjoint frames. The first installation returned ENOMEM after two actual
PTE writes; the VM verified rollback and VFS acknowledged release before
retry. All five acquisitions (including the failed installation) received
release acknowledgements. Final counts were zero for backing obligations,
regions, PMM references and both child frame owners. Both leases settled
and QEMU exited 0 after S5. QT-29's separate 1/2/4-vCPU results stand.

**Reproduction.** Build the release kernel with ordinary features and
SUNLIGHT_QT27_CASE=linux for the login fixture. Compile
tools/helios-dynamic-elf/shared-file-map.c with musl-gcc and apply
tools/stamp_helios_elf.sh to the fixture. Put it at /mapguest in a copy of
the QT-16 auxiliary FAT disk. Update /boot/sunlight-kernel.elf in a copy of
the qualified boot disk. Use runtime-publication-guest.py with --linux-mmap
and --accel kvm. For turnover, use SUNLIGHT_QT27=1 and
SUNLIGHT_QT27_CASE=linux-cycle; init coordinates the two Linux children.
The application profile uses SUNLIGHT_QT27_CASE=wayland and --qalculate.
Only the manifest-pinned platform plugin is staged in tmpfs.

**Historical and separate failures.** An unstamped development fixture was
classified as a native ELF. A fresh firmware-variable run timed out before the
kernel started. Dynamic exec replacement with /mnt/muslprobe was rejected as
an invalid ELF; dynamic musl launch and static exec replacement are separate
gates. The first plugin deployment under /run/platforms did not publish.
The candidate VFS library suite reproduces the existing boot-root seed test
failure. Prior QT-11 application failures and QT-29 qualification remain in
their original reports and logs.

**Actual Qalculate: plugin loaded; first window blocked at display connection.**
The authenticated shell compared the FAT input with /run/libqwayland.so
before starting the unchanged application. The mutable bundle path still
refused the shared map. Qt then found the sealed plugin through
QT_QPA_PLATFORM_PLUGIN_PATH=/run, mapped five original frames, decoded
the QWaylandIntegrationPlugin metadata and loaded /run/libqwayland.so.
The guest terminal capture records “XDG_RUNTIME_DIR is invalid or not set
in the environment” followed by “Failed to create wl_display (No such file
or directory)”. Qalculate exited 134. No registry, surface, buffer,
committed frame or window interaction was observed. In the ordinary launch
the reaper accounted for 76,652 user frames and 161 page tables; both
leases settled, ACPI S5 ran and QEMU exited 0.

The independently passing two-vCPU Wayland fixture starts its server under
a debug-only kernel feature and uses /sunlight/native-unix/wayland-fixture.
That test does not establish an ordinary release session endpoint. The next
integration gate is to make the existing service available to that session
and supply a matching runtime directory and display address. Dynamic musl
and DSO launches, default/blocked/ignored SIGABRT, and the separate memfd
pool regression passed. See the results JSON for the raw evidence paths.
