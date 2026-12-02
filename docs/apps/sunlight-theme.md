# Sunlight Theme resources

Vortex provisions the Qt directory using the home resolved from the desktop
account UID. The directory is created through native file APIs and Ring-3 VFS.
New directories use owner-only permissions. Provisioning only creates
directories and preserves existing file contents and permissions.

```text
~/.theme/sunlight-theme/
  qt/
    palette       Optional text file containing light or dark
  gtk-3.0/        Reserved for GTK 3
  gtk-4.0/        Reserved for GTK 4
  icons/          Reserved for icon sets
  cursors/        Reserved for cursor sets
```

The Qt adapter accepts one case-sensitive value, `light` or `dark`, with
optional surrounding whitespace and a total file size of at most 32 bytes.
An absent, unreadable, incomplete, or invalid file lets Qt select its
available platform default. Settings are read when a process initializes Qt.

The trusted runtime can request the `sunlight` platform theme with a
child-local `QT_QPA_PLATFORMTHEME=sunlight` when the child has no explicit
platform theme. It must supply the authenticated home as `HOME` and discover
the module through the trusted Qt plugin root. Keep the Qt plugin root
independent of the home directory. The adapter opens the palette as data
and does not register additional plugin paths.

Valid settings provide a system palette, Inter at 13 logical pixels with
Qt font substitution when Inter is unavailable, and a Fusion style
preference. The palette uses the existing Qt port of the
[sunlight-ui theme](../../sunlight-ui/theme.rs). Qt handles widget rendering,
including buttons, inputs, menus and tooltips, with its normal palette
roles. An application can set its own style, palette, font or stylesheet
through Qt, and partial palette overrides inherit the remaining defaults.
The existing Sunlight custom widget style remains separately selectable.

The adapter builds with `SUNLIGHT_BUILD_QT_PLATFORM_THEME=ON` and installs
under `plugins/platformthemes/` using the existing CMake install root.
It uses Qt's private QPA ABI and must be built against the exact Qt runtime
that loads it. Host qualification and the status of the guest runtime
binding are in the [HELIOS-QT-01 report](../audit/helios-qt-01.md).
