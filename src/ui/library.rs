//! The wallpaper library view. Its content is issue #5.

pub(crate) fn build() -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name("view-grid-symbolic")
        .title("Library")
        .description("Browsing wallpapers is not available yet.")
        .build()
}
