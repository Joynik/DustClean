use anyhow::{Context, Result, ensure};
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_foundation::{
    NSFileManager, NSNumber, NSString, NSURL, NSURLVolumeIsInternalKey, NSURLVolumeIsLocalKey,
    NSURLVolumeNameKey, NSURLVolumeUUIDStringKey,
};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub uuid: String,
    pub name: String,
    pub external: bool,
}

pub trait Platform {
    fn volume(&self, root: &Path) -> Result<Volume>;
    fn trash(&self, path: &Path) -> Result<()>;
}
pub struct Mac;
impl Platform for Mac {
    fn volume(&self, root: &Path) -> Result<Volume> {
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(root).context("Invalid path")?;
            let resource = |key: &NSString| -> Result<Retained<AnyObject>> {
                let mut value = None;
                // Foundation writes an Objective-C object. Check its class before using it.
                unsafe { url.getResourceValue_forKey_error(&mut value, key) }
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                value.context("Unknown volume")
            };
            let boolean = |key| {
                resource(key)?
                    .downcast::<NSNumber>()
                    .ok()
                    .map(|v| v.boolValue())
                    .context("Unknown drive type")
            };
            let string = |key| {
                resource(key)?
                    .downcast::<NSString>()
                    .ok()
                    .map(|v| v.to_string())
                    .filter(|s| !s.is_empty())
                    .context("Unknown volume")
            };
            // These are immutable Foundation constants available on supported macOS versions.
            unsafe {
                ensure!(boolean(NSURLVolumeIsLocalKey)?, "Remote storage");
                Ok(Volume {
                    uuid: string(NSURLVolumeUUIDStringKey)?,
                    name: string(NSURLVolumeNameKey)?,
                    external: !boolean(NSURLVolumeIsInternalKey)?,
                })
            }
        })
    }
    fn trash(&self, path: &Path) -> Result<()> {
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(path).context("Invalid path")?;
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&url, None)
                .map_err(|e| match (e.domain().to_string().as_str(), e.code()) {
                    ("NSCocoaErrorDomain", 257 | 513) | ("NSPOSIXErrorDomain", 1 | 13) => {
                        std::io::Error::new(std::io::ErrorKind::PermissionDenied, e.to_string())
                            .into()
                    }
                    _ => anyhow::anyhow!("{e}"),
                })
        })
    }
}
