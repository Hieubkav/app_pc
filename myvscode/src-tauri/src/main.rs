#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "windows")]
    {
        // Lean WebView2 runtime flags: limit renderer processes, disable unused Edge background features & cap V8 heap
        if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
            std::env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "--renderer-process-limit=1 --disable-background-networking --disable-component-update --disable-default-apps --disable-extensions --disable-sync --disk-cache-size=1048576 --media-cache-size=1048576 --disable-features=msSmartScreenProtection,Translate,OptimizationHints,MediaRouter,CalculateNativeWinOcclusion --js-flags=--max-old-space-size=192",
            );
        }
    }
    my_vscode_lib::run()
}
