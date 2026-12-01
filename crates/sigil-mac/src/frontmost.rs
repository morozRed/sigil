#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontApp {
    pub name: String,
    /// Empty for a process that is not in a bundle.
    pub bundle_id: String,
    pub pid: u32,
}

/// The app in front now. `NSWorkspace.frontmostApplication` needs no permission. A process with
/// no localized name is named by its bundle id, and one with neither is not reported.
#[cfg(target_os = "macos")]
pub fn frontmost() -> Option<FrontApp> {
    use objc2_app_kit::NSWorkspace;

    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
    let name = app
        .localizedName()
        .map(|s| s.to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| bundle_id.clone().filter(|id| !id.is_empty()))?;
    Some(FrontApp {
        name,
        bundle_id: bundle_id.unwrap_or_default(),
        pid: u32::try_from(app.processIdentifier()).ok()?,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn frontmost() -> Option<FrontApp> {
    None
}

/// Whether macOS's Reduce Motion accessibility preference is on.
#[cfg(target_os = "macos")]
pub fn reduce_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(not(target_os = "macos"))]
pub fn reduce_motion() -> bool {
    false
}

#[cfg(test)]
#[path = "frontmost_tests.rs"]
mod tests;
