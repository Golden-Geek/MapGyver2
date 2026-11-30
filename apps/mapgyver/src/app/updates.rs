use golden_core::app::DesktopUpdateConfig;

pub(super) fn config() -> Option<DesktopUpdateConfig> {
    let (download_suffix, updater_suffix) = match env!("MAPGYVER_TARGET") {
        "x86_64-pc-windows-msvc" => ("-windows-x64-setup.exe", Some("-windows-x64-setup.exe")),
        "aarch64-pc-windows-msvc" => ("-windows-arm64-setup.exe", Some("-windows-arm64-setup.exe")),
        "aarch64-apple-darwin" => ("-macos-arm64.zip", Some("-macos-arm64.app.tar.gz")),
        "x86_64-apple-darwin" => ("-macos-x86_64.zip", Some("-macos-x86_64.app.tar.gz")),
        "x86_64-unknown-linux-gnu" => ("-ubuntu-24.04-amd64.deb", None),
        "aarch64-unknown-linux-gnu" => ("-debian-13-arm64.deb", None),
        "armv7-unknown-linux-gnueabihf" => ("-debian-13-armhf.deb", None),
        _ => return None,
    };
    Some(DesktopUpdateConfig {
        github_repository: "Golden-Geek/MapGyver2",
        download_suffix,
        updater_suffix,
        public_key: option_env!("MAPGYVER_UPDATE_PUBLIC_KEY"),
    })
}
