//! The wallpaper preview view. Its content is issue #6.

pub(crate) fn build() -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name("image-x-generic-symbolic")
        .title("No wallpaper selected")
        .description("Previewing wallpapers is not available yet.")
        .build()
}
