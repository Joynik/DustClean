# Changelog

## Unreleased

## 0.3.2 — 2026-12-31

### Added

- Expand a reason in results or History to see all skipped paths and copy any path.
- At the first file permission error, choose whether to allow administrator access for this cleanup.
  DustClean keeps your selected destination and asks only once per run.

### Changed

- Confirming a preview now includes new files that match your rules. Unchecked items and excluded
  folders stay protected.

### Fixed

- Clean selected hard links in one pass, including shared build files in Cargo caches.
- Refresh affected folder sizes after cleanup, including stopped and partial runs. A spinner in the
  header shows when a scan is in progress.

## 0.3.1 — 2026-12-30

### Fixed

- Adding folders or files now counts only the new items in the background. Existing rows keep their
  sizes and stay available while the new rows show progress.

## 0.3.0 — 2026-12-29

### Changed

- Add folders from Finder or type a path in a dialog. Create and edit groups without leaving the
  list. Drag rows in manual order to see the destination group and insertion line.
- Choose a sort order from the folder toolbar. Move entries between groups from their menus.
- Open tool settings with Configure. Back and Done now return to the page you came from.
- Show tool rows immediately and check them in parallel. Use a ready tool while the rest load.
- Keep text weight consistent across choices. Match the Trash dropdown to the Add dropdown.
- Show full import and export labels in Settings.
- Highlight tool rows once and place Copy and Clean side by side for each command.

### Fixed

- Save the value being edited when you click Done in tool settings.
- Detect completed Gradle Wrapper installations when the global command is missing. Choose a trusted
  project again if the Gradle script or launcher changes.
- Keep the tool list intact when resetting settings during detection. Allow deselecting an operation
  that is no longer supported.
- Include the project directory in copied commands. Stop before starting a command if cancellation
  arrives during validation.
- Count files already moved to Trash or deleted when a temporary folder cannot be removed. Report
  the leftover folder separately.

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
