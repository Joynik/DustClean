# DustClean

**Clear out old files on your Mac and keep the ones you still need.**

Maybe your video exports are piling up, or you keep downloading installers you only use once. Drag
those folders into DustClean, tell it what to keep and see how much space the rest takes up.
DustClean remembers your choices. You decide when to clean.

[Install with Homebrew](#install) · [GitHub Releases](https://github.com/Joynik/DustClean/releases)

![DustClean shows 6.33 GB selected for cleanup, with design drafts left unchecked and 1.16 GB excluded](docs/dustclean.png)

## Install

DustClean requires a Mac with Apple Silicon. To install it from the
[Joynik Homebrew tap](https://github.com/Joynik/homebrew-tap), run this command in Terminal.

```sh
brew install --cask joynik/tap/dustclean
```

To install manually, download the DMG from
[GitHub Releases](https://github.com/Joynik/DustClean/releases). Open it and drag **DustClean** to
**Applications**. The app is not notarized by Apple.

## Try it with one folder

1. Drag a folder from Finder into **Folders**. Choose **Edit…** from its **…** menu to keep a
   subfolder such as `Archive` or limit cleanup to files older than 30 days.
2. Choose **Preview…** to see what will go and what will stay. Uncheck a file to keep it this time,
   or choose **Always exclude** to keep it on future runs.
3. Check the destination and confirm. DustClean includes new files that match your rules when you
   confirm. It leaves the folder itself in place. In **History**, expand a reason to see which files
   DustClean skipped.

On your Mac’s internal drive, DustClean moves files to Trash by default. Empty Trash when you’re
ready to reclaim the space. **On external drives, DustClean deletes files permanently.** It shows
the drive name before cleanup.

## Developer tools

Open **Tools** to clear caches and build files from apps such as Docker, Xcode, npm and Cargo.
Review the exact commands before you run them. These commands bypass Trash and ignore folder
exclusions. For Docker volumes, DustClean shows you the list and starts with nothing selected.

If you have several Python versions, open the gear beside **pip** and choose one. DustClean shows
the exact interpreter it will use. Different Python versions can share the same pip cache.
