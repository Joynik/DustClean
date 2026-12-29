# Changelog

## Unreleased

## 0.2.0 — 2026-12-29

### Added

- Choose which installed Python interpreter to use for pip cache previews and cleanup.

### Changed

- Group settings and folder rules into clearer rows. See tool commands, warnings, cleanup results
  and history in a consistent layout.
- See separate Trash and permanent deletion totals in preview, with a clearer sort menu and full
  paths on hover.
- Use the same flat blue ghost on white for the macOS app icon as in the sidebar.

### Fixed

- Keep the selected page highlighted on hover and show the full Russian preview label.
- Close an open menu with Escape without closing the preview underneath.
- Keep the deletion confirmation visible even when many drives have warnings.
- Preserve choices for the current cleanup when you change tool parameters.

## 0.1.0 — 2026-12-29

### Added

- Install DustClean on Apple Silicon from the Joynik Homebrew tap or a macOS disk image.
- Add files and folders from Finder, a picker or a typed path. Group, reorder, select and rescan
  entries. Compare selected, unselected and excluded sizes.
- Filter by name, path, age and visibility. Preview changes before saving rules.
- Search and sort the preview. Keep individual items or subtrees once or exclude them permanently.
- Move eligible items to Trash or delete them permanently. Review separate totals and see which
  local external drives bypass Trash. Skip changed files and unverified drives.
- Inspect and run built-in commands for 19 developer tools. Review local Docker volumes individually
  and select trusted projects for build tasks.
- Stop after the current operation, retry failed items and review the last ten run summaries.
- Switch between English, Russian and Ukrainian and choose light, dark or system appearance. Restore
  window layout, group state and selections on launch.
- Preview settings imports, export or reset preferences and recover a validated backup.

### Fixed

- Allow multiple independent entries while rejecting duplicate and overlapping paths.
- Preserve literal names containing glob characters, backslashes and spaces in picked exceptions.
